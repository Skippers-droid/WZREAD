use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::anyhow;
use serde_json::{json, Value};

use super::db;
use super::pairing::{self, SyncMsg};
use super::sessions::{
    next_session_id, register_session, remove_session, SyncSession, SyncSessionState,
};
use super::{ChangeRecord, DeletionTombstone};
use crate::db::DbPool;

const SYNC_TICK: Duration = Duration::from_secs(3);

async fn send_payload<S>(
    stream: &mut S,
    pool: &DbPool,
    key: &[u8],
    device_id: &str,
    force: bool,
) -> anyhow::Result<()>
where
    S: tokio::io::AsyncReadExt + tokio::io::AsyncWriteExt + Unpin,
{
    let payload = build_sync_payload(pool, device_id).map_err(|e| anyhow!(e))?;
    let changes = payload
        .get("changes")
        .and_then(|value| value.as_array())
        .map(|value| value.len())
        .unwrap_or(0);
    let deletions = payload
        .get("deletions")
        .and_then(|value| value.as_array())
        .map(|value| value.len())
        .unwrap_or(0);
    if !force && changes == 0 && deletions == 0 {
        return Ok(());
    }
    let encrypted = pairing::encrypt_payload(key, &payload).map_err(|e| anyhow!(e))?;
    pairing::write_sync_payload(stream, &SyncMsg::Payload { encrypted }).await?;
    Ok(())
}

pub async fn host_exchange(
    mut stream: tokio::net::TcpStream,
    peer_address: String,
    pool: &DbPool,
    code: &str,
    shutdown: Arc<AtomicBool>,
) -> anyhow::Result<()> {
    let key = pairing::exchange_shares_host(&mut stream, code).await?;

    let remote: SyncMsg = pairing::read_sync_payload(&mut stream).await?;
    let payload = match remote {
        SyncMsg::Payload { encrypted } => pairing::decrypt_payload(&key, &encrypted)?,
        SyncMsg::Close => return Ok(()),
        SyncMsg::Ping => return Err(anyhow!("unexpected ping before sync payload")),
    };

    let session_id = next_session_id();
    let session = Arc::new(Mutex::new(SyncSession {
        id: session_id,
        peer_address: peer_address.clone(),
        shared_key: Some(key.clone()),
        device_id: payload
            .get("device_id")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        state: SyncSessionState::Paired,
    }));
    register_session(session.clone());

    let remote_device = session.lock().unwrap().device_id.clone();
    let (applied, skipped) =
        apply_sync_payload(pool, &payload, &remote_device).map_err(|e| anyhow!(e))?;

    let conn = crate::db::DbConn::get(pool).map_err(|e| anyhow!(e))?;
    let device_id = db::get_device_id(conn.conn()).map_err(|e| anyhow!(e))?;
    drop(conn);
    send_payload(&mut stream, pool, &key, &device_id, true).await?;

    session.lock().unwrap().state = SyncSessionState::Synced;
    tracing::info!(
        "sync exchange with {peer_address} applied {applied}, skipped {skipped}"
    );

    loop {
        if shutdown.load(Ordering::Relaxed) {
            let _ = pairing::write_sync_payload(&mut stream, &SyncMsg::Close).await;
            break;
        }
        tokio::select! {
            _ = tokio::time::sleep(SYNC_TICK) => {
                if let Err(error) = send_payload(&mut stream, pool, &key, &device_id, false).await {
                    tracing::info!("sync peer {peer_address} disconnected: {error}");
                    break;
                }
            }
            incoming = pairing::read_sync_payload(&mut stream) => match incoming {
                Ok(SyncMsg::Payload { encrypted }) => {
                    let remote_payload = pairing::decrypt_payload(&key, &encrypted)
                        .map_err(|e| anyhow!(e))?;
                    let remote_device = session.lock().unwrap().device_id.clone();
                    let (applied_now, _) = apply_sync_payload(pool, &remote_payload, &remote_device)
                        .map_err(|e| anyhow!(e))?;
                    if applied_now > 0 {
                        tracing::info!("sync from {peer_address} applied {applied_now} records");
                    }
                }
                Ok(SyncMsg::Close) => break,
                Ok(SyncMsg::Ping) => {}
                Err(error) => {
                    tracing::info!("sync peer {peer_address} disconnected: {error}");
                    break;
                }
            }
        }
    }

    remove_session(session_id);
    tracing::info!("sync session with {peer_address} ended");
    Ok(())
}

pub async fn joiner_session(
    mut stream: tokio::net::TcpStream,
    session: Arc<Mutex<SyncSession>>,
    pool: DbPool,
    key: Vec<u8>,
    device_id: String,
) {
    loop {
        tokio::select! {
            _ = tokio::time::sleep(SYNC_TICK) => {
                if let Err(error) = send_payload(&mut stream, &pool, &key, &device_id, false).await {
                    tracing::info!("sync host disconnected: {error}");
                    break;
                }
            }
            incoming = pairing::read_sync_payload(&mut stream) => match incoming {
                Ok(SyncMsg::Payload { encrypted }) => {
                    match pairing::decrypt_payload(&key, &encrypted) {
                        Ok(remote_payload) => {
                            let remote_device = session.lock().unwrap().device_id.clone();
                            if let Err(error) = apply_sync_payload(&pool, &remote_payload, &remote_device) {
                                tracing::warn!("sync payload rejected: {error}");
                            }
                        }
                        Err(error) => tracing::warn!("sync payload rejected: {error}"),
                    }
                }
                Ok(SyncMsg::Close) => break,
                Ok(SyncMsg::Ping) => {}
                Err(error) => {
                    tracing::info!("sync host disconnected: {error}");
                    break;
                }
            }
        }
    }
    remove_session(session.lock().unwrap().id);
}

pub fn build_sync_payload(pool: &DbPool, device_id: &str) -> Result<Value, String> {
    let conn = crate::db::DbConn::get(pool).map_err(|e| e.to_string())?;
    let local_state = db::load_sync_state(conn.conn(), device_id).map_err(|e| e.to_string())?;
    let cursor = db::get_last_sync_cursor(conn.conn()).map_err(|e| e.to_string())?;

    let changes: Vec<ChangeRecord> = local_state.changes_since(cursor);
    let deletions: Vec<DeletionTombstone> = local_state.deletions_since(cursor);

    Ok(json!({
        "device_id": device_id,
        "changes": changes,
        "deletions": deletions,
    }))
}

pub fn apply_sync_payload(
    pool: &DbPool,
    payload: &Value,
    device_id: &str,
) -> Result<(i64, i64), String> {
    let changes: Vec<ChangeRecord> = serde_json::from_value(
        payload
            .get("changes")
            .cloned()
            .unwrap_or(Value::Array(vec![])),
    )
    .map_err(|e| format!("invalid changes: {e}"))?;
    let deletions: Vec<DeletionTombstone> = serde_json::from_value(
        payload
            .get("deletions")
            .cloned()
            .unwrap_or(Value::Array(vec![])),
    )
    .map_err(|e| format!("invalid deletions: {e}"))?;

    let mut conn = crate::db::DbConn::get(pool).map_err(|e| e.to_string())?;
    let mut applied = 0i64;
    let mut skipped = 0i64;

    let tx = conn.conn_mut().transaction().map_err(|e| e.to_string())?;

    for change in &changes {
        if db::apply_change(&tx, change).map_err(|e| e.to_string())? {
            applied += 1;
        } else {
            skipped += 1;
        }
    }
    for tombstone in &deletions {
        if db::apply_deletion(&tx, tombstone).map_err(|e| e.to_string())? {
            applied += 1;
        } else {
            skipped += 1;
        }
    }

    let now = chrono::Utc::now().to_rfc3339();
    tx.execute(
        "INSERT INTO sync_meta (device_id, last_sync_at) VALUES (?, ?)
         ON CONFLICT(device_id) DO UPDATE SET last_sync_at = excluded.last_sync_at",
        rusqlite::params![device_id, &now],
    )
    .map_err(|e| e.to_string())?;

    tx.commit().map_err(|e| e.to_string())?;

    Ok((applied, skipped))
}
