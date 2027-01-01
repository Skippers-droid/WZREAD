use crate::compat::value::{value_to_json, Value};
use anyhow::Result;
use serde_json::{json, Value as JsonValue};
use crate::models::{ChapterImagesResult, EpisodeStreamsResult, NovelChapterResult};
use crate::runtime::cjs::{
    book_info_from_value, chapter_from_value, chapter_images_from_value,
    episode_streams_from_value, list_item_from_value, novel_chapter_from_value,
    page_result_from_value,
};
use crate::runtime::{BookInfo, ChapterInfo, ListItem, PageResult};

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_a_bare_search_list() {
        let item = Value::object("LItem;")
            .with_field("id", Value::String("1".to_string()))
            .with_field("title", Value::String("Example".to_string()))
            .with_field("cover", Value::String("cover.jpg".to_string()));
        let page = page_result(&Value::List(vec![item]), 1).unwrap();
        assert_eq!(page.data.len(), 1);
        assert_eq!(page.data[0].id, "1");
        assert_eq!(page.data[0].title, "Example");
        assert_eq!(page.per_page, 1);
    }

    #[test]
    fn normalizes_book_and_chapter_fields() {
        let chapter = Value::object("LChapter;")
            .with_field("id", Value::String("chapter-1".to_string()))
            .with_field("number", Value::Double(1.0))
            .with_field("title", Value::String("Chapter 1".to_string()));
        let book = Value::object("LBook;")
            .with_field("id", Value::String("book-1".to_string()))
            .with_field("title", Value::String("Book".to_string()))
            .with_field("chapters", Value::List(vec![chapter]));
        let info = book_info(&book).unwrap();
        assert_eq!(info.id, "book-1");
        assert_eq!(info.chapters.len(), 1);
        assert_eq!(info.chapters[0].title, "Chapter 1");
    }

    #[test]
    fn normalizes_image_novel_and_stream_results() {
        let images = chapter_images(
            &Value::List(vec![Value::String("image.jpg".to_string())]),
            1,
            50,
        )
        .unwrap();
        assert_eq!(images.images, vec!["image.jpg".to_string()]);

        let novel = novel_chapter(&Value::String("text".to_string()), "2").unwrap();
        assert_eq!(novel.text, "text");
        assert_eq!(novel.number, 2);

        let stream = Value::object("LStream;").with_field(
            "url",
            Value::String("https://example.com/video".to_string()),
        );
        let streams = episode_streams(&Value::List(vec![stream])).unwrap();
        assert_eq!(streams.total, 1);
        assert_eq!(streams.streams[0].url, "https://example.com/video");
    }
}
