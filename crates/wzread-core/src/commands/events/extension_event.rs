use std::sync::Arc;

use serde_json::Value;

use crate::commands::events::req_str;
use crate::commands::extension::{download_extension_with, get_chapter_data_with};
use crate::db::{DbConn, DbPool};
use crate::extension::bus::ExtensionBus;
use crate::extension::ExtensionHandler;
use crate::services::SourceService;

pub(crate) fn handler_for(
    pool: &DbPool,
    bus: &Arc<ExtensionBus>,
) -> Result<ExtensionHandler, String> {
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
    let source = SourceService::get_active_source(&conn)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "No active source found".to_string())?;
    Ok(ExtensionHandler::new(
        source.source_link,
        pool.clone(),
        bus.clone(),
    ))
}

fn is_external_extension_id(extension_id: &str) -> bool {
    let lower = extension_id.trim().to_ascii_lowercase();
    lower.starts_with("tachiyomi:")
        || lower.starts_with("aidoku:")
        || lower.starts_with("paperback:")
        || lower.starts_with("lnreader:")
        || lower.starts_with("eu.kanade.tachiyomi.extension.")
}

pub(crate) fn handler_for_extension(
    pool: &DbPool,
    bus: &Arc<ExtensionBus>,
    extension_id: &str,
) -> Result<ExtensionHandler, String> {
    if is_external_extension_id(extension_id) {
        return Ok(ExtensionHandler::new(
            String::new(),
            pool.clone(),
            bus.clone(),
        ));
    }
    handler_for(pool, bus)
}

pub async fn dispatch(
    operation: &str,
    payload: &Value,
    pool: &DbPool,
    bus: &Arc<ExtensionBus>,
) -> Result<Value, String> {
    match operation {
        "get_page_bytes" => get_page_bytes(pool, payload).await,
        "get_pagination_extensions" => {
            let handler = handler_for_extension(pool, bus, &req_str(payload, "extension_id"))?;
            handler
                .get_pagination_extension(
                    &req_str(payload, "extension_id"),
                    payload.get("page").and_then(|v| v.as_i64()).unwrap_or(1),
                )
                .await
                .map_err(|e| e.to_string())
        }
        "get_episode_streams" => {
            let extension_id = req_str(payload, "extension_id");
            let id = req_str(payload, "id");
            let chapter = req_str(payload, "chapter");
            if extension_id.trim() == "local-library" || id.starts_with("lib://") {
                return crate::commands::library::library_scan::local_episode_streams(
                    pool, &id, &chapter,
                )
                .await;
            }
            let handler = handler_for_extension(pool, bus, &extension_id)?;
            let result = handler
                .get_episode_streams(&extension_id, &id, &chapter)
                .await
                .map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(result).map_err(|e| e.to_string())?)
        }
        "get_novel_chapter" => {
            let extension_id = req_str(payload, "extension_id");
            let id = req_str(payload, "id");
            let chapter = req_str(payload, "chapter");
            if extension_id.trim() == "local-library" || id.starts_with("lib://") {
                return crate::commands::library::library_scan::local_novel_chapter(
                    pool, &id, &chapter,
                )
                .await;
            }
            let handler = handler_for_extension(pool, bus, &extension_id)?;
            let result = handler
                .get_novel_chapter(&extension_id, &id, &chapter)
                .await
                .map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(result).map_err(|e| e.to_string())?)
        }
        "get_chapter_data" => {
            get_chapter_data_with(
                pool,
                bus,
                req_str(payload, "extension_id"),
                req_str(payload, "id"),
                req_str(payload, "chapter"),
                payload.get("page").and_then(|v| v.as_i64()),
                payload.get("per_page").and_then(|v| v.as_i64()),
            )
            .await
        }
        "download_extension" => {
            let extension_id = req_str(payload, "extension_id");
            let source_id = payload
                .get("source_id")
                .and_then(|v| v.as_i64())
                .or_else(|| {
                    payload
                        .get("source_id")
                        .and_then(|v| v.as_str())
                        .and_then(|s| s.parse::<i64>().ok())
                });
            let source_name = payload
                .get("source_name")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            download_extension_with(
                pool,
                bus,
                extension_id,
                source_id.map(|id| id.to_string()),
                source_name,
            )
            .await
        }
        _ => Err(format!("Unknown extension operation: {}", operation)),
    }
}

pub async fn purge_extension_cache(pool: &DbPool) -> Result<Vec<String>, String> {
    let registered: Vec<String> = {
        let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
        let mut stmt = conn
            .conn()
            .prepare("SELECT extension_id FROM loaded_extension WHERE extension_id IS NOT NULL")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        rows.filter_map(|row| row.ok()).collect()
    };

    let mut known = std::collections::HashSet::new();
    for id in registered {
        let trimmed = id.trim();
        known.insert(crate::extension::loader::sanitize_dir_name(trimmed));
        for prefix in ["tachiyomi:", "mihon:"] {
            if let Some(bare) = trimmed.strip_prefix(prefix) {
                known.insert(crate::extension::loader::sanitize_dir_name(bare));
            }
        }
    }

    let Some(dir) = crate::paths::extensions_dir() else {
        return Ok(Vec::new());
    };
    if !dir.exists() {
        return Ok(Vec::new());
    }

    let entries = std::fs::read_dir(&dir).map_err(|e| e.to_string())?;
    let mut removed = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if known.contains(&name) {
            continue;
        }
        match std::fs::remove_dir_all(&path) {
            Ok(()) => removed.push(name),
            Err(e) => {
                tracing::warn!("Failed to remove cached extension {}: {}", name, e);
            }
        }
    }
    removed.sort();
    Ok(removed)
}

pub async fn browse_with(
    pool: &DbPool,
    bus: &Arc<ExtensionBus>,
    extension_id: String,
    query_type: String,
    query: String,
    page: i64,
) -> Result<Value, String> {
    let handler = handler_for_extension(pool, bus, &extension_id)?;
    let result = match query_type.as_str() {
        "popular" => handler
            .get_popular_extension(&extension_id, page)
            .await
            .map_err(|e| e.to_string()),
        "latest" => handler
            .get_latest_extension(&extension_id, page)
            .await
            .map_err(|e| e.to_string()),
        "search" => handler
            .search_extension(&extension_id, query)
            .await
            .map_err(|e| e.to_string()),
        "filtered" => handler
            .get_filtered_extension(&extension_id, &query, page)
            .await
            .map_err(|e| e.to_string()),
        _ => Err(format!("Unknown query_type: {}", query_type)),
    };

    match result {
        Ok(v) => {
            let err = v
                .get("error")
                .and_then(|e| e.as_str())
                .map(|s| s.to_string());
            if let Some(ref err) = err {
                tracing::error!("Browse for extension {} failed: {}", extension_id, err);
            }
            let data = v.get("data").cloned().unwrap_or_else(|| v.clone());
            let per_page = v
                .get("per_page")
                .and_then(|p| p.as_i64())
                .unwrap_or_else(|| data.as_array().map(|a| a.len() as i64).unwrap_or(0));
            let has_more = v.get("has_more").and_then(|h| h.as_bool()).unwrap_or(false);
            Ok(serde_json::json!({
                "success": err.is_none(),
                "data": data,
                "total": v.get("total").and_then(|t| t.as_i64()).unwrap_or(0),
                "has_more": has_more,
                "per_page": per_page,
                "error": err,
                "extension_id": extension_id,
                "page": page,
            }))
        }
        Err(e) => {
            tracing::error!("Browse for extension {} failed: {}", extension_id, e);
            Ok(serde_json::json!({
                "success": false,
                "data": serde_json::json!([]),
                "total": 0,
                "has_more": false,
                "per_page": 0,
                "error": e.to_string(),
                "extension_id": extension_id,
                "page": page,
            }))
        }
    }
}

const PAGE_BYTES_MAX: usize = 20 * 1024 * 1024;
const PAGE_BYTES_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);
const PAGE_BYTES_REDIRECTS: usize = 5;

fn page_bytes_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() < 12 {
        return None;
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some("image/jpeg");
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        return Some("image/png");
    }
    if bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if &bytes[4..8] == b"ftyp" {
        let brand = &bytes[8..12];
        if brand == b"avif" || brand == b"avis" || brand == b"mif1" {
            return Some("image/avif");
        }
    }
    None
}

async fn get_page_bytes(pool: &DbPool, payload: &Value) -> Result<Value, String> {
    let url = req_str(payload, "url");
    let parsed = url::Url::parse(&url).map_err(|e| format!("Invalid page URL: {}", e))?;
    let host = parsed.host_str().unwrap_or_default();
    let port = parsed.port_or_known_default().unwrap_or(0);
    let is_image_proxy = host == "127.0.0.1"
        || host == "localhost"
        || host == "[::1]"
        || host == "::1";
    let is_image_proxy = is_image_proxy
        && crate::suwayomi::config::IMAGE_PROXY_PORTS.contains(&(port as u16));
    if !is_image_proxy {
        wzsource::net::validate_public_url(&url)
            .await
            .map_err(|e| e.to_string())?;
        if parsed.scheme() != "https" {
            return Err("Only https page URLs are allowed".to_string());
        }
    }

    let mut current = parsed.clone();
    let mut hops = 0usize;
    loop {
        hops += 1;
        if hops > PAGE_BYTES_REDIRECTS {
            return Err("Too many redirects".to_string());
        }
        let client = crate::http_client::get_client(pool);
        let response = client
            .get(current.clone())
            .timeout(PAGE_BYTES_TIMEOUT)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let status = response.status();
        if status.is_redirection() {
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
                .ok_or_else(|| "Redirect without location".to_string())?;
            let next = current
                .join(&location)
                .map_err(|e| format!("Invalid redirect: {}", e))?;
            if next.scheme() != "https" {
                return Err("Redirects to non-https URLs are not allowed".to_string());
            }
            wzsource::net::validate_public_url(next.as_str())
                .await
                .map_err(|e| e.to_string())?;
            current = next;
            continue;
        }
        if !status.is_success() {
            return Err(format!("Page fetch failed with status {}", status));
        }

        let total = response.content_length().unwrap_or(0);
        if total as usize > PAGE_BYTES_MAX {
            return Err("Page image exceeds the 20 MB limit".to_string());
        }
        let mut bytes: Vec<u8> = Vec::with_capacity(total.min(PAGE_BYTES_MAX as u64) as usize);
        let mut stream = response;
        while let Some(chunk) = stream.chunk().await.map_err(|e| e.to_string())? {
            if bytes.len() + chunk.len() > PAGE_BYTES_MAX {
                return Err("Page image exceeds the 20 MB limit".to_string());
            }
            bytes.extend_from_slice(&chunk);
        }
        let Some(mime) = page_bytes_mime(&bytes) else {
            return Err("Unsupported page image format".to_string());
        };
        return Ok(serde_json::json!({
            "success": true,
            "mime": mime,
            "data": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes),
        }));
    }
}
