use std::sync::Arc;

use crate::commands::events::{req_i64, req_i64_opt, req_opt_str, req_str};
use crate::db::{DbConn, DbPool};
use crate::extension::bus::ExtensionBus;
use crate::services::ReadingHistoryService;
use serde_json::Value;

pub async fn dispatch(
    operation: &str,
    payload: &Value,
    pool: &DbPool,
    _bus: &Arc<ExtensionBus>,
) -> Result<Value, String> {
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;

    match operation {
        "reading_history" => reading_history_with(pool, payload),
        "get_reading_history_ext" => {
            let history = ReadingHistoryService::get_reading_history_ext(
                &conn,
                &req_str(payload, "extension_id"),
                &req_str(payload, "id"),
            )
            .map_err(|e| e.to_string())?;
            serde_json::to_value(history).map_err(|e| e.to_string())
        }
        "get_last_read_ext" => {
            let entry = ReadingHistoryService::get_last_read_ext(
                &conn,
                &req_str(payload, "extension_id"),
                &req_str(payload, "id"),
            )
            .map_err(|e| e.to_string())?;
            serde_json::to_value(entry).map_err(|e| e.to_string())
        }
        "get_chapter_history_ext" => {
            let entry = ReadingHistoryService::get_chapter_history_ext(
                &conn,
                &req_str(payload, "extension_id"),
                &req_str(payload, "id"),
                &req_str(payload, "chapter_slug"),
            )
            .map_err(|e| e.to_string())?;
            serde_json::to_value(entry).map_err(|e| e.to_string())
        }
        "delete_chapter_history_ext" => {
            ReadingHistoryService::delete_chapter_history_ext(
                &conn,
                &req_str(payload, "extension_id"),
                &req_str(payload, "id"),
                &req_str(payload, "chapter_slug"),
            )
            .map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "delete_all_reading_history" => {
            ReadingHistoryService::clear_reading_history(&conn).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "get_reading_history" => {
            let history =
                ReadingHistoryService::get_reading_history(&conn).map_err(|e| e.to_string())?;
            serde_json::to_value(history).map_err(|e| e.to_string())
        }
        "save_reading_history_event" => {
            ReadingHistoryService::save_reading_history_ext(
                &conn,
                &req_str(payload, "extension_id"),
                &req_str(payload, "id"),
                req_i64(payload, "chapter_number"),
                &req_str(payload, "chapter_slug"),
                req_opt_str(payload, "title").as_deref(),
                req_i64(payload, "page_number"),
                req_opt_str(payload, "cover").as_deref(),
                req_i64_opt(payload, "read_duration_seconds"),
            )
            .map_err(|e| e.to_string())?;

            let event_payload = serde_json::json!({
                "extension_id": req_str(payload, "extension_id"),
                "id": req_str(payload, "id"),
                "chapter_number": req_i64(payload, "chapter_number"),
                "chapter_slug": req_str(payload, "chapter_slug"),
                "title": req_opt_str(payload, "title"),
                "page_number": req_i64(payload, "page_number"),
                "cover": req_opt_str(payload, "cover"),
                "read_duration_seconds": req_i64_opt(payload, "read_duration_seconds"),
            });
            let event = serde_json::json!({
                "jsonrpc": "2.0",
                "method": "reading_history",
                "params": event_payload
            });
            crate::context::push_app_event(event);
            Ok(serde_json::json!({ "success": true }))
        }
        "get_reading_history_event" => {
            let extension_id = req_str(payload, "extension_id");
            let id = req_str(payload, "id");
            let history = ReadingHistoryService::get_reading_history_ext(&conn, &extension_id, &id)
                .map_err(|e| e.to_string())?;

            let event_payload = serde_json::json!({
                "extension_id": extension_id,
                "id": id,
                "history": history,
            });
            let event = serde_json::json!({
                "jsonrpc": "2.0",
                "method": "reading_history",
                "params": event_payload
            });
            crate::context::push_app_event(event);
            serde_json::to_value(history).map_err(|e| e.to_string())
        }
        "get_statistics" => get_statistics(&conn),
        _ => Err(format!("Unknown history operation: {}", operation)),
    }
}

fn get_statistics(conn: &DbConn) -> Result<Value, String> {
    let mut stmt = conn
        .conn()
        .prepare("SELECT extension_id, ext_id, history FROM reading_history_ext")
        .map_err(|e| e.to_string())?;
    let rows: Vec<(String, String, String)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();

    let mut total_chapters = 0i64;
    let mut total_read_seconds: i64 = 0;
    let mut days: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
    let mut per_comic: std::collections::HashMap<(String, String), (i64, Option<String>)> =
        std::collections::HashMap::new();
    let mut recent: Vec<(String, Value)> = Vec::new();

    for (extension_id, ext_id, history_json) in rows {
        let history: std::collections::HashMap<String, Value> =
            match serde_json::from_str(&history_json) {
                Ok(v) => v,
                Err(_) => continue,
            };
        for (_slug, entry) in history {
            let read_at = match entry.get("read_at").and_then(|v| v.as_str()) {
                Some(s) => s.to_string(),
                None => continue,
            };
            total_chapters += 1;
            total_read_seconds += entry
                .get("read_duration_seconds")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            if let Some(day) = read_at.get(..10) {
                *days.entry(day.to_string()).or_insert(0) += 1;
            }
            let key = (extension_id.clone(), ext_id.clone());
            let slot = per_comic.entry(key).or_insert((0, None));
            slot.0 += 1;
            if slot
                .1
                .as_deref()
                .map(|prev| read_at.as_str() > prev)
                .unwrap_or(true)
            {
                slot.1 = Some(read_at.clone());
            }
            recent.push((
                read_at.clone(),
                serde_json::json!({
                    "extension_id": extension_id,
                    "ext_id": ext_id,
                    "chapter_number": entry.get("chapter_number").and_then(|v| v.as_i64()).unwrap_or(0),
                    "chapter_slug": entry.get("chapter_slug").and_then(|v| v.as_str()).unwrap_or(""),
                    "read_at": read_at,
                }),
            ));
        }
    }

    let total_comics: i64 = conn
        .conn()
        .query_row("SELECT COUNT(*) FROM comics", [], |row| row.get(0))
        .map_err(|e| e.to_string())?;

    let total_library_chapters: i64 = conn
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM comics WHERE latest_chapter IS NOT NULL AND latest_chapter > 0",
            [],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;

    let total_downloads: i64 = crate::context::current_account()
        .map(crate::services::DownloadService::get_download_dir)
        .filter(|dir| dir.exists())
        .map(|dir| count_download_files(&dir))
        .unwrap_or(0);

    let total_tracked: i64 = conn
        .conn()
        .query_row("SELECT COUNT(*) FROM tracked_manga", [], |row| row.get(0))
        .map_err(|e| e.to_string())?;

    let mut titles: std::collections::HashMap<(String, String), (String, Option<String>)> =
        std::collections::HashMap::new();
    {
        let mut stmt = conn
            .conn()
            .prepare("SELECT extension_id, ext_id, title, cover FROM comics")
            .map_err(|e| e.to_string())?;
        let rows: Vec<(String, String, Option<String>, Option<String>)> = stmt
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect();
        for (extension_id, ext_id, title, cover) in rows {
            titles.insert((extension_id, ext_id), (title.unwrap_or_default(), cover));
        }
    }

    let mut top_comics: Vec<Value> = per_comic
        .iter()
        .map(|((extension_id, ext_id), (chapters, last_read))| {
            let (title, cover) = titles
                .get(&(extension_id.clone(), ext_id.clone()))
                .cloned()
                .unwrap_or((String::new(), None));
            serde_json::json!({
                "extension_id": extension_id,
                "ext_id": ext_id,
                "title": title,
                "cover": cover,
                "chapters": chapters,
                "last_read": last_read,
            })
        })
        .collect();
    top_comics.sort_by(|a, b| {
        b.get("chapters")
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
            .cmp(&a.get("chapters").and_then(|v| v.as_i64()).unwrap_or(0))
    });
    top_comics.truncate(10);

    let mut days: Vec<(String, i64)> = days.into_iter().collect();
    days.sort();
    days.reverse();
    days.truncate(90);
    days.reverse();
    let days: Vec<Value> = days
        .into_iter()
        .map(|(date, chapters)| serde_json::json!({ "date": date, "chapters": chapters }))
        .collect();

    recent.sort_by(|a, b| b.0.cmp(&a.0));
    recent.truncate(20);
    let recent: Vec<Value> = recent.into_iter().map(|(_, entry)| entry).collect();

    Ok(serde_json::json!({
        "total_chapters_read": total_chapters,
        "unique_comics": per_comic.len(),
        "total_comics": total_comics,
        "total_library_chapters": total_library_chapters,
        "total_downloads": total_downloads,
        "total_tracked": total_tracked,
        "total_read_seconds": total_read_seconds,
        "days": days,
        "top_comics": top_comics,
        "recent": recent,
    }))
}

fn count_download_files(dir: &std::path::Path) -> i64 {
    let mut count = 0i64;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return count;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            count += count_download_files(&path);
        } else if let Some(ext) = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
        {
            if ["cbz", "mp4", "txt"].contains(&ext.as_str()) {
                count += 1;
            }
        }
    }
    count
}

pub fn reading_history_with(pool: &DbPool, payload: &Value) -> Result<Value, String> {
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
    let work_id = {
        let id = req_str(payload, "id");
        if !id.is_empty() {
            id
        } else {
            req_str(payload, "ext_id")
        }
    };
    match req_str(payload, "method").to_lowercase().as_str() {
        "post" => {
            ReadingHistoryService::save_reading_history_ext(
                &conn,
                &req_str(payload, "extension_id"),
                &work_id,
                req_i64(payload, "chapter_number"),
                &req_str(payload, "chapter_slug"),
                req_opt_str(payload, "title").as_deref(),
                req_i64(payload, "page_number"),
                req_opt_str(payload, "cover").as_deref(),
                req_i64_opt(payload, "read_duration_seconds"),
            )
            .map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "delete" => {
            ReadingHistoryService::delete_reading_history(
                &conn,
                &req_str(payload, "extension_id"),
                &work_id,
            )
            .map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        other => Err(format!(
            "Unknown reading_history method: {} (expected post or delete)",
            other
        )),
    }
}
