use crate::db::DbConn;
use crate::db::DbPool;
use crate::models::ChapterHistoryEntry;
use crate::services::ReadingHistoryService;
use serde_json::Value;
use tauri::State;

#[tauri::command(rename_all = "snake_case")]
pub async fn save_reading_history_ext(
    pool: State<'_, DbPool>,
    extension_id: String,
    id: String,
    chapter_number: i64,
    chapter_slug: String,
    title: Option<String>,
    page_number: i64,
    cover: Option<String>,
) -> Result<(), String> {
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
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_reading_history_ext(
    pool: State<'_, DbPool>,
    extension_id: String,
    id: String,
) -> Result<Value, String> {
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let history = ReadingHistoryService::get_reading_history_ext(&conn, &extension_id, &id)
        .map_err(|e| e.to_string())?;
    serde_json::to_value(history).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_last_read_ext(
    pool: State<'_, DbPool>,
    extension_id: String,
    id: String,
) -> Result<Option<ChapterHistoryEntry>, String> {
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let last_read = ReadingHistoryService::get_last_read_ext(&conn, &extension_id, &id)
        .map_err(|e| e.to_string())?;
    Ok(last_read)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_chapter_history_ext(
    pool: State<'_, DbPool>,
    extension_id: String,
    id: String,
    chapter_slug: String,
) -> Result<Option<ChapterHistoryEntry>, String> {
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let history =
        ReadingHistoryService::get_chapter_history_ext(&conn, &extension_id, &id, &chapter_slug)
            .map_err(|e| e.to_string())?;
    Ok(history)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_chapter_history_ext(
    pool: State<'_, DbPool>,
    extension_id: String,
    id: String,
    chapter_slug: String,
) -> Result<(), String> {
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    ReadingHistoryService::delete_chapter_history_ext(&conn, &extension_id, &id, &chapter_slug)
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_reading_history(
    pool: State<'_, DbPool>,
    extension_id: String,
    ext_id: String,
) -> Result<(), String> {
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    ReadingHistoryService::delete_reading_history(&conn, &extension_id, &ext_id)
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_reading_history(pool: State<'_, DbPool>) -> Result<Value, String> {
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let history = ReadingHistoryService::get_reading_history(&conn).map_err(|e| e.to_string())?;
    serde_json::to_value(history).map_err(|e| e.to_string())
}
