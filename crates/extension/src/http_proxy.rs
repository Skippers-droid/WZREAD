use base64::Engine;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};
use tauri::{AppHandle, Emitter};
use tracing::{debug, warn};
use url::Url;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FetchOpts {
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub headers: Option<HashMap<String, String>>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FetchResult {
    pub id: String,
    pub status: u16,
    pub status_text: String,
    pub ok: bool,
    pub headers: HashMap<String, String>,
    pub body: String,
    pub url: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "error_type", content = "error_data")]
pub enum FetchError {
    CloudflareChallenge { url: String },
    Other { message: String },
}

struct RawResponse {
    status: u16,
    headers: HashMap<String, String>,
    body: Vec<u8>,
    url: String,
}

struct CookieEntry {
    cookies: Vec<String>,
    created_at: SystemTime,
}

static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

const MAX_BODY_BYTES: u64 = 10 * 1024 * 1024; 
const MAX_COOKIES_PER_DOMAIN: usize = 50;
const MAX_COOKIE_SIZE: usize = 4096;
const COOKIE_TTL_SECS: u64 = 86_400;

static CF_COOKIES: OnceLock<Mutex<HashMap<String, HashMap<String, CookieEntry>>>> = OnceLock::new();

static EXTENSION_ALLOWED_SITES: OnceLock<Mutex<HashMap<String, Vec<String>>>> = OnceLock::new();
static ALLOW_UNCHECKED_SITES: AtomicBool = AtomicBool::new(false);

pub fn set_allow_unchecked_sites(enabled: bool) {
    ALLOW_UNCHECKED_SITES.store(enabled, Ordering::SeqCst);
}

pub fn allow_unchecked_sites() -> bool {
    ALLOW_UNCHECKED_SITES.load(Ordering::SeqCst)
}

fn extension_allowed_sites() -> &'static Mutex<HashMap<String, Vec<String>>> {
    EXTENSION_ALLOWED_SITES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cf_cookies() -> &'static Mutex<HashMap<String, HashMap<String, CookieEntry>>> {
    CF_COOKIES.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn register_extension_sites(extension_id: &str, sites: &[String]) {
    if let Ok(mut guard) = extension_allowed_sites().lock() {
        guard.insert(extension_id.to_string(), sites.to_vec());
        debug!(
            "[extension-lib] registered allowed sites for {}: {:?}",
            extension_id, sites
        );
    }
}

pub fn clear_extension_sites(extension_id: &str) {
    if let Ok(mut guard) = extension_allowed_sites().lock() {
        guard.remove(extension_id);
    }
}

pub fn extension_site_list(extension_id: &str) -> Option<Vec<String>> {
    extension_allowed_sites()
        .lock()
        .ok()
        .and_then(|g| g.get(extension_id).cloned())
}

fn url_host(url: &str) -> Option<String> {
    Url::parse(url)
        .ok()
        .and_then(|u| u.domain().map(|d| d.to_lowercase()))
}


fn is_local_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let octets = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || (octets[0] == 100 && (octets[1] & 0xc0) == 64)
                || (octets[0] == 0)
        }
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
                || v6
                    .to_ipv4_mapped()
                    .map(|v4| is_local_ip(IpAddr::V4(v4)))
                    .unwrap_or(false)
        }
    }
}

fn resolves_to_local(host: &str) -> bool {
    let Ok(addrs) = std::net::ToSocketAddrs::to_socket_addrs(&(host, 80)) else {
        return true;
    };
    let mut any = false;
    for addr in addrs {
        any = true;
        if is_local_ip(addr.ip()) {
            return true;
        }
    }
    !any
}

fn is_private_or_loopback(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_lowercase();
    if host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local") {
        return true;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return is_local_ip(ip);
    }
    resolves_to_local(&host)
}


fn site_allowed(extension_id: &str, url: &str) -> bool {
    let Some(sites) = extension_site_list(extension_id) else {
        return true;
    };
    let Some(host) = url_host(url) else {
        return false;
    };
    sites.iter().any(|site| {
        let site = site.trim().to_lowercase();
        !site.is_empty() && (host == site || host.ends_with(&format!(".{site}")))
    })
}

fn emit_site_violation(app: &AppHandle, extension_id: &str, url: &str, allowed: &[String]) {
    let payload = serde_json::json!({
        "extension_id": extension_id,
        "url": url,
        "allowed_sites": allowed,
        "message": format!(
            "Extension '{}' attempted to fetch '{}' which is not in its allowed sites: {:?}",
            extension_id, url, allowed
        ),
    });
    let _ = app.emit("extension-site-violation", payload);
    warn!(
        "[extension-site-violation] extension={} url={} allowed={:?}",
        extension_id, url, allowed
    );
}

#[tauri::command]
pub fn extension_fetch(
    app: AppHandle,
    id: String,
    extension_id: String,
    url: String,
    opts: Option<FetchOpts>,
) -> Result<FetchResult, FetchError> {
    let rt =
        RT.get_or_init(|| tokio::runtime::Runtime::new().expect("failed to create tokio runtime"));
    let opts = opts.unwrap_or(FetchOpts {
        method: None,
        headers: None,
        body: None,
        timeout_ms: None,
    });

    let method = opts.method.clone().unwrap_or_else(|| "GET".to_string());
    debug!("[extension_fetch] {} {} {}", extension_id, method, url);

    let unchecked = allow_unchecked_sites();

    let sites = match extension_site_list(&extension_id) {
        Some(sites) if !sites.is_empty() => sites,
        _ if unchecked => Vec::new(),
        _ => {
            return Err(FetchError::Other {
                message: format!(
                    "Extension '{}' has no allowed sites configured — fetch refused",
                    extension_id
                ),
            });
        }
    };

    let host = url_host(&url).ok_or_else(|| FetchError::Other {
        message: format!("Invalid URL '{}'", url),
    })?;
    if is_private_or_loopback(&host) {
        return Err(FetchError::Other {
            message: format!(
                "Extension '{}' is not allowed to fetch '{}': host resolves to a private or loopback address",
                extension_id, url
            ),
        });
    }

    if !unchecked && !sites.is_empty() && !site_allowed(&extension_id, &url) {
        emit_site_violation(&app, &extension_id, &url, &sites);
        return Err(FetchError::Other {
            message: format!(
                "Extension '{}' is not allowed to fetch '{}'. Allowed sites: {:?}",
                extension_id, url, sites
            ),
        });
    }

    let raw = rt.block_on(send(&extension_id, &method, &url, &opts))?;

    let final_host = url_host(&raw.url).ok_or_else(|| FetchError::Other {
        message: format!("Invalid redirect URL '{}'", raw.url),
    })?;
    if is_private_or_loopback(&final_host) {
        return Err(FetchError::Other {
            message: format!(
                "Extension '{}' redirected to '{}': host resolves to a private or loopback address",
                extension_id, raw.url
            ),
        });
    }
    if !unchecked && !sites.is_empty() && !site_allowed(&extension_id, &raw.url) {
        emit_site_violation(&app, &extension_id, &raw.url, &sites);
        return Err(FetchError::Other {
            message: format!(
                "Extension '{}' redirected to '{}' which is not in its allowed sites: {:?}",
                extension_id, raw.url, sites
            ),
        });
    }

    Ok(FetchResult {
        id,
        status: raw.status,
        status_text: reason_phrase(raw.status),
        ok: (200..300).contains(&raw.status),
        headers: raw.headers,
        body: base64::engine::general_purpose::STANDARD.encode(&raw.body),
        url: raw.url,
    })
}

#[tauri::command]
pub fn cloudflare_store_cookies(
    extension_id: String,
    domain: String,
    cookies: Vec<String>,
) -> Result<(), String> {
    if domain.is_empty() || !domain.contains('.') {
        return Err("Invalid domain".to_string());
    }

    let mut filtered = Vec::new();
    for cookie in cookies {
        if cookie.len() > MAX_COOKIE_SIZE {
            continue;
        }
        if filtered.len() >= MAX_COOKIES_PER_DOMAIN {
            break;
        }
        filtered.push(cookie);
    }

    if filtered.is_empty() {
        return Ok(());
    }

    let now = SystemTime::now();
    if let Ok(mut guard) = cf_cookies().lock() {
        let domain_map = guard.entry(domain.clone()).or_default();
        domain_map.insert(
            extension_id,
            CookieEntry {
                cookies: filtered,
                created_at: now,
            },
        );
        purge_expired(&mut guard);
    }
    Ok(())
}

#[tauri::command]
pub fn cloudflare_get_cookies(extension_id: String, domain: String) -> Result<Vec<String>, String> {
    if domain.is_empty() {
        return Ok(Vec::new());
    }
    if let Ok(guard) = cf_cookies().lock() {
        if let Some(domain_map) = guard.get(&domain) {
            if let Some(entry) = domain_map.get(&extension_id) {
                if entry.created_at.elapsed().unwrap_or(Duration::ZERO)
                    > Duration::from_secs(COOKIE_TTL_SECS)
                {
                    return Ok(Vec::new());
                }
                return Ok(entry.cookies.clone());
            }
        }
    }
    Ok(Vec::new())
}

fn purge_expired(guard: &mut MutexGuard<'_, HashMap<String, HashMap<String, CookieEntry>>>) {
    let now = SystemTime::now();
    guard.retain(|_, domain_map| {
        domain_map.retain(|_, entry| {
            now.duration_since(entry.created_at)
                .unwrap_or(Duration::ZERO)
                <= Duration::from_secs(COOKIE_TTL_SECS)
        });
        !domain_map.is_empty()
    });
}

fn reason_phrase(status: u16) -> String {
    reqwest::StatusCode::from_u16(status)
        .ok()
        .and_then(|s| s.canonical_reason())
        .unwrap_or("")
        .to_string()
}

#[cfg(not(target_os = "android"))]
async fn send(
    extension_id: &str,
    method: &str,
    url: &str,
    opts: &FetchOpts,
) -> Result<RawResponse, FetchError> {
    use cloudscraper_rs::CloudScraperBuilder;
    use tokio::time::timeout;
    use url::Url;

    let wants_json = opts
        .headers
        .as_ref()
        .and_then(|h| {
            h.get("Content-Type")
                .or_else(|| h.get("content-type"))
                .or_else(|| h.get("CONTENT-TYPE"))
        })
        .map(|v| v.to_ascii_lowercase().contains("json"))
        .unwrap_or(false);

    let scraper = if wants_json {
        CloudScraperBuilder::new()
            .with_content_type("application/json".to_string())
            .disable_metrics()
            .disable_performance_monitoring()
            .build()
            .map_err(|e| FetchError::Other {
                message: e.to_string(),
            })?
    } else {
        CloudScraperBuilder::new()
            .disable_metrics()
            .disable_performance_monitoring()
            .build()
            .map_err(|e| FetchError::Other {
                message: e.to_string(),
            })?
    };

    let parsed = Url::parse(url).map_err(|e| FetchError::Other {
        message: format!("Invalid URL '{url}': {e}"),
    })?;
    let method = http::Method::from_bytes(method.as_bytes()).map_err(|e| FetchError::Other {
        message: format!("Invalid HTTP method for {url}: {e}"),
    })?;
    let body = opts.body.as_ref().map(|b| b.clone().into_bytes());

    if let Ok(guard) = cf_cookies().lock() {
        if let Some(domain_map) = guard.get(parsed.domain().unwrap_or("")) {
            if let Some(entry) = domain_map.get(extension_id) {
                if entry.created_at.elapsed().unwrap_or(Duration::ZERO)
                    > Duration::from_secs(COOKIE_TTL_SECS)
                {
                } else {
                    for cookie in &entry.cookies {
                        let _ = scraper.set_cookie(&parsed, cookie);
                    }
                }
            }
        }
    }

    let timeout_ms = opts.timeout_ms.unwrap_or(30_000).clamp(1_000, 120_000);
    let timeout_duration = Duration::from_millis(timeout_ms);

    let response = timeout(timeout_duration, scraper.request(method, parsed, body))
        .await
        .map_err(|_| FetchError::Other {
            message: format!("Request to {url} timed out after {timeout_ms}ms"),
        })?
        .map_err(|e| FetchError::Other {
            message: format!("Request to {url} failed: {e}"),
        })?;

    let status = response.status();
    let headers = header_map_to_plain(response.headers());

    if let Some(len) = headers
        .get("content-length")
        .and_then(|v| v.trim().parse::<u64>().ok())
    {
        if len > MAX_BODY_BYTES {
            return Err(FetchError::Other {
                message: format!("Response body too large: {len} bytes (max {MAX_BODY_BYTES})"),
            });
        }
    }

    let body = response.bytes().await.to_vec();
    if body.len() as u64 > MAX_BODY_BYTES {
        return Err(FetchError::Other {
            message: format!("Response body too large: {} bytes (max {})", body.len(), MAX_BODY_BYTES),
        });
    }
    let final_url = response.url().to_string();

    if status == 403 {
        if let Some(cf_mitigated) = headers.get("cf-mitigated") {
            if cf_mitigated == "challenge" {
                return Err(FetchError::CloudflareChallenge {
                    url: final_url.clone(),
                });
            }
        }
        if let Some(text) = String::from_utf8(body.clone()).ok() {
            if text.contains("challenge-platform") || text.contains("Enable JavaScript and cookies")
            {
                return Err(FetchError::CloudflareChallenge {
                    url: final_url.clone(),
                });
            }
        }
    }

    Ok(RawResponse {
        status,
        headers,
        body,
        url: final_url,
    })
}

#[cfg(not(target_os = "android"))]
fn header_map_to_plain(headers: &http::HeaderMap) -> HashMap<String, String> {
    let mut out: HashMap<String, String> = HashMap::new();
    for (name, value) in headers.iter() {
        let value = value
            .to_str()
            .map(|s| s.to_string())
            .unwrap_or_else(|_| String::from_utf8_lossy(value.as_bytes()).into_owned());
        match out.get_mut(name.as_str()) {
            Some(existing) => {
                existing.push_str(", ");
                existing.push_str(&value);
            }
            None => {
                out.insert(name.as_str().to_string(), value);
            }
        }
    }
    out
}

#[cfg(target_os = "android")]
async fn send(
    _extension_id: &str,
    method: &str,
    url: &str,
    opts: &FetchOpts,
) -> Result<RawResponse, FetchError> {
    use std::time::Duration;

    static HTTP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    let client = HTTP_CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .user_agent(
                "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Mobile Safari/537.36"
            )
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    });

    let method = reqwest::Method::from_bytes(method.as_bytes()).map_err(|e| FetchError::Other {
        message: format!("Invalid HTTP method for {url}: {e}"),
    })?;
    let timeout = Duration::from_millis(opts.timeout_ms.unwrap_or(30_000).clamp(1_000, 120_000));

    let mut request = client.request(method, url).timeout(timeout);

    if let Some(headers) = &opts.headers {
        for (name, value) in headers {
            let lower = name.to_ascii_lowercase();
            if lower == "origin" || lower == "referer" {
                continue;
            }
            let Ok(name) = reqwest::header::HeaderName::from_bytes(name.as_bytes()) else {
                continue;
            };
            let Ok(value) = value.parse::<reqwest::header::HeaderValue>() else {
                continue;
            };
            request = request.header(name, value);
        }
    }

    if let Some(body) = &opts.body {
        request = request.body(body.clone());
    }

    let mut response = request.send().await.map_err(|e| FetchError::Other {
        message: format!("Request to {url} failed: {e}"),
    })?;

    let status = response.status().as_u16();
    let headers = {
        let mut out: HashMap<String, String> = HashMap::new();
        for (name, value) in response.headers().iter() {
            let value = value
                .to_str()
                .map(|s| s.to_string())
                .unwrap_or_else(|_| String::from_utf8_lossy(value.as_bytes()).into_owned());
            match out.get_mut(name.as_str()) {
                Some(existing) => {
                    existing.push_str(", ");
                    existing.push_str(&value);
                }
                None => {
                    out.insert(name.as_str().to_string(), value);
                }
            }
        }
        out
    };
    if let Some(len) = response.content_length() {
        if len > MAX_BODY_BYTES {
            return Err(FetchError::Other {
                message: format!("Response body too large: {len} bytes (max {MAX_BODY_BYTES})"),
            });
        }
    }

    let mut body: Vec<u8> = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| FetchError::Other {
        message: format!("Failed to read response body: {e}"),
    })? {
        if body.len() as u64 + chunk.len() as u64 > MAX_BODY_BYTES {
            return Err(FetchError::Other {
                message: format!(
                    "Response body too large: exceeds {} bytes (max {})",
                    MAX_BODY_BYTES,
                    MAX_BODY_BYTES
                ),
            });
        }
        body.extend_from_slice(&chunk);
    }
    let final_url = response.url().to_string();

    if status == 403 {
        if let Some(cf_mitigated) = headers.get("cf-mitigated") {
            if cf_mitigated == "challenge" {
                return Err(FetchError::CloudflareChallenge {
                    url: final_url.clone(),
                });
            }
        }
        if let Some(text) = String::from_utf8(body.clone()).ok() {
            if text.contains("challenge-platform") || text.contains("Enable JavaScript and cookies")
            {
                return Err(FetchError::CloudflareChallenge {
                    url: final_url.clone(),
                });
            }
        }
    }

    Ok(RawResponse {
        status,
        headers,
        body,
        url: final_url,
    })
}

use std::sync::MutexGuard;
