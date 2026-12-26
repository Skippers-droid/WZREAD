use anyhow::{anyhow, bail, Context, Result};
use once_cell::sync::Lazy;
use serde_json::Value;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

const INDEX_TTL: Duration = Duration::from_secs(600);
const MAX_INDEX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, serde::Serialize)]
pub struct IndexSource {
    pub id: String,
    pub name: String,
    pub lang: String,
    pub home_url: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct IndexExtension {
    pub pkg_name: String,
    pub name: String,
    pub version_name: String,
    pub version_code: String,
    pub lang: String,
    pub icon: String,
    pub jar_url: String,
    pub apk_url: String,
    pub content_warning: String,
    pub sources: Vec<IndexSource>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct StoreIndex {
    pub name: String,
    pub badge: String,
    pub signing_key: String,
    pub extensions: Vec<IndexExtension>,
}

impl StoreIndex {
    pub fn find(&self, pkg_name: &str) -> Option<&IndexExtension> {
        self.extensions.iter().find(|e| e.pkg_name == pkg_name)
    }
}

static CACHE: Lazy<RwLock<Option<(Instant, Arc<StoreIndex>)>>> = Lazy::new(|| RwLock::new(None));
static INDEX_URL: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);

pub fn set_index_url(url: &str) {
    let trimmed = url.trim().to_string();
    if let Ok(mut guard) = INDEX_URL.write() {
        *guard = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
    }
    clear_cache();
}

pub fn index_url() -> Option<String> {
    INDEX_URL.read().ok().and_then(|g| g.clone())
}

pub fn clear_cache() {
    if let Ok(mut guard) = CACHE.try_write() {
        *guard = None;
    }
}

pub fn https_only(url: &str, what: &str) -> Result<()> {
    let lower = url.trim().to_ascii_lowercase();
    if !lower.starts_with("https://") {
        bail!("{} must be an https:// URL", what);
    }
    let rest = &url[8..];
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_name = host.rsplit('@').next().unwrap_or("");
    let host_name = host_name.rsplit(':').next().unwrap_or("");
    let h = host_name.to_ascii_lowercase();
    let blocked = h == "localhost"
        || h.ends_with(".localhost")
        || h == "127.0.0.1"
        || h == "::1"
        || h == "0.0.0.0"
        || h == "[::1]"
        || h.starts_with("10.")
        || h.starts_with("192.168.")
        || h.starts_with("169.254.")
        || (h.starts_with("172.") && {
            let octet = h.split('.').nth(1).and_then(|s| s.parse::<u16>().ok());
            matches!(octet, Some(n) if (16..=31).contains(&n))
        });
    if blocked {
        bail!("{} must point at a public https host", what);
    }
    Ok(())
}

pub fn detect(value: &Value) -> Result<StoreIndex> {
    let signing_key = value
        .get("signingKey")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if signing_key.len() != 64 || !signing_key.chars().all(|c| c.is_ascii_hexdigit()) {
        bail!("index has no valid signingKey — not a supported store index");
    }

    let extensions = value
        .pointer("/extensionList/extensions")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("index has no extensionList.extensions"))?;
    if extensions.is_empty() {
        bail!("index lists no extensions");
    }

    let mut parsed = Vec::with_capacity(extensions.len());
    for raw in extensions {
        let pkg_name = raw
            .get("packageName")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let jar_url = raw
            .pointer("/resources/jarUrl")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if pkg_name.is_empty() || jar_url.is_empty() {
            continue;
        }
        https_only(jar_url, "extension jarUrl")?;

        let sources: Vec<IndexSource> = raw
            .get("sources")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| {
                        let id = s.get("id")?.as_str()?.to_string();
                        if id.is_empty() {
                            return None;
                        }
                        Some(IndexSource {
                            id,
                            name: s
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            lang: s
                                .get("language")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            home_url: s
                                .get("homeUrl")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        parsed.push(IndexExtension {
            pkg_name: pkg_name.to_string(),
            name: raw
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            version_name: raw
                .get("versionName")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            version_code: raw
                .get("versionCode")
                .map(|v| match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .unwrap_or_default(),
            lang: sources.first().map(|s| s.lang.clone()).unwrap_or_default(),
            icon: raw
                .pointer("/resources/iconUrl")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            jar_url: jar_url.to_string(),
            apk_url: raw
                .pointer("/resources/apkUrl")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            content_warning: raw
                .get("contentWarning")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            sources,
        });
    }

    if parsed.is_empty() {
        bail!("index contains no installable extensions");
    }

    Ok(StoreIndex {
        name: value
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("Extension store")
            .to_string(),
        badge: value
            .get("badgeLabel")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        signing_key,
        extensions: parsed,
    })
}

fn http() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(120))
        .build()
        .context("failed to build index client")
}

pub async fn fetch_bytes(url: &str, max: u64, label: &str) -> Result<Vec<u8>> {
    https_only(url, label)?;
    let mut resp = http()?
        .get(url.trim())
        .send()
        .await
        .with_context(|| format!("{} request failed", label))?;
    if !resp.status().is_success() {
        bail!("{} download failed: HTTP {}", label, resp.status());
    }
    if let Some(len) = resp.content_length() {
        if len > max {
            bail!("{} is too large ({} bytes)", label, len);
        }
    }

    let mut body: Vec<u8> = Vec::new();
    let mut chunk = resp.chunk().await?;
    while let Some(part) = chunk {
        if body.len() + part.len() > max as usize {
            bail!("{} is too large", label);
        }
        body.extend_from_slice(&part);
        chunk = resp.chunk().await?;
    }
    Ok(body)
}

pub async fn fetch(url: &str) -> Result<StoreIndex> {
    let body = fetch_bytes(url, MAX_INDEX_BYTES, "store index").await?;
    let value: Value = serde_json::from_slice(&body).context("index is not valid JSON")?;
    detect(&value)
}

pub async fn load() -> Result<Arc<StoreIndex>> {
    {
        let guard = CACHE.read().await;
        if let Some((at, index)) = guard.as_ref() {
            if at.elapsed() < INDEX_TTL {
                return Ok(index.clone());
            }
        }
    }

    let url = index_url().ok_or_else(|| anyhow!("no extension store index configured"))?;
    let index = Arc::new(fetch(&url).await?);
    let mut guard = CACHE.write().await;
    *guard = Some((Instant::now(), index.clone()));
    Ok(index)
}
