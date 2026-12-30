use crate::models::{ChapterImagesResult, EpisodeStreamsResult, NovelChapterResult};
use crate::runtime::{
    BookInfo, Capabilities, EngineKind, PageResult, SourceError, SourceFuture, SourceId,
    SourceResult, SourceRuntime,
};
use std::sync::{Arc, OnceLock};

pub trait SuwayomiBridge: Send + Sync {
    fn search<'a>(&'a self, pkg: &'a str, query: &'a str) -> SourceFuture<'a, PageResult>;
    fn popular<'a>(&'a self, pkg: &'a str, page: i64) -> SourceFuture<'a, PageResult>;
    fn latest<'a>(&'a self, pkg: &'a str, page: i64) -> SourceFuture<'a, PageResult>;
    fn filtered<'a>(
        &'a self,
        pkg: &'a str,
        filter: &'a str,
        page: i64,
    ) -> SourceFuture<'a, PageResult>;
    fn manga_info<'a>(&'a self, pkg: &'a str, book: &'a str) -> SourceFuture<'a, BookInfo>;
    fn chapter_images<'a>(
        &'a self,
        pkg: &'a str,
        book: &'a str,
        ch: &'a str,
        page: i64,
        per_page: i64,
    ) -> SourceFuture<'a, ChapterImagesResult>;
    fn novel_chapter<'a>(&'a self, pkg: &'a str, book: &'a str, ch: &'a str) -> SourceFuture<'a, NovelChapterResult> {
        let _ = (pkg, book, ch);
        Box::pin(async { Err(SourceError::Unsupported("novel_chapter".to_string())) })
    }
    fn episode_streams<'a>(&'a self, pkg: &'a str, book: &'a str, ch: &'a str) -> SourceFuture<'a, EpisodeStreamsResult> {
        let _ = (pkg, book, ch);
        Box::pin(async { Err(SourceError::Unsupported("episode_streams".to_string())) })
    }
    fn installed_count<'a>(&'a self) -> SourceFuture<'a, usize> {
        Box::pin(async { Ok(0) })
    }
    fn stop_idle_jvm(&self) {}
}

static BRIDGE: OnceLock<Arc<dyn SuwayomiBridge>> = OnceLock::new();

pub fn set_suwayomi_bridge(bridge: Arc<dyn SuwayomiBridge>) {
    let _ = BRIDGE.set(bridge);
}

pub fn suwayomi_bridge() -> Option<Arc<dyn SuwayomiBridge>> {
    BRIDGE.get().cloned()
}

pub struct TachiyomiRuntime;

impl TachiyomiRuntime {
    pub fn new() -> Self {
        Self
    }

    fn bridge(&self) -> SourceResult<Arc<dyn SuwayomiBridge>> {
        suwayomi_bridge().ok_or_else(|| SourceError::Other("Suwayomi bridge unavailable".into()))
    }
}

impl SourceRuntime for TachiyomiRuntime {
    fn kind(&self) -> EngineKind {
        EngineKind::Tachiyomi
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            search: true,
            popular: true,
            latest: true,
            filtered: true,
            pagination: true,
            manga_info: true,
            chapter_images: true,
            novel_chapter: false,
            episode_streams: false,
            filters: false,
            settings: false,
            image_request: false,
        }
    }

    fn unload_idle(&self, _max_idle: std::time::Duration) -> usize {
        0
    }

    fn search<'a>(&'a self, src: &'a SourceId, query: &'a str) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let bridge = self.bridge()?;
            bridge.search(&src.native_id(), query).await
        })
    }

    fn popular<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let bridge = self.bridge()?;
            bridge.popular(&src.native_id(), page).await
        })
    }

    fn latest<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let bridge = self.bridge()?;
            bridge.latest(&src.native_id(), page).await
        })
    }

    fn filtered<'a>(
        &'a self,
        src: &'a SourceId,
        filter: &'a str,
        page: i64,
    ) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let bridge = self.bridge()?;
            bridge.filtered(&src.native_id(), filter, page).await
        })
    }

    fn pagination<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let bridge = self.bridge()?;
            bridge.popular(&src.native_id(), page).await
        })
    }

    fn manga_info<'a>(&'a self, src: &'a SourceId, book: &'a str) -> SourceFuture<'a, BookInfo> {
        Box::pin(async move {
            let bridge = self.bridge()?;
            bridge.manga_info(&src.native_id(), book).await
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
            let bridge = self.bridge()?;
            bridge
                .chapter_images(&src.native_id(), book, ch, page, per_page)
                .await
        })
    }

    fn novel_chapter<'a>(
        &'a self,
        src: &'a SourceId,
        book: &'a str,
        ch: &'a str,
    ) -> SourceFuture<'a, NovelChapterResult> {
        Box::pin(async move {
            let bridge = self.bridge()?;
            bridge.novel_chapter(&src.native_id(), book, ch).await
        })
    }

    fn episode_streams<'a>(
        &'a self,
        src: &'a SourceId,
        book: &'a str,
        ch: &'a str,
    ) -> SourceFuture<'a, EpisodeStreamsResult> {
        Box::pin(async move {
            let bridge = self.bridge()?;
            bridge.episode_streams(&src.native_id(), book, ch).await
        })
    }
}

pub type AnyBridge = Arc<dyn SuwayomiBridge>;