use crate::db::DbConn;
use crate::db::DbPool;
use crate::extension::bus::ExtensionBus;
use crate::extension::http_proxy::FetchError;
use crate::http_client;
use crate::models::DownloadChapterInput;
use crate::services::DownloadService;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::AsyncWriteExt;

pub async fn get_cached_chapter_images(
    _pool: DbPool,
    input: DownloadChapterInput,
) -> Result<Value, String> {
    let chapter_title = match input.chapter_title.as_deref() {
        Some(title) => title.to_string(),
        None => format!("Chapter {}", input.chapter_number),
    };
    let cbz_path = DownloadService::get_chapter_path(_pool.account_id(), &input.comic_title, &chapter_title);

    if cbz_path.exists() {
        let result = serde_json::json!({
            "success": true,
            "path": cbz_path.to_string_lossy(),
            "title": chapter_title,
            "comic_title": input.comic_title,
            "chapter_number": input.chapter_number,
            "cached": true,
        });
        return serde_json::to_value(&result).map_err(|e| e.to_string());
    }

    let result = serde_json::json!({
        "success": false,
        "cached": false,
        "message": "Chapter not cached locally",
    });

    serde_json::to_value(&result).map_err(|e| e.to_string())
}

pub async fn download_chapter(
    pool: DbPool,
    bus: Arc<ExtensionBus>,
    input: DownloadChapterInput,
) -> Result<Value, String> {
    download_chapter_with(&pool, &bus, input).await
}

pub async fn download_chapter_with(
    pool: &DbPool,
    bus: &Arc<ExtensionBus>,
    input: DownloadChapterInput,
) -> Result<Value, String> {
    let chapter_title = match input.chapter_title.as_deref() {
        Some(title) => title.to_string(),
        None => format!("Chapter {}", input.chapter_number),
    };

    let external_id = crate::extension::provider::is_compat(&input.extension_id)
        || input.extension_id.trim().to_ascii_lowercase().starts_with("aidoku:")
        || input.extension_id.trim().to_ascii_lowercase().starts_with("paperback:")
        || input.extension_id.trim().to_ascii_lowercase().starts_with("lnreader:");
    let source_link = if external_id {
        String::new()
    } else {
        let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
        crate::services::SourceService::get_active_source(&conn)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Active source not found".to_string())?
            .source_link
    };

    let handler =
        crate::extension::ExtensionHandler::new(source_link, pool.clone(), bus.clone());

    let kind = if external_id {
        let native_id = crate::commands::extensions::repositories::compat_native_id(
            &input.extension_id,
        )
        .to_ascii_lowercase();
        if input.extension_id.trim().to_ascii_lowercase().starts_with("lnreader:")
            || native_id.contains("novel")
            || native_id.starts_with("ireader.")
        {
            "novel".to_string()
        } else if native_id.contains("anime") {
            "anime".to_string()
        } else {
            "comic".to_string()
        }
    } else {
        handler
            .load_extensions()
            .await
            .map_err(|e| format!("Failed to load extensions: {}", e))?;
        crate::models::normalize_extension_kind(
            handler
                .extensions
                .lock()
                .await
                .get(&input.extension_id)
                .map(|info| info.kind.as_str()),
        )
    };

    let (ext, dest_path) = match kind.as_str() {
        "anime" => (
            "mp4",
            DownloadService::get_library_media_path(
                pool.account_id(),
                "anime",
                &input.comic_title,
                &chapter_title,
                "mp4",
            ),
        ),
        "novel" => (
            "txt",
            DownloadService::get_library_media_path(
                pool.account_id(),
                "novel",
                &input.comic_title,
                &chapter_title,
                "txt",
            ),
        ),
        _ => (
            "cbz",
            DownloadService::get_library_media_path(
                pool.account_id(),
                "comic",
                &input.comic_title,
                &chapter_title,
                "cbz",
            ),
        ),
    };

    let lib_kind = match kind.as_str() {
        "anime" => "anime",
        "novel" => "novel",
        _ => "comic",
    };

    DownloadService::ensure_library_dir(pool.account_id(), lib_kind, &input.comic_title)
        .await
        .map_err(|e| e.to_string())?;

    let metadata = serde_json::json!({
        "title": input.comic_title,
        "extension_id": input.extension_id,
        "comic_id": input.comic_id,
        "kind": kind,
        "last_chapter": {
            "title": chapter_title,
            "number": input.chapter_number,
            "slug": input.chapter_slug,
        },
        "downloaded_at": chrono::Utc::now().to_rfc3339(),
    });
    let _ = DownloadService::write_metadata(pool.account_id(), lib_kind, &input.comic_title, &metadata).await;

    if dest_path.exists() {
        let result = serde_json::json!({
            "success": true,
            "path": dest_path.to_string_lossy(),
            "title": chapter_title,
            "comic_title": input.comic_title,
            "chapter_number": input.chapter_number,
            "already_downloaded": true,
            "media_type": ext,
        });
        return serde_json::to_value(&result).map_err(|e| e.to_string());
    }

    match kind.as_str() {
        "anime" => {
            let streams_result = handler
                .get_episode_streams(&input.extension_id, &input.id, &input.chapter_slug)
                .await
                .map_err(|e| format!("Failed to fetch episode streams: {}", e))?;

            let stream_url = streams_result
                .streams
                .iter()
                .find(|s| s.url.to_lowercase().contains(".mp4"))
                .or_else(|| streams_result.streams.first())
                .map(|s| s.url.clone())
                .ok_or_else(|| "No streams found for this episode".to_string())?;

            download_file_to(&dest_path, &stream_url, pool)
                .await
                .map_err(|e| format!("Failed to download episode file: {}", e))?;

            let result = serde_json::json!({
                "success": true,
                "path": dest_path.to_string_lossy(),
                "title": chapter_title,
                "comic_title": input.comic_title,
                "chapter_number": input.chapter_number,
                "already_downloaded": false,
                "media_type": "mp4",
                "page_count": 1,
            });
            serde_json::to_value(&result).map_err(|e| e.to_string())
        }
        "novel" => {
            let novel = handler
                .get_novel_chapter(&input.extension_id, &input.id, &input.chapter_slug)
                .await
                .map_err(|e| format!("Failed to fetch novel chapter: {}", e))?;

            let text = if !novel.text.trim().is_empty() {
                novel.text.clone()
            } else {
                novel.paragraphs.join("\n\n")
            };

            if text.trim().is_empty() {
                return Err("No text found for this chapter".to_string());
            }

            tokio::fs::write(&dest_path, text.as_bytes())
                .await
                .map_err(|e| format!("Failed to write chapter file: {}", e))?;

            let result = serde_json::json!({
                "success": true,
                "path": dest_path.to_string_lossy(),
                "title": chapter_title,
                "comic_title": input.comic_title,
                "chapter_number": input.chapter_number,
                "already_downloaded": false,
                "media_type": "txt",
                "page_count": 1,
            });
            serde_json::to_value(&result).map_err(|e| e.to_string())
        }
        _ => {
            let images = handler
                .get_chapter_images_all(&input.extension_id, &input.id, &input.chapter_slug)
                .await;

            match images {
                Ok(images) => {
                    if images.is_empty() {
                        return Err("No images found for this chapter".to_string());
                    }

                    create_cbz(&dest_path, &images, &chapter_title, pool)
                        .await
                        .map_err(|e| format!("Failed to create CBZ: {}", e))?;

                    let result = serde_json::json!({
                        "success": true,
                        "path": dest_path.to_string_lossy(),
                        "title": chapter_title,
                        "comic_title": input.comic_title,
                        "chapter_number": input.chapter_number,
                        "already_downloaded": false,
                        "page_count": images.len(),
                        "media_type": "cbz",
                    });

                    serde_json::to_value(&result).map_err(|e| e.to_string())
                }
                Err(e) => {
                    let err_str = e.to_string();
                    if let Ok(fetch_err) = serde_json::from_str::<FetchError>(&err_str) {
                        if let FetchError::CloudflareChallenge { url } = fetch_err {
                            return Ok(serde_json::json!({
                                "success": false,
                                "error_type": "cloudflare",
                                "challenge_url": url,
                                "message": "Cloudflare challenge detected. Please solve the challenge to continue.",
                            }));
                        }
                    }
                    Err(format!("Failed to fetch images: {}", e))
                }
            }
        }
    }
}

async fn download_file_to(path: &PathBuf, url: &str, pool: &DbPool) -> Result<(), String> {
    let client = http_client::get_client(pool);
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Failed to fetch {}: {}", url, e))?;
    if !response.status().is_success() {
        return Err(format!("HTTP {} for {}", response.status(), url));
    }
    let mut file = tokio::fs::File::create(path)
        .await
        .map_err(|e| format!("Failed to create {}: {}", path.display(), e))?;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("Failed to read chunk from {}: {}", url, e))?
    {
        file.write_all(&chunk)
            .await
            .map_err(|e| format!("Failed to write to {}: {}", path.display(), e))?;
    }
    Ok(())
}

pub(crate) fn sanitize_path(name: &str) -> String {
    let invalid_chars = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    let mut sanitized = name
        .chars()
        .filter(|c| !invalid_chars.contains(c))
        .collect::<String>();

    sanitized = sanitized.trim().to_string();

    if sanitized.is_empty() {
        sanitized = "untitled".to_string();
    }

    sanitized
        .replace(' ', "_")
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}

async fn create_cbz(
    path: &PathBuf,
    images: &[String],
    _title: &str,
    pool: &DbPool,
) -> Result<(), String> {
    use std::io::Write;
    use zip::write::FileOptions;
    use zip::ZipWriter;

    let client = http_client::get_client(pool);
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(file);
    let options = FileOptions::default().compression_method(zip::CompressionMethod::Stored);

    for (index, url) in images.iter().enumerate() {
        let mut response = client
            .get(url)
            .send()
            .await
            .map_err(|e| format!("Failed to fetch image {}: {}", index + 1, e))?;

        let extension = url.split('.').last().unwrap_or("jpg");
        let filename = format!("{:04}.{}", index + 1, extension);

        zip.start_file(filename, options)
            .map_err(|e| format!("Failed to create file in zip: {}", e))?;

        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| format!("Failed to read image {} chunk: {}", index + 1, e))?
        {
            zip.write_all(&chunk)
                .map_err(|e| format!("Failed to write image {} to zip: {}", index + 1, e))?;
        }
    }

    zip.finish().map_err(|e| format!("Failed to finish zip: {}", e))?;
    Ok(())
}