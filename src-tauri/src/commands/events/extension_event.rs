use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde_json::Value;
use tauri::{Emitter, State};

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

pub(crate) async fn dispatch(
    operation: &str,
    payload: &Value,
    pool: &DbPool,
    bus: &Arc<ExtensionBus>,
) -> Result<Value, String> {
    match operation {
        "get_pagination_extensions" => {
            let handler = handler_for(pool, bus)?;
            handler
                .get_pagination_extension(
                    &req_str(payload, "extension_id"),
                    payload.get("page").and_then(|v| v.as_i64()).unwrap_or(1),
                )
                .await
                .map_err(|e| e.to_string())
        }
        "check_extension_updates" => {
            let handler = handler_for(pool, bus)?;
            handler
                .check_extension_updates()
                .await
                .map_err(|e| e.to_string())
        }
        "update_extension" => {
            let handler = handler_for(pool, bus)?;
            let ext_id = req_str(payload, "extension_id");
            handler
                .update_extension(&ext_id)
                .await
                .map_err(|e| e.to_string())?;
            Ok(serde_json::json!({ "success": true, "extension_id": ext_id }))
        }
        "get_episode_streams" => {
            let handler = handler_for(pool, bus)?;
            let result = handler
                .get_episode_streams(
                    &req_str(payload, "extension_id"),
                    &req_str(payload, "id"),
                    &req_str(payload, "chapter"),
                )
                .await
                .map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(result).map_err(|e| e.to_string())?)
        }
        "get_novel_chapter" => {
            let handler = handler_for(pool, bus)?;
            let result = handler
                .get_novel_chapter(
                    &req_str(payload, "extension_id"),
                    &req_str(payload, "id"),
                    &req_str(payload, "chapter"),
                )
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
                .or_else(|| payload.get("source_id").and_then(|v| v.as_str()).and_then(|s| s.parse::<i64>().ok()));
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
        "browse" => {
            let extension_id = req_str(payload, "extension_id");
            let mut query_type = req_str(payload, "queryType");
                        if query_type.is_empty() {
                            query_type = req_str(payload, "query_type");
                        }
            let query = payload.get("query").and_then(|v| v.as_str()).map(|s| s.to_string());
            let page = payload.get("page").and_then(|v| v.as_i64()).unwrap_or(1);
            let _kind = payload.get("kind").and_then(|v| v.as_str()).map(|s| s.to_string());

            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            let source = SourceService::get_active_source(&conn)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "No active source found".to_string())?;

            let handler = ExtensionHandler::new(source.source_link, pool.clone(), bus.clone());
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
                    .search_extension(&extension_id, query.unwrap_or_default())
                    .await
                    .map_err(|e| e.to_string()),
                "filtered" => handler
                    .get_filtered_extension(&extension_id, &query.unwrap_or_default(), page)
                    .await
                    .map_err(|e| e.to_string()),
                _ => Err(format!("Unknown query_type: {}", query_type)),
            };

            match result {
                Ok(v) => {
                    let err = v.get("error").and_then(|e| e.as_str()).map(|s| s.to_string());
                    if let Some(ref err) = err {
                        tracing::error!("Browse for extension {} failed: {}", extension_id, err);
                    }
                    Ok(serde_json::json!({
                        "success": err.is_none(),
                        "data": v.get("data").cloned().unwrap_or_else(|| v.clone()),
                        "total": v.get("total").and_then(|t| t.as_i64()).unwrap_or(0),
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
                        "error": e.to_string(),
                        "extension_id": extension_id,
                        "page": page,
                    }))
                }
            }
        }
        "get_extension_download_status" => {
            let handler = handler_for(pool, bus)?;
            let worker_id = req_str(payload, "worker_id");
            if let Some(worker) = handler.get_worker_status(&worker_id).await {
                Ok(serde_json::json!({
                    "success": true,
                    "worker_id": worker.id,
                    "extension_id": worker.extension_id,
                    "status": worker.status,
                    "message": worker.message,
                    "completed": worker.completed,
                    "error": worker.error,
                }))
            } else {
                Ok(serde_json::json!({
                    "success": false,
                    "error": "Worker not found"
                }))
            }
        }
        _ => Err(format!("Unknown extension operation: {}", operation)),
    }
}

#[tauri::command]
pub async fn search_extensions_stream(
    pool: State<'_, DbPool>,
    bus: State<'_, Arc<ExtensionBus>>,
    extension_id: String,
    query_type: String,
    query: Option<String>,
    page: Option<i64>,
    kind: Option<String>,
) -> Result<String, String> {
    let pool = (*pool).clone();
    let bus = (*bus).clone();

    let (source_link, mut targets) = {
        let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
        let source = SourceService::get_active_source(&conn)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "No active source found".to_string())?;
        let targets: Vec<String> = if extension_id == "all" {
            SourceService::get_active_extensions(&conn)
                .map_err(|e| e.to_string())?
                .into_iter()
                .filter_map(|ext| ext.extension_id)
                .collect()
        } else {
            vec![extension_id.clone()]
        };
        (source.source_link, targets)
    };

    // Keiyoushi sources ride along in "search everything".
    if extension_id == "all" {
        for source in crate::suwayomi::installed_sources()
            .await
            .unwrap_or_default()
        {
            let id = source.id.to_string();
            if !targets.contains(&id) {
                targets.push(id);
            }
        }
    }

    if targets.is_empty() {
        return Err("No active extensions found".to_string());
    }

    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let search_id = format!(
        "search-{}-{}-{}",
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default(),
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    );

    let query = query.unwrap_or_default();
    let page = page.unwrap_or(1);
    let _wanted_kind = kind;
    let stream_search_id = search_id.clone();

    tauri::async_runtime::spawn(async move {
        let mut set = tokio::task::JoinSet::new();
        for target in targets {
            let handler = ExtensionHandler::new(source_link.clone(), pool.clone(), bus.clone());
            let (qt, q, eid) = (query_type.clone(), query.clone(), target);
            set.spawn(async move {
                let started = std::time::Instant::now();
                let result = match qt.as_str() {
                    "search" => handler.search_extension(&eid, q).await,
                    "popular" => handler.get_popular_extension(&eid, page).await,
                    "latest" => handler.get_latest_extension(&eid, page).await,
                    "filtered" => handler.get_filtered_extension(&eid, &q, page).await,
                    _ => Err(anyhow::anyhow!("Unknown query_type: {}", qt)),
                };
                (eid, result, started.elapsed().as_millis() as u64)
            });
        }

        let mut completed: i64 = 0;
        while let Some(joined) = set.join_next().await {
            completed += 1;
            let Ok((eid, result, duration_ms)) = joined else {
                tracing::error!("Search task panicked");
                continue;
            };
            let (success, data, total, error, raw) = match result {
                Ok(v) => {
                    let err = v
                        .get("error")
                        .and_then(|e| e.as_str())
                        .map(|s| s.to_string());
                    if let Some(ref err) = err {
                        tracing::error!(
                            "Search for extension {} failed: {}",
                            eid,
                            err
                        );
                    }
                    let data = v.get("data").cloned().unwrap_or_else(|| v.clone());
                    let total = v
                        .get("total")
                        .and_then(|t| t.as_i64())
                        .unwrap_or_else(|| data.as_array().map(|a| a.len() as i64).unwrap_or(0));
                    (err.is_none(), data, total, err, v)
                }
                Err(e) => {
                    tracing::error!(
                        "Search for extension {} failed with error: {}",
                        eid,
                        e
                    );
                    (
                        false,
                        serde_json::json!([]),
                        0,
                        Some(e.to_string()),
                        Value::Null,
                    )
                }
            };
            if let Some(app) = crate::extension::get_app_handle() {
                let _ = app.emit(
                    "app:event",
                    serde_json::json!({
                        "jsonrpc": "2.0",
                        "method": "extension_search_result",
                        "params": {
                            "search_id": stream_search_id.clone(),
                            "extension_id": eid,
                            "success": success,
                            "data": data,
                            "total": total,
                            "error": error,
                            "result": raw,
                            "duration_ms": duration_ms,
                        }
                    }),
                );
            }
        }

        if let Some(app) = crate::extension::get_app_handle() {
            let _ = app.emit(
                "app:event",
                serde_json::json!({
                    "jsonrpc": "2.0",
                    "method": "extension_search_done",
                    "params": { "search_id": stream_search_id, "completed": completed }
                }),
            );
        }
    });

    Ok(search_id)
}
