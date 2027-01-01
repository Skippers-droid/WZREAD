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
    Aix,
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
    pub apk_url: Option<String>,
    pub jar_url: Option<String>,
    pub dex_url: Option<String>,
    pub aix_url: Option<String>,
    pub sha256: Option<String>,
    pub home_url: Option<String>,
    pub source_id: Option<String>,
    pub lang: Option<String>,
    pub description: Option<String>,
    pub nsfw: bool,
    pub source_dir: Option<String>,
    pub assets_dir: Option<String>,
    pub languages: Vec<String>,
    pub content_rating: Option<u8>,
    pub min_app_version: Option<String>,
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
            apk_url: None,
            jar_url: None,
            dex_url: None,
            aix_url: None,
            sha256: None,
            home_url: None,
            source_id: None,
            lang: None,
            description: None,
            nsfw: false,
            source_dir: None,
            assets_dir: None,
            languages: Vec::new(),
            content_rating: None,
            min_app_version: None,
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
    crate::compat::host::validate_url(url, false)?;
    let response = client
        .get(url)
        .send()
        .context("failed to fetch extension index")?;
    crate::compat::host::validate_url(response.url().as_str(), false)?;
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
    resolve_extension_index(url, &body)
}

pub async fn fetch_extension_index_async(
    url: &str,
    max_bytes: usize,
) -> Result<Vec<ExtensionDescriptor>> {
    crate::compat::host::validate_url(url, false)?;
    let body = crate::net::fetch_simple(url, max_bytes).await?;
    let body = String::from_utf8(body).context("extension index is not UTF-8")?;
    resolve_extension_index(url, &body)
}

pub fn resolve_extension_index(url: &str, body: &str) -> Result<Vec<ExtensionDescriptor>> {
    let mut descriptors = parse_extension_index(body)?;
    if let Ok(base) = reqwest::Url::parse(url) {
        for descriptor in &mut descriptors {
            let artifact_kind = descriptor.artifact_kind;
            descriptor.artifact_url = descriptor
                .artifact_url
                .as_deref()
                .map(|value| resolve_url(&base, value, artifact_kind));
            descriptor.apk_url = descriptor
                .apk_url
                .as_deref()
                .map(|value| resolve_url(&base, value, ArtifactKind::Apk));
            descriptor.jar_url = descriptor
                .jar_url
                .as_deref()
                .map(|value| resolve_url(&base, value, ArtifactKind::Jar));
            descriptor.dex_url = descriptor
                .dex_url
                .as_deref()
                .map(|value| resolve_url(&base, value, ArtifactKind::Dex));
            descriptor.aix_url = descriptor
                .aix_url
                .as_deref()
                .map(|value| resolve_url(&base, value, ArtifactKind::Aix));
            descriptor.icon_url = descriptor
                .icon_url
                .as_deref()
                .map(|value| resolve_url(&base, value, ArtifactKind::Unknown));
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
        "/sources",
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
    let download = object.get("downloadURL").or_else(|| object.get("aixUrl"));
    let id = map_string_field(
        object,
        &["pkgName", "packageName", "package_name", "pkg", "id"],
    )
    .or_else(|| string_field(resources, &["packageName"]))
    .unwrap_or_default();
    let name = map_string_field(object, &["name", "displayName", "label"])
        .or_else(|| string_field(resources, &["name"]))
        .unwrap_or_else(|| id.clone());
    let version =
        map_string_field(object, &["versionName", "version", "version_name"]).unwrap_or_default();
    let icon_url = map_string_field(object, &["iconUrl", "iconURL", "icon", "icon_url"])
        .or_else(|| string_field(resources, &["iconUrl", "iconURL", "icon"]))
        .map(|value| clean_url(&value));
    let (artifact_url, artifact_kind, artifact_hash) = artifact(object, apk, jar, dex, resources);
    let sha256 = artifact_hash
        .or_else(|| map_string_field(object, &["sha256", "sha256Hash", "hash"]))
        .map(|value| clean_url(&value));
    let home_url = object
        .get("sources")
        .and_then(Value::as_array)
        .and_then(|sources| sources.first())
        .and_then(|source| {
            string_field(
                Some(source),
                &["homeUrl", "baseUrl", "baseURL", "url", "site"],
            )
        })
        .or_else(|| map_string_field(object, &["homeUrl", "baseUrl", "baseURL", "site"]))
        .map(|value| clean_url(&value));
    let source_id = object
        .get("sources")
        .and_then(Value::as_array)
        .and_then(|sources| sources.first())
        .and_then(|source| string_field(Some(source), &["id", "sourceId"]))
        .or_else(|| map_string_field(object, &["sourceId", "id"]));
    let languages = object
        .get("languages")
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let lang =
        map_string_field(object, &["lang", "language"]).or_else(|| languages.first().cloned());
    let description = map_string_field(object, &["description", "desc"]);
    let content_rating = object
        .get("contentRating")
        .and_then(Value::as_u64)
        .and_then(|value| u8::try_from(value).ok());
    let nsfw = object
        .get("nsfw")
        .and_then(Value::as_bool)
        .or_else(|| content_rating.map(|rating| rating >= 2))
        .unwrap_or(false);
    let source_dir = map_string_field(object, &["sourceDir", "source_dir"]);
    let assets_dir = map_string_field(object, &["assetsDir", "assets_dir"]);
    let min_app_version = map_string_field(object, &["minAppVersion", "min_app_version"]);
    Ok(ExtensionDescriptor {
        id,
        name,
        version,
        icon_url,
        artifact_url,
        artifact_kind,
        apk_url: artifact_by_kind(object, apk, resources, ArtifactKind::Apk),
        jar_url: artifact_by_kind(object, jar, resources, ArtifactKind::Jar),
        dex_url: artifact_by_kind(object, dex, resources, ArtifactKind::Dex),
        aix_url: artifact_by_kind(object, download, resources, ArtifactKind::Aix),
        sha256,
        home_url,
        source_id,
        lang,
        description,
        nsfw,
        source_dir,
        assets_dir,
        languages,
        content_rating,
        min_app_version,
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
    if let Some(value) = object.get("downloadURL").or_else(|| object.get("aixUrl")) {
        if let Some(url) = artifact_url(value, &["url", "downloadURL", "aixUrl", "path"]) {
            return (Some(clean_url(&url)), ArtifactKind::Aix, None);
        }
    }
    for (kind, keys) in [
        (ArtifactKind::Apk, &["apkUrl"][..]),
        (ArtifactKind::Jar, &["jarUrl"][..]),
        (ArtifactKind::Dex, &["dexUrl"][..]),
        (ArtifactKind::Aix, &["downloadURL", "aixUrl"][..]),
    ] {
        if let Some(url) = map_string_field(object, keys) {
            return (Some(clean_url(&url)), kind, None);
        }
    }
    if let Some(url) = string_field(
        resources,
        &["jarUrl", "apkUrl", "dexUrl", "downloadURL", "aixUrl"],
    ) {
        let kind = if url.to_ascii_lowercase().ends_with(".apk") {
            ArtifactKind::Apk
        } else if url.to_ascii_lowercase().ends_with(".dex") {
            ArtifactKind::Dex
        } else if url.to_ascii_lowercase().ends_with(".aix") {
            ArtifactKind::Aix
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
        } else if lower.ends_with(".aix") {
            ArtifactKind::Aix
        } else {
            ArtifactKind::Unknown
        };
        return (Some(clean_url(url)), kind, None);
    }
    (None, ArtifactKind::Unknown, None)
}

fn artifact_by_kind(
    object: &serde_json::Map<String, Value>,
    direct: Option<&Value>,
    resources: Option<&Value>,
    kind: ArtifactKind,
) -> Option<String> {
    let (keys, fields) = match kind {
        ArtifactKind::Apk => (&["url", "apkUrl", "path"][..], &["apkUrl"][..]),
        ArtifactKind::Jar => (&["url", "jarUrl", "path"][..], &["jarUrl"][..]),
        ArtifactKind::Dex => (&["url", "dexUrl", "path"][..], &["dexUrl"][..]),
        ArtifactKind::Aix => (
            &["url", "downloadURL", "aixUrl", "path"][..],
            &["downloadURL", "aixUrl"][..],
        ),
        ArtifactKind::Unknown => return None,
    };
    if let Some(url) = direct.and_then(|value| artifact_url(value, keys)) {
        return Some(clean_url(&url));
    }
    fields
        .iter()
        .find_map(|field| {
            map_string_field(object, &[*field]).or_else(|| string_field(resources, &[*field]))
        })
        .map(|value| clean_url(&value))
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

fn resolve_url(base: &reqwest::Url, value: &str, kind: ArtifactKind) -> String {
    let value = clean_url(value);
    let relative = if kind == ArtifactKind::Apk
        && !value.contains("://")
        && !value.starts_with('/')
        && !value.starts_with("apk/")
    {
        format!("apk/{}", value)
    } else {
        value
    };
    base.join(&relative)
        .map(|url| url.to_string())
        .unwrap_or(relative)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_keiyoushi_index() {
        let body = r#"{"extensionList":{"extensions":[{"name":"Example","packageName":"eu.kanade.tachiyomi.extension.example","versionName":"1.2","resources":{"iconUrl":"@url:`https://example.com/icon.png`","jarUrl":"extensions/example.jar","apkUrl":"extensions/example.apk"},"sources":[{"homeUrl":"@url:`https://example.com`"}]}]}}"#;
        let entries = parse_extension_index(body).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "eu.kanade.tachiyomi.extension.example");
        assert_eq!(entries[0].artifact_kind, ArtifactKind::Jar);
        assert_eq!(
            entries[0].artifact_url.as_deref(),
            Some("extensions/example.jar")
        );
        assert_eq!(entries[0].home_url.as_deref(), Some("https://example.com"));
        assert_eq!(
            entries[0].apk_url.as_deref(),
            Some("extensions/example.apk")
        );
        assert_eq!(
            entries[0].jar_url.as_deref(),
            Some("extensions/example.jar")
        );
    }

    #[test]
    fn parses_anime_pkg_and_apk_filename() {
        let body = r#"[{"name":"Aniyomi: AnimeOnsen","pkg":"eu.kanade.tachiyomi.animeextension.all.animeonsen","apk":"aniyomi-all.animeonsen-v16.12.apk"}]"#;
        let entries = parse_extension_index(body).unwrap();
        assert_eq!(
            entries[0].id,
            "eu.kanade.tachiyomi.animeextension.all.animeonsen"
        );
        assert_eq!(
            entries[0].apk_url.as_deref(),
            Some("aniyomi-all.animeonsen-v16.12.apk")
        );
    }

    #[test]
    fn resolves_anime_artifacts_under_the_apk_directory() {
        let base = reqwest::Url::parse("https://example.com/repo/index.min.json").unwrap();
        assert_eq!(
            resolve_url(&base, "aniyomi-all.example-v1.apk", ArtifactKind::Apk),
            "https://example.com/repo/apk/aniyomi-all.example-v1.apk"
        );
        assert_eq!(
            resolve_url(&base, "extensions/example.jar", ArtifactKind::Jar),
            "https://example.com/repo/extensions/example.jar"
        );
    }

    #[test]
    fn parses_apk_min_index() {
        let body = r#"{"extensions":[{"name":"Anime","pkgName":"example.anime","versionName":"2.0","apk":{"url":"https://example.com/anime.apk","signature":"abc"},"sources":[{"id":42,"baseUrl":"https://example.com"}]}]}"#;
        let entries = parse_extension_index(body).unwrap();
        assert_eq!(entries[0].artifact_kind, ArtifactKind::Apk);
        assert_eq!(entries[0].sha256.as_deref(), Some("abc"));
        assert_eq!(entries[0].source_id.as_deref(), Some("42"));
    }

    #[test]
    fn parses_amqx_source_index() {
        let body = r#"{"name":"AMQX","sources":[{"id":"ar.aasq","name":"3asq","version":3,"iconURL":"icons/ar.aasq-v3.png","downloadURL":"sources/ar.aasq-v3.aix","languages":["ar"],"contentRating":0,"baseURL":"https://3asq.online","minAppVersion":"0.9"}]}"#;
        let entries = parse_extension_index(body).unwrap();
        let entry = &entries[0];
        assert_eq!(entry.id, "ar.aasq");
        assert_eq!(entry.artifact_kind, ArtifactKind::Aix);
        assert_eq!(
            entry.artifact_url.as_deref(),
            Some("sources/ar.aasq-v3.aix")
        );
        assert_eq!(entry.aix_url.as_deref(), Some("sources/ar.aasq-v3.aix"));
        assert_eq!(entry.icon_url.as_deref(), Some("icons/ar.aasq-v3.png"));
        assert_eq!(entry.home_url.as_deref(), Some("https://3asq.online"));
        assert_eq!(entry.languages, vec!["ar".to_string()]);
        assert_eq!(entry.content_rating, Some(0));
        assert_eq!(entry.min_app_version.as_deref(), Some("0.9"));
        let base = reqwest::Url::parse("https://amqx.github.io/sources/index.min.json").unwrap();
        assert_eq!(
            resolve_url(&base, "sources/ar.aasq-v3.aix", ArtifactKind::Aix),
            "https://amqx.github.io/sources/sources/ar.aasq-v3.aix"
        );
        let resolved =
            resolve_extension_index("https://amqx.github.io/sources/index.min.json", body).unwrap();
        assert_eq!(
            resolved[0].artifact_url.as_deref(),
            Some("https://amqx.github.io/sources/sources/ar.aasq-v3.aix")
        );
    }

    #[test]
    fn parses_ireader_index() {
        let body = r#"[{"pkg":"ireader.allnovel.en","apk":"ireader-en-allnovel-v2.1.apk","name":"AllNovel","id":4368737766418014452,"lang":"en","code":1,"version":"2.1","description":"Read novels online","nsfw":false,"sourceDir":"allnovel","assetsDir":"multisrc/readnovelfull/allnovel/assets"}]"#;
        let entries = parse_extension_index(body).unwrap();
        let entry = &entries[0];
        assert_eq!(entry.id, "ireader.allnovel.en");
        assert_eq!(entry.source_id.as_deref(), Some("4368737766418014452"));
        assert_eq!(entry.artifact_kind, ArtifactKind::Apk);
        assert_eq!(
            entry.apk_url.as_deref(),
            Some("ireader-en-allnovel-v2.1.apk")
        );
        assert_eq!(entry.lang.as_deref(), Some("en"));
        assert_eq!(entry.description.as_deref(), Some("Read novels online"));
        assert_eq!(entry.source_dir.as_deref(), Some("allnovel"));
        assert_eq!(
            entry.assets_dir.as_deref(),
            Some("multisrc/readnovelfull/allnovel/assets")
        );
        assert!(!entry.nsfw);
        let resolved = resolve_extension_index(
            "https://raw.githubusercontent.com/IReaderorg/IReader-extensions/refs/heads/repov2/index.min.json",
            body,
        )
        .unwrap();
        assert_eq!(
            resolved[0].apk_url.as_deref(),
            Some("https://raw.githubusercontent.com/IReaderorg/IReader-extensions/refs/heads/repov2/apk/ireader-en-allnovel-v2.1.apk")
        );
    }
}
