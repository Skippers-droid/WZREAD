use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use tokio::sync::mpsc::Sender;

use wzread_core::db::DbPool;

pub const CLOSE_SENTINEL: &str = "__wzread_close__";

#[derive(Clone)]
pub struct PendingExtension {
    pub conn: u64,
    pub extension_id: String,
}

#[derive(Clone)]
pub struct ConnAccount {
    pub account_id: i64,
    pub session: String,
    pub pool: DbPool,
}

pub struct Hub {
    conns: Mutex<HashMap<u64, Sender<String>>>,
    next_conn_id: AtomicU64,
    host_conns: Mutex<HashSet<u64>>,
    device_conns: Mutex<HashMap<u64, i64>>,
    account_conns: Mutex<HashMap<u64, ConnAccount>>,
    pending: Mutex<HashMap<String, PendingExtension>>,
}

impl Hub {
    pub fn new() -> Self {
        Self {
            conns: Mutex::new(HashMap::new()),
            next_conn_id: AtomicU64::new(0),
            host_conns: Mutex::new(HashSet::new()),
            device_conns: Mutex::new(HashMap::new()),
            account_conns: Mutex::new(HashMap::new()),
            pending: Mutex::new(HashMap::new()),
        }
    }

    pub fn register_conn(&self, tx: Sender<String>) -> u64 {
        let id = self.next_conn_id.fetch_add(1, Ordering::Relaxed) + 1;
        self.conns.lock().unwrap().insert(id, tx);
        id
    }

    pub fn unregister_conn(&self, id: u64) -> Vec<String> {
        self.conns.lock().unwrap().remove(&id);
        self.host_conns.lock().unwrap().remove(&id);
        self.device_conns.lock().unwrap().remove(&id);
        self.account_conns.lock().unwrap().remove(&id);
        let mut pending = self.pending.lock().unwrap();
        let orphaned: Vec<String> = pending
            .iter()
            .filter(|(_, meta)| meta.conn == id)
            .map(|(request_id, _)| request_id.clone())
            .collect();
        for request_id in &orphaned {
            pending.remove(request_id);
        }
        orphaned
    }

    pub fn send_to_conn(&self, id: u64, message: String) -> bool {
        let tx = self.conns.lock().unwrap().get(&id).cloned();
        match tx {
            Some(tx) => match tx.try_send(message) {
                Ok(()) => true,
                Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {
                    tracing::warn!(
                        "Dropping outbound frame for connection {}: send buffer full",
                        id
                    );
                    false
                }
                Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => false,
            },
            None => false,
        }
    }

    pub fn set_host_conn(&self, id: u64) {
        self.host_conns.lock().unwrap().insert(id);
    }

    pub fn is_host_conn(&self, id: u64) -> bool {
        self.host_conns.lock().unwrap().contains(&id)
    }

    pub fn set_device_conn(&self, id: u64, device_id: i64) {
        self.device_conns.lock().unwrap().insert(id, device_id);
    }

    pub fn device_of_conn(&self, id: u64) -> Option<i64> {
        self.device_conns.lock().unwrap().get(&id).copied()
    }

    pub fn host_conn(&self) -> Option<u64> {
        self.host_conns.lock().unwrap().iter().next().copied()
    }

    pub fn set_conn_account(&self, conn_id: u64, account: ConnAccount) {
        self.account_conns
            .lock()
            .unwrap()
            .insert(conn_id, account);
    }

    pub fn conn_account(&self, conn_id: u64) -> Option<ConnAccount> {
        self.account_conns.lock().unwrap().get(&conn_id).cloned()
    }

    pub fn publish_account(&self, account_id: i64, message: String) {
        let targets: Vec<u64> = self
            .account_conns
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, account)| account.account_id == account_id)
            .map(|(conn, _)| *conn)
            .collect();
        for conn in targets {
            self.send_to_conn(conn, message.clone());
        }
    }

    pub fn publish_all_accounts(&self, message: String) {
        let targets: Vec<u64> = self
            .account_conns
            .lock()
            .unwrap()
            .keys()
            .copied()
            .collect();
        for conn in targets {
            self.send_to_conn(conn, message.clone());
        }
    }

    pub fn publish_to_host(&self, message: String) {
        let targets: Vec<u64> = self.host_conns.lock().unwrap().iter().copied().collect();
        for conn in targets {
            self.send_to_conn(conn, message.clone());
        }
    }

    fn close_conns(&self, targets: Vec<u64>) {
        for conn in &targets {
            self.send_to_conn(*conn, CLOSE_SENTINEL.to_string());
        }
        let mut accounts = self.account_conns.lock().unwrap();
        for conn in targets {
            accounts.remove(&conn);
        }
    }

    pub fn revoke_session(&self, session: &str) {
        let targets: Vec<u64> = {
            let accounts = self.account_conns.lock().unwrap();
            accounts
                .iter()
                .filter(|(_, account)| account.session == session)
                .map(|(conn, _)| *conn)
                .collect()
        };
        self.close_conns(targets);
    }

    pub fn revoke_device_conns(&self, device_id: i64) {
        let targets: Vec<u64> = self
            .device_conns
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, id)| **id == device_id)
            .map(|(conn, _)| *conn)
            .collect();
        self.close_conns(targets);
        self.device_conns
            .lock()
            .unwrap()
            .retain(|_, id| *id != device_id);
    }

    pub fn conns_for_account(&self, account_id: i64) -> Vec<u64> {
        self.account_conns
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, account)| account.account_id == account_id)
            .map(|(conn, _)| *conn)
            .collect()
    }

    pub fn single_conn_for_account(&self, account_id: i64) -> Option<u64> {
        let matches: Vec<u64> = self
            .account_conns
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, account)| account.account_id == account_id)
            .map(|(conn, _)| *conn)
            .collect();
        if matches.len() == 1 {
            matches.first().copied()
        } else {
            None
        }
    }

    pub fn single_conn(&self) -> Option<u64> {
        let conns = self.account_conns.lock().unwrap();
        if conns.len() == 1 {
            conns.keys().next().copied()
        } else {
            None
        }
    }

    pub fn record_pending(&self, request_id: String, conn: u64, extension_id: String) {
        self.pending
            .lock()
            .unwrap()
            .insert(request_id, PendingExtension { conn, extension_id });
    }

    pub fn claim_response(&self, request_id: &str, from_conn: u64) -> Option<String> {
        let mut pending = self.pending.lock().unwrap();
        match pending.get(request_id) {
            Some(meta) if meta.conn == from_conn => {
                pending.remove(request_id).map(|meta| meta.extension_id)
            }
            _ => None,
        }
    }

    pub fn bound_extension_for_conn(&self, from_conn: u64, requested: &str) -> Option<String> {
        let pending = self.pending.lock().unwrap();
        pending
            .values()
            .find(|meta| meta.conn == from_conn && meta.extension_id == requested)
            .map(|meta| meta.extension_id.clone())
    }
}