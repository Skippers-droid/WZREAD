use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

const MAX_ENTRIES: usize = 1024;
const MAX_TOTAL_BYTES: u64 = 64 * 1024 * 1024;
const MAX_WASM_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceInfo {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default, rename = "contentRating")]
    pub content_rating: Option<u8>,
    #[serde(default)]
    pub languages: Vec<String>,
    #[serde(default, rename = "altNames")]
    pub alt_names: Vec<String>,
    #[serde(default, rename = "minAppVersion")]
    pub min_app_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceManifest {
    pub info: SourceInfo,
    #[serde(default)]
    pub listings: Vec<SourceListing>,
    #[serde(default)]
    pub config: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceListing {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AidokuPackage {
    pub source: SourceManifest,
    pub wasm: Vec<u8>,
    pub filters: Option<String>,
    pub settings: Option<String>,
    pub icon: Option<Vec<u8>>,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceListEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: u32,
    #[serde(default, rename = "iconURL")]
    pub icon_url: Option<String>,
    #[serde(default, rename = "downloadURL")]
    pub download_url: String,
    #[serde(default)]
    pub languages: Vec<String>,
    #[serde(default, rename = "contentRating")]
    pub content_rating: Option<u8>,
    #[serde(default, rename = "baseURL")]
    pub base_url: Option<String>,
    #[serde(default, rename = "minAppVersion")]
    pub min_app_version: Option<String>,
    #[serde(default)]
    pub resolved_download_url: String,
    #[serde(default)]
    pub resolved_icon_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceList {
    #[serde(default)]
    pub name: String,
    pub sources: Vec<SourceListEntry>,
}

fn safe_entry_path(raw: &str) -> Result<PathBuf> {
    let normalized = raw.replace('\\', "/");
    let path = Path::new(&normalized);
    if path.is_absolute() {
        bail!("archive entry '{}' is absolute", raw);
    }
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            Component::ParentDir => bail!("archive entry '{}' escapes the package root", raw),
            Component::RootDir | Component::Prefix(_) => {
                bail!("archive entry '{}' is absolute", raw)
            }
        }
    }
    if out.as_os_str().is_empty() {
        bail!("archive entry '{}' has an empty path", raw);
    }
    Ok(out)
}

pub fn read_package(bytes: &[u8]) -> Result<AidokuPackage> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .context("package is not a valid .aix archive")?;
    if zip.len() > MAX_ENTRIES {
        bail!("package contains too many entries ({} > {})", zip.len(), MAX_ENTRIES);
    }

    let mut files: HashMap<String, Vec<u8>> = HashMap::new();
    let mut total: u64 = 0;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).context("failed to read archive entry")?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        let safe = safe_entry_path(&name)?;
        let key = safe.to_string_lossy().replace('\\', "/");
        let declared = entry.size();
        let cap = if key == "Payload/main.wasm" {
            MAX_WASM_BYTES
        } else {
            8 * 1024 * 1024
        };
        if declared > cap {
            bail!("archive entry '{}' is too large ({} bytes)", name, declared);
        }
        let mut data = Vec::new();
        let read_limit = cap + 1;
        entry
            .by_ref()
            .take(read_limit)
            .read_to_end(&mut data)
            .with_context(|| format!("failed to extract '{}'", name))?;
        if data.len() as u64 > cap {
            bail!("archive entry '{}' exceeds size limit", name);
        }
        total += data.len() as u64;
        if total > MAX_TOTAL_BYTES {
            bail!("package exceeds the total size limit of {} bytes", MAX_TOTAL_BYTES);
        }
        files.insert(key, data);
    }

    let wasm = files
        .remove("Payload/main.wasm")
        .ok_or_else(|| anyhow!("package is missing Payload/main.wasm"))?;
    let manifest_bytes = files
        .remove("source.json")
        .or_else(|| files.remove("Payload/source.json"))
        .ok_or_else(|| anyhow!("package is missing source.json"))?;
    let source: SourceManifest = serde_json::from_slice(&manifest_bytes)
        .context("source.json is not a valid Aidoku source manifest")?;
    if source.info.id.trim().is_empty() {
        bail!("source.json has an empty source id");
    }

    let filters = files
        .remove("filters.json")
        .or_else(|| files.remove("Payload/filters.json"))
        .map(|bytes| String::from_utf8_lossy(&bytes).to_string());
    let settings = files
        .remove("settings.json")
        .or_else(|| files.remove("Payload/settings.json"))
        .map(|bytes| String::from_utf8_lossy(&bytes).to_string());
    let mut icon = None;
    for name in [
        "icon.png",
        "Payload/icon.png",
        "icon.jpg",
        "Payload/icon.jpg",
        "icon.jpeg",
        "Payload/icon.jpeg",
        "icon.webp",
        "Payload/icon.webp",
    ] {
        if let Some(data) = files.remove(name) {
            icon = Some(data);
            break;
        }
    }

    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let sha256 = format!("{:x}", hasher.finalize());

    Ok(AidokuPackage {
        source,
        wasm,
        filters,
        settings,
        icon,
        sha256,
        size: bytes.len() as u64,
    })
}

pub fn install_from_bytes(dir: &Path, bytes: &[u8]) -> Result<(AidokuPackage, PathBuf)> {
    let package = read_package(bytes)?;
    let target = dir.join(&package.source.info.id);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let staging = dir.join(format!(".install-{}", uuid_like()));
    if staging.exists() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    std::fs::create_dir_all(staging.join("Payload"))?;
    std::fs::write(staging.join("source.json"), serde_json::to_vec_pretty(&package.source)?)?;
    std::fs::write(staging.join("Payload").join("main.wasm"), &package.wasm)?;
    if let Some(filters) = &package.filters {
        std::fs::write(staging.join("filters.json"), filters)?;
    }
    if let Some(settings) = &package.settings {
        std::fs::write(staging.join("settings.json"), settings)?;
    }
    if let Some(icon) = &package.icon {
        std::fs::write(staging.join("icon.png"), icon)?;
    }
    std::fs::write(staging.join("package.sha256"), &package.sha256)?;
    if target.exists() {
        std::fs::remove_dir_all(&target)?;
    }
    std::fs::rename(&staging, &target).or_else(|_| {
        copy_dir_all(&staging, &target)?;
        std::fs::remove_dir_all(&staging)?;
        Ok::<(), anyhow::Error>(())
    })?;
    Ok((package, target))
}

fn copy_dir_all(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &dst.join(entry.file_name()))?;
        } else {
            std::fs::copy(entry.path(), dst.join(entry.file_name()))?;
        }
    }
    Ok(())
}

fn uuid_like() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}-{}", std::process::id(), nanos)
}

pub fn require_https(url: &str) -> Result<()> {
    let parsed = url::Url::parse(url).map_err(|e| anyhow!("Invalid URL '{}': {}", url, e))?;
    if parsed.scheme() != "https" {
        bail!("Only HTTPS URLs are allowed for source repositories");
    }
    Ok(())
}

pub fn parse_source_list(body: &str, base_url: &str) -> Result<Vec<SourceListEntry>> {
    let mut list: SourceList = serde_json::from_str(body)
        .context("source list is not valid Aidoku repository JSON")?;
    let base = url::Url::parse(base_url).context("invalid repository URL")?;
    for entry in &mut list.sources {
        let download = base
            .join(&entry.download_url)
            .with_context(|| format!("invalid download URL '{}'", entry.download_url))?;
        require_https(download.as_str())?;
        entry.resolved_download_url = download.to_string();
        entry.resolved_icon_url = entry
            .icon_url
            .as_deref()
            .and_then(|icon| base.join(icon).ok())
            .map(|url| url.to_string());
    }
    Ok(list.sources)
}

pub async fn fetch_source_list(list_url: &str) -> Result<Vec<SourceListEntry>> {
    require_https(list_url)?;
    let bytes = crate::core::net::fetch_simple(list_url, 4 * 1024 * 1024).await?;
    let body = String::from_utf8_lossy(&bytes);
    parse_source_list(&body, list_url)
}

pub async fn download_package(url: &str) -> Result<Vec<u8>> {
    require_https(url)?;
    crate::core::net::fetch_simple(url, MAX_TOTAL_BYTES as usize).await
}

pub fn load_installed(dir: &Path, id: &str) -> Result<LoadedPackage> {
    let safe = crate::compat::aidoku::sanitize_source_id(id);
    let root = dir.join(safe);
    let manifest_bytes = std::fs::read(root.join("source.json"))
        .with_context(|| format!("Aidoku source '{}' is not installed", id))?;
    let source: SourceManifest = serde_json::from_slice(&manifest_bytes)?;
    let wasm = std::fs::read(root.join("Payload").join("main.wasm"))
        .context("installed source is missing Payload/main.wasm")?;
    let filters = std::fs::read_to_string(root.join("filters.json")).ok();
    let settings = std::fs::read_to_string(root.join("settings.json")).ok();
    let sha256 = std::fs::read_to_string(root.join("package.sha256")).unwrap_or_default();
    Ok(LoadedPackage {
        source,
        wasm,
        filters,
        settings,
        sha256,
        root,
    })
}

#[derive(Debug, Clone)]
pub struct LoadedPackage {
    pub source: SourceManifest,
    pub wasm: Vec<u8>,
    pub filters: Option<String>,
    pub settings: Option<String>,
    pub sha256: String,
    pub root: PathBuf,
}

impl LoadedPackage {
    pub fn display_size(&self) -> u64 {
        self.wasm.len() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn parses_amqx_source_list_and_urls() {
        let body = r#"{"name":"AMQX","sources":[{"id":"ar.aasq","name":"3asq","version":3,"iconURL":"icons/ar.aasq-v3.png","downloadURL":"sources/ar.aasq-v3.aix","languages":["ar"],"contentRating":0,"baseURL":"https://3asq.online","minAppVersion":"0.9"}]}"#;
        let entries = parse_source_list(body, "https://amqx.github.io/sources/index.min.json").unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].resolved_download_url,
            "https://amqx.github.io/sources/sources/ar.aasq-v3.aix"
        );
        assert_eq!(
            entries[0].resolved_icon_url.as_deref(),
            Some("https://amqx.github.io/sources/icons/ar.aasq-v3.png")
        );
    }

    #[test]
    fn reads_amqx_payload_package() {
        let mut bytes = std::io::Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut bytes);
            let options = zip::write::FileOptions::default();
            writer.start_file("Payload/main.wasm", options).unwrap();
            writer.write_all(b"wasm-test").unwrap();
            writer.start_file("Payload/source.json", options).unwrap();
            writer
                .write_all(br#"{"info":{"id":"ar.aasq","name":"3asq","version":3}}"#)
                .unwrap();
            writer.start_file("Payload/filters.json", options).unwrap();
            writer.write_all(b"[]").unwrap();
            writer.start_file("Payload/icon.png", options).unwrap();
            writer.write_all(b"icon").unwrap();
            writer.finish().unwrap();
        }
        let package = read_package(bytes.get_ref()).unwrap();
        assert_eq!(package.source.info.id, "ar.aasq");
        assert_eq!(package.wasm, b"wasm-test");
        assert_eq!(package.filters.as_deref(), Some("[]"));
        assert_eq!(package.icon.as_deref(), Some(b"icon".as_slice()));
    }
}
