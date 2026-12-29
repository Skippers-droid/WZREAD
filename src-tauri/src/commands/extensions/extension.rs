use crate::db::DbConn;
use crate::db::DbPool;
use crate::models::Source;
use crate::extension::bus::ExtensionBus;
use crate::extension::http_proxy::FetchError;
use crate::extension::provider;
use crate::extension::ExtensionHandler;
use crate::services::SourceService;
use crate::commands::source::is_cjs_link;
use serde_json::{json, Value};
use std::sync::Arc;
use tauri::State;
use tracing::{error, info};

#[tauri::command(rename_all = "snake_case")]
pub async fn search_extensions(
    pool: State<'_, DbPool>,
    bus: State<'_, Arc<ExtensionBus>>,
    extension_id: String,
    query_type: String,
    query: Option<String>,
    page: Option<i64>,
) -> Result<Value, String> {
    info!(
        "Searching extensions with extension_id: {}, query_type: {}, query: {:?}, page: {:?}",
        extension_id, query_type, query, page
    );

    let source_link = {
        let conn = DbConn::get(&pool).map_err(|e| {
            error!("Failed to get DB connection: {}", e);
            e.to_string()
        })?;

        SourceService::get_active_source(&conn)
            .map_err(|e| {
                error!("Failed to get active source: {}", e);
                e.to_string()
            })?
            .ok_or_else(|| {
                error!("No active source found");
                "No active source found".to_string()
            })?
            .source_link
    };

    let handler = ExtensionHandler::new(
        source_link,
        pool.inner().clone(),
        bus.inner().clone(),
    );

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

#[tauri::command(rename_all = "snake_case")]
pub async fn get_popular_extensions(
    pool: State<'_, DbPool>,
    bus: State<'_, Arc<ExtensionBus>>,
    kind: Option<String>,
) -> Result<Value, String> {
    info!("Getting popular extensions");

    let source_link = {
        let conn = DbConn::get(&pool).map_err(|e| {
            error!("Failed to get DB connection: {}", e);
            e.to_string()
        })?;

        SourceService::get_active_source(&conn)
            .map_err(|e| {
                error!("Failed to get active source: {}", e);
                e.to_string()
            })?
            .ok_or_else(|| {
                error!("No active source found");
                "No active source found".to_string()
            })?
            .source_link
    };

    let handler = ExtensionHandler::new(
        source_link,
        pool.inner().clone(),
        bus.inner().clone(),
    );
    let result = handler.get_popular_all(kind).await.map_err(|e| {
        error!("Get popular failed: {}", e);
        e.to_string()
    })?;

    Ok(result)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_latest_extensions(
    pool: State<'_, DbPool>,
    bus: State<'_, Arc<ExtensionBus>>,
    page: Option<i64>,
    kind: Option<String>,
) -> Result<Value, String> {
    let page = page.unwrap_or(1);
    info!(
        "Getting latest extensions with page: {}, kind: {:?}",
        page, kind
    );

    let source_link = {
        let conn = DbConn::get(&pool).map_err(|e| {
            error!("Failed to get DB connection: {}", e);
            e.to_string()
        })?;

        SourceService::get_active_source(&conn)
            .map_err(|e| {
                error!("Failed to get active source: {}", e);
                e.to_string()
            })?
            .ok_or_else(|| {
                error!("No active source found");
                "No active source found".to_string()
            })?
            .source_link
    };

    let handler = ExtensionHandler::new(
        source_link,
        pool.inner().clone(),
        bus.inner().clone(),
    );
    let result = handler.get_latest_all(page, kind).await.map_err(|e| {
        error!("Get latest failed: {}", e);
        e.to_string()
    })?;

    Ok(result)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_pagination_extensions(
    pool: State<'_, DbPool>,
    bus: State<'_, Arc<ExtensionBus>>,
    extension_id: String,
    page: Option<i64>,
) -> Result<Value, String> {
    let page = page.unwrap_or(1);
    info!(
        "Getting pagination for extension: {}, page: {}",
        extension_id, page
    );

    let source_link = {
        let conn = DbConn::get(&pool).map_err(|e| {
            error!("Failed to get DB connection: {}", e);
            e.to_string()
        })?;

        SourceService::get_active_source(&conn)
            .map_err(|e| {
                error!("Failed to get active source: {}", e);
                e.to_string()
            })?
            .ok_or_else(|| {
                error!("No active source found");
                "No active source found".to_string()
            })?
            .source_link
    };

    let handler = ExtensionHandler::new(
        source_link,
        pool.inner().clone(),
        bus.inner().clone(),
    );
    let result = handler
        .get_pagination_extension(&extension_id, page)
        .await
        .map_err(|e| {
            error!("Get pagination failed: {}", e);
            e.to_string()
        })?;

    Ok(result)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_manga_info(
    pool: State<'_, DbPool>,
    bus: State<'_, Arc<ExtensionBus>>,
    extension_id: String,
    id: String,
) -> Result<Value, String> {
    info!(
        "Getting manga info for extension: {}, book: {}",
        extension_id, id
    );

    let source_link = {
        let conn = DbConn::get(&pool).map_err(|e| {
            error!("Failed to get DB connection: {}", e);
            e.to_string()
        })?;

        SourceService::get_active_source(&conn)
            .map_err(|e| {
                error!("Failed to get active source: {}", e);
                e.to_string()
            })?
            .ok_or_else(|| {
                error!("No active source found");
                "No active source found".to_string()
            })?
            .source_link
    };

    let handler = ExtensionHandler::new(
        source_link,
        pool.inner().clone(),
        bus.inner().clone(),
    );
    let result = handler.manga_info(&extension_id, &id).await.map_err(|e| {
        error!("Manga info failed: {}", e);
        e.to_string()
    })?;

    Ok(result)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_episode_streams(
    pool: State<'_, DbPool>,
    bus: State<'_, Arc<ExtensionBus>>,
    extension_id: String,
    id: String,
    chapter: String,
) -> Result<Value, String> {
    info!(
        "Getting episode streams for extension: {}, book: {}, chapter: {}",
        extension_id, id, chapter
    );

    let source_link = {
        let conn = DbConn::get(&pool).map_err(|e| {
            error!("Failed to get DB connection: {}", e);
            e.to_string()
        })?;

        SourceService::get_active_source(&conn)
            .map_err(|e| {
                error!("Failed to get active source: {}", e);
                e.to_string()
            })?
            .ok_or_else(|| {
                error!("No active source found");
                "No active source found".to_string()
            })?
            .source_link
    };

    let handler = ExtensionHandler::new(
        source_link,
        pool.inner().clone(),
        bus.inner().clone(),
    );
    let result = handler
        .get_episode_streams(&extension_id, &id, &chapter)
        .await
        .map_err(|e| {
            error!("Episode streams failed: {}", e);
            e.to_string()
        })?;

    Ok(serde_json::to_value(result).map_err(|e| e.to_string())?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_novel_chapter(
    pool: State<'_, DbPool>,
    bus: State<'_, Arc<ExtensionBus>>,
    extension_id: String,
    id: String,
    chapter: String,
) -> Result<Value, String> {
    info!(
        "Getting novel chapter for extension: {}, book: {}, chapter: {}",
        extension_id, id, chapter
    );

    let source_link = {
        let conn = DbConn::get(&pool).map_err(|e| {
            error!("Failed to get DB connection: {}", e);
            e.to_string()
        })?;

        SourceService::get_active_source(&conn)
            .map_err(|e| {
                error!("Failed to get active source: {}", e);
                e.to_string()
            })?
            .ok_or_else(|| {
                error!("No active source found");
                "No active source found".to_string()
            })?
            .source_link
    };

    let handler = ExtensionHandler::new(
        source_link,
        pool.inner().clone(),
        bus.inner().clone(),
    );
    let result = handler
        .get_novel_chapter(&extension_id, &id, &chapter)
        .await
        .map_err(|e| {
            error!("Get novel chapter failed: {}", e);
            e.to_string()
        })?;

    Ok(serde_json::to_value(result).map_err(|e| e.to_string())?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_chapter_images(
    pool: State<'_, DbPool>,
    bus: State<'_, Arc<ExtensionBus>>,
    extension_id: String,
    id: String,
    chapter: String,
    page: Option<i64>,
    per_page: Option<i64>,
) -> Result<Value, String> {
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

    if provider::is_tachiyomi(&extension_id) {
        let result = provider::chapter_images(
            &extension_id,
            &id,
            &chapter,
            page.unwrap_or(1),
            per_page.unwrap_or(50),
        )
        .await
        .map_err(|e| format!("Failed to fetch chapter images: {}", e))?;

        if result.images.is_empty() {
            return Err("No images found for this chapter".to_string());
        }

        return Ok(serde_json::json!({
            "success": true,
            "cached": false,
            "media_type": "image",
            "images": result.images,
            "total": result.total,
            "page": result.page,
            "per_page": result.per_page,
            "has_more": result.has_more,
            "title": format!("Chapter {}", chapter),
            "comic_title": id,
            "chapter_number": page.unwrap_or(1),
        }));
    }

    let source_link = {
        let conn = DbConn::get(pool).map_err(|e| {
            error!("Failed to get DB connection: {}", e);
            e.to_string()
        })?;

        SourceService::get_active_source(&conn)
            .map_err(|e| {
                error!("Failed to get active source: {}", e);
                e.to_string()
            })?
            .ok_or_else(|| {
                error!("No active source found");
                "No active source found".to_string()
            })?
            .source_link
    };

    let handler = ExtensionHandler::new(source_link, pool.clone(), bus.clone());

    handler
        .load_extensions()
        .await
        .map_err(|e| format!("Failed to load extensions: {}", e))?;
    let kind = crate::models::normalize_extension_kind(
        handler
            .extensions
            .lock()
            .await
            .get(&extension_id)
            .map(|info| info.kind.as_str()),
    );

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
    let cached_path = crate::services::DownloadService::get_chapter_path(&id, &chapter_title);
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

#[tauri::command(rename_all = "snake_case")]
pub async fn download_extension(
    pool: State<'_, DbPool>,
    bus: State<'_, Arc<ExtensionBus>>,
    extension_id: String,
    source_id: Option<String>,
    source_name: Option<String>,
) -> Result<Value, String> {
    download_extension_with(&pool, &bus, extension_id, source_id, source_name).await
}

pub(crate) async fn download_extension_with(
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

    if provider::is_tachiyomi(&extension_id) || provider::suwayomi_package(&extension_id).is_some() {
        let pkg = provider::suwayomi_package(&extension_id)
            .unwrap_or_else(|| extension_id.trim_start_matches("tachiyomi:").to_string());
        let resolved_id = source_id
            .as_deref()
            .and_then(|id| id.parse::<i64>().ok())
            .map(|id| id.to_string())
            .or_else(|| resolve_source_id_by_name(pool, source_name.as_deref()));

        return install_external_package(pool, &pkg, resolved_id.as_deref(), false).await;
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
        "suwayomi".to_string()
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
            if let Some(source) = parsed.and_then(|id| {
                source
                    .into_iter()
                    .find(|s| s.id == id)
            }) {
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
        let stored = SourceService::get_loaded_extensions(conn, source.id)
            .map_err(|e| format!("Failed to load extensions for source {}: {}", source.source_name, e))?;
        let hit = stored.iter().any(|ext| {
            let id_matches = ext.extension_id.as_deref().is_some_and(|id| {
                id.eq_ignore_ascii_case(extension_id)
                    || id.trim_start_matches("tachiyomi:")
                        .eq_ignore_ascii_case(extension_id.trim_start_matches("tachiyomi:"))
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
    update: bool,
) -> Result<Value, String> {
    let pkg_name = provider::suwayomi_package(extension_id)
        .unwrap_or_else(|| extension_id.trim_start_matches("tachiyomi:").to_string());
    info!(
        "Installing Suwayomi extension: {} (update: {})",
        pkg_name, update
    );

    let sidecar = crate::suwayomi::client()
        .await
        .ok_or_else(|| "Start Suwayomi in Settings".to_string())?;

    let result = match sidecar.install(&pkg_name, update).await {
        Ok(v) => v,
        Err(e) => {
            let msg = e.to_string();

            if msg.contains("already installed") {
                json!({ "isInstalled": true })
            } else {
                return Err(msg);
            }
        }
    };
    crate::suwayomi::invalidate_source_cache();

    let installed = result
        .get("isInstalled")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let target_source_id: Option<i64> = source_id
        .and_then(|id| id.parse::<i64>().ok())
        .or_else(|| {
            let conn = DbConn::get(pool).ok()?;
            let sources = SourceService::get_all_sources(&conn).ok()?;
            sources
                .iter()
                .find(|s| !is_cjs_link(&s.source_link))
                .or_else(|| sources.first())
                .map(|s| s.id)
        });

    let entry = match target_source_id {
        Some(sid) => {
            let store_url = {
                let conn = DbConn::get(pool).ok();
                conn.and_then(|conn| {
                    SourceService::get_all_sources(&conn)
                        .ok()
                        .and_then(|sources| {
                            sources
                                .into_iter()
                                .find(|s| s.id == sid)
                                .map(|s| s.source_link)
                        })
                })
            };
            match store_url {
                Some(url) => sidecar
                    .list_extensions(&url)
                    .await
                    .ok()
                    .and_then(|entries| entries.into_iter().find(|e| e.pkg_name == pkg_name)),
                None => None,
            }
        }
        None => None,
    };

    let display_name = entry
        .as_ref()
        .map(|e| e.name.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| pkg_name.clone());
    let resolved_source_name = source_name_for(pool, &pkg_name).await;

    if let (Ok(mut conn), Some(sid)) = (DbConn::get(pool), target_source_id) {
        let existing = SourceService::get_loaded_extensions(&conn, sid).unwrap_or_default();
        let new_id = format!("tachiyomi:{}", pkg_name);
        let item = crate::models::ExtensionListItem {
            name: display_name.clone(),
            id: new_id.clone(),
            source_id: Some(sid),
            version: entry
                .as_ref()
                .map(|e| e.version_name.clone())
                .unwrap_or_default(),
            description: String::new(),
            author: String::new(),
            cover: entry.as_ref().and_then(|e| e.icon_url.clone()),
            is_active: installed,
            is_loaded: installed,
            download_status: if installed { "completed" } else { "not_downloaded" }.to_string(),
            source_name: resolved_source_name.clone(),
            kind: "comic".to_string(),
            extension_type: "suwayomi".to_string(),
        };
        let mut merged: Vec<crate::models::ExtensionListItem> = existing
            .into_iter()
            .map(|e| crate::models::ExtensionListItem {
                name: e.extension_name.clone(),
                id: e.extension_id.clone().unwrap_or_default(),
                source_id: Some(sid),
                version: e.version.clone().unwrap_or_default(),
                description: e.extension_description.clone().unwrap_or_default(),
                author: String::new(),
                cover: None,
                is_active: e.is_active,
                is_loaded: e.download_status == "completed",
                download_status: e.download_status.clone(),
                source_name: String::new(),
                kind: "comic".to_string(),
                extension_type: "suwayomi".to_string(),
            })
            .collect();
        if let Some(pos) = merged.iter().position(|e| e.id == new_id) {
            merged[pos] = item;
        } else {
            merged.push(item);
        }

        if let Err(e) = SourceService::save_loaded_extensions(&mut conn, sid, &merged) {
            error!("Failed to persist installed extension {}: {}", extension_id, e);
        }
    }

    Ok(json!({
        "success": installed,
        "source_type": "suwayomi",
        "source_id": target_source_id,
        "source_name": resolved_source_name,
        "message": if installed {
            format!("{} installed via Suwayomi", display_name)
        } else {
            format!("{} installed", display_name)
        }
    }))
}

async fn source_name_for(pool: &DbPool, extension_id: &str) -> String {
    let conn = match DbConn::get(pool) {
        Ok(c) => c,
        Err(_) => return String::new(),
    };
    let raw = extension_id.trim_start_matches("tachiyomi:");
    if let Ok(sources) = SourceService::get_all_sources(&conn) {
        for source in &sources {
            let stored = match SourceService::get_loaded_extensions(&conn, source.id) {
                Ok(items) => items,
                Err(_) => continue,
            };
            if stored.iter().any(|e| {
                e.extension_id
                    .as_deref()
                    .map(|id| id.trim_start_matches("tachiyomi:") == raw)
                    .unwrap_or(false)
            }) {
                return source.source_name.clone();
            }
        }
    }
    String::new()
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_extension_download_status(
    pool: State<'_, DbPool>,
    bus: State<'_, Arc<ExtensionBus>>,
    worker_id: String,
) -> Result<Value, String> {
    let source_link = {
        let conn = DbConn::get(&pool).map_err(|e| {
            error!("Failed to get DB connection: {}", e);
            e.to_string()
        })?;

        SourceService::get_active_source(&conn)
            .map_err(|e| {
                error!("Failed to get active source: {}", e);
                e.to_string()
            })?
            .ok_or_else(|| {
                error!("No active source found");
                "No active source found".to_string()
            })?
            .source_link
    };

    let handler = ExtensionHandler::new(
        source_link,
        pool.inner().clone(),
        bus.inner().clone(),
    );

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
