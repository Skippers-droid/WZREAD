use std::sync::Arc;

use crate::commands::comic::build_comic_data;
use crate::commands::events::req_str;
use crate::db::{DbConn, DbPool};
use crate::extension::bus::ExtensionBus;
use crate::models::{ReorderTagsInput, SaveComicInput, SaveTagInput};
use crate::services::ComicService;
use serde_json::Value;

const MANGA_INFO_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(300);
type MangaInfoCacheKey = (i64, String, String);
static MANGA_INFO_CACHE: once_cell::sync::Lazy<
    std::sync::Mutex<std::collections::HashMap<MangaInfoCacheKey, (std::time::Instant, Value)>>,
> = once_cell::sync::Lazy::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

fn manga_info_cache_key(pool: &DbPool, extension_id: &str, id: &str) -> MangaInfoCacheKey {
    (pool.account_id(), extension_id.to_string(), id.to_string())
}

fn cached_manga_info(pool: &DbPool, extension_id: &str, id: &str) -> Option<Value> {
    let key = manga_info_cache_key(pool, extension_id, id);
    let mut guard = MANGA_INFO_CACHE.lock().ok()?;
    let entry = guard.get(&key)?.clone();
    if entry.0.elapsed() >= MANGA_INFO_CACHE_TTL {
        guard.remove(&key);
        return None;
    }
    Some(entry.1)
}

fn store_manga_info(pool: &DbPool, extension_id: &str, id: &str, value: &Value) {
    if value.get("error").is_some() {
        return;
    }
    if let Ok(mut guard) = MANGA_INFO_CACHE.lock() {
        guard.insert(
            manga_info_cache_key(pool, extension_id, id),
            (std::time::Instant::now(), value.clone()),
        );
    }
}

pub fn invalidate_manga_info_cache() {
    if let Ok(mut guard) = MANGA_INFO_CACHE.lock() {
        guard.clear();
    }
}

fn chapter_number(value: &Value) -> f64 {
    value
        .get("number")
        .and_then(|number| {
            number
                .as_f64()
                .or_else(|| number.as_str().and_then(|value| value.parse().ok()))
        })
        .unwrap_or(0.0)
}

fn chapter_date(value: &Value) -> String {
    value
        .get("date")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn paginate_manga_chapters(manga: &mut Value, payload: &Value) {
    let Some(per_page) = payload
        .get("chapter_per_page")
        .and_then(Value::as_i64)
        .filter(|value| *value > 0)
    else {
        return;
    };
    let page = payload
        .get("chapter_page")
        .and_then(Value::as_i64)
        .unwrap_or(1)
        .max(1);
    let per_page = per_page.clamp(1, 200);
    let descending = payload
        .get("chapter_sort")
        .and_then(Value::as_str)
        .map(|value| {
            value.eq_ignore_ascii_case("desc") || value.eq_ignore_ascii_case("newest")
        })
        .unwrap_or(true);
    let Some(object) = manga.as_object_mut() else {
        return;
    };
    let mut chapters = object
        .get("chapters")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let total = chapters.len();
    chapters.sort_by(|a, b| {
        let order = chapter_date(a)
            .cmp(&chapter_date(b))
            .then_with(|| {
                chapter_number(a)
                    .partial_cmp(&chapter_number(b))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        if descending { order.reverse() } else { order }
    });
    let first_chapter = chapters
        .iter()
        .filter(|chapter| chapter.get("is_locked").and_then(Value::as_bool) != Some(true))
        .min_by(|a, b| {
            chapter_number(a)
                .partial_cmp(&chapter_number(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .cloned();
    let latest_chapter = chapters
        .iter()
        .max_by(|a, b| {
            chapter_number(a)
                .partial_cmp(&chapter_number(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .cloned();
    let start = ((page - 1) as usize).saturating_mul(per_page as usize);
    let end = start.saturating_add(per_page as usize).min(total);
    let page_chapters = if start <= total {
        chapters[start..end].to_vec()
    } else {
        Vec::new()
    };
    object.insert("chapters".to_string(), Value::Array(page_chapters));
    object.insert("chapter_total".to_string(), Value::from(total as u64));
    object.insert("chapter_page".to_string(), Value::from(page));
    object.insert("chapter_per_page".to_string(), Value::from(per_page));
    object.insert("has_more_chapters".to_string(), Value::Bool(end < total));
    if let Some(first) = first_chapter {
        object.insert("first_chapter".to_string(), first);
    }
    if let Some(latest) = latest_chapter {
        object.insert(
            "latest_chapter".to_string(),
            Value::from(chapter_number(&latest)),
        );
        object.insert(
            "latest_chapter_date".to_string(),
            Value::String(chapter_date(&latest)),
        );
    }
}

fn attach_source(mut item: Value, ext_id: &str) -> Value {
    if let Some(obj) = item.as_object_mut() {
        obj.insert(
            "extension_id".to_string(),
            Value::String(ext_id.to_string()),
        );

        let has_ext_id = obj
            .get("ext_id")
            .and_then(|v| v.as_str())
            .map(|s| !s.is_empty())
            .unwrap_or(false);
        if !has_ext_id {
            let mut fallback = Value::Null;
            if let Some(slug) = obj.get("slug").and_then(|v| v.as_str()) {
                if !slug.is_empty() {
                    fallback = Value::String(slug.to_string());
                }
            }
            if fallback.is_null() {
                if let Some(id) = obj.get("id").and_then(|v| v.as_str()) {
                    if !id.is_empty() {
                        fallback = Value::String(id.to_string());
                    }
                }
            }
            obj.insert("ext_id".to_string(), fallback);
        }
    }
    item
}

static LIBRARY_SCAN_AT: once_cell::sync::Lazy<
    std::sync::Mutex<std::collections::HashMap<i64, std::time::Instant>>,
> = once_cell::sync::Lazy::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

pub fn library_payload(pool: &DbPool) -> Result<Value, String> {
    let (comics, tags) = {
        let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
        scan_local_library_once(pool, &conn);
        let comics = ComicService::get_all_comics(&conn).map_err(|e| e.to_string())?;
        let tags = ComicService::get_all_tags(&conn).map_err(|e| e.to_string())?;
        (comics, tags)
    };
    let all_tag_names: Vec<String> = tags.iter().map(|t| t.name.clone()).collect();
    let tag_map: std::collections::HashMap<i64, String> =
        tags.into_iter().map(|t| (t.id, t.name)).collect();
    let mut grouped: std::collections::HashMap<String, Vec<Value>> =
        std::collections::HashMap::new();
    for comic in &comics {
        if comic.extension_id.trim().is_empty() {
            continue;
        }
        let tag_name = comic
            .tag_id
            .and_then(|id| tag_map.get(&id).cloned())
            .unwrap_or_else(|| "Untagged".to_string());
        grouped
            .entry(tag_name)
            .or_default()
            .push(build_comic_data(comic));
    }
    let mut tab_names: Vec<String> = all_tag_names;
    for name in grouped.keys() {
        if !tab_names.contains(name) && !grouped[name].is_empty() {
            tab_names.push(name.clone());
        }
    }
    let mut formatted: Vec<Value> = tab_names
        .clone()
        .into_iter()
        .filter(|tag_name| !grouped.get(tag_name).map_or(true, |v| v.is_empty()))
        .map(|tag_name| {
            let tag_comics = grouped[&tag_name].clone();
            serde_json::json!({ tag_name: tag_comics })
        })
        .collect();
    formatted.insert(0, serde_json::json!({ "tags": tab_names }));
    Ok(Value::Array(formatted))
}

fn scan_local_library_once(pool: &DbPool, conn: &DbConn) {
    let account_id = pool.account_id();
    if let Ok(mut guard) = LIBRARY_SCAN_AT.lock() {
        if guard
            .get(&account_id)
            .is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(5))
        {
            return;
        }
        guard.insert(account_id, std::time::Instant::now());
    }
    if let Ok(root) = crate::db::pool::account_dir(account_id) {
        let scanned = crate::commands::library_scan::scan_library_at(&root, conn);
        if scanned > 0 {
            tracing::info!("Local library scan ingested {} items", scanned);
        }
    }
}

pub async fn dispatch(
    operation: &str,
    payload: &Value,
    pool: &DbPool,
    bus: &Arc<ExtensionBus>,
) -> Result<Value, String> {
    match operation {
        "get_all_comics" => {
            let (comics, tags) = {
                let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
                scan_local_library_once(pool, &conn);
                let comics = ComicService::get_all_comics(&conn).map_err(|e| e.to_string())?;
                let tags = ComicService::get_all_tags(&conn).map_err(|e| e.to_string())?;
                (comics, tags)
            };

            let all_tag_names: Vec<String> = tags.iter().map(|t| t.name.clone()).collect();
            let tag_map: std::collections::HashMap<i64, String> =
                tags.into_iter().map(|t| (t.id, t.name)).collect();

            let mut grouped: std::collections::HashMap<String, Vec<Value>> =
                std::collections::HashMap::new();
            for comic in &comics {
                let tag_name = comic
                    .tag_id
                    .and_then(|id| tag_map.get(&id).cloned())
                    .unwrap_or_else(|| "Untagged".to_string());
                grouped
                    .entry(tag_name)
                    .or_default()
                    .push(build_comic_data(comic));
            }

            let mut sorted_tags: Vec<String> = all_tag_names.clone();
            for name in grouped.keys() {
                if !sorted_tags.contains(name) {
                    sorted_tags.push(name.clone());
                }
            }

            let mut formatted: Vec<Value> = sorted_tags
                .into_iter()
                .filter(|tag_name| !grouped.get(tag_name).map_or(true, |v| v.is_empty()))
                .map(|tag_name| {
                    let tag_comics = grouped[&tag_name].clone();
                    serde_json::json!({ tag_name: tag_comics })
                })
                .collect();

            let mut tab_names: Vec<String> = all_tag_names;
            for name in grouped.keys() {
                if !tab_names.contains(name) && !grouped[name].is_empty() {
                    tab_names.push(name.clone());
                }
            }

            let mut latest_from_ext: Vec<Value> = Vec::new();
            let mut trending_from_ext: Vec<Value> = Vec::new();
            let mut ext_error: Option<String> = None;

            let handler = crate::commands::events::extension_event::handler_for(pool, bus)?;
            match handler.get_latest_all(1, None).await {
                Ok(latest_obj) => {
                    if let Some(obj) = latest_obj.as_object() {
                        for (ext_id, ext_result) in obj {
                            if let Some(data) = ext_result.get("data").and_then(|v| v.as_array()) {
                                for item in data {
                                    if let Some(comics_arr) =
                                        item.get("data").and_then(|v| v.as_array())
                                    {
                                        for c in comics_arr {
                                            latest_from_ext.push(attach_source(c.clone(), ext_id));
                                        }
                                    } else {
                                        latest_from_ext.push(attach_source(item.clone(), ext_id));
                                    }
                                }
                            }
                        }
                    }
                }
                Err(e) => ext_error = Some(e.to_string()),
            }

            match handler.get_popular_all(None).await {
                Ok(popular_obj) => {
                    if let Some(obj) = popular_obj.as_object() {
                        for (ext_id, ext_result) in obj {
                            if let Some(data) = ext_result.get("data").and_then(|v| v.as_array()) {
                                for item in data {
                                    if let Some(comics_arr) =
                                        item.get("data").and_then(|v| v.as_array())
                                    {
                                        for c in comics_arr {
                                            trending_from_ext
                                                .push(attach_source(c.clone(), ext_id));
                                        }
                                    } else {
                                        trending_from_ext.push(attach_source(item.clone(), ext_id));
                                    }
                                }
                            }
                        }
                    }
                }
                Err(e) => {
                    if ext_error.is_none() {
                        ext_error = Some(e.to_string());
                    }
                }
            }

            if !latest_from_ext.is_empty() {
                formatted.push(serde_json::json!({ "Latest": latest_from_ext }));
            }

            if !trending_from_ext.is_empty() {
                formatted.push(serde_json::json!({ "Trending": trending_from_ext }));
            }

            if latest_from_ext.is_empty() && trending_from_ext.is_empty() {
                if let Some(err) = &ext_error {
                    formatted.push(serde_json::json!({
                        "error": format!("No compatible comic extension found. Please install one. {}", err)
                    }));
                } else {
                    formatted.push(serde_json::json!({
                        "error": "No compatible comic extension found. Please install one."
                    }));
                }
            }

            formatted.insert(0, serde_json::json!({ "tags": tab_names }));
            Ok(Value::Array(formatted))
        }
        "updates.latest" => latest_updates_value(pool).await,
        "get_library_comics" => library_payload(pool),
        "save_comic" => {
            let input: SaveComicInput =
                serde_json::from_value(payload.get("input").cloned().unwrap_or(Value::Null))
                    .map_err(|e| e.to_string())?;
            let (comic, tag_name) = {
                let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
                let comic = ComicService::save_comic(&conn, input).map_err(|e| e.to_string())?;
                let tag_name = if let Some(tag_id) = comic.tag_id {
                    ComicService::get_all_tags(&conn)
                        .ok()
                        .and_then(|tags| {
                            tags.iter().find(|t| t.id == tag_id).map(|t| t.name.clone())
                        })
                        .unwrap_or_else(|| "Comic".to_string())
                } else {
                    "Comic".to_string()
                };
                (comic, tag_name)
            };
            let event = serde_json::json!({
                "jsonrpc": "2.0",
                "method": "save_comic",
                "params": { tag_name: build_comic_data(&comic) }
            });
            crate::context::push_app_event(event);
            Ok(Value::Null)
        }
        "get_comic_details" => {
            let extension_id = req_str(payload, "extension_id");
            let id = req_str(payload, "id");
            let include_manga = payload
                .get("include_manga")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);

            if extension_id == "local-library" || id.starts_with("lib://") {
                let comic = {
                    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
                    ComicService::get_comic(&conn, &extension_id, &id)
                        .map_err(|e| e.to_string())?
                        .ok_or_else(|| {
                            format!("Local library item not found: {} (run a library scan)", id)
                        })?
                };
                let mut manga = if include_manga {
                    Some(
                        crate::commands::library::library_scan::local_manga_info(pool, &comic)
                            .await?,
                    )
                } else {
                    None
                };
                if let Some(manga) = manga.as_mut() {
                    paginate_manga_chapters(manga, payload);
                }
                return Ok(serde_json::json!({ "comic": comic, "manga": manga }));
            }

            if crate::extension::provider::is_compat(&extension_id) {
                let mut manga = if include_manga {
                    match crate::extension::provider::manga_info(&extension_id, &id).await {
                        Ok(v) => Some(v),
                        Err(e) => Some(serde_json::json!({ "error": e.to_string() })),
                    }
                } else {
                    None
                };
                if let Some(manga) = manga.as_mut() {
                    paginate_manga_chapters(manga, payload);
                }
                return Ok(serde_json::json!({ "comic": null, "manga": manga }));
            }

            if extension_id == "mangabaka" {
                let comic = {
                    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
                    ComicService::get_comic(&conn, &extension_id, &id).map_err(|e| e.to_string())?
                };
                let mut manga = if include_manga {
                    match crate::sync::tracker::api::mangabaka_manga_info(&id).await {
                        Ok(v) => Some(v),
                        Err(e) => Some(serde_json::json!({ "error": e.to_string() })),
                    }
                } else {
                    None
                };
                if let Some(manga) = manga.as_mut() {
                    paginate_manga_chapters(manga, payload);
                }
                return Ok(serde_json::json!({ "comic": comic, "manga": manga }));
            }

            let comic = {
                let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
                ComicService::get_comic(&conn, &extension_id, &id).map_err(|e| e.to_string())?
            };
            let mut manga = if include_manga {
                if let Some(cached) = cached_manga_info(pool, &extension_id, &id) {
                    Some(cached)
                } else {
                    let handler = crate::commands::events::extension_event::handler_for_extension(
                        pool,
                        bus,
                        &extension_id,
                    )?;
                    let value = handler
                        .manga_info(&extension_id, &id)
                        .await
                        .map_err(|e| e.to_string())?;
                    store_manga_info(pool, &extension_id, &id, &value);
                    Some(value)
                }
            } else {
                None
            };
            if let Some(manga) = manga.as_mut() {
                paginate_manga_chapters(manga, payload);
            }
            Ok(serde_json::json!({ "comic": comic, "manga": manga }))
        }
        "delete_comic" => {
            let comic_id = payload
                .get("id")
                .and_then(|v| v.as_i64())
                .or_else(|| payload.get("comic_id").and_then(|v| v.as_i64()))
                .unwrap_or(0);
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            ComicService::delete_comic(&conn, comic_id).map_err(|e| e.to_string())?;
            crate::context::push_app_event(serde_json::json!({
                "jsonrpc": "2.0",
                "method": "library.updated",
                "params": { "reason": "delete", "comic_id": comic_id }
            }));
            Ok(Value::Null)
        }
        "save_tag" => {
            let input: SaveTagInput =
                serde_json::from_value(payload.get("input").cloned().unwrap_or(Value::Null))
                    .map_err(|e| e.to_string())?;
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            let tag = ComicService::save_tag(&conn, input).map_err(|e| e.to_string())?;
            serde_json::to_value(tag).map_err(|e| e.to_string())
        }
        "delete_tag" => {
            let input = payload.get("input").cloned().unwrap_or(Value::Null);
            let tag_id = input.get("tag_id").and_then(|v| v.as_i64()).unwrap_or(0);
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            ComicService::delete_tag(&conn, tag_id).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "reorder_tags" => {
            let input: ReorderTagsInput =
                serde_json::from_value(payload.get("input").cloned().unwrap_or(Value::Null))
                    .map_err(|e| e.to_string())?;
            let mut conn_mut = DbConn::get(pool).map_err(|e| e.to_string())?;
            ComicService::reorder_tags(&mut conn_mut, input).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        _ => Err(format!("Unknown comics operation: {}", operation)),
    }
}

pub async fn latest_updates_value(pool: &DbPool) -> Result<Value, String> {
    let comics = {
        let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
        ComicService::get_latest_updates(&conn).map_err(|e| e.to_string())?
    };
    Ok(Value::Array(comics.iter().map(build_comic_data).collect()))
}
