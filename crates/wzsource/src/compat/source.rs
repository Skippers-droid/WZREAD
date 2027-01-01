pub mod aidoku;
pub mod cjs;
pub mod lnreader;
pub mod paperback;
pub mod registry;
pub mod compat;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{OnceLock, RwLock};

use crate::models::{ChapterImagesResult, EpisodeStreamsResult, NovelChapterResult};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ListItem {
    pub id: String,
    #[serde(default)]
    pub slug: String,
    pub title: String,
    #[serde(default)]
    pub cover: String,
    #[serde(default)]
    pub status: String,
    #[serde(rename = "type", default)]
    pub type_: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PageResult {
    pub data: Vec<ListItem>,
    pub total: i64,
    pub page: i64,
    pub per_page: i64,
    pub has_more: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChapterInfo {
    pub id: String,
    pub number: f64,
    #[serde(default)]
    pub slug: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub is_locked: bool,
    #[serde(default)]
    pub read: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BookInfo {
    pub id: String,
    #[serde(default)]
    pub slug: String,
    pub title: String,
    #[serde(default)]
    pub alt_title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub cover: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub status: String,
    #[serde(rename = "type", default)]
    pub type_: String,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub chapters: Vec<ChapterInfo>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct Capabilities {
    pub search: bool,
    pub popular: bool,
    pub latest: bool,
    pub filtered: bool,
    pub pagination: bool,
    pub manga_info: bool,
    pub chapter_images: bool,
    pub novel_chapter: bool,
    pub episode_streams: bool,
    pub filters: bool,
    pub settings: bool,
    pub image_request: bool,
}

impl Capabilities {
    pub fn all() -> Self {
        Self {
            search: true,
            popular: true,
            latest: true,
            filtered: true,
            pagination: true,
            manga_info: true,
            chapter_images: true,
            novel_chapter: true,
            episode_streams: true,
            filters: true,
            settings: true,
            image_request: true,
        }
    }

    pub fn none() -> Self {
        Self {
            search: false,
            popular: false,
            latest: false,
            filtered: false,
            pagination: false,
            manga_info: false,
            chapter_images: false,
            novel_chapter: false,
            episode_streams: false,
            filters: false,
            settings: false,
            image_request: false,
        }
    }
}

#[derive(Debug)]
pub enum SourceError {
    Unsupported(String),
    Other(String),
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SourceError::Unsupported(method) => write!(f, "Unsupported method: {}", method),
            SourceError::Other(message) => write!(f, "{}", message),
        }
    }
}

impl std::error::Error for SourceError {}

impl From<anyhow::Error> for SourceError {
    fn from(value: anyhow::Error) -> Self {
        SourceError::Other(value.to_string())
    }
}

pub type SourceResult<T> = std::result::Result<T, SourceError>;
pub type SourceFuture<'a, T> = Pin<Box<dyn Future<Output = SourceResult<T>> + Send + 'a>>;

pub fn unsupported<T>(method: &str) -> SourceResult<T> {
    Err(SourceError::Unsupported(method.to_string()))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct SourceId(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EngineKind {
    Cjs,
    Aidoku,
    Paperback,
    Compat,
    LnReader,
}

impl SourceId {
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    pub fn kind(&self) -> EngineKind {
        let raw = self.0.trim();
        let lower = raw.to_ascii_lowercase();
        if lower.starts_with("cjs:") {
            EngineKind::Cjs
        } else if lower.starts_with("aidoku:") {
            EngineKind::Aidoku
        } else if lower.starts_with("paperback:") {
            EngineKind::Paperback
        } else if lower.starts_with("lnreader:") {
            EngineKind::LnReader
        } else if lower.starts_with("tachiyomi:")
            || lower.starts_with("mihon:")
            || lower.starts_with("ireader:")
            || lower.starts_with("aniyomi:")
            || lower.starts_with("apk:")
            || lower.starts_with("compat:")
            || lower.starts_with("eu.kanade.tachiyomi.extension.")
        {
            EngineKind::Compat
        } else {
            EngineKind::Cjs
        }
    }

    pub fn native_id(&self) -> String {
        let raw = self.0.trim();
        for prefix in [
            "cjs:",
            "aidoku:",
            "paperback:",
            "tachiyomi:",
            "mihon:",
            "ireader:",
            "aniyomi:",
            "apk:",
            "compat:",
            "lnreader:",
        ] {
            if let Some(rest) = raw.strip_prefix(prefix) {
                return rest.to_string();
            }
            if raw.to_ascii_lowercase().starts_with(prefix) {
                return raw[prefix.len()..].to_string();
            }
        }
        raw.to_string()
    }

    pub fn canonical(kind: EngineKind, native: &str) -> Self {
        let prefix = match kind {
            EngineKind::Cjs => "cjs:",
            EngineKind::Aidoku => "aidoku:",
            EngineKind::Paperback => "paperback:",
            EngineKind::Compat => "compat:",
            EngineKind::LnReader => "lnreader:",
        };
        Self(format!("{}{}", prefix, native))
    }
}

pub trait SourceRuntime: Send + Sync {
    fn kind(&self) -> EngineKind;

    fn capabilities(&self) -> Capabilities {
        Capabilities::all()
    }

    fn unload_idle(&self, max_idle: std::time::Duration) -> usize {
        let _ = max_idle;
        0
    }

    fn search<'a>(&'a self, src: &'a SourceId, query: &'a str) -> SourceFuture<'a, PageResult>;
    fn popular<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult>;
    fn latest<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult>;
    fn filtered<'a>(
        &'a self,
        src: &'a SourceId,
        filter: &'a str,
        page: i64,
    ) -> SourceFuture<'a, PageResult>;
    fn pagination<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult>;
    fn manga_info<'a>(&'a self, src: &'a SourceId, book: &'a str) -> SourceFuture<'a, BookInfo>;
    fn chapter_images<'a>(
        &'a self,
        src: &'a SourceId,
        book: &'a str,
        ch: &'a str,
        page: i64,
        per_page: i64,
    ) -> SourceFuture<'a, ChapterImagesResult>;
    fn novel_chapter<'a>(
        &'a self,
        src: &'a SourceId,
        book: &'a str,
        ch: &'a str,
    ) -> SourceFuture<'a, NovelChapterResult>;
    fn episode_streams<'a>(
        &'a self,
        src: &'a SourceId,
        book: &'a str,
        ch: &'a str,
    ) -> SourceFuture<'a, EpisodeStreamsResult>;
    fn filters<'a>(&'a self, src: &'a SourceId) -> SourceFuture<'a, Value> {
        let _ = src;
        Box::pin(async { unsupported("filters") })
    }
    fn settings<'a>(&'a self, src: &'a SourceId) -> SourceFuture<'a, Value> {
        let _ = src;
        Box::pin(async { unsupported("settings") })
    }
    fn image_request<'a>(
        &'a self,
        src: &'a SourceId,
        book: &'a str,
        ch: &'a str,
        page: i64,
    ) -> SourceFuture<'a, Value> {
        let _ = (src, book, ch, page);
        Box::pin(async { unsupported("image_request") })
    }
}

static ENGINES: OnceLock<registry::RuntimeRegistry> = OnceLock::new();

pub fn registry() -> &'static registry::RuntimeRegistry {
    ENGINES.get_or_init(registry::RuntimeRegistry::new)
}

static USER_AGENT: OnceLock<RwLock<String>> = OnceLock::new();

pub fn user_agent() -> String {
    USER_AGENT
        .get()
        .and_then(|u| u.read().ok().map(|g| g.clone()))
        .unwrap_or_else(|| {
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_string()
        })
}

pub fn set_user_agent(agent: &str) {
    let lock = USER_AGENT.get_or_init(|| RwLock::new(String::new()));
    if let Ok(mut guard) = lock.write() {
        *guard = agent.to_string();
    }
}