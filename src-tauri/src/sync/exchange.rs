use std::sync::{Arc, Mutex};

use anyhow::anyhow;
use serde_json::{json, Value};

use super::db;
use super::pairing::{self, SyncMsg};
use super::sessions::{next_session_id, register_session, SyncSession, SyncSessionState};
use super::{ChangeRecord, DeletionTombstone};
use crate::db::DbPool;

pub async fn host_exchange(
    mut stream: tokio::net::TcpStream,
    peer_address: String,
    pool: &DbPool,
    code: &str,
) -> anyhow::Result<()> {
    let key = pairing::exchange_shares_host(&mut stream, code).await?;

    let remote: SyncMsg = pairing::read_sync_payload(&mut stream).await?;
    let encrypted = match remote {
        SyncMsg::Payload { encrypted } => encrypted,
    };
    let payload = pairing::decrypt_payload(&key, &encrypted)?;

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

    let (applied, skipped) = {
        let remote_device = session.lock().unwrap().device_id.clone();
        apply_sync_payload(pool, &payload, &remote_device).map_err(|e| anyhow!(e))?
    };

    let conn = crate::db::DbConn::get(pool).map_err(|e| anyhow!(e))?;
    let device_id = db::get_device_id(conn.conn()).map_err(|e| anyhow!(e))?;
    drop(conn);
    let local_payload = build_sync_payload(pool, &device_id).map_err(|e| anyhow!(e))?;
    let reply = pairing::encrypt_payload(&key, &local_payload)?;
    pairing::write_sync_payload(&mut stream, &SyncMsg::Payload { encrypted: reply }).await?;

    session.lock().unwrap().state = SyncSessionState::Synced;
    tracing::info!("sync exchange with {peer_address} applied {applied}, skipped {skipped}");
    Ok(())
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
