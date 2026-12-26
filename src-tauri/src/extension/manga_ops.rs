use crate::extension::handler::ExtensionHandler;
use crate::extension::provider;
use crate::extension::validate_manga_info_request;
use crate::models::*;
use anyhow::Result;
use serde_json::{json, Value};

fn normalize_stream_url(url: &str) -> String {
    if url.contains("action=play") {
        if let Some(file_start) = url.find("file=") {
            let file = url[file_start + 5..]
                .split('&')
                .next()
                .unwrap_or_default()
                .trim_start_matches('/');
            if !file.is_empty() {
                if let Some(scheme_end) = url.find("://") {
                    let host_start = scheme_end + 3;
                    if let Some(path_start) = url[host_start..].find('/') {
                        let origin = &url[..host_start + path_start];
                        return format!("{}/videos/{}", origin, file);
                    }
                }
            }
        }
    }
    url.to_string()
}

impl ExtensionHandler {
    pub async fn manga_info(&self, extension_id: &str, book_id: &str) -> Result<Value> {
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
            validate_manga_info_request(extension_id, book_id, &extensions, &active_ids).map_err(
                |e| {
                    tracing::error!("Manga info validation failed: {}", e);
                    e
                },
            )?;

        let method = "manga_info";

        match self
            .execute_extension_rpc(&validated.extension_id, method, vec![json!(validated.id)])
            .await
        {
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
            validate_manga_info_request(extension_id, book_id, &extensions, &active_ids).map_err(
                |e| {
                    tracing::error!("Get chapter images validation failed: {}", e);
                    e
                },
            )?;

        let chapter_norm = chapter.trim();
        if chapter_norm.is_empty() {
            return Err(anyhow::anyhow!("Invalid request: chapter is empty"));
        }

        let params = vec![
            json!(validated.id),
            json!(chapter_norm),
            json!(page),
            json!(per_page),
        ];

        match self
            .execute_extension_rpc(&validated.extension_id, "get_chapter_images", params)
            .await
        {
            Ok(json) => {
                let images: Vec<String> = json
                    .get("images")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                            .map(|s| s.replace("\\/", "/"))
                            .collect()
                    })
                    .unwrap_or_default();

                Ok(ChapterImagesResult {
                    images,
                    total: json.get("total").and_then(|v| v.as_i64()).unwrap_or(0),
                    page: json.get("page").and_then(|v| v.as_i64()).unwrap_or(page),
                    per_page: json
                        .get("per_page")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(per_page),
                    has_more: json
                        .get("has_more")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                })
            }
            Err(e) => {
                tracing::error!(
                    "Failed to execute get_chapter_images for extension_id={}, book_id={}, chapter={}: {}",
                    extension_id, book_id, chapter, e
                );
                Err(e)
            }
        }
    }

    pub async fn get_chapter_images_all(
        &self,
        extension_id: &str,
        book_id: &str,
        chapter: &str,
    ) -> Result<Vec<String>> {
        if provider::is_tachiyomi(extension_id) {
            let result = provider::chapter_images(extension_id, book_id, chapter, 1, 9999).await?;
            return Ok(result.images);
        }
        let result = self
            .get_chapter_images(extension_id, book_id, chapter, 1, 9999)
            .await?;
        Ok(result.images)
    }

    pub async fn get_novel_chapter(
        &self,
        extension_id: &str,
        book_id: &str,
        chapter: &str,
    ) -> Result<NovelChapterResult> {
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
            validate_manga_info_request(extension_id, book_id, &extensions, &active_ids).map_err(
                |e| {
                    tracing::error!("Get novel chapter validation failed: {}", e);
                    e
                },
            )?;

        let chapter_norm = chapter.trim();
        if chapter_norm.is_empty() {
            return Err(anyhow::anyhow!("Invalid request: chapter is empty"));
        }

        let params = vec![json!(validated.id), json!(chapter_norm)];

        let json = self
            .execute_extension_rpc(&validated.extension_id, "get_novel_chapter", params)
            .await
            .map_err(|e| {
                tracing::error!(
                    "Failed to execute get_novel_chapter for extension_id={}, book_id={}, chapter={}: {}",
                    extension_id, book_id, chapter, e
                );
                e
            })?;

        let paragraphs: Vec<String> = json
            .get("paragraphs")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        let text = json
            .get("text")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| paragraphs.join("\n\n"));
        let number = json
            .get("number")
            .and_then(|v| v.as_i64())
            .or_else(|| chapter_norm.parse::<i64>().ok())
            .unwrap_or(0);
        let title_value = json.get("title").and_then(|v| v.as_str()).unwrap_or("");

        Ok(NovelChapterResult {
            slug: json
                .get("slug")
                .and_then(|v| v.as_str())
                .unwrap_or(chapter_norm)
                .to_string(),
            number,
            title: if title_value.is_empty() {
                format!("Chapter {}", chapter_norm)
            } else {
                title_value.to_string()
            },
            paragraphs,
            text,
            is_locked: json
                .get("is_locked")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        })
    }
}
impl ExtensionHandler {
    pub async fn get_episode_streams(
        &self,
        extension_id: &str,
        book_id: &str,
        chapter: &str,
    ) -> Result<EpisodeStreamsResult> {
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
            validate_manga_info_request(extension_id, book_id, &extensions, &active_ids).map_err(
                |e| {
                    tracing::error!("Episode streams validation failed: {}", e);
                    e
                },
            )?;

        let chapter_norm = chapter.trim();
        if chapter_norm.is_empty() {
            return Err(anyhow::anyhow!("Invalid request: chapter is empty"));
        }

        let params = vec![json!(validated.id), json!(chapter_norm)];

        let json = self
            .execute_extension_rpc(&validated.extension_id, "get_episode_streams", params)
            .await
            .map_err(|e| {
                tracing::error!(
                    "Failed to execute get_episode_streams for extension_id={}, book_id={}, chapter={}: {}",
                    extension_id, book_id, chapter, e
                );
                e
            })?;

        let streams: Vec<EpisodeStream> = json
            .get("streams")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|item| {
                        let url = normalize_stream_url(item.get("url")?.as_str()?);
                        Some(EpisodeStream {
                            url,
                            label: item
                                .get("label")
                                .and_then(|v| v.as_str())
                                .unwrap_or("Server")
                                .to_string(),
                            type_: item
                                .get("type")
                                .and_then(|v| v.as_str())
                                .unwrap_or("sub")
                                .to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        let total = json
            .get("total")
            .and_then(|v| v.as_i64())
            .unwrap_or(streams.len() as i64);

        Ok(EpisodeStreamsResult { streams, total })
    }
}
