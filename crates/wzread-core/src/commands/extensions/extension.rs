use crate::commands::source::is_cjs_link;
use crate::db::DbConn;
use crate::db::DbPool;
use crate::extension::bus::ExtensionBus;
use crate::extension::http_proxy::FetchError;
use crate::extension::provider;
use crate::extension::ExtensionHandler;
use crate::models::Source;
use crate::services::SourceService;
use serde_json::{json, Value};
use std::sync::Arc;
use tracing::{error, info};

fn is_external_extension_id(extension_id: &str) -> bool {
    provider::is_compat(extension_id)
        || extension_id
            .trim()
            .to_ascii_lowercase()
            .starts_with("aidoku:")
        || extension_id
            .trim()
            .to_ascii_lowercase()
            .starts_with("paperback:")
        || extension_id
            .trim()
            .to_ascii_lowercase()
            .starts_with("lnreader:")
}

pub fn emit_extension_installing(extension_id: &str, extension_name: &str, is_update: bool) {
    let event = json!({
        "jsonrpc": "2.0",
        "method": "extension_installing",
        "params": {
            "extension_id": extension_id,
            "extension_name": extension_name,
            "is_update": is_update,
        }
    });
    crate::context::push_app_event(event);
}

fn active_source_link(pool: &DbPool) -> Result<String, String> {
    let conn = DbConn::get(pool).map_err(|e| {
        error!("Failed to get DB connection: {}", e);
        e.to_string()
    })?;
    let source = SourceService::get_active_source(&conn).map_err(|e| {
        error!("Failed to get active source: {}", e);
        e.to_string()
    })?;
    source.map(|s| s.source_link).ok_or_else(|| {
        error!("No active source found");
        "No active source found".to_string()
    })
}

fn active_source_link_for(pool: &DbPool, extension_id: &str) -> Result<String, String> {
    if is_external_extension_id(extension_id) {
        return Ok(String::new());
    }
    active_source_link(pool)
}

pub async fn search_extensions(
    session: Option<String>,
    bus: Arc<ExtensionBus>,
    extension_id: String,
    query_type: String,
    query: Option<String>,
    page: Option<i64>,
) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    info!(
        "Searching extensions with extension_id: {}, query_type: {}, query: {:?}, page: {:?}",
        extension_id, query_type, query, page
    );

    let source_link = active_source_link_for(&pool, &extension_id)?;

    let handler = ExtensionHandler::new(source_link, pool.clone(), bus.clone());

    let result = match query_type.as_str() {
        "search" => {
            let query_str = query.unwrap_or_default();
            handler
                .search_extension(&extension_id, query_str)
                .await
                .map_err(|e| {
                    error!("Search failed: {}", e);
                    e.to_string()
                })?
        }
        "popular" => {
            let page_num = page.unwrap_or(1);
            handler
                .get_popular_extension(&extension_id, page_num)
                .await
                .map_err(|e| {
                    error!("Get popular failed: {}", e);
                    e.to_string()
                })?
        }
        "latest" => {
            let page_num = page.unwrap_or(1);
            handler
                .get_latest_extension(&extension_id, page_num)
                .await
                .map_err(|e| {
                    error!("Get latest failed: {}", e);
                    e.to_string()
                })?
        }
        "filtered" => {
            let filter = query.unwrap_or_default();
            let page_num = page.unwrap_or(1);
            handler
                .get_filtered_extension(&extension_id, &filter, page_num)
                .await
                .map_err(|e| {
                    error!("Get filtered failed: {}", e);
                    e.to_string()
                })?
        }
        _ => {
            return Err(format!("Unknown query_type: {}", query_type));
        }
    };

    Ok(result)
}

pub async fn get_popular_extensions(
    session: Option<String>,
    bus: Arc<ExtensionBus>,
    kind: Option<String>,
) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    info!("Getting popular extensions");

    let source_link = active_source_link(&pool)?;

    let handler = ExtensionHandler::new(source_link, pool.clone(), bus.clone());
    let result = handler.get_popular_all(kind).await.map_err(|e| {
        error!("Get popular failed: {}", e);
        e.to_string()
    })?;

    Ok(result)
}

pub async fn get_latest_extensions(
    session: Option<String>,
    bus: Arc<ExtensionBus>,
    page: Option<i64>,
    kind: Option<String>,
) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    let page = page.unwrap_or(1);
    info!(
        "Getting latest extensions with page: {}, kind: {:?}",
        page, kind
    );

    let source_link = active_source_link(&pool)?;

    let handler = ExtensionHandler::new(source_link, pool.clone(), bus.clone());
    let result = handler.get_latest_all(page, kind).await.map_err(|e| {
        error!("Get latest failed: {}", e);
        e.to_string()
    })?;

    Ok(result)
}

pub async fn get_pagination_extensions(
    session: Option<String>,
    bus: Arc<ExtensionBus>,
    extension_id: String,
    page: Option<i64>,
) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    let page = page.unwrap_or(1);
    info!(
        "Getting pagination for extension: {}, page: {}",
        extension_id, page
    );

    let source_link = active_source_link_for(&pool, &extension_id)?;

    let handler = ExtensionHandler::new(source_link, pool.clone(), bus.clone());
    let result = handler
        .get_pagination_extension(&extension_id, page)
        .await
        .map_err(|e| {
            error!("Get pagination failed: {}", e);
            e.to_string()
        })?;

    Ok(result)
}

pub async fn get_manga_info(
    session: Option<String>,
    bus: Arc<ExtensionBus>,
    extension_id: String,
    id: String,
) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    info!(
        "Getting manga info for extension: {}, book: {}",
        extension_id, id
    );

    let source_link = active_source_link_for(&pool, &extension_id)?;

    let handler = ExtensionHandler::new(source_link, pool.clone(), bus.clone());
    let result = handler.manga_info(&extension_id, &id).await.map_err(|e| {
        error!("Manga info failed: {}", e);
        e.to_string()
    })?;

    Ok(result)
}

pub async fn get_episode_streams(
    session: Option<String>,
    bus: Arc<ExtensionBus>,
    extension_id: String,
    id: String,
    chapter: String,
) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    info!(
        "Getting episode streams for extension: {}, book: {}, chapter: {}",
        extension_id, id, chapter
    );

    if extension_id.trim() == "local-library" || id.starts_with("lib://") {
        return crate::commands::library::library_scan::local_episode_streams(&pool, &id, &chapter)
            .await;
    }

    let source_link = active_source_link_for(&pool, &extension_id)?;

    let handler = ExtensionHandler::new(source_link, pool.clone(), bus.clone());
    let result = handler
        .get_episode_streams(&extension_id, &id, &chapter)
        .await
        .map_err(|e| {
            error!("Episode streams failed: {}", e);
            e.to_string()
        })?;

    Ok(serde_json::to_value(result).map_err(|e| e.to_string())?)
}

pub async fn get_novel_chapter(
    session: Option<String>,
    bus: Arc<ExtensionBus>,
    extension_id: String,
    id: String,
    chapter: String,
) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    info!(
        "Getting novel chapter for extension: {}, book: {}, chapter: {}",
        extension_id, id, chapter
    );

    if extension_id.trim() == "local-library" || id.starts_with("lib://") {
        return crate::commands::library::library_scan::local_novel_chapter(&pool, &id, &chapter)
            .await;
    }

    let source_link = active_source_link_for(&pool, &extension_id)?;

    let handler = ExtensionHandler::new(source_link, pool.clone(), bus.clone());
    let result = handler
        .get_novel_chapter(&extension_id, &id, &chapter)
        .await
        .map_err(|e| {
            error!("Get novel chapter failed: {}", e);
            e.to_string()
        })?;

    Ok(serde_json::to_value(result).map_err(|e| e.to_string())?)
}

pub async fn get_chapter_images(
    session: Option<String>,
    bus: Arc<ExtensionBus>,
    extension_id: String,
    id: String,
    chapter: String,
    page: Option<i64>,
    per_page: Option<i64>,
) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    get_chapter_data_with(&pool, &bus, extension_id, id, chapter, page, per_page).await
}

pub(crate) async fn get_chapter_data_with(
    pool: &DbPool,
    bus: &Arc<ExtensionBus>,
    extension_id: String,
    id: String,
    chapter: String,
    page: Option<i64>,
    per_page: Option<i64>,
) -> Result<Value, String> {
    info!(
        "Getting chapter images for extension: {}, book: {}, chapter: {}",
        extension_id, id, chapter
    );

    if extension_id.trim() == "local-library" || id.starts_with("lib://") {
        return crate::commands::library::library_scan::local_chapter_data(pool, &id, &chapter)
            .await;
    }

    let source_link = active_source_link_for(&pool, &extension_id)?;

    let handler = ExtensionHandler::new(source_link, pool.clone(), bus.clone());

    let kind = if is_external_extension_id(&extension_id) {
        let native_id = crate::commands::extensions::repositories::compat_native_id(&extension_id)
            .to_ascii_lowercase();
        if extension_id
            .trim()
            .to_ascii_lowercase()
            .starts_with("lnreader:")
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
                .get(&extension_id)
                .map(|info| info.kind.as_str()),
        )
    };

    if kind == "anime" {
        let streams_result = handler
            .get_episode_streams(&extension_id, &id, &chapter)
            .await
            .map_err(|e| format!("Failed to fetch episode streams: {}", e))?;
        let streams = serde_json::to_value(&streams_result.streams).map_err(|e| e.to_string())?;
        let stream_url = streams_result
            .streams
            .first()
            .map(|s| Value::String(s.url.clone()))
            .unwrap_or(Value::Null);
        return Ok(serde_json::json!({
            "success": true,
            "cached": false,
            "media_type": "video",
            "stream_url": stream_url,
            "streams": streams,
            "images": [],
            "total": streams_result.total,
            "page": page.unwrap_or(1),
            "per_page": per_page.unwrap_or(50),
            "has_more": false,
            "title": format!("Chapter {}", chapter),
            "comic_title": id,
        }));
    }

    if kind == "novel" {
        let novel = handler
            .get_novel_chapter(&extension_id, &id, &chapter)
            .await
            .map_err(|e| format!("Failed to fetch novel chapter: {}", e))?;
        return Ok(serde_json::json!({
            "success": true,
            "cached": false,
            "media_type": "text",
            "text": novel.text,
            "paragraphs": novel.paragraphs,
            "slug": novel.slug,
            "number": novel.number,
            "title": novel.title,
            "is_locked": novel.is_locked,
            "images": [],
            "total": 0,
            "page": 1,
            "per_page": per_page.unwrap_or(50),
            "has_more": false,
            "comic_title": id,
        }));
    }

    let chapter_title = format!("Chapter {}", chapter);
    let cached_path =
        crate::services::DownloadService::get_chapter_path(pool.account_id(), &id, &chapter_title);
    if cached_path.exists() {
        let result = serde_json::json!({
            "success": true,
            "cached": true,
            "media_type": "image",
            "path": cached_path.to_string_lossy(),
            "title": chapter_title,
            "comic_title": id,
            "chapter_number": page.unwrap_or(1),
            "images": [],
            "total": 0,
            "page": 1,
            "per_page": per_page.unwrap_or(50),
            "has_more": false,
        });
        return Ok(result);
    }

    let per_page_val = per_page.unwrap_or(50);
    let page_val = page.unwrap_or(1);

    match handler
        .get_chapter_images(&extension_id, &id, &chapter, page_val, per_page_val)
        .await
    {
        Ok(images_result) => {
            let images: Vec<String> = images_result.images;

            if images.is_empty() {
                return Err("No images found for this chapter".to_string());
            }

            let result = serde_json::json!({
                "success": true,
                "cached": false,
                "media_type": "image",
                "images": images,
                "total": images_result.total,
                "page": images_result.page,
                "per_page": images_result.per_page,
                "has_more": images_result.has_more,
                "title": chapter_title,
                "comic_title": id,
                "chapter_number": page_val,
            });

            Ok(result)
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

pub async fn download_extension(
    session: Option<String>,
    bus: Arc<ExtensionBus>,
    extension_id: String,
    source_id: Option<String>,
    source_name: Option<String>,
) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    download_extension_with(&pool, &bus, extension_id, source_id, source_name).await
}

pub async fn download_extension_with(
    pool: &DbPool,
    bus: &Arc<ExtensionBus>,
    extension_id: String,
    source_id: Option<String>,
    source_name: Option<String>,
) -> Result<Value, String> {
    info!(
        "Downloading extension: {} (source: {:?}, name: {:?})",
        extension_id, source_id, source_name
    );

    if extension_id.starts_with("lnreader:") || extension_id.starts_with("aidoku:") {
        let prefix = if extension_id.starts_with("lnreader:") {
            "lnreader:"
        } else {
            "aidoku:"
        };
        let requested_source_id = source_id
            .as_deref()
            .and_then(|id| id.parse::<i64>().ok());
        let source = {
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            let sources = SourceService::get_all_sources(&conn).map_err(|e| e.to_string())?;
            sources
                .iter()
                .find(|source| {
                    requested_source_id == Some(source.id)
                        && source.is_active
                        && source.source_link.starts_with(prefix)
                })
                .cloned()
                .or_else(|| {
                    sources
                        .iter()
                        .find(|source| requested_source_id == Some(source.id))
                        .cloned()
                })
                .or_else(|| {
                    sources
                        .iter()
                        .find(|source| source.is_active && source.source_link.starts_with(prefix))
                        .cloned()
                })
                .or_else(|| {
                    sources
                        .iter()
                        .find(|source| source.source_link.starts_with(prefix))
                        .cloned()
                })
        };
        let link = source.as_ref().map(|source| source.source_link.clone());
        emit_extension_installing(&extension_id, &extension_id, false);
        let result = if prefix == "lnreader:" {
            crate::commands::extensions::repositories::install_lnreader_plugin(
                &extension_id,
                link.as_deref(),
            )
            .await
        } else {
            crate::commands::extensions::repositories::install_aidoku_extension(
                &extension_id,
                link.as_deref(),
            )
            .await
        }
        .map_err(|e| format!("Failed to install extension: {}", e))?;

        if let (Ok(mut conn), Some(source)) = (DbConn::get(pool), source) {
            let source_id = source.id;
            let item = crate::models::ExtensionListItem {
                name: result
                    .get("name")
                    .and_then(|value| value.as_str())
                    .unwrap_or(&extension_id)
                    .to_string(),
                id: result
                    .get("extension_id")
                    .and_then(|value| value.as_str())
                    .unwrap_or(&extension_id)
                    .to_string(),
                version: result
                    .get("version")
                    .and_then(|value| value.as_str())
                    .unwrap_or_default()
                    .to_string(),
                description: result
                    .get("description")
                    .and_then(|value| value.as_str())
                    .unwrap_or_default()
                    .to_string(),
                author: result
                    .get("author")
                    .and_then(|value| value.as_str())
                    .unwrap_or_default()
                    .to_string(),
                cover: result
                    .get("cover")
                    .and_then(|value| value.as_str())
                    .map(str::to_string),
                is_active: true,
                is_loaded: true,
                download_status: "completed".to_string(),
                source_name: source.source_name,
                source_id: Some(source_id),
                kind: if prefix == "lnreader:" { "novel" } else { "comic" }.to_string(),
                extension_type: prefix.trim_end_matches(':').to_string(),
            };
            if let Err(error) = SourceService::save_loaded_extensions(&mut conn, source_id, &[item]) {
                error!(
                    "Failed to persist installed extension {}: {}",
                    extension_id, error
                );
            }
        }
        crate::extension::ExtensionHandler::invalidate().await;
        return Ok(result);
    }

    if provider::is_compat(&extension_id) {
        let resolved_id = source_id
            .as_deref()
            .and_then(|id| id.parse::<i64>().ok())
            .map(|id| id.to_string())
            .or_else(|| resolve_source_id_by_name(pool, source_name.as_deref()));

        emit_extension_installing(&extension_id, &extension_id, false);
        return install_external_package(pool, &extension_id, resolved_id.as_deref(), false).await;
    }

    let source = {
        let conn = DbConn::get(pool).map_err(|e| {
            error!("Failed to get DB connection: {}", e);
            e.to_string()
        })?;
        resolve_source_for_extension(&conn, &extension_id, source_id.clone())?
            .ok_or_else(|| {
                format!(
                    "Cannot install '{}': it belongs to no configured source. Add or open its source first.",
                    extension_id
                )
            })?
    };

    info!(
        "Downloading extension {} from source {} ({})",
        extension_id, source.source_name, source.source_link
    );

    let source_type = if is_cjs_link(&source.source_link) {
        "wzextension".to_string()
    } else {
        "compat".to_string()
    };

    let handler = ExtensionHandler::new(source.source_link.clone(), pool.clone(), bus.clone());

    let worker_id = handler.create_download_worker(&extension_id).await;

    handler
        .download_extension(&extension_id, &worker_id, Some(&source))
        .await
        .map_err(|e| format!("Failed to download extension: {e}"))?;

    Ok(json!({
        "success": true,
        "worker_id": worker_id,
        "source_id": source.id,
        "source_name": source.source_name,
        "source_type": source_type,
        "message": "Download completed"
    }))
}

fn resolve_source_for_extension(
    conn: &DbConn,
    extension_id: &str,
    source_id: Option<String>,
) -> Result<Option<Source>, String> {
    if let Some(source_id) = source_id {
        if let Ok(source) = SourceService::get_all_sources(conn) {
            let parsed = source_id.parse::<i64>().ok();
            if let Some(source) = parsed.and_then(|id| source.into_iter().find(|s| s.id == id)) {
                return Ok(Some(Source {
                    id: source.id,
                    source_name: source.source_name,
                    source_link: source.source_link,
                    source_cover: source.source_cover,
                    is_active: source.is_active,
                    created_at: source.created_at,
                    updated_at: source.updated_at,
                }));
            }
        }
    }

    let sources = SourceService::get_all_sources(conn)
        .map_err(|e| format!("Failed to list sources: {}", e))?;

    for source in &sources {
        let stored = SourceService::get_loaded_extensions(conn, source.id).map_err(|e| {
            format!(
                "Failed to load extensions for source {}: {}",
                source.source_name, e
            )
        })?;
        let hit = stored.iter().any(|ext| {
            let id_matches = ext.extension_id.as_deref().is_some_and(|id| {
                id.eq_ignore_ascii_case(extension_id)
                    || crate::commands::extensions::repositories::compat_native_id(id)
                        .eq_ignore_ascii_case(
                            &crate::commands::extensions::repositories::compat_native_id(
                                extension_id,
                            ),
                        )
            });
            id_matches || ext.extension_name.eq_ignore_ascii_case(extension_id)
        });
        if hit {
            return Ok(Some(Source {
                id: source.id,
                source_name: source.source_name.clone(),
                source_link: source.source_link.clone(),
                source_cover: source.source_cover.clone(),
                is_active: source.is_active,
                created_at: source.created_at.clone(),
                updated_at: source.updated_at.clone(),
            }));
        }
    }

    Ok(None)
}

fn resolve_source_id_by_name(pool: &DbPool, source_name: Option<&str>) -> Option<String> {
    let name = source_name?;
    let conn = DbConn::get(pool).ok()?;
    let sources = SourceService::get_all_sources(&conn).ok()?;
    sources
        .into_iter()
        .find(|s| s.source_name.eq_ignore_ascii_case(name))
        .map(|s| s.id.to_string())
}

pub(crate) async fn install_external_package(
    pool: &DbPool,
    extension_id: &str,
    source_id: Option<&str>,
    _update: bool,
) -> Result<Value, String> {
    let (target_source_id, source_link, resolved_source_name) = {
        let conn = DbConn::get(pool).map_err(|error| error.to_string())?;
        let sources = SourceService::get_all_sources(&conn).map_err(|error| error.to_string())?;
        let requested = source_id.and_then(|id| id.parse::<i64>().ok());
        let source = requested
            .and_then(|id| sources.iter().find(|source| source.id == id).cloned())
            .or_else(|| {
                sources
                    .iter()
                    .find(|source| {
                        crate::commands::extensions::repositories::is_compat_link(
                            &source.source_link,
                        )
                    })
                    .cloned()
            });
        let Some(source) = source else {
            return Err("No compatibility source is configured for this extension".to_string());
        };
        (
            Some(source.id),
            Some(source.source_link.clone()),
            Some(source.source_name),
        )
    };

    let mut result = crate::commands::extensions::repositories::install_compat_extension(
        extension_id,
        source_link.as_deref(),
    )
    .await
    .map_err(|error| error.to_string())?;

    if let (Ok(mut conn), Some(source_id)) = (DbConn::get(pool), target_source_id) {
        let native_id = crate::commands::extensions::repositories::compat_native_id(extension_id);
        let kind = if native_id.contains("anime") {
            "anime"
        } else if native_id.contains("novel") || native_id.starts_with("ireader.") {
            "novel"
        } else {
            "comic"
        };
        let item = crate::models::ExtensionListItem {
            name: result
                .get("name")
                .and_then(|value| value.as_str())
                .unwrap_or(&native_id)
                .to_string(),
            id: result
                .get("extension_id")
                .and_then(|value| value.as_str())
                .unwrap_or(extension_id)
                .to_string(),
            version: result
                .get("version")
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .to_string(),
            description: String::new(),
            author: "Compatibility repository".to_string(),
            cover: None,
            is_active: true,
            is_loaded: true,
            download_status: "completed".to_string(),
            source_name: resolved_source_name.clone().unwrap_or_default(),
            source_id: Some(source_id),
            kind: kind.to_string(),
            extension_type: "compat".to_string(),
        };
        if let Err(error) = SourceService::save_loaded_extensions(&mut conn, source_id, &[item]) {
            error!(
                "Failed to persist installed extension {}: {}",
                extension_id, error
            );
        }
    }

    result["source_type"] = Value::String("compat".to_string());
    result["source_id"] = target_source_id
        .map(|id| Value::from(id))
        .unwrap_or(Value::Null);
    result["source_name"] = resolved_source_name
        .map(Value::String)
        .unwrap_or(Value::Null);
    Ok(result)
}

pub async fn get_extension_download_status(
    session: Option<String>,
    bus: Arc<ExtensionBus>,
    worker_id: String,
) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    let source_link = active_source_link(&pool)?;

    let handler = ExtensionHandler::new(source_link, pool.clone(), bus.clone());

    if let Some(worker) = handler.get_worker_status(&worker_id).await {
        Ok(json!({
            "success": true,
            "worker_id": worker.id,
            "extension_id": worker.extension_id,
            "status": worker.status,
            "message": worker.message,
            "completed": worker.completed,
            "error": worker.error,
        }))
    } else {
        Ok(json!({
            "success": false,
            "error": "Worker not found"
        }))
    }
}

pub async fn install_paperback_source_command(
    session: Option<String>,
    registry_url: String,
    source_id: String,
    confirm: Option<bool>,
) -> Result<Value, String> {
    let _ = crate::accounts::pool_for_session(session.as_deref())?;
    crate::commands::extensions::repositories::install_paperback_source(
        &registry_url,
        &source_id,
        confirm.unwrap_or(false),
    )
    .await
    .map_err(|e| e.to_string())
}
