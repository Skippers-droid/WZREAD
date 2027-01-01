use anyhow::{bail, Context, Result};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Read;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArtifactKind {
    Apk,
    Jar,
    Dex,
    Unknown,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExtensionDescriptor {
    pub id: String,
    pub name: String,
    pub version: String,
    pub icon_url: Option<String>,
    pub artifact_url: Option<String>,
    pub artifact_kind: ArtifactKind,
    pub sha256: Option<String>,
    pub home_url: Option<String>,
    pub source_id: Option<String>,
}

impl Default for ExtensionDescriptor {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            version: String::new(),
            icon_url: None,
            artifact_url: None,
            artifact_kind: ArtifactKind::Unknown,
            sha256: None,
            home_url: None,
            source_id: None,
        }
    }
}

pub fn parse_extension_index(body: &str) -> Result<Vec<ExtensionDescriptor>> {
    let root: Value = serde_json::from_str(body).context("extension index is not valid JSON")?;
    let extensions = find_extensions(&root)
        .ok_or_else(|| anyhow::anyhow!("extension index has no extensions array"))?;
    let mut result = Vec::with_capacity(extensions.len());
    for extension in extensions {
        result.push(parse_extension(extension)?);
    }
    Ok(result)
}

pub fn fetch_extension_index(
    client: &Client,
    url: &str,
    max_bytes: usize,
) -> Result<Vec<ExtensionDescriptor>> {
    crate::host::validate_url(url, false)?;
    let response = client
        .get(url)
        .send()
        .context("failed to fetch extension index")?;
    crate::host::validate_url(response.url().as_str(), false)?;
    if !response.status().is_success() {
        bail!("extension index returned HTTP {}", response.status());
    }
    let mut body = Vec::new();
    response
        .take(max_bytes as u64 + 1)
        .read_to_end(&mut body)
        .context("failed to read extension index")?;
    if body.len() > max_bytes {
        bail!("extension index exceeds the {} byte limit", max_bytes);
    }
    let body = String::from_utf8(body).context("extension index is not UTF-8")?;
    let mut descriptors = parse_extension_index(&body)?;
    if let Ok(base) = reqwest::Url::parse(url) {
        for descriptor in &mut descriptors {
            descriptor.artifact_url = descriptor.artifact_url.as_deref().map(|value| {
                base.join(&clean_url(value))
                    .map(|url| url.to_string())
                    .unwrap_or_else(|_| clean_url(value).to_string())
            });
            descriptor.icon_url = descriptor.icon_url.as_deref().map(|value| {
                base.join(&clean_url(value))
                    .map(|url| url.to_string())
                    .unwrap_or_else(|_| clean_url(value).to_string())
            });
        }
    }
    Ok(descriptors)
}

fn find_extensions(root: &Value) -> Option<&Vec<Value>> {
    if let Some(values) = root.as_array() {
        return Some(values);
    }
    for pointer in [
        "/extensions",
        "/extensionList/extensions",
        "/extension_list/extensions",
        "/data/extensions",
        "/result/extensions",
    ] {
        if let Some(values) = root.pointer(pointer).and_then(Value::as_array) {
            return Some(values);
        }
    }
    None
}

fn parse_extension(value: &Value) -> Result<ExtensionDescriptor> {
    let object = value
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("extension index entry is not an object"))?;
    let resources = object.get("resources");
    let apk = object.get("apk");
    let jar = object.get("jar");
    let dex = object.get("dex");
    let id = map_string_field(object, &["pkgName", "packageName", "package_name", "id"])
        .or_else(|| string_field(resources, &["packageName"]))
        .unwrap_or_default();
    let name = map_string_field(object, &["name", "displayName", "label"])
        .or_else(|| string_field(resources, &["name"]))
        .unwrap_or_else(|| id.clone());
    let version =
        map_string_field(object, &["versionName", "version", "version_name"]).unwrap_or_default();
    let icon_url = map_string_field(object, &["iconUrl", "icon", "icon_url"])
        .or_else(|| string_field(resources, &["iconUrl", "icon"]))
        .map(|value| clean_url(&value));
    let (artifact_url, artifact_kind, artifact_hash) = artifact(object, apk, jar, dex, resources);
    let sha256 = artifact_hash
        .or_else(|| map_string_field(object, &["sha256", "sha256Hash", "hash"]))
        .map(|value| clean_url(&value));
    let home_url = object
        .get("sources")
        .and_then(Value::as_array)
        .and_then(|sources| sources.first())
        .and_then(|source| string_field(Some(source), &["homeUrl", "baseUrl", "url", "site"]))
        .or_else(|| map_string_field(object, &["homeUrl", "baseUrl", "site"]))
        .map(|value| clean_url(&value));
    let source_id = object
        .get("sources")
        .and_then(Value::as_array)
        .and_then(|sources| sources.first())
        .and_then(|source| string_field(Some(source), &["id", "sourceId"]))
        .or_else(|| map_string_field(object, &["sourceId"]));
    Ok(ExtensionDescriptor {
        id,
        name,
        version,
        icon_url,
        artifact_url,
        artifact_kind,
        sha256,
        home_url,
        source_id,
    })
}

fn artifact(
    object: &serde_json::Map<String, Value>,
    apk: Option<&Value>,
    jar: Option<&Value>,
    dex: Option<&Value>,
    resources: Option<&Value>,
) -> (Option<String>, ArtifactKind, Option<String>) {
    if let Some(value) = apk {
        if let Some(url) = artifact_url(value, &["url", "apkUrl", "path"]) {
            return (
                Some(clean_url(&url)),
                ArtifactKind::Apk,
                string_field(Some(value), &["signature", "sha256", "hash"]),
            );
        }
        if let Some(url) = value.as_str() {
            return (Some(clean_url(url)), ArtifactKind::Apk, None);
        }
    }
    if let Some(value) = dex {
        if let Some(url) = artifact_url(value, &["url", "dexUrl", "path"]) {
            return (
                Some(clean_url(&url)),
                ArtifactKind::Dex,
                string_field(Some(value), &["signature", "sha256", "hash"]),
            );
        }
    }
    if let Some(value) = jar {
        if let Some(url) = artifact_url(value, &["url", "jarUrl", "path"]) {
            return (
                Some(clean_url(&url)),
                ArtifactKind::Jar,
                string_field(Some(value), &["signature", "sha256", "hash"]),
            );
        }
    }
    for (kind, keys) in [
        (ArtifactKind::Apk, &["apkUrl"][..]),
        (ArtifactKind::Jar, &["jarUrl"][..]),
        (ArtifactKind::Dex, &["dexUrl"][..]),
    ] {
        if let Some(url) = map_string_field(object, keys) {
            return (Some(clean_url(&url)), kind, None);
        }
    }
    if let Some(url) = string_field(resources, &["jarUrl", "apkUrl", "dexUrl"]) {
        let kind = if url.to_ascii_lowercase().ends_with(".apk") {
            ArtifactKind::Apk
        } else if url.to_ascii_lowercase().ends_with(".dex") {
            ArtifactKind::Dex
        } else {
            ArtifactKind::Jar
        };
        return (Some(clean_url(&url)), kind, None);
    }
    if let Some(url) = object.get("url").and_then(Value::as_str) {
        let lower = url.to_ascii_lowercase();
        let kind = if lower.ends_with(".apk") {
            ArtifactKind::Apk
        } else if lower.ends_with(".dex") {
            ArtifactKind::Dex
        } else if lower.ends_with(".jar") {
            ArtifactKind::Jar
        } else {
            ArtifactKind::Unknown
        };
        return (Some(clean_url(url)), kind, None);
    }
    (None, ArtifactKind::Unknown, None)
}

fn artifact_url(value: &Value, keys: &[&str]) -> Option<String> {
    if let Some(url) = value.as_str() {
        return Some(url.to_string());
    }
    string_field(Some(value), keys)
}

fn string_field(value: Option<&Value>, keys: &[&str]) -> Option<String> {
    map_string_field(value?.as_object()?, keys)
}

fn map_string_field(object: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(value) = object.get(*key) {
            match value {
                Value::String(value) if !value.is_empty() => return Some(value.clone()),
                Value::Number(value) => return Some(value.to_string()),
                _ => {}
            }
        }
    }
    None
}

fn clean_url(value: &str) -> String {
    let value = value.trim();
    let value = value.strip_prefix("@url:`").unwrap_or(value);
    value.strip_suffix('`').unwrap_or(value).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_keiyoushi_index() {
        let body = r#"{"extensionList":{"extensions":[{"name":"Example","packageName":"eu.kanade.tachiyomi.extension.example","versionName":"1.2","resources":{"iconUrl":"@url:`https://example.com/icon.png`","jarUrl":"extensions/example.jar"},"sources":[{"homeUrl":"@url:`https://example.com`"}]}]}}"#;
        let entries = parse_extension_index(body).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "eu.kanade.tachiyomi.extension.example");
        assert_eq!(entries[0].artifact_kind, ArtifactKind::Jar);
        assert_eq!(
            entries[0].artifact_url.as_deref(),
            Some("extensions/example.jar")
        );
        assert_eq!(entries[0].home_url.as_deref(), Some("https://example.com"));
    }

    #[test]
    fn parses_suwayomi_min_index() {
        let body = r#"{"extensions":[{"name":"Anime","pkgName":"example.anime","versionName":"2.0","apk":{"url":"https://example.com/anime.apk","signature":"abc"},"sources":[{"id":42,"baseUrl":"https://example.com"}]}]}"#;
        let entries = parse_extension_index(body).unwrap();
        assert_eq!(entries[0].artifact_kind, ArtifactKind::Apk);
        assert_eq!(entries[0].sha256.as_deref(), Some("abc"));
        assert_eq!(entries[0].source_id.as_deref(), Some("42"));
    }
}
