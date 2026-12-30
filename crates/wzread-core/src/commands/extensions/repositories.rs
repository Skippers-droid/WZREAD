use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;

use wzsource::runtime::aidoku::package;
use wzsource::runtime::lnreader::{LnReaderEntry, LNREADER_DEFAULT_REPO_URL};
use wzsource::runtime::paperback;

pub fn aidoku_root() -> PathBuf {
    crate::paths::extensions_dir()
        .unwrap_or_default()
        .join("aidoku")
}

pub fn paperback_index_path() -> PathBuf {
    crate::paths::extensions_dir()
        .unwrap_or_default()
        .join("paperback")
        .join("sources.json")
}

pub fn lnreader_index_path() -> PathBuf {
    crate::paths::extensions_dir()
        .unwrap_or_default()
        .join("lnreader")
        .join("sources.json")
}

pub fn is_lnreader_link(link: &str) -> bool {
    link.trim().starts_with("lnreader:")
}

pub fn is_aidoku_link(link: &str) -> bool {
    link.trim().starts_with("aidoku:")
}

pub fn is_external_source_link(link: &str) -> bool {
    is_lnreader_link(link) || is_aidoku_link(link)
}

fn normalize_lnreader_url(url: &str) -> String {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("github.com/lnreader/lnreader-plugins") {
        if lower.ends_with(".json") {
            return trimmed.to_string();
        }
        return LNREADER_DEFAULT_REPO_URL.to_string();
    }
    trimmed.to_string()
}

pub fn lnreader_manifest_url(link: &str) -> String {
    let raw = link.trim().strip_prefix("lnreader:").unwrap_or(link.trim());
    normalize_lnreader_url(raw)
}

pub fn aidoku_manifest_url(link: &str) -> String {
    link.trim()
        .strip_prefix("aidoku:")
        .unwrap_or(link.trim())
        .to_string()
}

pub async fn fetch_lnreader_entries(link: &str) -> Result<Vec<LnReaderEntry>> {
    let url = lnreader_manifest_url(link);
    package::require_https(&url)?;
    let bytes = wzsource::net::fetch_simple(&url, 8 * 1024 * 1024).await?;
    serde_json::from_slice(&bytes)
        .map_err(|e| anyhow!("Invalid LNReader plugin list: {}", e))
}

fn installed_lnreader_ids() -> HashSet<String> {
    let Ok(bytes) = std::fs::read(lnreader_index_path()) else {
        return HashSet::new();
    };
    serde_json::from_slice::<serde_json::Map<String, Value>>(&bytes)
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default()
}

fn installed_aidoku_ids() -> HashSet<String> {
    let mut ids = HashSet::new();
    let root = aidoku_root();
    if let Ok(entries) = std::fs::read_dir(&root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Ok(bytes) = std::fs::read(path.join("source.json")) else {
                continue;
            };
            if let Ok(manifest) =
                serde_json::from_slice::<package::SourceManifest>(&bytes)
            {
                ids.insert(manifest.info.id);
            }
        }
    }
    ids
}

pub async fn lnreader_catalog_entries(
    source_name: &str,
    source_id: i64,
    link: &str,
) -> Vec<Value> {
    let entries = match fetch_lnreader_entries(link).await {
        Ok(entries) => entries,
        Err(e) => {
            tracing::warn!("Failed to fetch LNReader source list: {}", e);
            return Vec::new();
        }
    };
    let installed = installed_lnreader_ids();
    entries
        .iter()
        .map(|entry| {
            let is_installed = installed.contains(&entry.id);
            json!({
                "id": format!("lnreader:{}", entry.id),
                "extension_id": format!("lnreader:{}", entry.id),
                "name": entry.name,
                "version": entry.version,
                "description": "LNReader plugin",
                "author": "LNReader",
                "cover": entry.icon_url,
                "is_active": is_installed,
                "is_loaded": is_installed,
                "download_status": if is_installed { "completed" } else { "not_downloaded" },
                "source_name": source_name,
                "source_id": source_id,
                "kind": "novel",
                "extension_type": "lnreader",
                "is_nsfw": false,
            })
        })
        .collect()
}

pub async fn install_lnreader_plugin(extension_id: &str, source_link: Option<&str>) -> Result<Value> {
    let plugin_id = extension_id
        .trim()
        .strip_prefix("lnreader:")
        .ok_or_else(|| anyhow!("Invalid LNReader extension id"))?;
    let link = source_link
        .ok_or_else(|| anyhow!("No LNReader source is configured for this plugin"))?;
    let entries = fetch_lnreader_entries(link).await?;
    let entry = entries
        .into_iter()
        .find(|e| e.id.eq_ignore_ascii_case(plugin_id))
        .ok_or_else(|| anyhow!("LNReader plugin '{}' was not found in the source list", plugin_id))?;
    let path = lnreader_index_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut map: serde_json::Map<String, Value> = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    map.insert(entry.id.clone(), serde_json::to_value(&entry)?);
    std::fs::write(&path, serde_json::to_vec_pretty(&Value::Object(map))?)?;
    crate::commands::source::invalidate_catalog_cache();
    Ok(json!({
        "success": true,
        "extension_id": format!("lnreader:{}", entry.id),
        "name": entry.name,
        "message": "LNReader plugin installed",
    }))
}

pub fn uninstall_lnreader_plugin(extension_id: &str) -> Result<()> {
    let plugin_id = extension_id
        .trim()
        .strip_prefix("lnreader:")
        .unwrap_or(extension_id.trim());
    let path = lnreader_index_path();
    if !path.exists() {
        return Ok(());
    }
    let mut map: serde_json::Map<String, Value> = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    map.remove(plugin_id);
    std::fs::write(&path, serde_json::to_vec_pretty(&Value::Object(map))?)?;
    crate::commands::source::invalidate_catalog_cache();
    Ok(())
}

pub async fn aidoku_catalog_entries(
    source_name: &str,
    source_id: i64,
    link: &str,
    allow_adult: bool,
) -> Vec<Value> {
    let url = aidoku_manifest_url(link);
    if let Err(e) = package::require_https(&url) {
        tracing::warn!("Invalid Aidoku source list URL: {}", e);
        return Vec::new();
    }
    let bytes = match wzsource::net::fetch_simple(&url, 4 * 1024 * 1024).await {
        Ok(bytes) => bytes,
        Err(e) => {
            tracing::warn!("Failed to fetch Aidoku source list: {}", e);
            return Vec::new();
        }
    };
    let body = String::from_utf8_lossy(&bytes);
    let entries = match package::parse_source_list(&body, &url) {
        Ok(entries) => entries,
        Err(e) => {
            tracing::warn!("Invalid Aidoku source list: {}", e);
            return Vec::new();
        }
    };
    let installed = installed_aidoku_ids();
    let mut out = Vec::new();
    for entry in entries {
        let rating = entry.content_rating.unwrap_or(0);
        if rating >= 2 && !allow_adult {
            continue;
        }
        let is_installed = installed.contains(&entry.id);
        out.push(json!({
            "id": format!("aidoku:{}", entry.id),
            "extension_id": format!("aidoku:{}", entry.id),
            "name": entry.name,
            "version": entry.version.to_string(),
            "description": "Aidoku source",
            "author": "Aidoku",
            "cover": entry.resolved_icon_url,
            "is_active": is_installed,
            "is_loaded": is_installed,
            "download_status": if is_installed { "completed" } else { "not_downloaded" },
            "source_name": source_name,
            "source_id": source_id,
            "kind": "comic",
            "extension_type": "aidoku",
            "is_nsfw": rating >= 2,
        }));
    }
    out
}

pub async fn install_aidoku_extension(extension_id: &str, source_link: Option<&str>) -> Result<Value> {
    let source_id = extension_id
        .trim()
        .strip_prefix("aidoku:")
        .ok_or_else(|| anyhow!("Invalid Aidoku extension id"))?;
    let link = source_link
        .ok_or_else(|| anyhow!("No Aidoku source is configured for this extension"))?;
    let url = aidoku_manifest_url(link);
    package::require_https(&url)?;
    let bytes = wzsource::net::fetch_simple(&url, 4 * 1024 * 1024).await?;
    let body = String::from_utf8_lossy(&bytes);
    let entries = package::parse_source_list(&body, &url)?;
    let entry = entries
        .into_iter()
        .find(|e| e.id.eq_ignore_ascii_case(source_id))
        .ok_or_else(|| anyhow!("Aidoku source '{}' was not found in the source list", source_id))?;
    let pkg_bytes = package::download_package(&entry.resolved_download_url).await?;
    let (package, dir) = package::install_from_bytes(&aidoku_root(), &pkg_bytes)?;
    crate::commands::source::invalidate_catalog_cache();
    Ok(json!({
        "success": true,
        "extension_id": format!("aidoku:{}", package.source.info.id),
        "name": package.source.info.name,
        "size": package.size,
        "sha256": package.sha256,
        "directory": dir.display().to_string(),
        "message": "Aidoku source installed",
    }))
}

pub fn uninstall_aidoku_extension(extension_id: &str) -> Result<()> {
    let id = extension_id
        .trim()
        .strip_prefix("aidoku:")
        .unwrap_or(extension_id.trim());
    let dir = aidoku_root().join(wzsource::runtime::aidoku::sanitize_source_id(id));
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    crate::commands::source::invalidate_catalog_cache();
    Ok(())
}

pub async fn install_paperback_source(
    registry_url: &str,
    source_id: &str,
    confirm: bool,
) -> Result<Value> {
    let entries = paperback::fetch_versioning(registry_url).await?;
    let entry = entries
        .iter()
        .find(|e| e.id.eq_ignore_ascii_case(source_id))
        .ok_or_else(|| anyhow!("Source '{}' was not found in the Paperback registry", source_id))?;
    let preview = json!({
        "id": entry.id,
        "source_id": format!("paperback:{}", entry.id),
        "name": entry.name,
        "version": entry.version,
        "language": entry.language,
        "content_rating": entry.content_rating,
        "script_url": entry.resolved_script_url,
    });
    if !confirm {
        return Ok(json!({
            "preview": preview,
            "requires_confirmation": true,
            "note": "The bundle is loaded from the registry at runtime and is not copied into WZRead",
        }));
    }
    let path = paperback_index_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut map: serde_json::Map<String, Value> = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    map.insert(
        entry.id.clone(),
        json!({
            "id": entry.id,
            "name": entry.name,
            "description": entry.description,
            "version": entry.version,
            "icon_url": entry.resolved_icon_url,
            "language": entry.language,
            "content_rating": entry.content_rating,
            "script_url": entry.resolved_script_url,
            "registry_url": registry_url,
        }),
    );
    std::fs::write(&path, serde_json::to_vec_pretty(&Value::Object(map))?)?;
    crate::commands::source::invalidate_catalog_cache();
    Ok(json!({ "preview": preview, "installed": true }))
}
pub async fn lnreader_extension_info(extension_id: &str, source_link: &str) -> Result<Value> {
    let plugin_id = extension_id
        .trim()
        .strip_prefix("lnreader:")
        .unwrap_or(extension_id.trim());
    let entries = fetch_lnreader_entries(source_link).await?;
    let entry = entries
        .into_iter()
        .find(|e| e.id.eq_ignore_ascii_case(plugin_id))
        .ok_or_else(|| anyhow!("LNReader plugin '{}' was not found in the source list", plugin_id))?;
    let installed = installed_lnreader_ids().contains(&entry.id);
    Ok(json!({
        "id": format!("lnreader:{}", entry.id),
        "name": entry.name,
        "version": entry.version,
        "description": "LNReader plugin",
        "author": "LNReader",
        "cover": entry.icon_url,
        "kind": "novel",
        "is_active": installed,
        "download_status": if installed { "completed" } else { "not_downloaded" },
        "extension_type": "lnreader",
    }))
}

pub async fn aidoku_extension_info(
    extension_id: &str,
    source_link: &str,
    allow_adult: bool,
) -> Result<Value> {
    let url = aidoku_manifest_url(source_link);
    package::require_https(&url)?;
    let bytes = wzsource::net::fetch_simple(&url, 4 * 1024 * 1024).await?;
    let body = String::from_utf8_lossy(&bytes);
    let entries = package::parse_source_list(&body, &url)?;
    let source_id = extension_id
        .trim()
        .strip_prefix("aidoku:")
        .unwrap_or(extension_id.trim());
    let entry = entries
        .into_iter()
        .find(|e| e.id.eq_ignore_ascii_case(source_id))
        .ok_or_else(|| anyhow!("Aidoku source '{}' was not found in the source list", source_id))?;
    let rating = entry.content_rating.unwrap_or(0);
    if rating >= 2 && !allow_adult {
        return Err(anyhow!("Aidoku source '{}' is hidden by content rating", source_id));
    }
    let installed = installed_aidoku_ids().contains(&entry.id);
    Ok(json!({
        "id": format!("aidoku:{}", entry.id),
        "name": entry.name,
        "version": entry.version.to_string(),
        "description": "Aidoku source",
        "author": "Aidoku",
        "cover": entry.resolved_icon_url,
        "kind": "comic",
        "is_active": installed,
        "download_status": if installed { "completed" } else { "not_downloaded" },
        "extension_type": "aidoku",
        "is_nsfw": rating >= 2,
    }))
}
