use crate::db::DbConn;
use crate::db::DbPool;
use crate::extension::get_app_handle;
use crate::models::Comic;
use crate::services::ComicService;
use serde_json::Value;
use tauri::{Emitter, State};

fn build_comic_data(comic: &Comic) -> Value {
    crate::commands::comic::build_comic_data(comic)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn emit_save_comic_event(
    pool: State<'_, DbPool>,
    extension_id: String,
    id: String,
) -> Result<Value, String> {
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let comic = ComicService::get_comic(&conn, &extension_id, &id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Comic not found".to_string())?;

    let tag_name = if let Some(tag_id) = comic.tag_id {
        if let Ok(tags) = ComicService::get_all_tags(&conn) {
            tags.iter()
                .find(|t| t.id == tag_id)
                .map(|t| t.name.clone())
                .unwrap_or_else(|| "Comic".to_string())
        } else {
            "Comic".to_string()
        }
    } else {
        "Comic".to_string()
    };

    let event_payload = serde_json::json!({
        tag_name: build_comic_data(&comic)
    });

    let event = serde_json::json!({ "jsonrpc": "2.0", "method": "save_comic", "params": event_payload });
    if let Some(app) = get_app_handle() {
        let _ = app.emit("app:event", event.clone());
    }
    crate::push_app_event(event);

    Ok(serde_json::json!({
        "comic": build_comic_data(&comic)
    }))
}
