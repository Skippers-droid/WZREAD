use anyhow::{anyhow, bail, Result};
use reqwest::redirect::Policy;
use reqwest::{Client, Method, Response};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, Instant};
use url::Url;

const DEFAULT_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";
pub const MAX_RESPONSE_BYTES: usize = 32 * 1024 * 1024;
const RATE_LIMIT_INTERVAL: Duration = Duration::from_millis(200);

static CLIENT: OnceLock<Client> = OnceLock::new();
static RATE: OnceLock<tokio::sync::Mutex<HashMap<String, Instant>>> = OnceLock::new();
static ALLOWED_SITE_OVERRIDES: OnceLock<RwLock<HashMap<String, Vec<String>>>> = OnceLock::new();

pub fn client() -> &'static Client {
    CLIENT.get_or_init(|| {
        Client::builder()
            .user_agent(DEFAULT_USER_AGENT)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .pool_idle_timeout(Duration::from_secs(90))
            .cookie_store(true)
            .redirect(Policy::custom(|attempt| {
                if attempt.previous().len() >= 5 {
                    return attempt.error("too many redirects");
                }
                match attempt.url().scheme() {
                    "http" | "https" => {}
                    _ => return attempt.error("redirect to unsupported scheme"),
                }
                if let Some(host) = attempt.url().host_str() {
                    if is_private_host_literal(host) {
                        return attempt.error("redirect to private address");
                    }
                }
                attempt.follow()
            }))
            .build()
            .unwrap_or_else(|_| Client::new())
    })
}

fn rate_table() -> &'static tokio::sync::Mutex<HashMap<String, Instant>> {
    RATE.get_or_init(|| tokio::sync::Mutex::new(HashMap::new()))
}

pub async fn rate_limit(source: &str) {
    let mut guard = rate_table().lock().await;
    if let Some(last) = guard.get(source) {
        let elapsed = last.elapsed();
        if elapsed < RATE_LIMIT_INTERVAL {
            tokio::time::sleep(RATE_LIMIT_INTERVAL - elapsed).await;
        }
    }
    guard.insert(source.to_string(), Instant::now());
}

pub fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.octets()[0] == 0
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

pub fn is_private_host_literal(host: &str) -> bool {
    let trimmed = host.trim_matches(['[', ']']);
    if trimmed.eq_ignore_ascii_case("localhost") {
        return true;
    }
    trimmed
        .parse::<IpAddr>()
        .map(is_private_ip)
        .unwrap_or(false)
}

pub async fn validate_public_url(url: &str) -> Result<Url> {
    let parsed = Url::parse(url).map_err(|e| anyhow!("Invalid URL '{}': {}", url, e))?;
    match parsed.scheme() {
        "http" | "https" => {}
        other => bail!("Unsupported URL scheme '{}'", other),
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| anyhow!("URL '{}' has no host", url))?;
    if is_private_host_literal(host) {
        bail!("URL '{}' points at a private or loopback address", url);
    }
    let port = parsed.port_or_known_default().unwrap_or(80);
    let resolved = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| anyhow!("Could not resolve host '{}': {}", host, e))?
        .collect::<Vec<_>>();
    if resolved.is_empty() {
        bail!("Host '{}' did not resolve", host);
    }
    if resolved.iter().any(|addr| is_private_ip(addr.ip())) {
        bail!("Host '{}' resolves to a private or loopback address", host);
    }
    Ok(parsed)
}

pub fn site_allowed(host: &str, sites: &[String]) -> bool {
    if sites.is_empty() {
        return false;
    }
    sites.iter().any(|site| {
        Url::parse(site)
            .ok()
            .and_then(|u| u.host_str().map(|h| h.eq_ignore_ascii_case(host)))
            .unwrap_or_else(|| site.trim().eq_ignore_ascii_case(host))
    })
}

pub fn set_source_sites(source: &str, sites: &[String]) {
    let map = ALLOWED_SITE_OVERRIDES.get_or_init(|| RwLock::new(HashMap::new()));
    if let Ok(mut guard) = map.write() {
        guard.insert(source.to_string(), sites.to_vec());
    }
}

pub fn source_sites(source: &str) -> Vec<String> {
    ALLOWED_SITE_OVERRIDES
        .get()
        .and_then(|m| m.read().ok().and_then(|g| g.get(source).cloned()))
        .unwrap_or_default()
}

pub struct Fetched {
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
    pub url: String,
}

pub async fn fetch(
    source: &str,
    method: Method,
    url: &str,
    headers: &[(String, String)],
    body: Option<Vec<u8>>,
    timeout: Option<Duration>,
    max_bytes: usize,
) -> Result<Fetched> {
    rate_limit(source).await;
    validate_public_url(url).await?;
    let allowed = source_sites(source);
    if !allowed.is_empty() {
        let host = Url::parse(url)?.host_str().unwrap_or_default().to_string();
        if !site_allowed(&host, &allowed) {
            bail!("Source '{}' is not allowed to fetch '{}'", source, url);
        }
    }
    let mut builder = client().request(method, url);
    for (key, value) in headers {
        builder = builder.header(key, value);
    }
    if let Some(bytes) = body {
        builder = builder.body(bytes);
    }
    if let Some(timeout) = timeout {
        builder = builder.timeout(timeout);
    }
    let response = builder
        .send()
        .await
        .map_err(|e| anyhow!("Request failed: {}", e))?;
    let final_url = response.url().to_string();
    let final_host = response.url().host_str().unwrap_or_default().to_string();
    if !allowed.is_empty() && !site_allowed(&final_host, &allowed) {
        bail!(
            "Source '{}' redirected to disallowed host '{}'",
            source,
            final_host
        );
    }
    if is_private_host_literal(&final_host) {
        bail!("Source '{}' redirected to a private address", source);
    }
    let status = response.status().as_u16();
    let header_map = collect_headers(&response);
    let body = read_capped(response, max_bytes).await?;
    Ok(Fetched {
        status,
        headers: header_map,
        body,
        url: final_url,
    })
}

fn collect_headers(response: &Response) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for (name, value) in response.headers() {
        if let Ok(text) = value.to_str() {
            out.insert(name.as_str().to_ascii_lowercase(), text.to_string());
        }
    }
    out
}

pub async fn read_capped(mut response: Response, max_bytes: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| anyhow!("Failed to read response body: {}", e))?
    {
        if out.len() + chunk.len() > max_bytes {
            bail!("Response body exceeds {} bytes", max_bytes);
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

pub async fn fetch_simple(url: &str, max_bytes: usize) -> Result<Vec<u8>> {
    rate_limit("manifest").await;
    validate_public_url(url).await?;
    let response = client()
        .get(url)
        .send()
        .await
        .map_err(|e| anyhow!("Failed to fetch {}: {}", url, e))?;
    if !response.status().is_success() {
        bail!("HTTP {} for {}", response.status(), url);
    }
    let final_host = response.url().host_str().unwrap_or_default().to_string();
    if is_private_host_literal(&final_host) {
        bail!("Redirected to a private address for {}", url);
    }
    read_capped(response, max_bytes).await
}

pub fn fetch_blocking(
    source: &str,
    method: Method,
    url: &str,
    headers: &[(String, String)],
    body: Option<Vec<u8>>,
    timeout: Option<Duration>,
) -> Result<Fetched> {
    let source = source.to_string();
    let url = url.to_string();
    let headers = headers.to_vec();
    let handle = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| anyhow!("Failed to create runtime for blocking fetch: {}", e))?;
        runtime.block_on(fetch(
            &source,
            method,
            &url,
            &headers,
            body,
            timeout,
            MAX_RESPONSE_BYTES,
        ))
    });
    handle
        .join()
        .map_err(|_| anyhow!("Blocking fetch thread panicked"))?
}

pub async fn open_stream(
    source: &str,
    url: &str,
    headers: &[(String, String)],
    range: Option<(u64, u64)>,
    timeout: Option<Duration>,
) -> Result<Response> {
    rate_limit(source).await;
    validate_public_url(url).await?;
    let allowed = source_sites(source);
    if !allowed.is_empty() {
        let host = Url::parse(url)?.host_str().unwrap_or_default().to_string();
        if !site_allowed(&host, &allowed) {
            bail!("Source '{}' is not allowed to fetch '{}'", source, url);
        }
    }
    let mut builder = client().get(url);
    for (key, value) in headers {
        builder = builder.header(key, value);
    }
    if let Some((start, end)) = range {
        builder = builder.header(reqwest::header::RANGE, format!("bytes={}-{}", start, end));
    }
    if let Some(timeout) = timeout {
        builder = builder.timeout(timeout);
    }
    builder
        .send()
        .await
        .map_err(|e| anyhow!("Stream request failed: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn validate_public_url_rejects_private_and_loopback() {
        for url in [
            "http://127.0.0.1/",
            "http://192.168.1.5/x.jpg",
            "http://[fe80::1]/x.jpg",
        ] {
            let result = validate_public_url(url).await;
            assert!(
                result.is_err(),
                "expected '{}' to be rejected, but it was accepted: {:?}",
                url,
                result
            );
        }
    }

    #[tokio::test]
    async fn validate_public_url_rejects_unsupported_scheme() {
        let result = validate_public_url("ftp://example.com/x.jpg").await;
        assert!(
            result.is_err(),
            "expected an ftp URL to be rejected, got {:?}",
            result
        );
    }

    // The https-only requirement is enforced in the `get_page_bytes` handler
    // (crates/wzread-core/src/commands/events/extension_event.rs); this guard
    // only proves the URL is public and not a local/private address.
    #[tokio::test]
    async fn validate_public_url_accepts_public_http() {
        let result = validate_public_url("http://example.com/x.jpg").await;
        assert!(
            result.is_ok(),
            "expected a public http URL to be accepted: {:?}",
            result
        );
    }
}
