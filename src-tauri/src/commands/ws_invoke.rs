use std::sync::Arc;

use serde_json::{json, Value};

use crate::db::{DbConn, DbPool};
use crate::extension::bus::ExtensionBus;
use crate::services::{ComicService, SettingsService};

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

pub async fn web_status(pool: &DbPool) -> Result<Value, String> {
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
    let enabled = SettingsService::get_setting::<Value>(&conn, "web_access_enabled")
        .ok()
        .flatten()
        .and_then(|v| match v {
            Value::Bool(b) => Some(b),
            Value::String(s) => Some(s == "true"),
            _ => None,
        })
        .unwrap_or(false);
    let configured_port = SettingsService::get_setting::<Value>(&conn, "web_port")
        .ok()
        .flatten()
        .and_then(|v| match v {
            Value::Number(n) => n.as_u64().map(|n| n as u16),
            Value::String(s) => s.trim().parse::<u16>().ok(),
            _ => None,
        })
        .unwrap_or(crate::server::web::DEFAULT_WEB_PORT);
    let running_port = crate::server::web::running_port();
    let ip = crate::server::auth::primary_lan_ip()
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

pub async fn web_set_access(pool: &DbPool, args: &Value) -> Result<Value, String> {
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
        .unwrap_or(crate::server::web::DEFAULT_WEB_PORT);

    {
        let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
        SettingsService::set_setting(&conn, "web_access_enabled", &enabled)
            .map_err(|e| e.to_string())?;
        SettingsService::set_setting(&conn, "web_port", &port).map_err(|e| e.to_string())?;
        if enabled {
            SettingsService::set_setting(&conn, "allow_unchecked_extension_sites", &false)
                .map_err(|e| e.to_string())?;
            crate::commands::settings::apply_extension_site_policy(&conn);
        }
    }

    crate::server::web::apply(pool, enabled, port)?;
    web_status(pool).await
}

pub async fn dispatch(
    pool: &DbPool,
    _bus: &Arc<ExtensionBus>,
    is_host: bool,
    command: &str,
    args: Value,
) -> Result<Value, String> {
    let ctx = || {
        crate::server::context().ok_or_else(|| "Server context unavailable".to_string())
    };

    match command {
        "platform" => Ok(json!(platform_name())),

        "get_setting" => {
            let ctx = ctx()?;
            crate::server::ws::read_setting(ctx, &args, is_host).await
        }
        "set_setting" => {
            require_host(is_host, "change settings")?;
            let ctx = ctx()?;
            crate::server::ws::write_setting(ctx, &args, true).await?;
            Ok(json!({ "success": true }))
        }
        "server_info" => {
            require_host(is_host, "read server info")?;
            let (url, token) = crate::server::info().ok_or("Server not ready")?;
            Ok(json!({ "url": url, "token": token }))
        }

        "get_app_state" => {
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
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            SettingsService::set_setting(&conn, "app_initialized", &"true".to_string())
                .map_err(|e| e.to_string())?;
            Ok(json!({ "success": true, "runtime_enabled": true }))
        }
        "save_initial_settings" => {
            require_host(is_host, "save initial settings")?;
            let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
            if let Some(settings) = args.get("settings").and_then(|v| v.as_object()) {
                for (key, value) in settings {
                    let _ = SettingsService::set_setting(&conn, key, value);
                }
            }
            Ok(json!({ "success": true }))
        }

        "get_storage_dir" | "get_default_storage_dir" => {
            let dir = crate::paths::app_data_dir().ok_or("Storage directory unavailable")?;
            Ok(json!(dir.to_string_lossy().to_string()))
        }
        "read_text_file" => {
            require_host(is_host, "read files from the host")?;
            let path = args.get("path").and_then(|v| v.as_str()).unwrap_or_default();
            let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
            Ok(json!(text))
        }

        "theme_safe_mode" => Ok(json!(crate::commands::theme::is_safe_mode())),
        "list_custom_themes" => {
            let dir = args
                .get("dir")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            crate::commands::theme::list_custom_themes(dir).await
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
            crate::commands::theme::activate_theme_pack(dir, folder).await
        }
        "deactivate_theme_pack" => crate::commands::theme::deactivate_theme_pack().await,

        "get_log_dir" => Ok(json!(crate::commands::database::get_log_dir().await?)),
        "list_log_files" => {
            let directory = args
                .get("directory")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| {
                    crate::paths::log_dir()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default()
                });
            Ok(json!(crate::commands::database::list_log_files(directory).await?))
        }
        "export_logs_to_downloads" => {
            require_host(is_host, "export host logs")?;
            Ok(json!(
                crate::commands::database::export_logs_to_downloads().await?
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
                crate::commands::database::save_text_to_downloads(filename, text).await?
            ))
        }
        "wipe_database_command" => {
            require_host(is_host, "wipe the database")?;
            Ok(json!(
                crate::commands::database::wipe_database_command().await?
            ))
        }

        "sync_status" => crate::commands::sync::sync_status_value(pool).await,
        "sync_start_host" => {
            require_host(is_host, "start sync hosting")?;
            let port = args.get("port").and_then(|v| v.as_u64()).map(|v| v as u16);
            crate::commands::sync::sync_start_host_value(pool, port).await
        }
        "sync_stop_host" => {
            require_host(is_host, "stop sync hosting")?;
            crate::commands::sync::sync_stop_host_value().await
        }
        "sync_connect" => {
            require_host(is_host, "connect to sync hosts")?;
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
            crate::commands::sync::sync_connect_value(pool, peer, code).await
        }

        "web_status" => web_status(pool).await,
        "web_set_access" => {
            require_host(is_host, "change network access")?;
            web_set_access(pool, &args).await
        }
        "web_start_pairing" => {
            require_host(is_host, "create pairing codes")?;
            crate::server::web::create_pairing(pool)
        }
        "web_list_devices" => {
            require_host(is_host, "list paired devices")?;
            crate::server::web::list_devices(pool)
        }
        "web_revoke_device" => {
            require_host(is_host, "revoke paired devices")?;
            let id = args.get("id").and_then(|v| v.as_i64()).unwrap_or_default();
            crate::server::web::revoke_device(pool, id)?;
            Ok(json!({ "success": true }))
        }

        "accounts_list" => crate::commands::accounts::accounts_list(pool),
        "accounts_create" => {
            let name = args.get("name").and_then(|v| v.as_str()).unwrap_or_default();
            let password = args
                .get("password")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let avatar = args.get("avatar").and_then(|v| v.as_str()).unwrap_or_default();
            crate::commands::accounts::accounts_create(pool, name, password, avatar)
        }
        "accounts_set_avatar" => {
            let id = args.get("id").and_then(|v| v.as_i64()).unwrap_or_default();
            let source_path = args
                .get("source_path")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            crate::commands::accounts::accounts_set_avatar(pool, id, source_path)
        }
        "accounts_unlock" => {
            let id = args.get("id").and_then(|v| v.as_i64()).unwrap_or_default();
            let password = args
                .get("password")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            crate::commands::accounts::accounts_unlock(pool, id, password)
        }
        "accounts_lock" => {
            let session = args
                .get("session")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            crate::commands::accounts::accounts_lock(session)
        }
        "accounts_logout" => crate::commands::accounts::accounts_logout(),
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
            crate::commands::accounts::accounts_set_profile(pool, session, password, profile)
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
            crate::commands::accounts::accounts_get_profile(pool, session, password)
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
            crate::commands::accounts::accounts_delete(pool, session, password)
        }

        other => Err(format!(
            "Command '{}' is not available over the web socket transport",
            other
        )),
    }
}