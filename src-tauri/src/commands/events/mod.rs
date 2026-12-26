pub mod backup_event;
pub mod chapters_event;
pub mod comics_event;
pub mod extension_event;
pub mod get_tags_event;
pub mod history_event;
pub mod keiyoushi_event;
pub mod reading_history_event;
pub mod save_comic_event;
pub mod settings_event;
pub mod sources_event;

pub use get_tags_event::get_created_tags;
pub use reading_history_event::get_reading_history_event;
pub use reading_history_event::save_reading_history_event;
pub use save_comic_event::emit_save_comic_event;

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use once_cell::sync::OnceCell;
use serde_json::{json, Value};
use tauri::State;

use crate::db::DbPool;
use crate::extension::bus::ExtensionBus;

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

#[tauri::command(rename_all = "snake_case")]
pub async fn events(
    pool: State<'_, DbPool>,
    bus: State<'_, Arc<ExtensionBus>>,
    operation: Option<String>,
    payload: Option<Value>,
    operations: Option<Vec<Value>>,
) -> Result<Value, String> {
    let pool = (*pool).clone();
    let bus = (*bus).clone();

    if let Some(ops) = operations {
        let mut results = Vec::new();
        for op in &ops {
            let op_name = op.get("operation").and_then(|v| v.as_str()).unwrap_or("");
            let op_payload = op.get("payload").cloned().unwrap_or(Value::Null);
            match dispatch_operation(op_name, &op_payload, &pool, &bus).await {
                Ok(result) => results.push(json!({ "operation": op_name, "result": result })),
                Err(error) => results.push(json!({ "operation": op_name, "error": error })),
            }
        }
        return Ok(Value::Array(results));
    }

    let payload = payload.unwrap_or(Value::Null);
    let operation = operation.unwrap_or_default();
    dispatch_operation(&operation, &payload, &pool, &bus).await
}

async fn dispatch_operation(
    operation: &str,
    payload: &Value,
    pool: &DbPool,
    bus: &Arc<ExtensionBus>,
) -> Result<Value, String> {
    match operation {
        "subscribe" => {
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
        "subscriptions" => {
            let mut subscribed: Vec<String> = Vec::new();
            if let Ok(guard) = subscribed_cell().lock() {
                subscribed = guard.iter().cloned().collect();
            }
            subscribed.sort();
            Ok(json!({ "subscriptions": subscribed }))
        }
        "get_active_source"
        | "save_source"
        | "set_active_source"
        | "delete_source"
        | "get_source_extensions"
        | "get_active_extensions"
        | "get_extension_by_id"
        | "set_active_extension"
        | "uninstall_extension" => sources_event::dispatch(&operation, &payload, &pool, &bus).await,
        "get_pagination_extensions"
        | "get_episode_streams"
        | "get_novel_chapter"
        | "get_chapter_data"
        | "download_extension"
        | "browse"
        | "get_extension_download_status"
        | "check_extension_updates"
        | "update_extension" => extension_event::dispatch(&operation, &payload, &pool, &bus).await,
        "get_all_comics" | "save_comic" | "get_comic_details" | "delete_comic" | "save_tag"
        | "delete_tag" | "reorder_tags" | "get_created_tags" | "get_latest_updates" => {
            comics_event::dispatch(&operation, &payload, &pool, &bus).await
        }
        "get_cached_chapter_images"
        | "download_chapter"
        | "get_chapter_download_status"
        | "delete_chapter_download" => {
            chapters_event::dispatch(&operation, &payload, &pool, &bus).await
        }
        "reading_history"
        | "get_reading_history"
        | "get_reading_history_ext"
        | "get_last_read_ext"
        | "get_chapter_history_ext"
        | "delete_chapter_history_ext"
        | "save_reading_history_event"
        | "get_reading_history_event"
        | "delete_all_reading_history" => {
            history_event::dispatch(&operation, &payload, &pool, &bus).await
        }
        "get_settings"
        | "save_settings"
        | "get_user_agent"
        | "save_user_agent"
        | "get_setting"
        | "set_setting"
        | "get_sources"
        | "get_trackers"
        | "set_tracker"
        | "verify_tracker"
        | "sync_tracked_comic"
        | "get_tracked_comics"
        | "mangaupdates_search"
        | "mangaupdates_login"
        | "set_sensitive_setting"
        | "set_tts_settings"
        | "set_reading_setting" => {
            settings_event::dispatch(&operation, &payload, &pool, &bus).await
        }
        "keiyoushi_status"
        | "keiyoushi_start"
        | "keiyoushi_sources"
        | "keiyoushi_extensions"
        | "keiyoushi_installed"
        | "keiyoushi_install"
        | "keiyoushi_uninstall" => keiyoushi_event::dispatch(&operation, &payload, &pool).await,
        "get_backup_data"
        | "restore_backup"
        | "import_backup_manga"
        | "get_unassigned_comics"
        | "auto_migrate"
        | "migrate_mangabaka_library"
        | "import_bookmarks"
        | "delete_unmigrated_comic" => backup_event::dispatch(&operation, &payload, &pool).await,
        _ => Err(format!("Unknown events operation: {}", operation)),
    }
}
