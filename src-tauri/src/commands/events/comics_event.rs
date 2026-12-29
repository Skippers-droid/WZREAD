use std::sync::Arc;

use serde_json::Value;
use tauri::Emitter;

use crate::commands::comic::build_comic_data;
use crate::commands::events::req_str;
use crate::db::{DbConn, DbPool};
use crate::extension::bus::ExtensionBus;
use crate::extension::get_app_handle;
use crate::models::{ReorderTagsInput, SaveComicInput, SaveTagInput};
use crate::services::ComicService;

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

static LIBRARY_SCAN_AT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

fn scan_local_library_once(conn: &DbConn) {
    if let Ok(mut guard) = LIBRARY_SCAN_AT.lock() {
        if guard.is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(5)) {
            return;
        }
        *guard = Some(std::time::Instant::now());
    }
    if let Ok(db_path) = crate::db::pool::get_db_path() {
        if let Some(root) = db_path.parent() {
            let scanned = crate::commands::library_scan::scan_library_at(root, conn);
            if scanned > 0 {
                tracing::info!("Local library scan ingested {} items", scanned);
            }
        }
    }
}

pub(crate) async fn dispatch(
    operation: &str,
    payload: &Value,
    pool: &DbPool,
    bus: &Arc<ExtensionBus>,
) -> Result<Value, String> {
    match operation {
        "get_all_comics" => {
            let (comics, tags) = {
                let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
                scan_local_library_once(&conn);
                let comics =
                    ComicService::get_all_comics(&conn).map_err(|e| e.to_string())?;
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
        "get_library_comics" => {
            let (comics, tags) = {
                let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
                scan_local_library_once(&conn);
                let comics =
                    ComicService::get_all_comics(&conn).map_err(|e| e.to_string())?;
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
                        .and_then(|tags| tags.iter().find(|t| t.id == tag_id).map(|t| t.name.clone()))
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
            if let Some(app) = get_app_handle() {
                let _ = app.emit("app:event", event.clone());
            }
            crate::push_app_event(event);
            Ok(Value::Null)
        }
        "get_comic_details" => {
            let extension_id = req_str(payload, "extension_id");
            let id = req_str(payload, "id");
            let include_manga = payload
                .get("include_manga")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);

            if crate::extension::provider::is_tachiyomi(&extension_id) {
                let manga = if include_manga {
                    match crate::extension::provider::manga_info(&extension_id, &id).await {
                        Ok(v) => Some(v),
                        Err(e) => Some(serde_json::json!({ "error": e.to_string() })),
                    }
                } else {
                    None
                };
                return Ok(serde_json::json!({ "comic": null, "manga": manga }));
            }

            let comic = {
                let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
                ComicService::get_comic(&conn, &extension_id, &id).map_err(|e| e.to_string())?
            };
            let manga = if include_manga {
                let handler = crate::commands::events::extension_event::handler_for(pool, bus)?;
                Some(
                    handler
                        .manga_info(&extension_id, &id)
                        .await
                        .map_err(|e| e.to_string())?,
                )
            } else {
                None
            };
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

pub(crate) async fn latest_updates_value(pool: &DbPool) -> Result<Value, String> {
    let comics = {
        let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
        ComicService::get_latest_updates(&conn).map_err(|e| e.to_string())?
    };
    Ok(Value::Array(comics.iter().map(build_comic_data).collect()))
}
