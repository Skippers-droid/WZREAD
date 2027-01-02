use serde_json::{json, Value};

use crate::accounts;
use crate::db::{DbConn, DbPool};
use crate::extension::builtin;
use crate::services::SettingsService;

pub async fn media_server_status(pool: &DbPool) -> Result<Value, String> {
    if let Err(error) = builtin::ensure_installed(pool) {
        tracing::warn!("Failed to provision built-in sources: {}", error);
    }
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
    let provider = SettingsService::get_setting::<String>(&conn, "media_server_provider")
        .map_err(|e| e.to_string())?
        .unwrap_or_else(|| "none".to_string());
    let provider = if provider == "anikoto" {
        SettingsService::set_setting(&conn, "media_server_provider", &"none")
            .map_err(|e| e.to_string())?;
        "none".to_string()
    } else {
        provider
    };
    let jellyfin_url = SettingsService::get_setting::<String>(&conn, "jellyfin_url")
        .ok()
        .flatten()
        .unwrap_or_default();
    let has_jellyfin_key = accounts::sensitive_get(pool, "jellyfin_api_key")
        .map(|value| !value.is_empty())
        .unwrap_or(false);
    Ok(json!({
        "provider": provider,
        "jellyfin_url": jellyfin_url,
        "has_jellyfin_key": has_jellyfin_key,
        "builtin_sources": builtin::installed_map(pool),
    }))
}

pub fn media_server_save(
    pool: &DbPool,
    provider: &str,
    jellyfin_url: &str,
    jellyfin_api_key: &str,
) -> Result<Value, String> {
    let provider = match provider.trim().to_ascii_lowercase().as_str() {
        "jellyfin" => "jellyfin",
        "animeheaven" => "animeheaven",
        "allanime" => "allanime",
        _ => "none",
    };
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
    SettingsService::set_setting(&conn, "media_server_provider", &provider.to_string())
        .map_err(|e| e.to_string())?;
    if provider == "jellyfin" || !jellyfin_url.trim().is_empty() {
        SettingsService::set_setting(&conn, "jellyfin_url", &jellyfin_url.trim().to_string())
            .map_err(|e| e.to_string())?;
    }
    if !jellyfin_api_key.trim().is_empty() {
        accounts::sensitive_set(pool, "jellyfin_api_key", jellyfin_api_key.trim())?;
    }
    if let Some(builtin_source) = builtin::find(provider) {
        builtin::activate(pool, builtin_source)?;
    }
    Ok(json!({ "success": true }))
}

pub fn install_builtin(pool: &DbPool, extension_id: &str) -> Result<Value, String> {
    let builtin_source =
        builtin::find(extension_id).ok_or_else(|| "Unknown built-in source".to_string())?;
    builtin::activate(pool, builtin_source)
}

pub async fn jellyfin_test(pool: &DbPool, url: &str, api_key: &str) -> Result<Value, String> {
    let base = url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("Jellyfin URL is required".to_string());
    }
    let mut key = api_key.trim().to_string();
    if key.is_empty() {
        key = accounts::sensitive_get(pool, "jellyfin_api_key").unwrap_or_default();
    }
    let client = crate::http_client::get_client(pool);
    let info = client
        .get(format!("{}/System/Info/Public", base))
        .send()
        .await
        .map_err(|e| format!("Connection failed: {}", e))?;
    if !info.status().is_success() {
        return Err(format!("Jellyfin returned HTTP {}", info.status()));
    }
    let info_json: Value = info.json().await.unwrap_or(Value::Null);
    let server_name = info_json
        .get("ServerName")
        .and_then(|v| v.as_str())
        .unwrap_or("Jellyfin")
        .to_string();
    let version = info_json
        .get("Version")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let mut authenticated = false;
    if !key.is_empty() {
        let users = client
            .get(format!("{}/Users", base))
            .header("X-Emby-Token", &key)
            .send()
            .await
            .map_err(|e| format!("Connection failed: {}", e))?;
        if !users.status().is_success() {
            return Err(format!(
                "Jellyfin rejected the API key (HTTP {})",
                users.status()
            ));
        }
        authenticated = true;
    }
    Ok(json!({
        "success": true,
        "server_name": server_name,
        "version": version,
        "authenticated": authenticated,
    }))
}
