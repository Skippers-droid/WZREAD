use crate::models::{ChapterImagesResult, EpisodeStreamsResult, NovelChapterResult};
use crate::runtime::aidoku::AidokuRuntime;
use crate::runtime::cjs::CjsRuntime;
use crate::runtime::lnreader::LnReaderRuntime;
use crate::runtime::paperback::PaperbackRuntime;
use crate::runtime::tachiyomi::TachiyomiRuntime;
use crate::runtime::{
    BookInfo, Capabilities, EngineKind, PageResult, SourceError, SourceFuture, SourceId,
    SourceResult, SourceRuntime,
};
use serde::Serialize;
use serde_json::Value;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub struct RuntimeRegistry {
    cjs: OnceLock<CjsRuntime>,
    tachiyomi: OnceLock<TachiyomiRuntime>,
    aidoku: OnceLock<AidokuRuntime>,
    paperback: OnceLock<PaperbackRuntime>,
    lnreader: OnceLock<LnReaderRuntime>,
    last_used: Mutex<std::collections::HashMap<EngineKind, Instant>>,
}

impl RuntimeRegistry {
    pub fn new() -> Self {
        Self {
            cjs: OnceLock::new(),
            tachiyomi: OnceLock::new(),
            aidoku: OnceLock::new(),
            paperback: OnceLock::new(),
            lnreader: OnceLock::new(),
            last_used: Mutex::new(std::collections::HashMap::new()),
        }
    }

    fn touch(&self, kind: EngineKind) {
        if let Ok(mut guard) = self.last_used.lock() {
            guard.insert(kind, Instant::now());
        }
    }

    pub fn idle_for(&self, kind: EngineKind) -> Option<Duration> {
        self.last_used
            .lock()
            .ok()
            .and_then(|g| g.get(&kind).map(|at| at.elapsed()))
    }

    pub fn unload_idle(&self, max_idle: Duration) -> usize {
        let mut removed = 0;
        if let Some(engine) = self.cjs.get() {
            removed += engine.unload_idle(max_idle);
        }
        if let Some(engine) = self.tachiyomi.get() {
            removed += engine.unload_idle(max_idle);
        }
        if let Some(engine) = self.aidoku.get() {
            removed += engine.unload_idle(max_idle);
        }
        if let Some(engine) = self.paperback.get() {
            removed += engine.unload_idle(max_idle);
        }
        if let Some(engine) = self.lnreader.get() {
            removed += engine.unload_idle(max_idle);
        }
        crate::cache::global().search().prune();
        crate::cache::global().details().prune();
        crate::cache::global().chapters().prune();
        crate::cache::global().pages().prune();
        removed
    }

    pub fn cjs_engine(&self) -> SourceResult<&CjsRuntime> {
        let bus = crate::bus::global_bus()
            .ok_or_else(|| SourceError::Other("Extension bus is not configured".to_string()))?;
        Ok(self.cjs.get_or_init(|| CjsRuntime::new(bus)))
    }

    pub fn tachiyomi_engine(&self) -> &TachiyomiRuntime {
        self.tachiyomi.get_or_init(TachiyomiRuntime::new)
    }

    pub fn aidoku_engine(&self) -> &AidokuRuntime {
        self.aidoku.get_or_init(AidokuRuntime::new_default)
    }

    pub fn paperback_engine(&self) -> &PaperbackRuntime {
        self.paperback.get_or_init(PaperbackRuntime::new_default)
    }

    pub fn lnreader_engine(&self) -> &LnReaderRuntime {
        self.lnreader.get_or_init(LnReaderRuntime::new_default)
    }

    fn engine(&self, kind: EngineKind) -> SourceResult<&dyn SourceRuntime> {
        self.touch(kind);
        match kind {
            EngineKind::Cjs => self.cjs_engine().map(|e| e as &dyn SourceRuntime),
            EngineKind::Tachiyomi => Ok(self.tachiyomi_engine() as &dyn SourceRuntime),
            EngineKind::Aidoku => Ok(self.aidoku_engine() as &dyn SourceRuntime),
            EngineKind::Paperback => Ok(self.paperback_engine() as &dyn SourceRuntime),
            EngineKind::LnReader => Ok(self.lnreader_engine() as &dyn SourceRuntime),
        }
    }

    fn cached<'a, T: Serialize + serde::de::DeserializeOwned + 'a>(
        &'a self,
        cache: &'static crate::cache::TtlCache,
        key: String,
        fut: SourceFuture<'a, T>,
    ) -> SourceFuture<'a, T> {
        Box::pin(async move {
            if let Some(value) = cache.get(&key) {
                if let Ok(parsed) = serde_json::from_value::<T>(value) {
                    return Ok(parsed);
                }
            }
            let value = fut.await?;
            if let Ok(json) = serde_json::to_value(&value) {
                cache.insert(key, json);
            }
            Ok(value)
        })
    }
}

impl SourceRuntime for RuntimeRegistry {
    fn kind(&self) -> EngineKind {
        EngineKind::Cjs
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::all()
    }

    fn search<'a>(&'a self, src: &'a SourceId, query: &'a str) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let key = format!("search:{}:{}", src.0, query);
            let cache = crate::cache::global().search();
            if let Some(value) = cache.get(&key) {
                if let Ok(parsed) = serde_json::from_value::<PageResult>(value) {
                    return Ok(parsed);
                }
            }
            let engine = self.engine(src.kind())?;
            let result = engine.search(src, query).await?;
            if let Ok(json) = serde_json::to_value(&result) {
                cache.insert(key, json);
            }
            Ok(result)
        })
    }

    fn popular<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let key = format!("popular:{}:{}", src.0, page);
            let cache = crate::cache::global().search();
            if let Some(value) = cache.get(&key) {
                if let Ok(parsed) = serde_json::from_value::<PageResult>(value) {
                    return Ok(parsed);
                }
            }
            let engine = self.engine(src.kind())?;
            let result = engine.popular(src, page).await?;
            if let Ok(json) = serde_json::to_value(&result) {
                cache.insert(key, json);
            }
            Ok(result)
        })
    }

    fn latest<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let key = format!("latest:{}:{}", src.0, page);
            let cache = crate::cache::global().search();
            if let Some(value) = cache.get(&key) {
                if let Ok(parsed) = serde_json::from_value::<PageResult>(value) {
                    return Ok(parsed);
                }
            }
            let engine = self.engine(src.kind())?;
            let result = engine.latest(src, page).await?;
            if let Ok(json) = serde_json::to_value(&result) {
                cache.insert(key, json);
            }
            Ok(result)
        })
    }

    fn filtered<'a>(
        &'a self,
        src: &'a SourceId,
        filter: &'a str,
        page: i64,
    ) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let key = format!("filtered:{}:{}:{}", src.0, filter, page);
            let cache = crate::cache::global().search();
            if let Some(value) = cache.get(&key) {
                if let Ok(parsed) = serde_json::from_value::<PageResult>(value) {
                    return Ok(parsed);
                }
            }
            let engine = self.engine(src.kind())?;
            let result = engine.filtered(src, filter, page).await?;
            if let Ok(json) = serde_json::to_value(&result) {
                cache.insert(key, json);
            }
            Ok(result)
        })
    }

    fn pagination<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let key = format!("pagination:{}:{}", src.0, page);
            let cache = crate::cache::global().search();
            if let Some(value) = cache.get(&key) {
                if let Ok(parsed) = serde_json::from_value::<PageResult>(value) {
                    return Ok(parsed);
                }
            }
            let engine = self.engine(src.kind())?;
            let result = engine.pagination(src, page).await?;
            if let Ok(json) = serde_json::to_value(&result) {
                cache.insert(key, json);
            }
            Ok(result)
        })
    }

    fn manga_info<'a>(&'a self, src: &'a SourceId, book: &'a str) -> SourceFuture<'a, BookInfo> {
        self.cached(
            crate::cache::global().details(),
            format!("book:{}:{}", src.0, book),
            self.engine(src.kind())
                .map(|engine| Box::pin(engine.manga_info(src, book)) as SourceFuture<'a, BookInfo>)
                .unwrap_or_else(|e| Box::pin(async move { Err(e) })),
        )
    }

    fn chapter_images<'a>(
        &'a self,
        src: &'a SourceId,
        book: &'a str,
        ch: &'a str,
        page: i64,
        per_page: i64,
    ) -> SourceFuture<'a, ChapterImagesResult> {
        self.cached(
            crate::cache::global().pages(),
            format!("pages:{}:{}:{}", src.0, book, ch),
            self.engine(src.kind())
                .map(|engine| {
                    Box::pin(engine.chapter_images(src, book, ch, page, per_page))
                        as SourceFuture<'a, ChapterImagesResult>
                })
                .unwrap_or_else(|e| Box::pin(async move { Err(e) })),
        )
    }

    fn novel_chapter<'a>(
        &'a self,
        src: &'a SourceId,
        book: &'a str,
        ch: &'a str,
    ) -> SourceFuture<'a, NovelChapterResult> {
        self.cached(
            crate::cache::global().chapters(),
            format!("novel:{}:{}:{}", src.0, book, ch),
            self.engine(src.kind())
                .map(|engine| {
                    Box::pin(engine.novel_chapter(src, book, ch))
                        as SourceFuture<'a, NovelChapterResult>
                })
                .unwrap_or_else(|e| Box::pin(async move { Err(e) })),
        )
    }

    fn episode_streams<'a>(
        &'a self,
        src: &'a SourceId,
        book: &'a str,
        ch: &'a str,
    ) -> SourceFuture<'a, EpisodeStreamsResult> {
        self.cached(
            crate::cache::global().pages(),
            format!("streams:{}:{}:{}", src.0, book, ch),
            self.engine(src.kind())
                .map(|engine| {
                    Box::pin(engine.episode_streams(src, book, ch))
                        as SourceFuture<'a, EpisodeStreamsResult>
                })
                .unwrap_or_else(|e| Box::pin(async move { Err(e) })),
        )
    }

    fn filters<'a>(&'a self, src: &'a SourceId) -> SourceFuture<'a, Value> {
        Box::pin(async move {
            let engine = self.engine(src.kind())?;
            engine.filters(src).await
        })
    }

    fn settings<'a>(&'a self, src: &'a SourceId) -> SourceFuture<'a, Value> {
        Box::pin(async move {
            let engine = self.engine(src.kind())?;
            engine.settings(src).await
        })
    }

    fn image_request<'a>(
        &'a self,
        src: &'a SourceId,
        book: &'a str,
        ch: &'a str,
        page: i64,
    ) -> SourceFuture<'a, Value> {
        Box::pin(async move {
            let engine = self.engine(src.kind())?;
            engine.image_request(src, book, ch, page).await
        })
    }
}