use std::sync::Arc;

use serde_json::Value;

use crate::commands::chapter::sanitize_path;
use crate::db::DbPool;
use crate::extension::bus::ExtensionBus;
use crate::models::DownloadChapterInput;
use crate::services::DownloadService;

fn parse_input(payload: &Value) -> Result<DownloadChapterInput, String> {
    serde_json::from_value(payload.get("input").cloned().unwrap_or(Value::Null))
        .map_err(|e| e.to_string())
}

fn parse_chapter_number(stem: &str) -> Option<i64> {
    let mut last: Option<String> = None;
    let mut current = String::new();
    for c in stem.chars() {
        if c.is_ascii_digit() {
            current.push(c);
        } else if !current.is_empty() {
            last = Some(current.clone());
            current.clear();
        }
    }
    if !current.is_empty() {
        last = Some(current);
    }
    last.and_then(|n| n.parse::<i64>().ok())
}

fn scan_downloaded_dir(dir: &std::path::Path, comic_title: &str) -> Vec<Value> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !["cbz", "mp4", "txt"].contains(&ext.as_str()) {
            continue;
        }
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        out.push(serde_json::json!({
            "title": stem,
            "chapter_number": parse_chapter_number(&stem),
            "path": path.to_string_lossy(),
            "media_type": ext,
            "comic_title": comic_title,
        }));
    }
    out.sort_by(|a, b| {
        a.get("chapter_number")
            .and_then(|v| v.as_i64())
            .cmp(&b.get("chapter_number").and_then(|v| v.as_i64()))
            .then_with(|| {
                a.get("title")
                    .and_then(|v| v.as_str())
                    .cmp(&b.get("title").and_then(|v| v.as_str()))
            })
    });
    out
}

fn scan_all_downloads(account_id: i64) -> Vec<Value> {
    let root = DownloadService::get_download_dir(account_id);
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(&root) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let comic_title = entry.file_name().to_string_lossy().to_string();
            out.extend(scan_downloaded_dir(&path, &comic_title));
        }
    }
    out
}

pub(crate) async fn dispatch(
    operation: &str,
    payload: &Value,
    pool: &DbPool,
    bus: &Arc<ExtensionBus>,
) -> Result<Value, String> {
    match operation {
        "chapter.download" => {
            let input = parse_input(payload)?;
            crate::commands::chapter::download_chapter_with(pool, bus, input).await
        }
        "chapter.downloads" => {
            let comic_title = payload
                .get("comic_title")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            Ok(chapter_downloads_value(pool, comic_title))
        }
        "get_cached_chapter_images" => {
            let input = parse_input(payload)?;
            let chapter_title = match input.chapter_title.as_deref() {
                Some(title) => title.to_string(),
                None => format!("Chapter {}", input.chapter_number),
            };
            let cbz_path = DownloadService::get_chapter_path(pool.account_id(), &input.comic_title, &chapter_title);
            if cbz_path.exists() {
                return Ok(serde_json::json!({
                    "success": true,
                    "path": cbz_path.to_string_lossy(),
                    "title": chapter_title,
                    "comic_title": input.comic_title,
                    "chapter_number": input.chapter_number,
                    "cached": true,
                }));
            }
            Ok(serde_json::json!({
                "success": false,
                "cached": false,
                "message": "Chapter not cached locally",
            }))
        }
        "delete_chapter_download" => {
            let input = parse_input(payload)?;
            let chapter_title = match input.chapter_title.as_deref() {
                Some(title) => title.to_string(),
                None => format!("Chapter {}", input.chapter_number),
            };
            let safe_comic_title = sanitize_path(&input.comic_title);
            let safe_chapter_title = sanitize_path(&chapter_title);
            let found =
                DownloadService::find_downloaded_chapter(pool.account_id(), &safe_comic_title, &safe_chapter_title);
            if let Some(path) = &found {
                std::fs::remove_file(path)
                    .map_err(|e| format!("Failed to delete {}: {}", path.display(), e))?;
            }
            Ok(serde_json::json!({
                "success": true,
                "deleted": found.is_some(),
                "path": found.as_ref().map(|p| p.to_string_lossy().to_string()),
            }))
        }
        _ => Err(format!("Unknown chapters operation: {}", operation)),
    }
}

pub fn chapter_downloads_value(pool: &DbPool, comic_title: &str) -> Value {
    let chapters = if comic_title.trim().is_empty() {
        scan_all_downloads(pool.account_id())
    } else {
        let dir = DownloadService::get_comic_dir(pool.account_id(), &sanitize_path(comic_title));
        scan_downloaded_dir(&dir, comic_title)
    };
    serde_json::json!({
        "success": true,
        "comic_title": comic_title,
        "count": chapters.len(),
        "chapters": chapters,
    })
}