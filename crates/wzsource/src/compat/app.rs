use crate::compat::value::{value_to_json, Value};
use anyhow::Result;
use serde_json::{json, Value as JsonValue};
use crate::core::models::{ChapterImagesResult, EpisodeStreamsResult, NovelChapterResult};
use crate::compat::cjs::{
    book_info_from_value, chapter_from_value, chapter_images_from_value,
    episode_streams_from_value, list_item_from_value, novel_chapter_from_value,
    page_result_from_value,
};
use crate::compat::{BookInfo, ChapterInfo, ListItem, PageResult};

pub fn list_item(value: &Value) -> Result<ListItem> {
    Ok(list_item_from_value(&value_to_json(value)?))
}

pub fn chapter(value: &Value) -> Result<ChapterInfo> {
    Ok(chapter_from_value(&value_to_json(value)?))
}

pub fn page_result(value: &Value, page: i64) -> Result<PageResult> {
    let value = value_to_json(value)?;
    let value = if value.is_array() {
        json!({ "data": value })
    } else if let Some(obj) = value.as_object() {
        // Handle Tachiyomi/Mihon MangasPage format: { mangas: [...], hasNextPage: bool }
        if obj.contains_key("mangas") && !obj.contains_key("data") {
            let mut normalized = serde_json::Map::new();
            normalized.insert("data".to_string(), obj.get("mangas").cloned().unwrap_or(json!([])));
            normalized.insert(
                "has_more".to_string(),
                obj.get("hasNextPage").cloned().unwrap_or(json!(false)),
            );
            normalized.insert("page".to_string(), json!(page));
            JsonValue::Object(normalized)
        } else {
            value
        }
    } else {
        value
    };
    Ok(page_result_from_value(&value, page))
}

pub fn book_info(value: &Value) -> Result<BookInfo> {
    Ok(book_info_from_value(&value_to_json(value)?))
}

pub fn chapter_images(value: &Value, page: i64, per_page: i64) -> Result<ChapterImagesResult> {
    let value = value_to_json(value)?;
    let value = if value.is_array() {
        json!({ "images": value })
    } else {
        value
    };
    Ok(chapter_images_from_value(&value, page, per_page))
}

pub fn novel_chapter(value: &Value, fallback_slug: &str) -> Result<NovelChapterResult> {
    let value = value_to_json(value)?;
    let value = if value.is_string() {
        json!({ "text": value })
    } else {
        value
    };
    Ok(novel_chapter_from_value(&value, fallback_slug))
}

pub fn episode_streams(value: &Value) -> Result<EpisodeStreamsResult> {
    let value = value_to_json(value)?;
    let value = if value.is_array() {
        json!({ "streams": value })
    } else {
        value
    };
    Ok(episode_streams_from_value(&value))
}

pub fn app_json(value: &Value) -> Result<JsonValue> {
    value_to_json(value)
}
