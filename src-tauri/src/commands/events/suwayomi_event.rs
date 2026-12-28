use std::collections::HashSet;
use std::time::{Duration, Instant};

use once_cell::sync::Lazy;
use serde_json::{json, Value};
use tokio::sync::RwLock;

use crate::commands::events::{req_bool, req_i64, req_opt_str, req_str};
use crate::db::{DbConn, DbPool};
use crate::services::SettingsService;
use crate::suwayomi;
use crate::suwayomi::index;

pub(crate) const INDEX_SETTING: &str = "keiyoushi_index_url";
const INSTALLED_TTL: Duration = Duration::from_secs(45);
const DEFAULT_PAGE_SIZE: i64 = 60;
const MAX_JAR_BYTES: u64 = 160 * 1024 * 1024;

static INSTALLED: Lazy<RwLock<Option<(Instant, HashSet<String>)>>> =
    Lazy::new(|| RwLock::new(None));

pub(crate) async fn dispatch(
    operation: &str,
    payload: &Value,
    pool: &DbPool,
) -> Result<Value, String> {
    match operation {
        "keiyoushi_status" => {
            let mut status = suwayomi::status().await;
            if let Some(obj) = status.as_object_mut() {
                let configured = index::index_url().is_some();
                obj.insert("index_configured".into(), json!(configured));
                if let Ok(index) = index::load().await {
                    obj.insert("store_name".into(), json!(index.name));
                    obj.insert("store_badge".into(), json!(index.badge));
                    obj.insert("store_count".into(), json!(index.extensions.len()));
                }
            }
            Ok(status)
        }

        "keiyoushi_start" => {
            suwayomi::start();
            Ok(suwayomi::status().await)
        }

        "keiyoushi_set_index" => {
            let url = req_str(payload, "url").trim().to_string();
            if url.is_empty() {
                index::set_index_url("");
                let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
                let _ = SettingsService::set_setting(
                    &conn,
                    INDEX_SETTING,
                    &Value::String(String::new()),
                );
                return Ok(json!({ "success": true, "configured": false }));
            }

            let parsed = index::fetch(&url)
                .await
                .map_err(|e| format!("invalid store index: {:#}", e))?;
            let summary = json!({
                "name": parsed.name,
                "badge": parsed.badge,
                "count": parsed.extensions.len(),
            });

            index::set_index_url(&url);
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            SettingsService::set_setting(&conn, INDEX_SETTING, &Value::String(url))
                .map_err(|e| e.to_string())?;

            Ok(json!({ "success": true, "configured": true, "store": summary }))
        }

        "keiyoushi_extensions" => {
            let query = req_opt_str(payload, "query")
                .unwrap_or_default()
                .to_lowercase();
            let page = req_i64(payload, "page").max(1);
            let page_size = {
                let size = req_i64(payload, "page_size");
                if size > 0 {
                    size
                } else {
                    DEFAULT_PAGE_SIZE
                }
            };
            if req_bool(payload, "refresh") {
                index::clear_cache();
            }

            let index = match index::load().await {
                Ok(i) => i,
                Err(e) => {
                    return Ok(json!({
                        "data": [],
                        "total": 0,
                        "page": page,
                        "per_page": page_size,
                        "has_more": false,
                        "needs_index": true,
                        "error": format!("{:#}", e),
                    }));
                }
            };
            let installed = installed_pkgs().await;

            let filtered: Vec<&index::IndexExtension> = index
                .extensions
                .iter()
                .filter(|e| {
                    if query.is_empty() {
                        return true;
                    }
                    e.name.to_lowercase().contains(&query)
                        || e.pkg_name.to_lowercase().contains(&query)
                        || e.lang.to_lowercase().contains(&query)
                        || e.sources.iter().any(|s| {
                            s.name.to_lowercase().contains(&query)
                                || s.lang.to_lowercase().contains(&query)
                        })
                })
                .collect();

            let total = filtered.len() as i64;
            let start = ((page - 1) * page_size).max(0) as usize;
            let end = (start + page_size as usize).min(filtered.len());
            let slice: Vec<Value> = if start < filtered.len() {
                filtered[start..end]
                    .iter()
                    .map(|e| map_extension(e, installed.contains(&e.pkg_name)))
                    .collect()
            } else {
                Vec::new()
            };

            Ok(json!({
                "data": slice,
                "total": total,
                "page": page,
                "per_page": page_size,
                "has_more": end < filtered.len(),
                "store": { "name": index.name, "badge": index.badge },
            }))
        }

        "keiyoushi_installed" => {
            let installed = installed_pkgs().await;
            let index = index::load().await.ok();
            let extensions: Vec<Value> = index
                .as_ref()
                .map(|i| {
                    i.extensions
                        .iter()
                        .filter(|e| installed.contains(&e.pkg_name))
                        .map(|e| map_extension(e, true))
                        .collect()
                })
                .unwrap_or_default();
            let sources = suwayomi::installed_sources().await.unwrap_or_default();

            Ok(json!({
                "extensions": extensions,
                "sources": sources,
                "pkg_names": installed.iter().cloned().collect::<Vec<_>>(),
            }))
        }

        "keiyoushi_install" => {
            let pkg = req_str(payload, "pkg_name").trim().to_string();
            if pkg.is_empty() {
                return Err("pkg_name is required".to_string());
            }

            let index = index::load().await.map_err(|e| format!("{:#}", e))?;
            let entry = index
                .find(&pkg)
                .ok_or_else(|| format!("{} is not listed in the configured index", pkg))?;

            let jar_url = entry.jar_url.clone();
            let file_name = jar_url
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("extension.jar")
                .to_string();

            let bytes = index::fetch_bytes(&jar_url, MAX_JAR_BYTES, "extension jar")
                .await
                .map_err(|e| format!("{:#}", e))?;

            let client = suwayomi::client()
                .await
                .ok_or_else(|| "Keiyoushi sidecar is not running".to_string())?;
            let installed = client
                .install_external(bytes, &file_name)
                .await
                .map_err(|e| format!("{:#}", e))?;

            suwayomi::invalidate_source_cache();
            if let Ok(mut guard) = INSTALLED.try_write() {
                *guard = None;
            }

            Ok(json!({ "success": true, "extension": installed }))
        }

        "keiyoushi_uninstall" => {
            let pkg = req_str(payload, "pkg_name").trim().to_string();
            if pkg.is_empty() {
                return Err("pkg_name is required".to_string());
            }
            let client = suwayomi::client()
                .await
                .ok_or_else(|| "Keiyoushi sidecar is not running".to_string())?;
            client
                .uninstall(&pkg)
                .await
                .map_err(|e| format!("{:#}", e))?;
            suwayomi::invalidate_source_cache();
            if let Ok(mut guard) = INSTALLED.try_write() {
                *guard = None;
            }
            Ok(json!({ "success": true }))
        }

        "keiyoushi_sources" => {
            let sources = suwayomi::installed_sources()
                .await
                .map_err(|e| format!("{:#}", e))?;
            Ok(json!({ "sources": sources }))
        }

        _ => Err(format!("Unknown keiyoushi operation: {}", operation)),
    }
}

async fn installed_pkgs() -> HashSet<String> {
    {
        let guard = INSTALLED.read().await;
        if let Some((at, set)) = guard.as_ref() {
            if at.elapsed() < INSTALLED_TTL {
                return set.clone();
            }
        }
    }

    let set = match suwayomi::client().await {
        Some(c) => c.installed_pkg_names().await.unwrap_or_default(),
        None => HashSet::new(),
    };
    if let Ok(mut guard) = INSTALLED.try_write() {
        *guard = Some((Instant::now(), set.clone()));
    }
    set
}

fn map_extension(e: &index::IndexExtension, installed: bool) -> Value {
    json!({
        "id": e.pkg_name,
        "pkg_name": e.pkg_name,
        "name": e.name,
        "version": e.version_name,
        "version_code": e.version_code,
        "lang": e.lang,
        "icon": e.icon,
        "jar_url": e.jar_url,
        "content_warning": e.content_warning,
        "is_installed": installed,
        "sources": e.sources,
    })
}

pub fn restore_index_url(pool: &DbPool) {
    let Ok(conn) = DbConn::get(pool) else {
        return;
    };
    if let Ok(Some(url)) = SettingsService::get_setting::<String>(&conn, INDEX_SETTING) {
        if !url.trim().is_empty() {
            index::set_index_url(&url);
        }
    }
}
