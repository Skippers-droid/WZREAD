use super::models::{Manifest, ManifestExtension};
use anyhow::Result;
use reqwest;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tracing::debug;

const MANIFEST_CACHE_TTL: Duration = Duration::from_secs(120);

fn manifest_cache() -> &'static Mutex<HashMap<String, (Instant, Manifest)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (Instant, Manifest)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn invalidate_manifest_cache() {
    if let Ok(mut guard) = manifest_cache().lock() {
        guard.clear();
    }
}

pub fn parse_manifest_body(body: &str) -> Result<Manifest> {
    if let Ok(manifest) = serde_json::from_str::<Manifest>(body) {
        return Ok(manifest);
    }
    parse_keiyoushi_body(body)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeiyoushiIndex {
    extension_list: KeiyoushiExtensionList,
}

#[derive(serde::Deserialize)]
struct KeiyoushiExtensionList {
    extensions: Vec<KeiyoushiExtension>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeiyoushiExtension {
    name: String,
    #[serde(default)]
    package_name: Option<String>,
    #[serde(default)]
    version_name: Option<String>,
    #[serde(default)]
    content_warning: Option<String>,
    #[serde(default)]
    resources: KeiyoushiResources,
    #[serde(default)]
    sources: Vec<KeiyoushiSource>,
}

#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct KeiyoushiResources {
    #[serde(default)]
    icon_url: Option<String>,
    #[serde(default)]
    jar_url: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeiyoushiSource {
    #[serde(default)]
    home_url: Option<String>,
}

pub fn unwrap_manifest_url(value: &str) -> String {
    let trimmed = value.trim();
    if let Some(rest) = trimmed.strip_prefix("@url:`") {
        if let Some(end) = rest.rfind('`') {
            return rest[..end].trim().to_string();
        }
    }
    trimmed.to_string()
}

fn parse_keiyoushi_body(body: &str) -> Result<Manifest> {
    let index: KeiyoushiIndex = serde_json::from_str(body).map_err(|e| {
        anyhow::anyhow!("response body is neither a WZRead nor a Keiyoushi manifest: {}", e)
    })?;
    let extensions = index
        .extension_list
        .extensions
        .into_iter()
        .map(|ext| {
            let site = ext
                .sources
                .into_iter()
                .find_map(|s| s.home_url.map(|u| unwrap_manifest_url(&u)));
            ManifestExtension {
                id: ext.package_name,
                name: ext.name,
                version: ext.version_name.unwrap_or_default(),
                description: None,
                author: None,
                cover: ext.resources.icon_url.as_deref().map(unwrap_manifest_url),
                script_path: None,
                executable_path: None,
                wasm_path: None,
                icon: ext.resources.icon_url.as_deref().map(unwrap_manifest_url),
                platform: None,
                kind: None,
                sha256: None,
                site: site.clone(),
                sites: site.map(|s| vec![s]),
                jar_url: ext.resources.jar_url.as_deref().map(unwrap_manifest_url),
                content_warning: ext.content_warning,
            }
        })
        .collect();
    Ok(Manifest { extensions })
}

fn manifest_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .pool_idle_timeout(Duration::from_secs(90))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

pub async fn fetch_manifest(source_path: &str) -> Result<Manifest> {
    debug!("Fetching manifest from: {}", source_path);
    if let Ok(guard) = manifest_cache().lock() {
        if let Some((at, manifest)) = guard.get(source_path) {
            if at.elapsed() < MANIFEST_CACHE_TTL {
                return Ok(manifest.clone());
            }
        }
    }

    let response = manifest_client().get(source_path).send().await
        .map_err(|e| anyhow::anyhow!("Failed to connect to manifest source {}: {}. On Android, manifest sources behind Cloudflare may not be reachable without the desktop proxy transport.", source_path, e))?;

    if !response.status().is_success() {
        return Err(anyhow::anyhow!("Failed to fetch manifest from {}: HTTP {} ({}). On Android, manifest sources behind Cloudflare may return errors that the desktop proxy transport would bypass.", source_path, response.status(), response.status().canonical_reason().unwrap_or("unknown")));
    }

    let body = response
        .text()
        .await
        .map_err(|e| anyhow::anyhow!("Failed to read manifest body from {}: {}", source_path, e))?;
    let manifest = parse_manifest_body(&body)
        .map_err(|e| anyhow::anyhow!("Failed to parse manifest from {}: {}", source_path, e))?;
    if let Ok(mut guard) = manifest_cache().lock() {
        guard.insert(source_path.to_string(), (Instant::now(), manifest.clone()));
    }
    Ok(manifest)
}

pub fn manifest_extension_id(ext: &ManifestExtension) -> String {
    if let Some(id) = ext.id.as_deref().map(str::trim).filter(|id| !id.is_empty()) {
        if id.starts_with("eu.kanade.tachiyomi.extension.") {
            return id.to_string();
        }
        return sanitize_dir_name(id);
    }
    sanitize_dir_name(&ext.name)
}
pub fn sanitize_dir_name(raw: &str) -> String {
    let id = raw
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
        .collect::<String>();

    if id == "." || id == ".." || id.starts_with('.') || id.is_empty() {
        return "extension".to_string();
    }

    id
}

fn normalize_id(value: &str) -> String {
    let trimmed = value.trim();
    let unprefixed = trimmed
        .strip_prefix("tachiyomi:")
        .or_else(|| trimmed.strip_prefix("mihon:"))
        .unwrap_or(trimmed);
    if unprefixed.starts_with("eu.kanade.tachiyomi.extension.") {
        return unprefixed.to_string();
    }
    unprefixed.to_lowercase().replace(' ', "")
}

pub fn manifest_extension_aliases(ext: &ManifestExtension) -> Vec<String> {
    let base_id = manifest_extension_id(ext);
    let mut aliases = vec![
        base_id.clone(),
        normalize_id(&ext.name),
        format!("tachiyomi:{}", base_id),
        format!("mihon:{}", base_id),
    ];
    aliases.sort();
    aliases.dedup();
    aliases
}

pub fn extension_matches_id(ext: &ManifestExtension, extension_id: &str) -> bool {
    let target = normalize_id(extension_id);
    manifest_extension_aliases(ext).iter().any(|a| a == &target)
}

pub fn stored_extension_matches_manifest(
    stored_id: &str,
    stored_name: &str,
    ext: &ManifestExtension,
) -> bool {
    extension_matches_id(ext, stored_id) || normalize_id(stored_name) == normalize_id(&ext.name)
}

pub fn find_extension_in_manifest<'a>(
    manifest: &'a Manifest,
    extension_id: &str,
) -> Option<&'a ManifestExtension> {
    manifest
        .extensions
        .iter()
        .find(|e| extension_matches_id(e, extension_id))
}
