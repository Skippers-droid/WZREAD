use crate::db::DbConn;
use crate::db::DbPool;
use crate::extension::get_app_handle;
use crate::services::ReadingHistoryService;
use serde_json::Value;
use tauri::{Emitter, State};
use crate::sync::tracker::TrackerService;

#[tauri::command(rename_all = "snake_case")]
pub async fn save_reading_history_event(
    pool: State<'_, DbPool>,
    extension_id: String,
    id: String,
    chapter_number: i64,
    chapter_slug: String,
    title: Option<String>,
    page_number: i64,
    cover: Option<String>,
) -> Result<Value, String> {
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    ReadingHistoryService::save_reading_history_ext(
        &conn,
        &extension_id,
        &id,
        chapter_number,
        &chapter_slug,
        title.as_deref(),
        page_number,
        cover.as_deref(),
    )
    .map_err(|e| e.to_string())?;

    let event_payload = serde_json::json!({
        "extension_id": extension_id,
        "id": id,
        "chapter_number": chapter_number,
        "chapter_slug": chapter_slug,
        "title": title,
        "page_number": page_number,
        "cover": cover,
    });

    let event = serde_json::json!({ "jsonrpc": "2.0", "method": "reading_history", "params": event_payload });
    if let Some(app) = get_app_handle() {
        let _ = app.emit("app:event", event.clone());
    }
    crate::push_app_event(event);

    // Auto-sync to tracker if sync_after_reading is enabled
    let key = format!("tracked_manga_{}_{}", extension_id, id);
    if let Some(tracked) = crate::services::SettingsService::get_setting::<Value>(&conn, &key)
        .map_err(|e| e.to_string())?
    {
        if let Some(obj) = tracked.as_object() {
            let sync_after = obj
                .get("sync_after_reading")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if sync_after {
                // Get comic title from tracked data
                let comic_title = obj
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let ext_id = obj
                    .get("extension_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or(&extension_id)
                    .to_string();
                let comic_id = obj
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or(&id)
                    .to_string();

                // Drop conn before async call
                drop(conn);

                let _ = TrackerService::sync_tracked_comic(
                    &ext_id,
                    &comic_id,
                    &comic_title,
                    Some(chapter_number as f64),
                )
                .await;
            }
        }
    }

    Ok(serde_json::json!({ "success": true }))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_reading_history_event(
    pool: State<'_, DbPool>,
    extension_id: String,
    id: String,
) -> Result<Value, String> {
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let history = ReadingHistoryService::get_reading_history_ext(&conn, &extension_id, &id)
        .map_err(|e| e.to_string())?;

    let event_payload = serde_json::json!({
        "extension_id": extension_id,
        "id": id,
        "history": history,
    });

    let event = serde_json::json!({ "jsonrpc": "2.0", "method": "reading_history", "params": event_payload });
    if let Some(app) = get_app_handle() {
        let _ = app.emit("app:event", event.clone());
    }
    crate::push_app_event(event);

    serde_json::to_value(history).map_err(|e| e.to_string())
}
