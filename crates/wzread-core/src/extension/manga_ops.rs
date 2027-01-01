use crate::extension::handler::ExtensionHandler;
use crate::models::*;
use crate::extension::validate_manga_info_request;
use wzsource::runtime::SourceRuntime;
use anyhow::Result;
use serde_json::{json, Value};

fn is_external_engine(extension_id: &str) -> bool {
    crate::extension::provider::is_compat(extension_id)
        || extension_id.trim().to_ascii_lowercase().starts_with("aidoku:")
        || extension_id.trim().to_ascii_lowercase().starts_with("paperback:")
        || extension_id.trim().to_ascii_lowercase().starts_with("lnreader:")
}

fn valid_book_id(book_id: &str) -> Result<()> {
    let trimmed = book_id.trim();
    if trimmed.is_empty() {
        return Err(anyhow::anyhow!("Invalid request: id is empty"));
    }
    Ok(())
}

impl ExtensionHandler {
    pub async fn manga_info(&self, extension_id: &str, book_id: &str) -> Result<Value> {
        if is_external_engine(extension_id) {
            valid_book_id(book_id)?;
            return self.runtime_book(extension_id, book_id).await;
        }
        self.load_extensions().await?;
        let extensions = self.extensions.lock().await;
        if !extensions.contains_key(extension_id) {
            return Err(anyhow::anyhow!("Extension not found: {}", extension_id));
        }
        let active_ids = self.active_extension_ids.lock().await;
        if !active_ids.contains(&extension_id.to_string()) {
            return Err(anyhow::anyhow!("Extension not active: {}", extension_id));
        }
        let validated =
            validate_manga_info_request(extension_id, book_id, &extensions, &active_ids)?;
        drop(extensions);
        drop(active_ids);
        match self.runtime_book(&validated.extension_id, &validated.id).await {
            Ok(v) => Ok(v),
            Err(e) => {
                tracing::error!(
                    "Failed to execute manga_info for extension_id={}, book_id={}: {}",
                    extension_id,
                    book_id,
                    e
                );
                Ok(json!({ "error": e.to_string() }))
            }
        }
    }

    pub async fn get_chapter_images(
        &self,
        extension_id: &str,
        book_id: &str,
        chapter: &str,
        page: i64,
        per_page: i64,
    ) -> Result<ChapterImagesResult> {
        if !is_external_engine(extension_id) {
            self.load_extensions().await?;
            let extensions = self.extensions.lock().await;
            if !extensions.contains_key(extension_id) {
                return Err(anyhow::anyhow!("Extension not found: {}", extension_id));
            }
            let active_ids = self.active_extension_ids.lock().await;
            if !active_ids.contains(&extension_id.to_string()) {
                return Err(anyhow::anyhow!("Extension not active: {}", extension_id));
            }
            let _ = validate_manga_info_request(extension_id, book_id, &extensions, &active_ids)?;
        }
        let chapter_norm = chapter.trim();
        if chapter_norm.is_empty() {
            return Err(anyhow::anyhow!("Invalid request: chapter is empty"));
        }
        let src = wzsource::runtime::SourceId::new(extension_id);
        wzsource::runtime::registry()
            .chapter_images(&src, book_id, chapter_norm, page, per_page)
            .await
            .map_err(|e| anyhow::anyhow!(e.to_string()))
    }

    pub async fn get_chapter_images_all(
        &self,
        extension_id: &str,
        book_id: &str,
        chapter: &str,
    ) -> Result<Vec<String>> {
        let result = self
            .get_chapter_images(extension_id, book_id, chapter, 1, 1000)
            .await?;
        Ok(result.images)
    }

    pub async fn get_novel_chapter(
        &self,
        extension_id: &str,
        book_id: &str,
        chapter: &str,
    ) -> Result<NovelChapterResult> {
        if !is_external_engine(extension_id) {
            self.load_extensions().await?;
            let extensions = self.extensions.lock().await;
            if !extensions.contains_key(extension_id) {
                return Err(anyhow::anyhow!("Extension not found: {}", extension_id));
            }
            let active_ids = self.active_extension_ids.lock().await;
            if !active_ids.contains(&extension_id.to_string()) {
                return Err(anyhow::anyhow!("Extension not active: {}", extension_id));
            }
            let _ = validate_manga_info_request(extension_id, book_id, &extensions, &active_ids)?;
        }
        let chapter_norm = chapter.trim();
        if chapter_norm.is_empty() {
            return Err(anyhow::anyhow!("Invalid request: chapter is empty"));
        }
        let src = wzsource::runtime::SourceId::new(extension_id);
        wzsource::runtime::registry()
            .novel_chapter(&src, book_id, chapter_norm)
            .await
            .map_err(|e| anyhow::anyhow!(e.to_string()))
    }

    pub async fn get_episode_streams(
        &self,
        extension_id: &str,
        book_id: &str,
        chapter: &str,
    ) -> Result<EpisodeStreamsResult> {
        if !is_external_engine(extension_id) {
            self.load_extensions().await?;
            let extensions = self.extensions.lock().await;
            if !extensions.contains_key(extension_id) {
                return Err(anyhow::anyhow!("Extension not found: {}", extension_id));
            }
            let active_ids = self.active_extension_ids.lock().await;
            if !active_ids.contains(&extension_id.to_string()) {
                return Err(anyhow::anyhow!("Extension not active: {}", extension_id));
            }
            let _ = validate_manga_info_request(extension_id, book_id, &extensions, &active_ids)?;
        }
        let chapter_norm = chapter.trim();
        if chapter_norm.is_empty() {
            return Err(anyhow::anyhow!("Invalid request: chapter is empty"));
        }
        let src = wzsource::runtime::SourceId::new(extension_id);
        wzsource::runtime::registry()
            .episode_streams(&src, book_id, chapter_norm)
            .await
            .map_err(|e| anyhow::anyhow!(e.to_string()))
    }
}