use std::sync::Arc;

use serde_json::{json, Value};

use crate::commands::events::{req_bool, req_i64, req_opt_str, req_str};
use crate::commands::source::{get_source_extensions_with, save_source_with};
use crate::commands::events::req_i64_opt;
use crate::db::{DbConn, DbPool};
use crate::extension::bus::ExtensionBus;
use crate::services::SourceService;

pub(crate) async fn dispatch(
    operation: &str,
    payload: &Value,
    pool: &DbPool,
    bus: &Arc<ExtensionBus>,
) -> Result<Value, String> {
    match operation {
        "get_sources" => {
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            let sources = SourceService::get_all_sources(&conn).map_err(|e| e.to_string())?;
            serde_json::to_value(sources).map_err(|e| e.to_string())
        }
        "get_active_source" => {
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            let source = SourceService::get_active_source(&conn).map_err(|e| e.to_string())?;
            serde_json::to_value(source).map_err(|e| e.to_string())
        }
        "save_source" => {
            save_source_with(
                pool,
                bus,
                req_str(payload, "source_name"),
                req_opt_str(payload, "source_link"),
                req_bool(payload, "is_active"),
            )
            .await
        }
        "set_active_source" => {
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            SourceService::set_active_source(
                &conn,
                req_i64(payload, "source_id"),
                payload
                    .get("is_active")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true),
            )
            .map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "delete_source" => {
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            SourceService::delete_source(&conn, req_i64(payload, "id"))
                .map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "get_source_extensions" => {
            let page = req_i64_opt(payload, "page").unwrap_or(1);
            let limit = req_i64_opt(payload, "limit").unwrap_or(50);
            let args = crate::commands::source::GetSourceExtensionsArgs {
                page: req_i64_opt(payload, "page").map(|v| v.max(1) as u32),
                limit: req_i64_opt(payload, "limit").map(|v| v.clamp(1, 200) as u32),
                search: req_opt_str(payload, "search"),
                kind: req_opt_str(payload, "kind"),
                nsfw: payload.get("nsfw").and_then(|v| v.as_bool()),
            };
            let full = get_source_extensions_with(pool, bus).await?;
            let filtered =
                crate::commands::source::apply_source_filters(full, Some(&args));
            Ok(crate::commands::source::serialize_paginated_opt(
                filtered,
                page,
                limit,
            ))
        }
        "get_active_extensions" => {
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            let active = SourceService::get_active_extensions(&conn)
                .map_err(|e| e.to_string())?;
            let sources = SourceService::get_all_sources(&conn).map_err(|e| e.to_string())?;
            let result: Vec<Value> = active
                .iter()
                .filter_map(|ext| {
                    let source = sources.iter().find(|s| s.id == ext.source_id)?;
                    Some(json!({
                        "id": ext.extension_id,
                        "name": ext.extension_name,
                        "version": ext.version,
                        "is_active": ext.is_active,
                        "download_status": ext.download_status,
                        "source_id": source.id,
                        "source_name": source.source_name,
                        "extension_type": if ext.extension_id.as_deref().unwrap_or("").starts_with("tachiyomi:") { "keiyoushi" } else { "wzextension" },
                    }))
                })
                .collect();
            Ok(json!({ "extensions": result }))
        }
        "set_active_extension" => {
            let mut conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            SourceService::set_active_extension(
                &mut conn,
                &req_str(payload, "extension_id"),
                req_bool(payload, "is_active"),
            )
            .map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "uninstall_extension" => {
            let extension_id = req_str(payload, "extension_id");

            let pkg = crate::extension::provider::keiyoushi_package(&extension_id);
            if let Some(pkg) = pkg.as_deref() {
                if let Some(client) = crate::suwayomi::client().await {
                    let _ = client.uninstall(pkg).await;
                    crate::suwayomi::invalidate_source_cache();
                }
            }

            let mut conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            SourceService::uninstall_extension(&mut conn, &extension_id)
                .map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "get_extension_by_id" => {
            let extension_id = req_str(payload, "extension_id");
            if extension_id.is_empty() {
                return Err("extension_id is required".to_string());
            }

            let pkg = crate::extension::provider::keiyoushi_package(&extension_id);
            let mut cover = String::new();
            if let Some(pkg) = pkg.as_deref() {
                if let Ok(store) = crate::suwayomi::index::load().await {
                    if let Some(entry) = store.find(pkg) {
                        if !entry.icon.is_empty() {
                            cover = entry.icon.clone();
                        }
                    }
                }
            }

            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            let sources = SourceService::get_all_sources(&conn).map_err(|e| e.to_string())?;
            let normalized_target = extension_id.trim_start_matches("tachiyomi:").to_lowercase();

            for source in &sources {
                let stored = SourceService::get_loaded_extensions(&conn, source.id)
                    .unwrap_or_default();
                if let Some(ext) = stored.iter().find(|e| {
                    let id = e.extension_id.as_deref().unwrap_or("");
                    let normalized_id = id.trim_start_matches("tachiyomi:").to_lowercase();
                    normalized_id == normalized_target
                }) {
                    return Ok(json!({
                        "id": ext.extension_id,
                        "name": ext.extension_name,
                        "version": ext.version,
                        "description": ext.extension_description,
                        "author": "",
                        "cover": cover,
                        "kind": "comic",
                        "is_active": ext.is_active,
                        "download_status": ext.download_status,
                        "source_id": source.id,
                        "source_name": source.source_name,
                        "source_link": source.source_link,
                        "extension_type": if ext.extension_id.as_deref().unwrap_or("").starts_with("tachiyomi:") { "keiyoushi" } else { "wzextension" },
                    }));
                }
            }

            Err(format!("Extension not found: {extension_id}"))
        }
        _ => Err(format!("Unknown sources operation: {operation}", operation = operation)),
    }
}
