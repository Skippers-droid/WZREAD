use std::sync::Arc;

use serde_json::{json, Value};

use crate::commands::events::req_str;
use crate::commands::settings::{build_tracker_status, get_settings_section};
use crate::db::{DbConn, DbPool};
use crate::extension::bus::ExtensionBus;
use crate::mangaupdates_api::login;
use crate::models::UserSettings;
use crate::services::{SettingsService, SourceService, TrackerService};
use crate::tracker_api::TrackerConfig;

pub(crate) async fn dispatch(
    operation: &str,
    payload: &Value,
    pool: &DbPool,
    _bus: &Arc<ExtensionBus>,
) -> Result<Value, String> {
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;

    match operation {
        "get_settings" => {
            let include: Option<Vec<String>> = payload
                .get("include")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect()
                });
            get_settings_section(pool, &req_str(payload, "section"), include.as_deref())
        }
        "get_sources" => {
            let sources = SourceService::get_all_sources(&conn).map_err(|e| e.to_string())?;
            Ok(json!({ "section": "sources", "sources": sources }))
        }
        "get_trackers" => {
            let tracker_status = build_tracker_status(&conn).map_err(|e| e.to_string())?;
            Ok(tracker_status)
        }
        "save_settings" => {
            let settings: UserSettings =
                serde_json::from_value(payload.get("settings").cloned().unwrap_or(Value::Null))
                    .map_err(|e| e.to_string())?;
            SettingsService::save_user_settings(&conn, &settings).map_err(|e| e.to_string())?;
            crate::commands::settings::apply_extension_site_policy(&conn);
            Ok(Value::Null)
        }
        "get_user_agent" => {
            let agent = SettingsService::get_user_agent(&conn).map_err(|e| e.to_string())?;
            Ok(Value::String(agent))
        }
        "save_user_agent" => {
            SettingsService::save_user_agent(&conn, &req_str(payload, "user_agent"))
                .map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "get_setting" => {
            let key = req_str(payload, "key");
            if crate::services::store::is_sensitive_key(&key) {
                if let Ok(Some(v)) = SettingsService::get_setting::<Value>(&conn, &key) {
                    let plain = v.as_str().unwrap_or("").to_string();
                    if !plain.is_empty() {
                        if let Some(app) = crate::extension::get_app_handle() {
                            if crate::services::store::get_sensitive_string(app, &key).is_empty() {
                                let _ = crate::services::store::set_sensitive(
                                    app,
                                    &key,
                                    Value::String(plain),
                                );
                            }
                        }
                        let _ = SettingsService::set_setting(&conn, &key, &"");
                    }
                }
                return Ok(Value::String(String::new()));
            }
            let value =
                SettingsService::get_setting::<Value>(&conn, &key).map_err(|e| e.to_string())?;
            Ok(value.unwrap_or(Value::Null))
        }
        "set_setting" => {
            let key = req_str(payload, "key");
            let value = payload.get("value").cloned().unwrap_or(Value::Null);
            if crate::services::store::is_sensitive_key(&key) {
                if value.as_str().map(|s| !s.is_empty()).unwrap_or(false) {
                    let app = crate::extension::get_app_handle()
                        .ok_or_else(|| "App handle unavailable".to_string())?;
                    crate::services::store::set_sensitive(app, &key, value)
                        .map_err(|e| e.to_string())?;
                }
                return Ok(Value::Null);
            }
            SettingsService::set_setting(&conn, &key, &value).map_err(|e| e.to_string())?;
            if key == "allow_unchecked_extension_sites" {
                crate::commands::settings::apply_extension_site_policy(&conn);
            }
            Ok(Value::Null)
        }
        "set_sensitive_setting" => {
            let key = req_str(payload, "key");
            if !crate::services::store::is_sensitive_key(&key) {
                return Err(format!("Key is not a sensitive setting: {}", key));
            }
            let value = payload.get("value").cloned().unwrap_or(Value::Null);
            if value.as_str().map(|s| !s.is_empty()).unwrap_or(false) {
                let app = crate::extension::get_app_handle()
                    .ok_or_else(|| "App handle unavailable".to_string())?;
                crate::services::store::set_sensitive(app, &key, value)
                    .map_err(|e| e.to_string())?;
            }
            Ok(Value::Null)
        }
        "set_tts_settings" => {
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            let provider = req_str(payload, "provider");
            let mode = req_str(payload, "mode");
            let api_url = req_str(payload, "api_url");
            let model = req_str(payload, "model");
            let api_key = req_str(payload, "api_key");
            let custom_fields = req_str(payload, "custom_fields");

            if provider != "browser" && provider != "api" {
                return Err("Invalid provider. Must be 'browser' or 'api'".to_string());
            }
            if mode != "whole" && mode != "one-by-one" {
                return Err("Invalid mode. Must be 'whole' or 'one-by-one'".to_string());
            }
            if provider == "api" {
                if api_url.trim().is_empty() {
                    return Err("API URL is required when using API provider".to_string());
                }
                if mode.trim().is_empty() {
                    return Err("Model is required when using API provider".to_string());
                }
            }

            let custom = if !custom_fields.trim().is_empty() {
                match serde_json::from_str::<Value>(&custom_fields.trim()) {
                    Ok(Value::Object(map)) => {
                        let sanitized = crate::commands::tts::sanitize_tts_custom_fields(map);
                        if sanitized.is_empty() {
                            String::new()
                        } else {
                            Value::Object(sanitized).to_string()
                        }
                    }
                    Ok(_) => return Err("Custom fields must be a JSON object".to_string()),
                    Err(_) => return Err("Custom fields must be a valid JSON object".to_string()),
                }
            } else {
                String::new()
            };

            SettingsService::set_setting(&conn, "tts_provider", &Value::String(provider))
                .map_err(|e| e.to_string())?;
            SettingsService::set_setting(&conn, "tts_mode", &Value::String(mode))
                .map_err(|e| e.to_string())?;
            SettingsService::set_setting(&conn, "tts_api_url", &Value::String(api_url))
                .map_err(|e| e.to_string())?;
            SettingsService::set_setting(&conn, "tts_model", &Value::String(model))
                .map_err(|e| e.to_string())?;
            if !api_key.trim().is_empty() {
                let app = crate::extension::get_app_handle()
                    .ok_or_else(|| "App handle unavailable".to_string())?;
                crate::services::store::set_sensitive(app, "tts_api_key", Value::String(api_key))
                    .map_err(|e| e.to_string())?;
            }
            SettingsService::set_setting(
                &conn,
                "tts_custom_fields",
                &Value::String(custom.to_string()),
            )
            .map_err(|e| e.to_string())?;

            Ok(Value::Null)
        }
        "set_reading_setting" => {
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            let novel_settings = req_str(payload, "novel_settings");
            let comic_settings = req_str(payload, "comic_settings");

            let novel = novel_settings.trim();
            if !novel.is_empty() && novel != "{}" {
                SettingsService::set_setting(
                    &conn,
                    "novel_reading_setting",
                    &Value::String(novel_settings),
                )
                .map_err(|e| e.to_string())?;
            }
            let comic = comic_settings.trim();
            if !comic.is_empty() && comic != "{}" {
                SettingsService::set_setting(
                    &conn,
                    "comic_reading_setting",
                    &Value::String(comic_settings),
                )
                .map_err(|e| e.to_string())?;
            }

            Ok(Value::Null)
        }
        "verify_tracker" => {
            let mangabaka = TrackerService::get_mangabaka_tracker_config(&conn)
                .map_err(|e| e.to_string())?
                .filter(|t| t.api_key.as_ref().map(|k| !k.is_empty()).unwrap_or(false))
                .ok_or_else(|| "No MangaBaka API key configured".to_string())?;
            let api_key = mangabaka.api_key.clone().filter(|k| !k.is_empty()).unwrap();
            let profile = crate::tracker_api::verify_mangabaka_key(&api_key).await?;
            Ok(serde_json::json!({ "valid": true, "profile": profile }))
        }
        "sync_tracked_comic" => {
            let extension_id = req_str(payload, "extension_id");
            let id = req_str(payload, "id");
            let title = req_str(payload, "title");
            let progress_chapter = payload.get("progress_chapter").and_then(|v| v.as_f64());
            let synced = TrackerService::sync_tracked_comic(
                pool,
                &extension_id,
                &id,
                &title,
                progress_chapter,
            )
            .await
            .map_err(|e| e.to_string())?;
            Ok(synced)
        }
        "set_tracker" => {
            let tracker: TrackerConfig =
                serde_json::from_value(payload.get("tracker").cloned().unwrap_or(Value::Null))
                    .map_err(|e| e.to_string())?;

            if let Some(api_key) = tracker.api_key.as_ref().filter(|k| !k.is_empty()) {
                if tracker.name == "MangaUpdates" {
                    if let Some(password) = tracker.api_key_2.as_ref().filter(|k| !k.is_empty()) {
                        login(api_key, password).await?;
                    }
                } else {
                    crate::tracker_api::verify_mangabaka_key(api_key).await?;
                }
            }

            crate::services::TrackerService::save_tracker_config_by_name(&conn, &tracker)
                .map_err(|e| e.to_string())?;

            if tracker.name != "MangaUpdates" {
                let has_key = tracker
                    .api_key
                    .as_ref()
                    .map(|k| !k.is_empty())
                    .unwrap_or(false);
                SettingsService::set_setting(&conn, "mangabaka_api_key", &has_key)
                    .map_err(|e| e.to_string())?;

                if let Some(app) = crate::extension::get_app_handle() {
                    if let Some(api_key) = tracker.api_key.as_ref().filter(|k| !k.is_empty()) {
                        let _ = crate::services::store::set_sensitive(
                            app,
                            "mangabaka_tracker_api_key",
                            Value::String(api_key.clone()),
                        );
                    }
                }
            }
            Ok(serde_json::json!({ "success": true }))
        }
        "get_tracked_comics" => {
            let all = SettingsService::get_all_settings_map(&conn).map_err(|e| e.to_string())?;
            let mut tracked = Vec::new();
            if let Some(map) = all.as_object() {
                for (key, value) in map {
                    if let Some(rest) = key.strip_prefix("tracked_manga_") {
                        if let Some((ext_id, comic_id)) = rest.rsplit_once('_') {
                            let mut entry = value.clone();
                            if entry.is_null() || !entry.is_object() {
                                entry = serde_json::json!({});
                            }
                            if let Some(obj) = entry.as_object_mut() {
                                obj.entry("extension_id")
                                    .or_insert(serde_json::Value::String(ext_id.to_string()));
                                obj.entry("id")
                                    .or_insert(serde_json::Value::String(comic_id.to_string()));
                            }
                            tracked.push(entry);
                        }
                    }
                }
            }
            Ok(serde_json::to_value(tracked).map_err(|e| e.to_string())?)
        }
        "mangaupdates_search" => {
            let query = req_str(payload, "query");
            let result = crate::mangaupdates_api::search_series(&query, Some(10))
                .await
                .map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(result).map_err(|e| e.to_string())?)
        }
        "mangaupdates_login" => {
            let username = req_str(payload, "username");
            let password = req_str(payload, "password");
            let session = crate::mangaupdates_api::login(&username, &password)
                .await
                .map_err(|e| e.to_string())?;
            Ok(serde_json::json!({ "session": session }))
        }
        _ => Err(format!("Unknown settings operation: {}", operation)),
    }
}
