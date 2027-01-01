use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::Value;

use wzread_core::accounts::AccountContext;
use wzread_core::db::DbConn;
use wzread_core::extension::bus::ExtensionBus;
use wzread_core::extension::ExtensionHandler;
use wzread_core::services::SourceService;

use super::hub;
use super::protocol::ServerFrame;

static COUNTER: AtomicU64 = AtomicU64::new(0);
static SEARCH_LIMIT: once_cell::sync::Lazy<Arc<tokio::sync::Semaphore>> =
    once_cell::sync::Lazy::new(|| Arc::new(tokio::sync::Semaphore::new(4)));
static CANCELS: once_cell::sync::Lazy<Mutex<HashMap<String, (Arc<AtomicBool>, u64)>>> =
    once_cell::sync::Lazy::new(|| Mutex::new(HashMap::new()));

pub fn cancel(search_id: &str, conn_id: u64) -> bool {
    let cancels = CANCELS.lock().unwrap();
    match cancels.get(search_id) {
        Some((flag, owner)) if *owner == conn_id => {
            flag.store(true, Ordering::Relaxed);
            true
        }
        _ => false,
    }
}

pub fn cancel_for_conn(conn_id: u64) {
    let cancels = CANCELS.lock().unwrap();
    for (flag, owner) in cancels.values() {
        if *owner == conn_id {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

pub async fn run(
    bus: &Arc<ExtensionBus>,
    account: &AccountContext,
    conn_id: u64,
    extension_id: &str,
    query_type: &str,
    query: Option<String>,
    page: Option<i64>,
    kind: Option<String>,
) -> String {
    let search_id = format!(
        "search-{}-{}-{}",
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default(),
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    );

    let (source_link, targets) = {
        let conn = match DbConn::get(&account.pool) {
            Ok(conn) => conn,
            Err(e) => {
                hub().send_to_conn(conn_id, ServerFrame::error(None, "search_failed", &e.to_string()));
                return search_id;
            }
        };
        let source = match SourceService::get_active_source(&conn) {
            Ok(Some(source)) => source,
            Ok(None) => {
                hub().send_to_conn(conn_id, ServerFrame::error(None, "search_failed", "No active source found"));
                return search_id;
            }
            Err(e) => {
                hub().send_to_conn(conn_id, ServerFrame::error(None, "search_failed", &e.to_string()));
                return search_id;
            }
        };
        let targets: Vec<String> = if extension_id == "all" {
            SourceService::get_running_extensions(&conn)
                .map_err(|e| e.to_string())
                .unwrap_or_default()
        } else {
            let running = SourceService::get_running_extensions(&conn)
                .map_err(|e| e.to_string())
                .unwrap_or_default();
            let normalized = extension_id
                .trim()
                .trim_start_matches("tachiyomi:")
                .trim_start_matches("mihon:")
                .to_string();
            if !running.iter().any(|id| id == &normalized) {
                hub().send_to_conn(
                    conn_id,
                    ServerFrame::error(
                        None,
                        "search_failed",
                        "Extension is not active in an active source",
                    ),
                );
                return search_id;
            }
            vec![normalized]
        };
        (source.source_link, targets)
    };

    if targets.is_empty() {
        hub().send_to_conn(
            conn_id,
            ServerFrame::error(None, "search_failed", "No active extensions found"),
        );
        return search_id;
    }

    let cancel_flag = Arc::new(AtomicBool::new(false));
    CANCELS
        .lock()
        .unwrap()
        .insert(search_id.clone(), (cancel_flag.clone(), conn_id));

    let query_type = query_type.to_string();
    let query = query.unwrap_or_default();
    let page = page.unwrap_or(1);
    let _wanted_kind = kind;
    let stream_search_id = search_id.clone();
    let pool = account.pool.clone();
    let bus = bus.clone();

    tokio::spawn(async move {
        let mut set = tokio::task::JoinSet::new();
        for target in targets {
            let handler = ExtensionHandler::new(source_link.clone(), pool.clone(), bus.clone());
            let (qt, q, eid) = (query_type.clone(), query.clone(), target);
            set.spawn(async move {
                let limit = SEARCH_LIMIT.clone();
                let _permit = limit.acquire_owned().await;
                let started = std::time::Instant::now();
                let work = async {
                    match qt.as_str() {
                        "search" => handler.search_extension(&eid, q).await,
                        "popular" => handler.get_popular_extension(&eid, page).await,
                        "latest" => handler.get_latest_extension(&eid, page).await,
                        "filtered" => handler.get_filtered_extension(&eid, &q, page).await,
                        _ => Err(anyhow::anyhow!("Unknown query_type: {}", qt)),
                    }
                };
                let result = match tokio::time::timeout(std::time::Duration::from_secs(45), work).await {
                    Ok(value) => value,
                    Err(_) => Err(anyhow::anyhow!("Source timed out")),
                };
                (eid, result, started.elapsed().as_millis() as u64)
            });
        }

        let mut completed: i64 = 0;
        let mut cancelled = false;
        while let Some(joined) = set.join_next().await {
            if cancel_flag.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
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
                    let data = v.get("data").cloned().unwrap_or_else(|| v.clone());
                    let total = v
                        .get("total")
                        .and_then(|t| t.as_i64())
                        .unwrap_or_else(|| data.as_array().map(|a| a.len() as i64).unwrap_or(0));
                    (err.is_none(), data, total, err, v)
                }
                Err(e) => {
                    tracing::error!("Search for extension {} failed with error: {}", eid, e);
                    (
                        false,
                        serde_json::json!([]),
                        0,
                        Some(e.to_string()),
                        Value::Null,
                    )
                }
            };

            hub().send_to_conn(
                conn_id,
                ServerFrame::push(
                    "search.result",
                    serde_json::json!({
                        "search_id": stream_search_id,
                        "extension_id": eid,
                        "success": success,
                        "data": data,
                        "total": total,
                        "error": error,
                        "result": raw,
                        "duration_ms": duration_ms,
                    }),
                ),
            );
        }

        if cancelled {
            set.abort_all();
        }
        CANCELS.lock().unwrap().remove(&stream_search_id);
        hub().send_to_conn(
            conn_id,
            ServerFrame::push(
                "search.done",
                serde_json::json!({
                    "search_id": stream_search_id,
                    "completed": completed,
                    "cancelled": cancelled,
                }),
            ),
        );
    });

    search_id
}