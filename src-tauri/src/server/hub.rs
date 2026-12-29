use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use tokio::sync::broadcast::Sender;
use tokio::sync::mpsc::UnboundedSender;

#[derive(Clone)]
pub struct PendingExtension {
    pub conn: u64,
    pub extension_id: String,
}

pub struct Hub {
    tx: Sender<String>,
    conns: Mutex<HashMap<u64, UnboundedSender<String>>>,
    next_conn_id: AtomicU64,
    host_conns: Mutex<HashSet<u64>>,
    device_conns: Mutex<HashMap<u64, i64>>,
    pending: Mutex<HashMap<String, PendingExtension>>,
}

impl Hub {
    pub fn new() -> Self {
        let (tx, _) = tokio::sync::broadcast::channel(512);
        Self {
            tx,
            conns: Mutex::new(HashMap::new()),
            next_conn_id: AtomicU64::new(0),
            host_conns: Mutex::new(HashSet::new()),
            device_conns: Mutex::new(HashMap::new()),
            pending: Mutex::new(HashMap::new()),
        }
    }

    pub fn subscribe(&self) -> tokio::sync::broadcast::Receiver<String> {
        self.tx.subscribe()
    }

    pub fn publish(&self, message: String) -> bool {
        self.tx.send(message).is_ok()
    }

    pub fn register_conn(&self, tx: UnboundedSender<String>) -> u64 {
        let id = self.next_conn_id.fetch_add(1, Ordering::Relaxed) + 1;
        self.conns.lock().unwrap().insert(id, tx);
        id
    }

    pub fn unregister_conn(&self, id: u64) -> Vec<String> {
        self.conns.lock().unwrap().remove(&id);
        self.host_conns.lock().unwrap().remove(&id);
        self.device_conns.lock().unwrap().remove(&id);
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
            Some(tx) => tx.send(message).is_ok(),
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

    pub fn revoke_device_conns(&self, device_id: i64) {
        self.device_conns
            .lock()
            .unwrap()
            .retain(|_, id| *id != device_id);
    }

    pub fn single_conn(&self) -> Option<u64> {
        let conns = self.conns.lock().unwrap();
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