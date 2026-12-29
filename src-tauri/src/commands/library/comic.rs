use crate::db::DbConn;
use crate::db::DbPool;
use crate::extension::get_app_handle;
use crate::models::{Comic, ReorderTagsInput, SaveComicInput, SaveTagInput};
use crate::services::ComicService;
use serde_json::Value;
use tauri::{Emitter, State};

pub(crate) fn build_comic_data(comic: &Comic) -> Value {
    serde_json::json!({
        "title": comic.title,
        "author": comic.author,
        "ext_id": comic.ext_id,
        "cover": comic.cover,
        "created_at": comic.created_at,
        "description": comic.description,
        "extension_id": comic.extension_id,
        "favorite": comic.favorite,
        "id": comic.id,
        "last_read": comic.last_read,
        "slug": comic.slug,
        "status": comic.status,
        "type": comic.type_,
        "kind": match comic.type_.as_deref() {
            Some("novel") => "novel",
            Some("anime") => "anime",
            _ => "comic",
        },
        "updated_at": comic.updated_at,
        "latest_chapter": comic.latest_chapter,
        "latest_chapter_date": comic.latest_chapter_date,
        "published_date": comic.published_date,
        "last_checked_at": comic.last_checked_at,
        "next_check_at": comic.next_check_at,
    })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_all_comics(
    pool: State<'_, DbPool>,
    page: Option<i64>,
    page_size: Option<i64>,
) -> Result<Value, String> {
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let page = page.unwrap_or(1).max(1);
    let page_size = page_size.unwrap_or(50).max(1).min(200);

    let (comics, total) =
        ComicService::get_all_comics_paginated(&conn, page, page_size).map_err(|e| e.to_string())?;
    let tags = ComicService::get_all_tags(&conn).map_err(|e| e.to_string())?;

    let tag_map: std::collections::HashMap<i64, String> =
        tags.into_iter().map(|t| (t.id, t.name)).collect();

    let mut grouped: std::collections::HashMap<String, Vec<Value>> =
        std::collections::HashMap::new();

    for comic in comics {
        let tag_name = comic
            .tag_id
            .and_then(|id| tag_map.get(&id).cloned())
            .unwrap_or_else(|| "Untagged".to_string());

        let comic_data = serde_json::json!({
            "id": comic.id,
            "extension_id": comic.extension_id,
            "ext_id": comic.ext_id,
            "slug": comic.slug,
            "title": comic.title,
            "cover": comic.cover,
            "status": comic.status,
            "tag_id": comic.tag_id,
            "latest_chapter": comic.latest_chapter,
            "latest_chapter_date": comic.latest_chapter_date,
            "created_at": comic.created_at,
        });
        grouped.entry(tag_name).or_default().push(comic_data);
    }

    let mut sorted_tags: Vec<String> = grouped.keys().cloned().collect();
    sorted_tags.sort();

    let formatted: Vec<Value> = sorted_tags
        .into_iter()
        .filter(|tag_name| !grouped.get(tag_name).map_or(true, |v| v.is_empty()))
        .map(|tag_name| {
            let comics = grouped[&tag_name].clone();
            serde_json::json!({
                tag_name: comics
            })
        })
        .collect();

    Ok(serde_json::json!({
        "comics": formatted,
        "total": total,
        "page": page,
        "page_size": page_size,
    }))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn save_comic(pool: State<'_, DbPool>, input: SaveComicInput) -> Result<Value, String> {
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let comic = ComicService::save_comic(&conn, input.clone()).map_err(|e| e.to_string())?;

    let response_payload = serde_json::json!({
        "comic": build_comic_data(&comic)
    });

    let tag_name = if let Some(tag_id) = input.tag_id {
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

    Ok(response_payload)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_comic(
    pool: State<'_, DbPool>,
    extension_id: String,
    id: String,
) -> Result<Value, String> {
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let comic = ComicService::get_comic(&conn, &extension_id, &id).map_err(|e| e.to_string())?;
    serde_json::to_value(comic).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn toggle_favorite(pool: State<'_, DbPool>, comic_id: i64) -> Result<Value, String> {
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let is_favorite = ComicService::toggle_favorite(&conn, comic_id).map_err(|e| e.to_string())?;
    serde_json::to_value(&serde_json::json!({
        "comic_id": comic_id,
        "is_favorite": is_favorite
    }))
    .map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_comic(pool: State<'_, DbPool>, comic_id: i64) -> Result<(), String> {
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    ComicService::delete_comic(&conn, comic_id).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn save_tag(pool: State<'_, DbPool>, input: SaveTagInput) -> Result<Value, String> {
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let tag = ComicService::save_tag(&conn, input).map_err(|e| e.to_string())?;
    serde_json::to_value(tag).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_tag(pool: State<'_, DbPool>, tag_id: i64) -> Result<(), String> {
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    ComicService::delete_tag(&conn, tag_id).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn reorder_tags(pool: State<'_, DbPool>, input: ReorderTagsInput) -> Result<(), String> {
    let mut conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    ComicService::reorder_tags(&mut conn, input).map_err(|e| e.to_string())?;
    Ok(())
}
