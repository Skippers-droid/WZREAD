use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::sync::exchange::{apply_sync_payload, build_sync_payload};
use crate::sync::{
    db,
    pairing::{self, SyncMsg},
    sessions::{
        accept_loop, next_session_id, register_session, HostState, SyncSession,
        SyncSessionState,
    },
};

use crate::db::DbPool;

static HOST: std::sync::OnceLock<Mutex<Option<HostState>>> = std::sync::OnceLock::new();
static PAIRING_CODE: std::sync::OnceLock<Mutex<Option<String>>> = std::sync::OnceLock::new();

fn host_state() -> &'static Mutex<Option<HostState>> {
    HOST.get_or_init(|| Mutex::new(None))
}

fn pairing_code_slot() -> &'static Mutex<Option<String>> {
    PAIRING_CODE.get_or_init(|| Mutex::new(None))
}

fn lan_address() -> Option<String> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    let addr = socket.local_addr().ok()?;
    Some(addr.ip().to_string())
}

fn sync_error_if_hosting() -> Result<(), String> {
    if host_state().lock().unwrap().is_some() {
        return Err("sync host already running".to_string());
    }
    Ok(())
}

pub async fn sync_status(session: Option<String>) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    sync_status_value(&pool).await
}

pub async fn sync_status_value(pool: &DbPool) -> Result<Value, String> {
    let conn = crate::db::DbConn::get(pool).map_err(|e| e.to_string())?;
    let device_id = db::get_device_id(conn.conn()).map_err(|e| e.to_string())?;
    let device_name = db::get_device_name(conn.conn()).map_err(|e| e.to_string())?;
    let host = host_state().lock().unwrap();
    let is_host = host.is_some();
    let host_port = host.as_ref().map(|h| h.port);
    drop(host);
    let pairing_code = pairing_code_slot().lock().unwrap().clone();
    let connected_peers = {
        let sessions = crate::sync::sessions::sessions_map().lock().unwrap();
        sessions.len()
    };
    let last_sync = db::get_last_sync(conn.conn()).map_err(|e| e.to_string())?;
    let host_url = match (is_host, host_port) {
        (true, Some(port)) => match lan_address() {
            Some(ip) => Some(format!("{ip}:{port}")),
            None => Some(format!("127.0.0.1:{port}")),
        },
        _ => None,
    };

    Ok(json!({
        "device_id": device_id,
        "device_name": device_name,
        "is_host": is_host,
        "host_port": host_port,
        "host_url": host_url,
        "pairing_code": pairing_code,
        "connected_peers": connected_peers,
        "last_sync": last_sync,
    }))
}

pub async fn sync_start_host(session: Option<String>, port: Option<u16>) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    sync_start_host_value(&pool, port).await
}

pub async fn sync_start_host_value(pool: &DbPool, port: Option<u16>) -> Result<Value, String> {
    sync_error_if_hosting()?;

    let conn = crate::db::DbConn::get(pool).map_err(|e| e.to_string())?;
    let device_id = db::get_device_id(conn.conn()).map_err(|e| e.to_string())?;
    drop(conn);

    let port = port.unwrap_or(0);
    let listener = std::net::TcpListener::bind(("0.0.0.0", port))
        .map_err(|e| format!("failed to bind sync port: {e}"))?;
    let real_port = listener.local_addr().map_err(|e| e.to_string())?.port();

    let code = pairing::generate_code();
    *pairing_code_slot().lock().unwrap() = Some(code.clone());

    crate::sync::start_mdns_advertiser(real_port);

    let shutdown = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let state = HostState {
        account_id: pool.account_id(),
        port: real_port,
        shutdown: Arc::clone(&shutdown),
    };
    *host_state().lock().unwrap() = Some(state);

    let pool_clone = pool.clone();
    let code_clone = code.clone();
    crate::context::spawn(async move {
        accept_loop(listener, pool_clone, code_clone, shutdown).await;
    });

    let host_url = lan_address()
        .map(|ip| format!("{ip}:{real_port}"))
        .unwrap_or_else(|| format!("127.0.0.1:{real_port}"));

    tracing::info!("Sync host started on {host_url}");

    Ok(json!({
        "success": true,
        "port": real_port,
        "host_url": host_url,
        "pairing_code": code,
        "device_id": device_id,
    }))
}

pub async fn sync_stop_host() -> Result<Value, String> {
    sync_stop_host_value().await
}

pub async fn sync_stop_host_value() -> Result<Value, String> {
    stop_host_for_account(None);
    Ok(json!({ "success": true }))
}

pub fn stop_host_for_account(account_id: Option<i64>) {
    let mut guard = host_state().lock().unwrap();
    let should_stop = match guard.as_ref() {
        Some(host) => account_id.is_none() || Some(host.account_id) == account_id,
        None => false,
    };
    if should_stop {
        if let Some(host) = guard.take() {
            host.shutdown
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        *pairing_code_slot().lock().unwrap() = None;
    }
}

pub async fn sync_connect(
    session: Option<String>,
    peer_address: String,
    code: String,
) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    sync_connect_value(&pool, peer_address, code).await
}

pub async fn sync_connect_value(
    pool: &DbPool,
    peer_address: String,
    code: String,
) -> Result<Value, String> {
    let trimmed = peer_address.trim().trim_start_matches("ws://").to_string();
    let addr: SocketAddr = trimmed
        .parse()
        .or_else(|_| {
            let (host, port) = trimmed
                .rsplit_once(':')
                .ok_or_else(|| "host address must be ip:port".to_string())?;
            if host.contains(':') {
                return Err("bare IPv6 addresses are not supported; wrap them in brackets".to_string());
            }
            let port: u16 = port
                .parse()
                .map_err(|_| "host address port must be numeric".to_string())?;
            std::net::ToSocketAddrs::to_socket_addrs(&(host, port))
                .map_err(|e| format!("failed to resolve host: {e}"))?
                .next()
                .ok_or_else(|| "failed to resolve host".to_string())
        })
        .map_err(|e: String| format!("invalid host address: {e}"))?;

    let conn = crate::db::DbConn::get(pool).map_err(|e| e.to_string())?;
    let device_id = db::get_device_id(conn.conn()).map_err(|e| e.to_string())?;
    drop(conn);

    let mut stream = tokio::net::TcpStream::connect(addr)
        .await
        .map_err(|e| format!("could not reach sync host at {addr}: {e}"))?;

    let key = pairing::exchange_shares_joiner(&mut stream, &code)
        .await
        .map_err(|e| e.to_string())?;

    let session_id = next_session_id();
    let session = Arc::new(Mutex::new(SyncSession {
        id: session_id,
        peer_address: addr.to_string(),
        shared_key: Some(key.clone()),
        device_id: device_id.clone(),
        state: SyncSessionState::Paired,
    }));
    register_session(session.clone());

    let local_payload = build_sync_payload(pool, &device_id)?;
    let encrypted = pairing::encrypt_payload(&key, &local_payload).map_err(|e| e.to_string())?;
    pairing::write_sync_payload(&mut stream, &SyncMsg::Payload { encrypted })
        .await
        .map_err(|e| e.to_string())?;

    let remote: SyncMsg = pairing::read_sync_payload(&mut stream)
        .await
        .map_err(|e| e.to_string())?;
    let encrypted = match remote {
        SyncMsg::Payload { encrypted } => encrypted,
        SyncMsg::Close => return Err("sync host closed the connection".to_string()),
        SyncMsg::Ping => return Err("unexpected ping from sync host".to_string()),
    };
    let peer_payload =
        pairing::decrypt_payload(&key, &encrypted).map_err(|e| e.to_string())?;

    let (applied, skipped) = apply_sync_payload(pool, &peer_payload, &device_id)?;

    session.lock().unwrap().state = SyncSessionState::Synced;

    let task_session = session.clone();
    let task_pool = pool.clone();
    let task_key = key.clone();
    let task_device_id = device_id.clone();
    crate::context::spawn(async move {
        crate::sync::exchange::joiner_session(
            stream,
            task_session,
            task_pool,
            task_key,
            task_device_id,
        )
        .await;
    });

    let peer_device = peer_payload
        .get("device_id")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();

    Ok(json!({
        "success": true,
        "session_id": session_id,
        "peer_device_id": peer_device,
        "applied": applied,
        "skipped": skipped,
    }))
}