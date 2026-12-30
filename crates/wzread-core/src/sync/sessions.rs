use std::collections::HashMap;
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde::Serialize;

use crate::db::DbPool;

static SESSIONS: OnceLock<Mutex<HashMap<u64, Arc<Mutex<SyncSession>>>>> = OnceLock::new();
static NEXT_ID: OnceLock<Mutex<u64>> = OnceLock::new();

pub fn sessions_map() -> &'static Mutex<HashMap<u64, Arc<Mutex<SyncSession>>>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn next_id() -> &'static Mutex<u64> {
    NEXT_ID.get_or_init(|| Mutex::new(0))
}

#[derive(Clone)]
pub struct SyncSession {
    pub id: u64,
    pub peer_address: String,
    pub shared_key: Option<Vec<u8>>,
    pub device_id: String,
    pub state: SyncSessionState,
}

#[derive(Clone, Copy, PartialEq)]
pub enum SyncSessionState {
    Pending,
    Paired,
    Synced,
}

pub fn next_session_id() -> u64 {
    let mut guard = next_id().lock().unwrap();
    let id = *guard;
    *guard += 1;
    id
}

pub fn register_session(session: Arc<Mutex<SyncSession>>) {
    let id = {
        let s = session.lock().unwrap();
        s.id
    };
    sessions_map().lock().unwrap().insert(id, session);
}

pub fn remove_session(session_id: u64) {
    sessions_map().lock().unwrap().remove(&session_id);
}

pub fn get_session(session_id: u64) -> Option<Arc<Mutex<SyncSession>>> {
    sessions_map().lock().unwrap().get(&session_id).cloned()
}

pub struct HostState {
    pub account_id: i64,
    pub port: u16,
    pub shutdown: Arc<AtomicBool>,
}

pub fn start_mdns_advertiser(_port: u16) {}

pub async fn accept_loop(
    listener: TcpListener,
    pool: DbPool,
    pairing_code: String,
    shutdown: Arc<AtomicBool>,
) {
    let listener = match tokio::net::TcpListener::from_std(listener) {
        Ok(l) => l,
        Err(e) => {
            tracing::warn!("sync host could not wrap listener: {e}");
            return;
        }
    };

    loop {
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(250)) => {
                if shutdown.load(Ordering::Relaxed) {
                    break;
                }
            }
            accepted = listener.accept() => {
                match accepted {
                    Ok((stream, peer_addr)) => {
                        if shutdown.load(Ordering::Relaxed) {
                            break;
                        }
                        let pool = pool.clone();
                        let code = pairing_code.clone();
                        let account_id = pool.account_id();
                        let sync_shutdown = Arc::clone(&shutdown);
                        tokio::spawn(async move {
                            let result = crate::context::CURRENT_ACCOUNT
                                .scope(
                                    account_id,
                                    super::host_exchange(
                                        stream,
                                        peer_addr.to_string(),
                                        &pool,
                                        &code,
                                        sync_shutdown,
                                    ),
                                )
                                .await;
                            if let Err(e) = result {
                                tracing::warn!("sync exchange with {peer_addr} failed: {e}");
                            }
                        });
                    }
                    Err(e) => {
                        tracing::warn!("sync host accept failed: {e}");
                        break;
                    }
                }
            }
        }
    }
}

#[derive(Serialize)]
pub struct JsonService {
    pub host: String,
    pub port: u16,
}