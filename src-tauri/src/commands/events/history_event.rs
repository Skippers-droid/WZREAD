use std::sync::Arc;

use serde_json::Value;
use tauri::Emitter;

use crate::commands::events::{req_i64, req_opt_str, req_str};
use crate::db::{DbConn, DbPool};
use crate::extension::bus::ExtensionBus;
use crate::extension::get_app_handle;
use crate::services::ReadingHistoryService;

pub(crate) async fn dispatch(
    operation: &str,
    payload: &Value,
    pool: &DbPool,
    _bus: &Arc<ExtensionBus>,
) -> Result<Value, String> {
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;

    match operation {
        "reading_history" => {
            let work_id = {
                let id = req_str(payload, "id");
                if !id.is_empty() {
                    id
                } else {
                    req_str(payload, "ext_id")
                }
            };
            match req_str(payload, "method").to_lowercase().as_str() {
                "post" => {
                    ReadingHistoryService::save_reading_history_ext(
                        &conn,
                        &req_str(payload, "extension_id"),
                        &work_id,
                        req_i64(payload, "chapter_number"),
                        &req_str(payload, "chapter_slug"),
                        req_opt_str(payload, "title").as_deref(),
                        req_i64(payload, "page_number"),
                        req_opt_str(payload, "cover").as_deref(),
                    )
                    .map_err(|e| e.to_string())?;
                    Ok(Value::Null)
                }
                "delete" => {
                    ReadingHistoryService::delete_reading_history(
                        &conn,
                        &req_str(payload, "extension_id"),
                        &work_id,
                    )
                    .map_err(|e| e.to_string())?;
                    Ok(Value::Null)
                }
                other => Err(format!(
                    "Unknown reading_history method: {} (expected post or delete)",
                    other
                )),
            }
        }
        "get_reading_history_ext" => {
            let history = ReadingHistoryService::get_reading_history_ext(
                &conn,
                &req_str(payload, "extension_id"),
                &req_str(payload, "id"),
            )
            .map_err(|e| e.to_string())?;
            serde_json::to_value(history).map_err(|e| e.to_string())
        }
        "get_last_read_ext" => {
            let entry = ReadingHistoryService::get_last_read_ext(
                &conn,
                &req_str(payload, "extension_id"),
                &req_str(payload, "id"),
            )
            .map_err(|e| e.to_string())?;
            serde_json::to_value(entry).map_err(|e| e.to_string())
        }
        "get_chapter_history_ext" => {
            let entry = ReadingHistoryService::get_chapter_history_ext(
                &conn,
                &req_str(payload, "extension_id"),
                &req_str(payload, "id"),
                &req_str(payload, "chapter_slug"),
            )
            .map_err(|e| e.to_string())?;
            serde_json::to_value(entry).map_err(|e| e.to_string())
        }
        "delete_chapter_history_ext" => {
            ReadingHistoryService::delete_chapter_history_ext(
                &conn,
                &req_str(payload, "extension_id"),
                &req_str(payload, "id"),
                &req_str(payload, "chapter_slug"),
            )
            .map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "delete_all_reading_history" => {
            ReadingHistoryService::clear_reading_history(&conn).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "get_reading_history" => {
            let history =
                ReadingHistoryService::get_reading_history(&conn).map_err(|e| e.to_string())?;
            serde_json::to_value(history).map_err(|e| e.to_string())
        }
        "save_reading_history_event" => {
            ReadingHistoryService::save_reading_history_ext(
                &conn,
                &req_str(payload, "extension_id"),
                &req_str(payload, "id"),
                req_i64(payload, "chapter_number"),
                &req_str(payload, "chapter_slug"),
                req_opt_str(payload, "title").as_deref(),
                req_i64(payload, "page_number"),
                req_opt_str(payload, "cover").as_deref(),
            )
            .map_err(|e| e.to_string())?;

            let event_payload = serde_json::json!({
                "extension_id": req_str(payload, "extension_id"),
                "id": req_str(payload, "id"),
                "chapter_number": req_i64(payload, "chapter_number"),
                "chapter_slug": req_str(payload, "chapter_slug"),
                "title": req_opt_str(payload, "title"),
                "page_number": req_i64(payload, "page_number"),
                "cover": req_opt_str(payload, "cover"),
            });
            if let Some(app) = get_app_handle() {
                let _ = app.emit(
                    "app:event",
                    serde_json::json!({
                        "jsonrpc": "2.0",
                        "method": "reading_history",
                        "params": event_payload
                    }),
                );
            }
            Ok(serde_json::json!({ "success": true }))
        }
        "get_reading_history_event" => {
            let extension_id = req_str(payload, "extension_id");
            let id = req_str(payload, "id");
            let history = ReadingHistoryService::get_reading_history_ext(&conn, &extension_id, &id)
                .map_err(|e| e.to_string())?;

            let event_payload = serde_json::json!({
                "extension_id": extension_id,
                "id": id,
                "history": history,
            });
            if let Some(app) = get_app_handle() {
                let _ = app.emit(
                    "app:event",
                    serde_json::json!({
                        "jsonrpc": "2.0",
                        "method": "reading_history",
                        "params": event_payload
                    }),
                );
            }
            serde_json::to_value(history).map_err(|e| e.to_string())
        }
        _ => Err(format!("Unknown history operation: {}", operation)),
    }
}
