use crate::core::bus::ExtensionBus;
use crate::compat::{
    SourceFuture, SourceId, SourceResult, SourceRuntime, EngineKind,
};
use crate::core::models::ChapterImagesResult;
use crate::compat::{BookInfo, Capabilities, SourceError, ChapterInfo, ListItem, PageResult};
use crate::core::models::{EpisodeStream, EpisodeStreamsResult, NovelChapterResult};
use serde_json::{json, Value};
use std::sync::Arc;

pub struct CjsRuntime {
    bus: Arc<ExtensionBus>,
}

impl CjsRuntime {
    pub fn new(bus: Arc<ExtensionBus>) -> Self {
        Self { bus }
    }

    async fn call(
        &self,
        src: &SourceId,
        method: &str,
        params: Vec<Value>,
    ) -> SourceResult<Value> {
        let extension_id = src.native_id();
        match self.bus.execute(&extension_id, method, params).await {
            Ok(value) => Ok(value),
            Err(e) => {
                let message = e.to_string();
                if message.contains("not found")
                    || message.contains("Unsupported")
                    || message.contains("Method not found")
                {
                    Ok(json!({}))
                } else {
                    Err(SourceError::Other(message))
                }
            }
        }
    }

    async fn page(
        &self,
        src: &SourceId,
        method: &str,
        mut params: Vec<Value>,
        page: i64,
    ) -> SourceResult<PageResult> {
        let agent = crate::compat::user_agent();
        if method == "search" {
            params.push(json!(agent));
        } else {
            params.push(json!(agent));
            params.push(json!(page));
        }
        let value = self.call(src, method, params).await?;
        Ok(page_result_from_value(&value, page))
    }
}

pub fn page_result_from_value(value: &Value, page: i64) -> PageResult {
    let items = value
        .get("data")
        .and_then(|d| d.as_array())
        .map(|arr| arr.iter().map(list_item_from_value).collect::<Vec<_>>())
        .unwrap_or_default();
    let total = value
        .get("total")
        .and_then(|v| v.as_i64())
        .unwrap_or(items.len() as i64);
    let per_page = value
        .get("per_page")
        .and_then(|v| v.as_i64())
        .unwrap_or(total);
    let has_more = value
        .get("has_more")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    PageResult {
        data: items,
        total,
        page: value.get("page").and_then(|v| v.as_i64()).unwrap_or(page),
        per_page,
        has_more,
    }
}

pub fn list_item_from_value(item: &Value) -> ListItem {
    let id = item
        .get("id")
        .or_else(|| item.get("url"))
        .map(|v| match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        })
        .unwrap_or_default();
    let slug = item
        .get("slug")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| id.clone());
    ListItem {
        id,
        slug,
        title: string_field(item, "title"),
        cover: {
            let cover = string_field(item, "cover");
            if cover.is_empty() {
                string_field(item, "thumbnail_url")
            } else {
                cover
            }
        },
        status: string_field(item, "status"),
        type_: string_field(item, "type"),
        kind: {
            let kind = string_field(item, "kind");
            if kind.is_empty() {
                "comic".to_string()
            } else {
                kind
            }
        },
        description: string_field(item, "description"),
        author: string_field(item, "author"),
    }
}

fn string_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string()
}

pub fn chapter_from_value(ch: &Value) -> ChapterInfo {
    let id = ch
        .get("id")
        .map(|v| match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        })
        .filter(|s| !s.is_empty())
        .or_else(|| {
            ch.get("slug")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_default();
    let number = ch
        .get("number")
        .and_then(|v| v.as_f64())
        .or_else(|| {
            ch.get("chapter")
                .and_then(|v| v.as_f64())
        })
        .or_else(|| {
            ch.get("slug")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<f64>().ok())
        })
        .unwrap_or(0.0);
    ChapterInfo {
        id,
        number,
        slug: string_field(ch, "slug"),
        title: string_field(ch, "title"),
        date: string_field(ch, "date"),
        url: string_field(ch, "url"),
        is_locked: ch
            .get("is_locked")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        read: ch.get("read").and_then(|v| v.as_bool()).unwrap_or(false),
    }
}

pub fn book_info_from_value(value: &Value) -> BookInfo {
    let id = value
        .get("id")
        .map(|v| match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        })
        .unwrap_or_default();
    let chapters = value
        .get("chapters")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().map(chapter_from_value).collect())
        .unwrap_or_default();
    let genres = value
        .get("genres")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|g| g.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    BookInfo {
        id: id.clone(),
        slug: {
            let slug = string_field(value, "slug");
            if slug.is_empty() {
                id
            } else {
                slug
            }
        },
        title: string_field(value, "title"),
        alt_title: string_field(value, "alt_title"),
        description: string_field(value, "description"),
        cover: string_field(value, "cover"),
        author: string_field(value, "author"),
        artist: string_field(value, "artist"),
        status: string_field(value, "status"),
        type_: string_field(value, "type"),
        genres,
        chapters,
    }
}

pub fn chapter_images_from_value(value: &Value, page: i64, per_page: i64) -> ChapterImagesResult {
    let images = value
        .get("images")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.replace("\\/", "/")))
                .collect()
        })
        .unwrap_or_default();
    ChapterImagesResult {
        images,
        total: value.get("total").and_then(|v| v.as_i64()).unwrap_or(0),
        page: value.get("page").and_then(|v| v.as_i64()).unwrap_or(page),
        per_page: value
            .get("per_page")
            .and_then(|v| v.as_i64())
            .unwrap_or(per_page),
        has_more: value
            .get("has_more")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    }
}

pub fn novel_chapter_from_value(value: &Value, fallback_slug: &str) -> NovelChapterResult {
    let paragraphs: Vec<String> = value
        .get("paragraphs")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let text = value
        .get("text")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| paragraphs.join("\n\n"));
    let number = value
        .get("number")
        .and_then(|v| v.as_i64())
        .or_else(|| fallback_slug.parse::<i64>().ok())
        .unwrap_or(0);
    let title = value.get("title").and_then(|v| v.as_str()).unwrap_or("");
    NovelChapterResult {
        slug: value
            .get("slug")
            .and_then(|v| v.as_str())
            .unwrap_or(fallback_slug)
            .to_string(),
        number,
        title: if title.is_empty() {
            format!("Chapter {}", fallback_slug)
        } else {
            title.to_string()
        },
        paragraphs,
        text,
        is_locked: value
            .get("is_locked")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    }
}

pub fn episode_streams_from_value(value: &Value) -> EpisodeStreamsResult {
    let streams: Vec<EpisodeStream> = value
        .get("streams")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|item| {
                    let url = item.get("url")?.as_str()?.to_string();
                    let mut extra = serde_json::Map::new();
                    for key in ["headers", "subtitles", "format", "quality"] {
                        if let Some(v) = item.get(key) {
                            extra.insert(key.to_string(), v.clone());
                        }
                    }
                    let mut stream: EpisodeStream = serde_json::from_value(json!({
                        "url": url,
                        "label": item.get("label").and_then(|v| v.as_str()).unwrap_or("Server"),
                        "type": item.get("type").and_then(|v| v.as_str()).unwrap_or("sub"),
                    }))
                    .ok()?;
                    if let Some(headers) = extra.get("headers").and_then(|v| v.as_object()) {
                        stream.headers = headers
                            .iter()
                            .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                            .collect();
                    }
                    if let Some(subs) = extra.get("subtitles") {
                        stream.subtitles = serde_json::from_value(subs.clone()).unwrap_or_default();
                    }
                    if let Some(format) = extra.get("format").and_then(|v| v.as_str()) {
                        stream.format = format.to_string();
                    }
                    if let Some(quality) = extra.get("quality").and_then(|v| v.as_str()) {
                        stream.quality = quality.to_string();
                    }
                    Some(stream)
                })
                .collect()
        })
        .unwrap_or_default();
    let total = value
        .get("total")
        .and_then(|v| v.as_i64())
        .unwrap_or(streams.len() as i64);
    EpisodeStreamsResult { streams, total }
}

impl SourceRuntime for CjsRuntime {
    fn kind(&self) -> EngineKind {
        EngineKind::Cjs
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::all()
    }

    fn search<'a>(&'a self, src: &'a SourceId, query: &'a str) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let value = self
                .call(src, "search", vec![json!(query), json!(crate::compat::user_agent())])
                .await?;
            Ok(page_result_from_value(&value, 1))
        })
    }

    fn popular<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        Box::pin(async move { self.page(src, "getPopular", vec![], page).await })
    }

    fn latest<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        Box::pin(async move { self.page(src, "getLatest", vec![], page).await })
    }

    fn filtered<'a>(
        &'a self,
        src: &'a SourceId,
        filter: &'a str,
        page: i64,
    ) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let value = self
                .call(
                    src,
                    "getFiltered",
                    vec![json!(filter), json!(crate::compat::user_agent()), json!(page)],
                )
                .await?;
            Ok(page_result_from_value(&value, page))
        })
    }

    fn pagination<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        Box::pin(async move { self.page(src, "getPagination", vec![], page).await })
    }

    fn manga_info<'a>(&'a self, src: &'a SourceId, book: &'a str) -> SourceFuture<'a, BookInfo> {
        Box::pin(async move {
            let value = self.call(src, "manga_info", vec![json!(book)]).await?;
            Ok(book_info_from_value(&value))
        })
    }

    fn chapter_images<'a>(
        &'a self,
        src: &'a SourceId,
        book: &'a str,
        ch: &'a str,
        page: i64,
        per_page: i64,
    ) -> SourceFuture<'a, ChapterImagesResult> {
        Box::pin(async move {
            let value = self
                .call(
                    src,
                    "get_chapter_images",
                    vec![json!(book), json!(ch), json!(page), json!(per_page)],
                )
                .await?;
            Ok(chapter_images_from_value(&value, page, per_page))
        })
    }

    fn novel_chapter<'a>(
        &'a self,
        src: &'a SourceId,
        book: &'a str,
        ch: &'a str,
    ) -> SourceFuture<'a, NovelChapterResult> {
        Box::pin(async move {
            let value = self
                .call(src, "get_novel_chapter", vec![json!(book), json!(ch)])
                .await?;
            Ok(novel_chapter_from_value(&value, ch))
        })
    }

    fn episode_streams<'a>(
        &'a self,
        src: &'a SourceId,
        book: &'a str,
        ch: &'a str,
    ) -> SourceFuture<'a, EpisodeStreamsResult> {
        Box::pin(async move {
            let value = self
                .call(src, "get_episode_streams", vec![json!(book), json!(ch)])
                .await?;
            Ok(episode_streams_from_value(&value))
        })
    }

    fn filters<'a>(&'a self, src: &'a SourceId) -> SourceFuture<'a, Value> {
        Box::pin(async move { self.call(src, "getFilters", vec![]).await })
    }

    fn settings<'a>(&'a self, src: &'a SourceId) -> SourceFuture<'a, Value> {
        Box::pin(async move { self.call(src, "getSettings", vec![]).await })
    }
}