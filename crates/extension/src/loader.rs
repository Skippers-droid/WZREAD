use crate::models::{Manifest, ManifestExtension};
use anyhow::Result;
use reqwest;
use serde::Deserialize;
use tracing::debug;

const KEIYOUSHI_SIGNING_KEY_LEN: usize = 64;

#[derive(Debug, Deserialize)]
struct SuwayomiIndex {
    #[serde(rename = "signingKey")]
    signing_key: Option<String>,
    #[serde(rename = "extensionList")]
    extension_list: Option<SuwayomiExtensionList>,
}

#[derive(Debug, Deserialize)]
struct SuwayomiExtensionList {
    #[serde(default)]
    extensions: Vec<SuwayomiExtension>,
}

#[derive(Debug, Deserialize)]
struct SuwayomiExtension {
    name: String,
    #[serde(rename = "packageName")]
    package_name: Option<String>,
    #[serde(rename = "versionName")]
    version_name: Option<String>,
    #[serde(default)]
    version_code: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    content_warning: Option<String>,
    #[serde(default)]
    sources: Option<Vec<SuwayomiSource>>,
    #[serde(default)]
    resources: Option<SuwayomiResources>,
    #[serde(default)]
    site: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SuwayomiSource {
    #[serde(default)]
    #[allow(dead_code)]
    name: Option<String>,
    #[serde(rename = "homeUrl")]
    #[serde(default)]
    home_url: Option<String>,
    #[serde(default)]
    url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SuwayomiResources {
    #[serde(rename = "jarUrl")]
    jar_url: Option<String>,
    #[serde(rename = "iconUrl")]
    icon_url: Option<String>,
    #[serde(default)]
    site: Option<String>,
}

fn suwayomi_to_manifest_extension(raw: &SuwayomiExtension) -> Option<ManifestExtension> {
    let package_name = raw.package_name.clone().unwrap_or_default();
    if package_name.is_empty() {
        return None;
    }
    let version = raw
        .version_name
        .clone()
        .or_else(|| raw.version_code.clone())
        .unwrap_or_default();
    if version.is_empty() {
        return None;
    }
    let resources = raw.resources.as_ref()?;
    let jar_url = resources.jar_url.clone()?;
    if jar_url.is_empty() {
        return None;
    }
    let icon = resources.icon_url.clone().or_else(|| raw.icon.clone());

    let site = raw
            .site
            .clone()
            .or_else(|| resources.site.clone())
            .or_else(|| {
                raw.sources
                    .as_ref()
                    .and_then(|sources| {
                        sources.iter().find_map(|s| {
                            s.home_url
                                .clone()
                                .or_else(|| s.url.clone())
                                .map(|u| u.trim().to_string())
                                .filter(|u| !u.is_empty())
                        })
                    })
            })
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

    let sites: Vec<String> = site.clone().into_iter().collect();
    let sites = if sites.is_empty() { None } else { Some(sites) };

    Some(ManifestExtension {
        id: Some(package_name),
        name: raw.name.clone(),
        version,
        description: raw
            .description
            .clone()
            .or_else(|| raw.content_warning.clone()),
        author: None,
        cover: icon.clone(),
        script_path: Some(jar_url.clone()),
        executable_path: None,
        wasm_path: None,
        icon,
        platform: None,
        kind: Some("comic".to_string()),
        sha256: None,
        jar_url: Some(jar_url.clone()),
        site: site.clone(),
        sites,
        content_warning: raw.content_warning.clone(),
    })
}

pub fn parse_manifest_body(body: &str) -> Result<Manifest> {
    if let Ok(manifest) = serde_json::from_str::<Manifest>(body) {
        return Ok(manifest);
    }
    let index: SuwayomiIndex = serde_json::from_str(body).map_err(|e| {
        anyhow::anyhow!(
            "response body is neither a WZRead manifest nor a Suwayomi index: {}",
            e
        )
    })?;
    let signing_key = index.signing_key.as_deref().unwrap_or("");
    if signing_key.len() != KEIYOUSHI_SIGNING_KEY_LEN
        || !signing_key.chars().all(|c| c.is_ascii_hexdigit())
    {
        return Err(anyhow::anyhow!(
            "response has no valid signingKey and no top-level extensions field"
        ));
    }
    let suwayomi_index = index
        .extension_list
        .ok_or_else(|| anyhow::anyhow!("index has no extensionList"))?;
    let manifest = Manifest {
        extensions: suwayomi_index
            .extensions
            .iter()
            .filter_map(suwayomi_to_manifest_extension)
            .collect(),
    };
    if manifest.extensions.is_empty() {
        return Err(anyhow::anyhow!("index listed no usable extensions"));
    }
    Ok(manifest)
}

pub async fn fetch_manifest(source_path: &str) -> Result<Manifest> {
    debug!("Fetching manifest from: {}", source_path);
    let response = reqwest::get(source_path).await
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
    if trimmed.starts_with("eu.kanade.tachiyomi.extension.") {
        return trimmed.to_string();
    }
    trimmed.to_lowercase().replace(' ', "")
}

pub fn manifest_extension_aliases(ext: &ManifestExtension) -> Vec<String> {
    let mut aliases = vec![manifest_extension_id(ext), normalize_id(&ext.name)];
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

pub fn find_extension_in_suwayomi<'a>(
    manifest: &'a Manifest,
    package_name: &str,
) -> Option<&'a ManifestExtension> {
    manifest.extensions.iter().find(|e| {
        e.id.as_deref() == Some(package_name)
            || manifest_extension_id(e) == package_name
            || e.name == package_name
    })
}
