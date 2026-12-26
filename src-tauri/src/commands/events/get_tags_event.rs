use crate::db::DbConn;
use crate::db::DbPool;
use crate::extension::get_app_handle;
use crate::services::ComicService;
use serde_json::Value;
use tauri::{Emitter, State};

#[tauri::command(rename_all = "snake_case")]
pub async fn get_created_tags(pool: State<'_, DbPool>) -> Result<Value, String> {
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let tags = ComicService::get_all_tags(&conn).map_err(|e| e.to_string())?;

    let tags_value: Vec<Value> = tags
        .into_iter()
        .map(|tag| {
            serde_json::json!({
                "id": tag.id,
                "name": tag.name,
                "color": tag.color,
                "sort_order": tag.sort_order,
                "created_at": tag.created_at,
            })
        })
        .collect();

    if let Some(app) = get_app_handle() {
        let _ = app.emit("app:event", serde_json::json!({ "jsonrpc": "2.0", "method": "created_tags", "params": serde_json::Value::Array(tags_value.clone()) }));
    }

    Ok(Value::Array(tags_value))
}
