use serde_json::{json, Value};

use crate::db::{DbConn, DbPool};
use crate::services::BackupService;

pub fn get_backup_data_value(pool: &DbPool, include: Option<&[String]>) -> Result<Value, String> {
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
    BackupService::get_backup_data(&conn, include).map_err(|e| e.to_string())
}

pub fn import_tachibk_bytes(pool: &DbPool, bytes: &[u8]) -> Result<Value, String> {
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
    let created = BackupService::import_mihon_backup(&conn, bytes).map_err(|e| e.to_string())?;
    Ok(json!({ "created": created }))
}

pub fn import_backup_bytes(pool: &DbPool, bytes: &[u8]) -> Result<Value, String> {
    let Some(start) = bytes.iter().position(|b| !b.is_ascii_whitespace()) else {
        return Err("Backup upload is empty".to_string());
    };
    let trimmed = &bytes[start..];
    if trimmed.first() == Some(&b'{') {
        let data: Value = serde_json::from_slice(trimmed)
            .map_err(|e| format!("Invalid backup JSON: {}", e))?;
        let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
        let created =
            BackupService::import_backup_manga(&conn, &data).map_err(|e| e.to_string())?;
        crate::context::push_app_event(json!({
            "jsonrpc": "2.0",
            "method": "library.updated",
            "params": { "reason": "import", "created": created.len() }
        }));
        return Ok(json!({ "created": created }));
    }
    let result = import_tachibk_bytes(pool, bytes)?;
    let created = result
        .get("created")
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    crate::context::push_app_event(json!({
        "jsonrpc": "2.0",
        "method": "library.updated",
        "params": { "reason": "import_tachibk", "created": created }
    }));
    Ok(result)
}

pub async fn dispatch(
    operation: &str,
    payload: &Value,
    pool: &DbPool,
) -> Result<Value, String> {
    match operation {
        "get_backup_data" => {
            let include = payload
                .get("include")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect::<Vec<String>>()
                });
            get_backup_data_value(pool, include.as_deref())
        }
        "restore_backup" => {
            let data = payload
                .get("data")
                .cloned()
                .ok_or_else(|| "restore_backup requires data".to_string())?;
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            BackupService::restore_backup(&conn, &data).map_err(|e| e.to_string())?;
            crate::context::push_app_event(json!({
                "jsonrpc": "2.0",
                "method": "library.updated",
                "params": { "reason": "restore" }
            }));
            Ok(json!({}))
        }
        "import_backup_manga" => {
            let data = payload
                .get("data")
                .cloned()
                .ok_or_else(|| "import_backup_manga requires data".to_string())?;
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            let created =
                BackupService::import_backup_manga(&conn, &data).map_err(|e| e.to_string())?;
            crate::context::push_app_event(json!({
                "jsonrpc": "2.0",
                "method": "library.updated",
                "params": { "reason": "import", "created": created.len() }
            }));
            Ok(json!({ "created": created }))
        }
        "import_tachibk" => {
            let data = payload
                .get("data")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "import_tachibk requires base64 data".to_string())?;
            use base64::Engine;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(data)
                .map_err(|e| format!("Invalid base64 data: {}", e))?;
            let result = import_tachibk_bytes(pool, &bytes)?;
            let created = result
                .get("created")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            crate::context::push_app_event(json!({
                "jsonrpc": "2.0",
                "method": "library.updated",
                "params": { "reason": "import_tachibk", "created": created }
            }));
            Ok(result)
        }
        "get_unassigned_comics" => {
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            let comics = BackupService::get_unassigned_comics(&conn).map_err(|e| e.to_string())?;
            Ok(json!(comics))
        }
        "auto_migrate" => {
            let result = BackupService::auto_migrate_with_mangabaka(pool)
                .await
                .map_err(|e| e.to_string())?;
            crate::context::push_app_event(json!({
                "jsonrpc": "2.0",
                "method": "library.updated",
                "params": { "reason": "auto_migrate" }
            }));
            Ok(result)
        }
        "migrate_mangabaka_library" => {
            let count = BackupService::migrate_mangabaka_library(pool)
                .await
                .map_err(|e| e.to_string())?;
            crate::context::push_app_event(json!({
                "jsonrpc": "2.0",
                "method": "library.updated",
                "params": { "reason": "mangabaka_library", "created": count }
            }));
            Ok(json!({ "created": count }))
        }
        "import_bookmarks" => {
            let html = payload
                .get("html")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "import_bookmarks requires html".to_string())?;
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            let created =
                BackupService::import_bookmarks(&conn, html).map_err(|e| e.to_string())?;
            crate::context::push_app_event(json!({
                "jsonrpc": "2.0",
                "method": "library.updated",
                "params": { "reason": "bookmarks", "created": created.len() }
            }));
            Ok(json!({ "created": created }))
        }
        "delete_unmigrated_comic" => {
            let comic_id = payload
                .get("comic_id")
                .and_then(|v| v.as_i64())
                .ok_or_else(|| "delete_unmigrated_comic requires comic_id".to_string())?;
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            BackupService::delete_unmigrated_comic(&conn, comic_id).map_err(|e| e.to_string())?;
            Ok(json!({ "deleted": true }))
        }
        "assign_unmigrated_comic" => {
            let comic_id = payload
                .get("comic_id")
                .and_then(|v| v.as_i64())
                .ok_or_else(|| "assign_unmigrated_comic requires comic_id".to_string())?;
            let extension_id = payload
                .get("extension_id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "assign_unmigrated_comic requires extension_id".to_string())?;
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            let comic =
                BackupService::assign_unmigrated_comic(&conn, comic_id, extension_id)
                    .map_err(|e| e.to_string())?;
            crate::context::push_app_event(json!({
                "jsonrpc": "2.0",
                "method": "library.updated",
                "params": { "reason": "assign_unmigrated_comic", "comic_id": comic_id }
            }));
            Ok(json!({ "comic": comic }))
        }
        _ => Err(format!("Unknown backup operation: {}", operation)),
    }
}
