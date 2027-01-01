use std::sync::Arc;

use serde_json::{json, Value};

use crate::commands::events::req_i64_opt;
use crate::commands::events::{req_bool, req_i64, req_opt_str, req_str};
use crate::commands::source::{get_source_extensions_with, save_source_with};
use crate::db::{DbConn, DbPool};
use crate::extension::bus::ExtensionBus;
use crate::extension::loader::{fetch_manifest, find_extension_in_manifest, unwrap_manifest_url};
use crate::services::SourceService;
use wzsource::core::models::normalize_extension_kind;

fn resolve_cover_url(source_link: &str, raw: &str) -> Option<String> {
    let value = raw.trim();
    if value.is_empty() {
        return None;
    }
    if value.starts_with("http://") || value.starts_with("https://") {
        return Some(value.to_string());
    }
    if let Some(rest) = value.strip_prefix("//") {
        return Some(format!("https://{}", rest));
    }
    let base = url::Url::parse(source_link.trim()).ok()?;
    base.join(value).ok().map(|url| url.to_string())
}

pub async fn dispatch(
    operation: &str,
    payload: &Value,
    pool: &DbPool,
    bus: &Arc<ExtensionBus>,
) -> Result<Value, String> {
    match operation {
        "get_active_source" => {
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            let source = SourceService::get_active_source(&conn).map_err(|e| e.to_string())?;
            serde_json::to_value(source).map_err(|e| e.to_string())
        }
        "save_source" => {
            let result = save_source_with(
                pool,
                bus,
                req_str(payload, "source_name"),
                req_opt_str(payload, "source_link"),
                req_bool(payload, "is_active"),
            )
            .await;
            if result.is_ok() {
                crate::extension::ExtensionHandler::invalidate().await;
            }
            result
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
            crate::extension::ExtensionHandler::invalidate().await;
            Ok(Value::Null)
        }
        "delete_source" => {
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            SourceService::delete_source(&conn, req_i64(payload, "id"))
                .map_err(|e| e.to_string())?;
            crate::extension::ExtensionHandler::invalidate().await;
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
                source_id: req_i64_opt(payload, "source_id"),
            };
            let full = get_source_extensions_with(pool, bus).await?;
            let filtered = crate::commands::source::apply_source_filters(full, Some(&args));
            Ok(crate::commands::source::serialize_paginated_opt(
                filtered, page, limit,
            ))
        }
        "get_active_extensions" => {
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            let active = SourceService::get_active_extensions(&conn).map_err(|e| e.to_string())?;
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
                        "extension_type": if crate::extension::provider::is_compat(ext.extension_id.as_deref().unwrap_or("")) { "compat" } else { "wzextension" },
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
            crate::extension::ExtensionHandler::invalidate_runtime().await;
            Ok(Value::Null)
        }
        "uninstall_extension" => {
            let extension_id = req_str(payload, "extension_id");
            if extension_id.starts_with("lnreader:") {
                crate::commands::extensions::repositories::uninstall_lnreader_plugin(&extension_id)
                    .map_err(|e| e.to_string())?;
                let mut conn = DbConn::get(pool).map_err(|e| e.to_string())?;
                SourceService::uninstall_extension(&mut conn, &extension_id)
                    .map_err(|e| e.to_string())?;
                crate::extension::ExtensionHandler::invalidate().await;
                return Ok(Value::Null);
            }
            if extension_id.starts_with("aidoku:") {
                crate::commands::extensions::repositories::uninstall_aidoku_extension(
                    &extension_id,
                )
                .map_err(|e| e.to_string())?;
                let mut conn = DbConn::get(pool).map_err(|e| e.to_string())?;
                SourceService::uninstall_extension(&mut conn, &extension_id)
                    .map_err(|e| e.to_string())?;
                crate::extension::ExtensionHandler::invalidate().await;
                return Ok(Value::Null);
            }

            if crate::extension::provider::is_compat(&extension_id) {
                crate::commands::extensions::repositories::uninstall_compat_extension(&extension_id)
                    .map_err(|error| error.to_string())?;
            }

            let mut conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            SourceService::uninstall_extension(&mut conn, &extension_id)
                .map_err(|e| e.to_string())?;
            crate::extension::ExtensionHandler::invalidate().await;
            Ok(Value::Null)
        }
        "get_extension_by_id" => {
            let extension_id = req_str(payload, "extension_id");
            if extension_id.is_empty() {
                return Err("extension_id is required".to_string());
            }

            if extension_id.starts_with("lnreader:") || extension_id.starts_with("aidoku:") {
                let prefix = if extension_id.starts_with("lnreader:") {
                    "lnreader:"
                } else {
                    "aidoku:"
                };
                let (source, allow_adult) = {
                    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
                    let sources =
                        SourceService::get_all_sources(&conn).map_err(|e| e.to_string())?;
                    let source = sources
                        .into_iter()
                        .find(|s| s.source_link.starts_with(prefix))
                        .ok_or_else(|| format!("No source configured for {}", extension_id))?;
                    let allow_adult = crate::services::SettingsService::get_setting::<bool>(
                        &conn,
                        "show_adult_sources",
                    )
                    .ok()
                    .flatten()
                    .unwrap_or(false);
                    (source, allow_adult)
                };
                let mut info = if prefix == "lnreader:" {
                    crate::commands::extensions::repositories::lnreader_extension_info(
                        &extension_id,
                        &source.source_link,
                    )
                    .await
                    .map_err(|e| e.to_string())?
                } else {
                    crate::commands::extensions::repositories::aidoku_extension_info(
                        &extension_id,
                        &source.source_link,
                        allow_adult,
                    )
                    .await
                    .map_err(|e| e.to_string())?
                };
                if let Some(obj) = info.as_object_mut() {
                    obj.insert("source_id".into(), json!(source.id));
                    obj.insert("source_name".into(), json!(source.source_name));
                    obj.insert("source_link".into(), json!(source.source_link));
                }
                return Ok(info);
            }

            let normalized_target = crate::commands::extensions::repositories::compat_native_id(
                &extension_id,
            )
            .to_lowercase();

            let stored = {
                let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
                let sources = SourceService::get_all_sources(&conn).map_err(|e| e.to_string())?;
                sources.iter().find_map(|source| {
                    let loaded =
                        SourceService::get_loaded_extensions(&conn, source.id).unwrap_or_default();
                    loaded
                        .into_iter()
                        .find(|e| {
                            let id = e.extension_id.as_deref().unwrap_or("");
                            crate::commands::extensions::repositories::compat_native_id(id)
                                .to_lowercase()
                                == normalized_target
                        })
                        .map(|ext| (ext, source.clone()))
                })
            };

            if let Some((ext, source)) = stored {
                if let Some(builtin_id) =
                    crate::extension::builtin::builtin_id_from_link(&source.source_link)
                {
                    if let Some(builtin) = crate::extension::builtin::find(builtin_id) {
                        return Ok(json!({
                            "id": builtin.id,
                            "name": builtin.name,
                            "version": builtin.version,
                            "description": builtin.description,
                            "author": "",
                            "cover": "",
                            "kind": "anime",
                            "is_active": ext.is_active,
                            "download_status": ext.download_status,
                            "source_id": source.id,
                            "source_name": source.source_name,
                            "source_link": source.source_link,
                            "extension_type": "cjs",
                        }));
                    }
                }
                let mut author = String::new();
                let mut effective_cover = String::new();
                let mut description = ext.extension_description.clone().unwrap_or_default();
                let mut kind = "comic".to_string();

                if crate::extension::provider::is_compat(&extension_id) {
                    if let Ok(entries) =
                        crate::commands::extensions::repositories::fetch_compat_entries(
                            &source.source_link,
                        )
                        .await
                    {
                        let native_id = crate::commands::extensions::repositories::compat_native_id(
                            &extension_id,
                        );
                        if let Some(entry) = entries.iter().find(|entry| {
                            crate::commands::extensions::repositories::compat_native_id(&entry.id)
                                .eq_ignore_ascii_case(&native_id)
                        }) {
                            if description.is_empty() {
                                description = entry.description.clone().unwrap_or_default();
                            }
                            effective_cover = entry.icon_url.clone().unwrap_or_default();
                            let value = format!("{} {}", entry.id, entry.name).to_ascii_lowercase();
                            kind = if value.contains("anime") {
                                "anime".to_string()
                            } else if value.contains("novel") || entry.id.starts_with("ireader.") {
                                "novel".to_string()
                            } else {
                                "comic".to_string()
                            };
                        }
                    }
                } else if let Ok(manifest) = fetch_manifest(&source.source_link).await {
                    if let Some(entry) = find_extension_in_manifest(
                        &manifest,
                        ext.extension_id.as_deref().unwrap_or(""),
                    )
                    .or_else(|| find_extension_in_manifest(&manifest, &ext.extension_name))
                    {
                        if description.is_empty() {
                            description = entry.description.clone().unwrap_or_default();
                        }
                        author = entry.author.clone().unwrap_or_default();
                        if effective_cover.is_empty() {
                            effective_cover = entry
                                .cover
                                .as_deref()
                                .map(unwrap_manifest_url)
                                .and_then(|value| resolve_cover_url(&source.source_link, &value))
                                .or_else(|| {
                                    entry.icon.as_deref().map(unwrap_manifest_url).and_then(
                                        |value| resolve_cover_url(&source.source_link, &value),
                                    )
                                })
                                .unwrap_or_default();
                        }
                        kind = normalize_extension_kind(entry.kind.as_deref());
                    }
                }

                return Ok(json!({
                    "id": ext.extension_id,
                    "name": ext.extension_name,
                    "version": ext.version,
                    "description": description,
                    "author": author,
                    "cover": effective_cover,
                    "kind": kind,
                    "is_active": ext.is_active,
                    "download_status": ext.download_status,
                    "source_id": source.id,
                    "source_name": source.source_name,
                    "source_link": source.source_link,
                    "extension_type": if crate::extension::provider::is_compat(ext.extension_id.as_deref().unwrap_or("")) { "compat" } else { "wzextension" },
                }));
            }

            Err(format!("Extension not found: {extension_id}"))
        }
        _ => Err(format!(
            "Unknown sources operation: {operation}",
            operation = operation
        )),
    }
}
