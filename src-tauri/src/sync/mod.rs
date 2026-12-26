use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

pub mod mangabaka_sync;
use tauri::State;
use wzread_sync::{
    self, db, pairing,
    sessions::{accept_loop, get_session, register_session, start_mdns_advertiser, HostState},
    ChangeRecord, DeletionTombstone,
};

use crate::db::DbPool;

static HOST: std::sync::OnceLock<Mutex<Option<HostState>>> = std::sync::OnceLock::new();
static SESSIONS: std::sync::OnceLock<
    Mutex<HashMap<u64, Arc<Mutex<wzread_sync::sessions::SyncSession>>>>,
> = std::sync::OnceLock::new();

fn host_state() -> &'static Mutex<Option<HostState>> {
    HOST.get_or_init(|| Mutex::new(None))
}

fn sessions_map() -> &'static Mutex<HashMap<u64, Arc<Mutex<wzread_sync::sessions::SyncSession>>>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct SyncStatus {
    pub device_id: String,
    pub device_name: String,
    pub is_host: bool,
    pub host_port: Option<u16>,
    pub connected_peers: usize,
    pub last_sync: Option<String>,
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sync_status(pool: State<'_, DbPool>) -> Result<Value, String> {
    let conn = crate::db::DbConn::get(&pool.inner()).map_err(|e| e.to_string())?;
    let device_id = db::get_device_id(conn.conn()).map_err(|e| e.to_string())?;
    let device_name = db::get_device_name(conn.conn()).map_err(|e| e.to_string())?;
    let host = host_state().lock().unwrap();
    let is_host = host.is_some();
    let host_port = host.as_ref().map(|h| h.port);
    let sessions = sessions_map().lock().unwrap();
    let connected_peers = sessions.len();
    let last_sync = db::get_last_sync(conn.conn()).map_err(|e| e.to_string())?;
    drop(host);
    drop(sessions);

    Ok(serde_json::json!({
        "device_id": device_id,
        "device_name": device_name,
        "is_host": is_host,
        "host_port": host_port,
        "connected_peers": connected_peers,
        "last_sync": last_sync,
    }))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sync_start_host(pool: State<'_, DbPool>, port: Option<u16>) -> Result<Value, String> {
    let conn = crate::db::DbConn::get(&pool.inner()).map_err(|e| e.to_string())?;
    let device_id = db::get_device_id(conn.conn()).map_err(|e| e.to_string())?;
    let port = port.unwrap_or(0);
    let listener = std::net::TcpListener::bind(("0.0.0.0", port))
        .map_err(|e| format!("failed to bind sync port: {e}"))?;
    let real_port = listener.local_addr().map_err(|e| e.to_string())?.port();

    start_mdns_advertiser(real_port);

    let state = HostState {
        port: real_port,
        listener: listener.try_clone().ok(),
    };
    let mut host = host_state().lock().unwrap();
    if host.is_some() {
        return Err("sync host already running".to_string());
    }
    *host = Some(state);
    drop(host);

    tokio::spawn(async move {
        accept_loop(listener).await;
    });

    Ok(serde_json::json!({
        "success": true,
        "port": real_port,
        "device_id": device_id,
    }))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sync_stop_host() -> Result<Value, String> {
    let mut host = host_state().lock().unwrap();
    host.take();
    Ok(serde_json::json!({ "success": true }))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sync_discover(_timeout_secs: Option<u64>) -> Result<Value, String> {
    Ok(serde_json::json!({ "services": Vec::<wzread_sync::sessions::JsonService>::new() }))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sync_pair(
    pool: State<'_, DbPool>,
    peer_address: String,
    code: Option<String>,
) -> Result<Value, String> {
    let conn = crate::db::DbConn::get(&pool.inner()).map_err(|e| e.to_string())?;
    let device_id = db::get_device_id(conn.conn()).map_err(|e| e.to_string())?;

    let addr: SocketAddr = peer_address
        .parse()
        .map_err(|e| format!("invalid peer address: {}", e))?;

    let device_id_clone = device_id.clone();

    if let Some(code) = code {
        let (session_id, shared_key) = pairing::run_pairing_joiner(addr, &code)
            .await
            .map_err(|e| e.to_string())?;
        let session = Arc::new(Mutex::new(wzread_sync::sessions::SyncSession {
            id: session_id,
            peer_address: peer_address.clone(),
            shared_key: Some(shared_key),
            device_id: device_id_clone,
            state: wzread_sync::sessions::SyncSessionState::Paired,
        }));
        register_session(session.clone());
        return Ok(serde_json::json!({
            "success": true,
            "session_id": session_id,
            "device_id": device_id,
        }));
    }

    let (session_id, code_out) = pairing::run_pairing_host(addr)
        .await
        .map_err(|e| e.to_string())?;
    Ok(serde_json::json!({
        "success": true,
        "session_id": session_id,
        "pairing_code": code_out,
        "device_id": device_id,
    }))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sync_preview(pool: State<'_, DbPool>, session_id: u64) -> Result<Value, String> {
    let conn = crate::db::DbConn::get(&pool.inner()).map_err(|e| e.to_string())?;
    let session =
        get_session(session_id).ok_or_else(|| format!("session {} not found", session_id))?;

    let mut s = session.lock().unwrap();
    let key = s
        .shared_key
        .take()
        .ok_or_else(|| "session not paired".to_string())?;

    let local_state = db::load_sync_state(conn.conn(), &s.device_id).map_err(|e| e.to_string())?;
    let cursor = db::get_last_sync_cursor(conn.conn()).map_err(|e| e.to_string())?;

    let changes: Vec<ChangeRecord> = local_state.changes_since(cursor);
    let deletions: Vec<DeletionTombstone> = local_state.deletions_since(cursor);

    let preview = json!({
        "changes": changes,
        "deletions": deletions,
        "device_id": s.device_id,
    });
    let encrypted = pairing::encrypt_payload(&key, &preview).map_err(|e| e.to_string())?;
    s.shared_key = Some(key);

    Ok(serde_json::json!({
        "success": true,
        "change_count": changes.len(),
        "deletion_count": deletions.len(),
        "encrypted_preview": encrypted,
    }))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sync_apply(
    pool: State<'_, DbPool>,
    session_id: u64,
    encrypted_preview: String,
) -> Result<Value, String> {
    let mut conn = crate::db::DbConn::get(&pool.inner()).map_err(|e| e.to_string())?;
    let session =
        get_session(session_id).ok_or_else(|| format!("session {} not found", session_id))?;

    let mut s = session.lock().unwrap();
    let key = s
        .shared_key
        .take()
        .ok_or_else(|| "session not paired".to_string())?;

    let preview: Value =
        pairing::decrypt_payload(&key, &encrypted_preview).map_err(|e| e.to_string())?;
    let changes: Vec<ChangeRecord> = serde_json::from_value(
        preview
            .get("changes")
            .cloned()
            .unwrap_or(Value::Array(vec![])),
    )
    .map_err(|e| format!("invalid changes: {}", e))?;
    let deletions: Vec<DeletionTombstone> = serde_json::from_value(
        preview
            .get("deletions")
            .cloned()
            .unwrap_or(Value::Array(vec![])),
    )
    .map_err(|e| format!("invalid deletions: {}", e))?;

    let mut applied = 0i64;
    let mut skipped = 0i64;

    let tx = conn.conn_mut().transaction().map_err(|e| e.to_string())?;

    for change in changes {
        if db::apply_change(&tx, &change).map_err(|e| e.to_string())? {
            applied += 1;
        } else {
            skipped += 1;
        }
    }
    for tombstone in deletions {
        if db::apply_deletion(&tx, &tombstone).map_err(|e| e.to_string())? {
            applied += 1;
        } else {
            skipped += 1;
        }
    }

    let now = chrono::Utc::now().to_rfc3339();
    tx.execute(
        "UPDATE sync_meta SET last_sync_at = ? WHERE device_id = ?",
        rusqlite::params![&now, &s.device_id],
    )
    .map_err(|e| e.to_string())?;

    tx.commit().map_err(|e| e.to_string())?;
    s.shared_key = Some(key);

    Ok(serde_json::json!({
        "success": true,
        "applied": applied,
        "skipped": skipped,
    }))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sync_close_session(session_id: u64) -> Result<Value, String> {
    let mut sessions = sessions_map().lock().unwrap();
    sessions.remove(&session_id);
    Ok(serde_json::json!({ "success": true }))
}
