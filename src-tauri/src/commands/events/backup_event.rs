use serde_json::{json, Value};

use crate::db::{DbConn, DbPool};
use crate::services::BackupService;

pub(crate) async fn dispatch(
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
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            let data = BackupService::get_backup_data(&conn, include.as_deref())
                .map_err(|e| e.to_string())?;
            Ok(data)
        }
        "restore_backup" => {
            let data = payload
                .get("data")
                .cloned()
                .ok_or_else(|| "restore_backup requires data".to_string())?;
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            BackupService::restore_backup(&conn, &data).map_err(|e| e.to_string())?;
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
            Ok(json!({ "created": created }))
        }
        "get_unassigned_comics" => {
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            let comics = BackupService::get_unassigned_comics(&conn).map_err(|e| e.to_string())?;
            Ok(json!(comics))
        }
        "auto_migrate" => {
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            let result = BackupService::auto_migrate(&conn).map_err(|e| e.to_string())?;
            Ok(result)
        }
        "migrate_mangabaka_library" => {
            let count = BackupService::migrate_mangabaka_library(pool)
                .await
                .map_err(|e| e.to_string())?;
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
        _ => Err(format!("Unknown backup operation: {}", operation)),
    }
}
