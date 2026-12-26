use anyhow::Result;
use std::sync::atomic::{AtomicU16, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

static UPSTREAM_PORT: AtomicU16 = AtomicU16::new(0);
static UPSTREAM_AUTH: std::sync::OnceLock<std::sync::Mutex<String>> = std::sync::OnceLock::new();

fn auth_slot() -> &'static std::sync::Mutex<String> {
    UPSTREAM_AUTH.get_or_init(|| std::sync::Mutex::new(String::new()))
}

pub fn set_upstream(port: u16, auth_header: &str) {
    UPSTREAM_PORT.store(port, Ordering::SeqCst);
    if let Ok(mut guard) = auth_slot().lock() {
        *guard = auth_header.to_string();
    }
}

fn upstream() -> Option<(u16, String)> {
    let port = UPSTREAM_PORT.load(Ordering::SeqCst);
    if port == 0 {
        return None;
    }
    let auth = auth_slot().lock().ok()?.clone();
    Some((port, auth))
}

fn http_client() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(5))
            .timeout(std::time::Duration::from_secs(180))
            .build()
            .unwrap_or_default()
    })
}

pub async fn start(ports: &[u16]) -> Option<u16> {
    for &port in ports {
        match TcpListener::bind(("127.0.0.1", port)).await {
            Ok(listener) => {
                tokio::spawn(accept_loop(listener));
                return Some(port);
            }
            Err(e) => {
                tracing::warn!("image proxy port {} unavailable: {}", port, e);
            }
        }
    }
    None
}

async fn accept_loop(listener: TcpListener) {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tokio::spawn(async move {
                    let _ = handle(stream).await;
                });
            }
            Err(e) => {
                tracing::warn!("image proxy accept error: {}", e);
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
        }
    }
}

const MAX_HEADER_BYTES: usize = 16 * 1024;

async fn handle(mut stream: TcpStream) -> Result<()> {
    let mut buf = Vec::with_capacity(1024);
    let mut tmp = [0u8; 2048];
    loop {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
        if buf.len() > MAX_HEADER_BYTES {
            return respond(&mut stream, 431, "text/plain", b"header too large").await;
        }
    }

    let head = String::from_utf8_lossy(&buf);
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or_default();
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");

    if method != "GET" && method != "HEAD" {
        return respond(&mut stream, 405, "text/plain", b"method not allowed").await;
    }

    let path = target.split('?').next().unwrap_or("");
    if !path.starts_with("/api/v1/") || path.contains("..") {
        return respond(&mut stream, 404, "text/plain", b"not found").await;
    }

    let Some((port, auth)) = upstream() else {
        return respond(&mut stream, 503, "text/plain", b"sidecar not running").await;
    };

    let url = format!("http://127.0.0.1:{}{}", port, target);
    let resp = http_client()
        .get(&url)
        .header(reqwest::header::AUTHORIZATION, auth)
        .header(reqwest::header::ACCEPT, "*/*")
        .send()
        .await;

    let resp = match resp {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!("image proxy upstream error: {}", e);
            return respond(&mut stream, 502, "text/plain", b"upstream error").await;
        }
    };

    let status = resp.status().as_u16();
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_string();

    let head = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nConnection: close\r\nCache-Control: max-age=86400\r\n\r\n",
        reason(status),
        content_type
    );
    stream.write_all(head.as_bytes()).await?;

    if method == "GET" {
        let mut body_stream = resp;
        while let Ok(Some(chunk)) = body_stream.chunk().await {
            stream.write_all(&chunk).await?;
        }
    }
    stream.flush().await?;
    Ok(())
}

async fn respond(stream: &mut TcpStream, status: u16, ctype: &str, body: &[u8]) -> Result<()> {
    let head = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        reason(status),
        ctype,
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await?;
    Ok(())
}

fn reason(status: u16) -> String {
    let text = match status {
        200 => "OK",
        404 => "Not Found",
        405 => "Method Not Allowed",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "OK",
    };
    format!("{} {}", status, text)
}
