use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use uuid::Uuid;

static DEVICE_ID: OnceLock<String> = OnceLock::new();

pub fn device_id() -> Option<&'static str> {
    DEVICE_ID.get().map(|s| s.as_str())
}

pub fn set_device_id(id: String) {
    let _ = DEVICE_ID.set(id);
}

pub fn generate_device_id() -> String {
    Uuid::new_v4().to_string()
}

static SEED: AtomicU64 = AtomicU64::new(0);

pub fn nonce_suffix() -> u64 {
    SEED.fetch_add(1, Ordering::Relaxed)
}
