use std::sync::Arc;

use serde_json::{json, Value};

use wzread_core::accounts::system as system_db;
use wzread_core::db::{DbConn, DbPool};
use wzread_core::extension::bus::ExtensionBus;
use wzread_core::services::{ComicService, SettingsService};

fn platform_name() -> String {
    if cfg!(target_os = "android") {
        "android".to_string()
    } else if cfg!(target_os = "ios") {
        "ios".to_string()
    } else if cfg!(target_os = "windows") {
        "windows".to_string()
    } else if cfg!(target_os = "macos") {
        "macos".to_string()
    } else {
        "linux".to_string()
    }
}

fn require_host(is_host: bool, action: &str) -> Result<(), String> {
    if is_host {
        Ok(())
    } else {
        Err(format!("Only the host can {}", action))
    }
}

fn require_pool<'a>(pool: Option<&'a DbPool>) -> Result<&'a DbPool, String> {
    pool.ok_or_else(|| "Sign in to a profile first".to_string())
}

pub async fn web_status() -> Result<Value, String> {
    if cfg!(target_os = "android") {
        return Ok(json!({
            "enabled": false,
            "supported": false,
            "port": Value::Null,
            "running_port": Value::Null,
            "effective_port": Value::Null,
            "ip": Value::Null,
            "url": Value::Null,
        }));
    }
    let enabled = system_db::get_host_setting_bool("web_access_enabled");
    let configured_port =
        system_db::get_host_setting_u16("web_port").unwrap_or(crate::web::DEFAULT_WEB_PORT);
    let running_port = crate::web::running_port();
    let ip = crate::auth::primary_lan_ip()
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let effective_port = running_port.unwrap_or(configured_port);
    Ok(json!({
        "enabled": enabled,
        "configured_port": configured_port,
        "running_port": running_port,
        "url": format!("http://{}:{}/", ip, effective_port),
        "ip": ip,
    }))
}

pub async fn web_set_access(args: &Value) -> Result<Value, String> {
    let enabled = args
        .get("enabled")
        .and_then(|v| match v {
            Value::Bool(b) => Some(*b),
            Value::String(s) => Some(s == "true"),
            _ => None,
        })
        .ok_or_else(|| "Missing enabled flag".to_string())?;
    let port = args
        .get("port")
        .and_then(|v| match v {
            Value::Number(n) => n.as_u64().map(|n| n as u16),
            Value::String(s) => s.trim().parse::<u16>().ok(),
            _ => None,
        })
        .unwrap_or(crate::web::DEFAULT_WEB_PORT);

    system_db::set_host_setting("web_access_enabled", &json!(enabled))?;
    system_db::set_host_setting("web_port", &json!(port))?;
    if enabled {
        system_db::set_host_setting("allow_unchecked_extension_sites", &json!(false))?;
        wzread_core::commands::settings::apply_extension_site_policy();
    }

    crate::web::apply(enabled, port)?;
    web_status().await
}
pub async fn dispatch(
    pool: Option<&DbPool>,
    _bus: &Arc<ExtensionBus>,
    is_host: bool,
    device_id: Option<i64>,
    command: &str,
    args: Value,
) -> Result<Value, String> {
    match command {
        "platform" => Ok(json!(platform_name())),

        "get_setting" => crate::ws::read_setting(pool, &args, is_host).await,
        "translate_text" => {
            let Some(pool) = pool else {
                return Err("Sign in to a profile first".to_string());
            };
            let text = args.get("text").and_then(|v| v.as_str()).unwrap_or_default();
            let from = args.get("from").and_then(|v| v.as_str()).unwrap_or_default();
            let to = args.get("to").and_then(|v| v.as_str()).unwrap_or_default();
            let api_url = args
                .get("api_url")
                .or_else(|| args.get("apiUrl"))
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let api_key = args
                .get("api_key")
                .or_else(|| args.get("apiKey"))
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let model = args.get("model").and_then(|v| v.as_str()).unwrap_or_default();
            wzread_core::commands::system::translate::translate_text(
                pool, text, from, to, api_url, api_key, model,
            )
            .await
        }
        "set_setting" => {
            require_host(is_host, "change settings")?;
            crate::ws::write_setting(pool, &args, true).await?;
            Ok(json!({ "success": true }))
        }
        "server_info" => {
            require_host(is_host, "read server info")?;
            let (url, token) = crate::info().ok_or("Server not ready")?;
            Ok(json!({ "url": url, "token": token }))
        }

        "get_app_state" => {
            let Some(pool) = pool else {
                return Ok(json!({ "initialized": true, "comic_count": 0 }));
            };
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            let initialized = SettingsService::get_setting::<String>(&conn, "app_initialized")
                .ok()
                .flatten()
                .map(|value| value == "true")
                .unwrap_or(false);
            let comics = ComicService::get_all_comics(&conn)
                .map_err(|e| e.to_string())?
                .len();
            Ok(json!({ "initialized": initialized, "comic_count": comics }))
        }
        "finish_onboarding" => {
            require_host(is_host, "finish onboarding")?;
            let pool = require_pool(pool)?;
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            SettingsService::set_setting(&conn, "app_initialized", &"true".to_string())
                .map_err(|e| e.to_string())?;
            Ok(json!({ "success": true, "runtime_enabled": true }))
        }
        "save_initial_settings" => {
            require_host(is_host, "save initial settings")?;
            let pool = require_pool(pool)?;
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            if let Some(settings) = args.get("settings").and_then(|v| v.as_object()) {
                for (key, value) in settings {
                    let _ = SettingsService::set_setting(&conn, key, value);
                }
            }
            Ok(json!({ "success": true }))
        }

        "get_storage_dir" | "get_default_storage_dir" => {
            let dir = wzread_core::paths::app_data_dir().ok_or("Storage directory unavailable")?;
            Ok(json!(dir.to_string_lossy().to_string()))
        }
        "read_text_file" => {
            require_host(is_host, "read files from the host")?;
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or_default();
            let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
            Ok(json!(text))
        }

        "theme_safe_mode" => Ok(json!(wzread_core::theme::is_safe_mode())),
        "list_custom_themes" => {
            let dir = args
                .get("dir")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            wzread_core::theme::list_custom_themes(dir).await
        }
        "activate_theme_pack" => {
            require_host(is_host, "activate theme packs")?;
            let dir = args
                .get("dir")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let folder = args
                .get("folder")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            wzread_core::theme::activate_theme_pack(dir, folder).await
        }
        "deactivate_theme_pack" => wzread_core::theme::deactivate_theme_pack().await,
        "import_theme_pack" => {
            require_host(is_host, "import theme packs")?;
            let dir = args
                .get("dir")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let folder = args
                .get("folder")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let data = args
                .get("data")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            wzread_core::theme::import_theme_pack(&dir, &folder, &data)
        }

        "get_log_dir" => Ok(json!(wzread_core::commands::database::get_log_dir().await?)),
        "list_log_files" => {
            let directory = args
                .get("directory")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| {
                    wzread_core::paths::log_dir()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default()
                });
            Ok(json!(wzread_core::commands::database::list_log_files(directory).await?))
        }
        "export_logs_to_downloads" => {
            require_host(is_host, "export host logs")?;
            Ok(json!(
                wzread_core::commands::database::export_logs_to_downloads().await?
            ))
        }
        "save_text_to_downloads" => {
            require_host(is_host, "save files on the host")?;
            let filename = args
                .get("filename")
                .and_then(|v| v.as_str())
                .unwrap_or("wzread-export.txt")
                .to_string();
            let text = args
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            Ok(json!(
                wzread_core::commands::database::save_text_to_downloads(filename, text).await?
            ))
        }
        "wipe_database_command" => {
            require_host(is_host, "wipe the database")?;
            Ok(json!(
                wzread_core::commands::database::wipe_database_command().await?
            ))
        }

        "sync_status" => {
            let pool = require_pool(pool)?;
            wzread_core::commands::sync::sync_status_value(pool).await
        }
        "sync_start_host" => {
            require_host(is_host, "start sync hosting")?;
            let pool = require_pool(pool)?;
            let port = args.get("port").and_then(|v| v.as_u64()).map(|v| v as u16);
            wzread_core::commands::sync::sync_start_host_value(pool, port).await
        }
        "sync_stop_host" => {
            require_host(is_host, "stop sync hosting")?;
            wzread_core::commands::sync::sync_stop_host_value().await
        }
        "sync_connect" => {
            require_host(is_host, "connect to sync hosts")?;
            let pool = require_pool(pool)?;
            let peer = args
                .get("peer_address")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let code = args
                .get("code")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            wzread_core::commands::sync::sync_connect_value(pool, peer, code).await
        }

        "web_status" => web_status().await,
        "web_set_access" => {
            require_host(is_host, "change network access")?;
            web_set_access(&args).await
        }
        "web_start_pairing" => {
            require_host(is_host, "create pairing codes")?;
            crate::web::create_pairing()
        }
        "web_list_devices" => {
            require_host(is_host, "list paired devices")?;
            crate::web::list_devices()
        }
        "web_revoke_device" => {
            require_host(is_host, "revoke paired devices")?;
            let id = args.get("id").and_then(|v| v.as_i64()).unwrap_or_default();
            crate::web::revoke_device(id)?;
            Ok(json!({ "success": true }))
        }

        "media_server_status" => {
            let pool = require_pool(pool)?;
            wzread_core::commands::extensions::media_server::media_server_status(pool).await
        }
        "media_server_save" => {
            let pool = require_pool(pool)?;
            let provider = args.get("provider").and_then(|v| v.as_str()).unwrap_or("none");
            let jellyfin_url = args
                .get("jellyfin_url")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let jellyfin_api_key = args
                .get("jellyfin_api_key")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            wzread_core::commands::extensions::media_server::media_server_save(
                pool,
                provider,
                jellyfin_url,
                jellyfin_api_key,
            )
        }
        "media_server_install" => {
            let pool = require_pool(pool)?.clone();
            let extension_id = args
                .get("extension_id")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let installed = tokio::task::spawn_blocking(move || {
                wzread_core::commands::extensions::media_server::install_builtin(&pool, &extension_id)
            })
            .await
            .map_err(|e| e.to_string())??;
            wzread_core::extension::ExtensionHandler::invalidate().await;
            Ok(installed)
        }
        "jellyfin_test" => {
            let pool = require_pool(pool)?;
            let url = args.get("url").and_then(|v| v.as_str()).unwrap_or_default();
            let api_key = args
                .get("api_key")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            wzread_core::commands::extensions::media_server::jellyfin_test(pool, url, api_key).await
        }
        "mangabaka_feed" => {
            let kind = args.get("kind").and_then(|v| v.as_str()).unwrap_or("comic");
            let section = args
                .get("section")
                .and_then(|v| v.as_str())
                .unwrap_or("latest");
            let page = args.get("page").and_then(|v| v.as_i64());
            let limit = args.get("limit").and_then(|v| v.as_i64());
            wzread_core::sync::tracker::api::mangabaka_feed(kind, section, page, limit).await
        }
        "mangabaka_search" => {
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let kind = args.get("kind").and_then(|v| v.as_str()).unwrap_or("comic");
            let page = args.get("page").and_then(|v| v.as_i64());
            let limit = args.get("limit").and_then(|v| v.as_i64());
            wzread_core::sync::tracker::api::mangabaka_search(query, kind, page, limit).await
        }
        "accounts_list" => wzread_core::commands::accounts::accounts_list(),
        "accounts_local" => wzread_core::accounts::local_session(),
        "accounts_create" => {
            require_host(is_host, "create profiles")?;
            let name = args.get("name").and_then(|v| v.as_str()).unwrap_or_default();
            let password = args
                .get("password")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let avatar = args.get("avatar").and_then(|v| v.as_str()).unwrap_or_default();
            wzread_core::commands::accounts::accounts_create(name, password, avatar, device_id)
        }
        "accounts_set_avatar" => {
            let session = args
                .get("session")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let data_base64 = args
                .get("data_base64")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            wzread_core::commands::accounts::accounts_set_avatar(session, data_base64)
        }
        "accounts_unlock" => {
            let id = args.get("id").and_then(|v| v.as_i64()).unwrap_or_default();
            let password = args
                .get("password")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            wzread_core::commands::accounts::accounts_unlock(id, password, device_id)
        }
        "accounts_lock" => {
            let session = args
                .get("session")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            wzread_core::commands::accounts::accounts_lock(session)
        }
        "accounts_logout" => {
            let session = args.get("session").and_then(|v| v.as_str());
            wzread_core::commands::accounts::accounts_logout(session)
        }
        "accounts_set_profile" => {
            let session = args
                .get("session")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let password = args
                .get("password")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let profile = args
                .get("profile")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            wzread_core::commands::accounts::accounts_set_profile(session, password, profile)
        }
        "accounts_get_profile" => {
            let session = args
                .get("session")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let password = args
                .get("password")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            wzread_core::commands::accounts::accounts_get_profile(session, password)
        }
        "accounts_delete" => {
            let session = args
                .get("session")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let password = args
                .get("password")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            wzread_core::commands::accounts::accounts_delete(session, password)
        }
        "install_paperback_source" => {
            require_pool(pool)?;
            let registry_url = args.get("registryUrl").or_else(|| args.get("registry_url")).and_then(|v| v.as_str()).unwrap_or_default().to_string();
            let source_id = args.get("sourceId").or_else(|| args.get("source_id")).and_then(|v| v.as_str()).unwrap_or_default().to_string();
            let confirm = args.get("confirm").and_then(|v| v.as_bool()).unwrap_or(false);
            wzread_core::commands::extensions::repositories::install_paperback_source(&registry_url, &source_id, confirm).await.map_err(|e| e.to_string())
        }
        "accounts_session_valid" => {
            let session = args
                .get("session")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            Ok(json!(wzread_core::accounts::session_account_id(session).is_some()))
        }
        "legacy_data_status" => {
            require_host(is_host, "read legacy data status")?;
            wzread_core::commands::accounts::legacy_data_status()
        }
        "legacy_data_import" => {
            require_host(is_host, "import legacy data")?;
            let session = args
                .get("session")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            wzread_core::commands::accounts::legacy_data_import(session)
        }

        other => Err(format!(
            "Command '{}' is not available over the web socket transport",
            other
        )),
    }
}