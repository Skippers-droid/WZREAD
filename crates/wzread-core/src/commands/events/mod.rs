pub mod backup_event;
pub mod chapters_event;
pub mod comics_event;
pub mod extension_event;
pub mod history_event;
pub mod reading_history_event;
pub mod save_comic_event;
pub mod settings_event;
pub mod sources_event;

pub use reading_history_event::get_reading_history_event;
pub use reading_history_event::save_reading_history_event;
pub use save_comic_event::emit_save_comic_event;

use std::collections::HashSet;
use std::sync::Mutex;

use once_cell::sync::OnceCell;
use serde_json::{json, Value};

static SUBSCRIBED_TYPES: OnceCell<Mutex<HashSet<String>>> = OnceCell::new();

fn subscribed_cell() -> &'static Mutex<HashSet<String>> {
    SUBSCRIBED_TYPES.get_or_init(|| Mutex::new(HashSet::new()))
}

pub(crate) fn req_str(payload: &Value, key: &str) -> String {
    payload
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

pub(crate) fn req_i64(payload: &Value, key: &str) -> i64 {
    payload.get(key).and_then(|v| v.as_i64()).unwrap_or(0)
}

pub(crate) fn req_i64_opt(payload: &Value, key: &str) -> Option<i64> {
    payload.get(key).and_then(|v| v.as_i64())
}

pub(crate) fn req_bool(payload: &Value, key: &str) -> bool {
    payload.get(key).and_then(|v| v.as_bool()).unwrap_or(false)
}

pub(crate) fn req_opt_str(payload: &Value, key: &str) -> Option<String> {
    payload
        .get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

pub async fn subscribe(payload: &Value) -> Result<Value, String> {
    let types: Vec<String> = payload
        .get("types")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let mut subscribed: Vec<String> = Vec::new();
    if let Ok(mut guard) = subscribed_cell().lock() {
        for t in types {
            guard.insert(t);
        }
        subscribed = guard.iter().cloned().collect();
    }
    subscribed.sort();
    Ok(json!({ "subscribed": subscribed }))
}
