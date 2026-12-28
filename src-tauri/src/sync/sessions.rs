use std::collections::HashMap;
use std::net::TcpListener;
use std::sync::{Arc, Mutex, OnceLock};

use serde::Serialize;

static HOST: OnceLock<Mutex<Option<HostState>>> = OnceLock::new();
static SESSIONS: OnceLock<Mutex<HashMap<u64, Arc<Mutex<SyncSession>>>>> = OnceLock::new();
static NEXT_ID: OnceLock<Mutex<u64>> = OnceLock::new();

pub fn host_state() -> &'static Mutex<Option<HostState>> {
    HOST.get_or_init(|| Mutex::new(None))
}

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

pub fn get_session(session_id: u64) -> Option<Arc<Mutex<SyncSession>>> {
    sessions_map().lock().unwrap().get(&session_id).cloned()
}

pub struct HostState {
    pub port: u16,
    pub listener: Option<TcpListener>,
}

pub fn start_mdns_advertiser(_port: u16) {}

pub async fn accept_loop(_listener: TcpListener) {}

#[derive(Serialize)]
pub struct JsonService {
    pub host: String,
    pub port: u16,
}
