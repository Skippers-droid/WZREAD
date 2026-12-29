use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use actix_web::{web, HttpRequest, HttpResponse};
use once_cell::sync::Lazy;
use serde_json::{json, Value};

use crate::db::{DbConn, DbPool};

use super::auth;

const PAIRING_TTL: Duration = Duration::from_secs(120);
const MAX_PAIR_ATTEMPTS: u32 = 5;
pub const DEFAULT_WEB_PORT: u16 = 8787;
const MEDIA_MAX_BYTES: u64 = 64 * 1024 * 1024;

struct PairingState {
    code: String,
    expires: Instant,
    attempts: u32,
}

struct WebHandle {
    port: u16,
    handle: actix_web::dev::ServerHandle,
}

static PAIRING: Lazy<Mutex<Option<PairingState>>> = Lazy::new(|| Mutex::new(None));
static WEB_SERVER: Lazy<Mutex<Option<WebHandle>>> = Lazy::new(|| Mutex::new(None));

pub fn ensure_tables(pool: &DbPool) -> Result<(), String> {
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
    conn.conn()
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS web_devices (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                token_hash TEXT NOT NULL UNIQUE,
                created_at TEXT NOT NULL,
                revoked INTEGER NOT NULL DEFAULT 0
            );",
        )
        .map_err(|e| e.to_string())
}

pub fn create_device_token(pool: &DbPool, name: &str) -> Result<(i64, String), String> {
    ensure_tables(pool)?;
    let token = auth::new_token();
    let hash = auth::sha256_hex(&token);
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
    conn.conn()
        .execute(
            "INSERT INTO web_devices (name, token_hash, created_at, revoked) VALUES (?1, ?2, ?3, 0)",
            rusqlite::params![name, hash, chrono::Utc::now().to_rfc3339()],
        )
        .map_err(|e| e.to_string())?;
    Ok((conn.conn().last_insert_rowid(), token))
}

pub fn list_devices(pool: &DbPool) -> Result<Value, String> {
    ensure_tables(pool)?;
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
    let mut stmt = conn
        .conn()
        .prepare("SELECT id, name, created_at, revoked FROM web_devices ORDER BY id DESC")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(json!({
                "id": row.get::<_, i64>(0)?,
                "name": row.get::<_, String>(1)?,
                "created_at": row.get::<_, String>(2)?,
                "revoked": row.get::<_, i64>(3)? != 0,
            }))
        })
        .map_err(|e| e.to_string())?;
    let devices: Vec<Value> = rows.filter_map(|row| row.ok()).collect();
    Ok(Value::Array(devices))
}

pub fn revoke_device(pool: &DbPool, id: i64) -> Result<(), String> {
    ensure_tables(pool)?;
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
    conn.conn()
        .execute("UPDATE web_devices SET revoked = 1 WHERE id = ?1", [id])
        .map_err(|e| e.to_string())?;
    super::hub().revoke_device_conns(id);
    Ok(())
}

pub fn create_pairing(pool: &DbPool) -> Result<Value, String> {
    ensure_tables(pool)?;
    let port = running_port().unwrap_or(DEFAULT_WEB_PORT);
    let ip = auth::primary_lan_ip()
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let url = format!("http://{}:{}/", ip, port);
    let code = format!("{:06}", rand::random::<u32>() % 1_000_000);
    *PAIRING.lock().unwrap() = Some(PairingState {
        code: code.clone(),
        expires: Instant::now() + PAIRING_TTL,
        attempts: 0,
    });
    let qr_svg = qrcode::QrCode::new(format!("{}?pair={}", url, code).as_bytes())
        .ok()
        .map(|qrcode| {
            qrcode
                .render::<qrcode::render::svg::Color>()
                .min_dimensions(220, 220)
                .build()
        });
    Ok(json!({
        "url": url,
        "ip": ip,
        "port": port,
        "code": code,
        "expires_in": PAIRING_TTL.as_secs(),
        "qr_svg": qr_svg,
    }))
}

pub fn running_port() -> Option<u16> {
    WEB_SERVER
        .lock()
        .unwrap()
        .as_ref()
        .map(|handle| handle.port)
}

pub fn apply(pool: &DbPool, enabled: bool, port: u16) -> Result<Option<u16>, String> {
    stop();
    if !enabled {
        return Ok(None);
    }
    ensure_tables(pool)?;
    let port = if port == 0 { DEFAULT_WEB_PORT } else { port };
    let host_token = super::info()
        .map(|(_, token)| token)
        .ok_or_else(|| "Server not started yet".to_string())?;

    let pool_clone = pool.clone();
    let (tx, rx) = std::sync::mpsc::channel::<Result<actix_web::dev::ServerHandle, String>>();
    std::thread::Builder::new()
        .name("web-server".to_string())
        .spawn(move || {
            let system = actix_web::rt::System::new();
            system.block_on(async move {
                let pool_data = pool_clone.clone();
                let token_data = host_token.clone();
                let server = match actix_web::HttpServer::new(move || {
                    actix_web::App::new()
                        .app_data(web::Data::new(pool_data.clone()))
                        .app_data(web::Data::new(token_data.clone()))
                        .route("/api/pair", web::post().to(pair_api))
                        .route("/api/media", web::get().to(media_api))
                        .route("/ws", web::get().to(super::ws::index))
                        .route("/{tail:.*}", web::get().to(spa))
                })
                .disable_signals()
                .bind(("0.0.0.0", port))
                {
                    Ok(server) => server,
                    Err(e) => {
                        let _ = tx.send(Err(format!("Failed to bind web port {}: {}", port, e)));
                        return;
                    }
                };
                let running = server.run();
                let _ = tx.send(Ok(running.handle()));
                let _ = running.await;
            });
        })
        .map_err(|e| e.to_string())?;

    match rx.recv() {
        Ok(Ok(handle)) => {
            *WEB_SERVER.lock().unwrap() = Some(WebHandle { port, handle });
            tracing::info!("Web access server listening on 0.0.0.0:{}", port);
            Ok(Some(port))
        }
        Ok(Err(e)) => Err(e),
        Err(_) => Err("Web server thread failed to start".to_string()),
    }
}

pub fn stop() {
    if let Some(web_handle) = WEB_SERVER.lock().unwrap().take() {
        let stop_future = web_handle.handle.stop(true);
        futures::executor::block_on(stop_future);
    }
}

fn trusted_http(req: &HttpRequest) -> bool {
    if !auth::private_peer(req.peer_addr()) {
        return false;
    }
    let host = req
        .headers()
        .get(actix_web::http::header::HOST)
        .and_then(|v| v.to_str().ok());
    if !auth::host_is_local(host) {
        return false;
    }
    let origin = req
        .headers()
        .get(actix_web::http::header::ORIGIN)
        .and_then(|v| v.to_str().ok());
    match origin {
        Some(origin) => auth::origin_is_local(Some(origin)) || origin.starts_with("http://localhost"),
        None => true,
    }
}

fn trusted_api(req: &HttpRequest) -> bool {
    let host = req
        .headers()
        .get(actix_web::http::header::HOST)
        .and_then(|v| v.to_str().ok());
    let origin = req
        .headers()
        .get(actix_web::http::header::ORIGIN)
        .and_then(|v| v.to_str().ok());
    let Some(origin) = origin else {
        return false;
    };
    if !auth::private_peer(req.peer_addr()) || !auth::host_is_local(host) {
        return false;
    }
    if !auth::origin_is_local(Some(origin)) {
        return false;
    }
    match (host.map(|h| h.to_ascii_lowercase()), origin.split_once("://").map(|(_, rest)| rest)) {
        (Some(host), Some(origin_host)) => {
            let origin_host = origin_host.split('/').next().unwrap_or_default();
            origin_host.eq_ignore_ascii_case(&host)
        }
        _ => false,
    }
}

async fn pair_api(
    state: web::Data<DbPool>,
    body: web::Json<Value>,
    req: HttpRequest,
) -> HttpResponse {
    if !trusted_api(&req) {
        return HttpResponse::Forbidden().json(json!({ "error": "forbidden" }));
    }
    let code = body
        .get("code")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .trim()
        .to_string();
    let device_name = body
        .get("device_name")
        .and_then(|v| v.as_str())
        .unwrap_or("Device")
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == ' ' || *c == '-' || *c == '_')
        .take(48)
        .collect::<String>();
    let device_name = if device_name.is_empty() {
        "Device".to_string()
    } else {
        device_name
    };

    let mut pairing = PAIRING.lock().unwrap();
    let Some(state_ref) = pairing.as_mut() else {
        return HttpResponse::NotFound().json(json!({ "error": "No active pairing code" }));
    };
    if Instant::now() >= state_ref.expires {
        *pairing = None;
        return HttpResponse::Gone().json(json!({ "error": "Pairing code expired" }));
    }
    state_ref.attempts += 1;
    if state_ref.attempts > MAX_PAIR_ATTEMPTS {
        *pairing = None;
        return HttpResponse::TooManyRequests().json(json!({ "error": "Too many attempts" }));
    }
    if state_ref.code != code {
        return HttpResponse::Forbidden().json(json!({ "error": "Invalid pairing code" }));
    }
    *pairing = None;
    drop(pairing);

    match create_device_token(&state, &device_name) {
        Ok((device_id, token)) => HttpResponse::Ok().json(json!({
            "device_id": device_id,
            "name": device_name,
            "token": token,
        })),
        Err(e) => HttpResponse::InternalServerError().json(json!({ "error": e })),
    }
}

fn request_token(req: &HttpRequest) -> Option<String> {
    if let Some(token) = req
        .headers()
        .get("x-wzread-token")
        .and_then(|v| v.to_str().ok())
    {
        if !token.is_empty() {
            return Some(token.to_string());
        }
    }
    if let Some(auth_header) = req
        .headers()
        .get(actix_web::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(token) = auth_header.strip_prefix("Bearer ") {
            if !token.is_empty() {
                return Some(token.to_string());
            }
        }
    }
    if let Some(cookie_header) = req
        .headers()
        .get(actix_web::http::header::COOKIE)
        .and_then(|v| v.to_str().ok())
    {
        for part in cookie_header.split(';') {
            let part = part.trim();
            if let Some(value) = part.strip_prefix("wzread_token=") {
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}

fn content_type_for(path: &std::path::Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        _ => "application/octet-stream",
    }
}

async fn media_api(
    state: web::Data<DbPool>,
    query: web::Query<std::collections::HashMap<String, String>>,
    req: HttpRequest,
) -> HttpResponse {
    if !trusted_http(&req) {
        return HttpResponse::Forbidden().finish();
    }
    if let Some(token) = request_token(&req).or_else(|| query.get("token").cloned()) {
        let host_token = super::info().map(|(_, t)| t);
        let authorized = host_token.as_deref() == Some(token.as_str())
            || auth::token_device_id(&state, &token).is_some();
        if !authorized {
            return HttpResponse::Unauthorized().finish();
        }
    }
    let rel = query.get("path").cloned().unwrap_or_default();
    if rel.is_empty() || rel.contains("..") || rel.starts_with('/') || rel.starts_with('\\') {
        return HttpResponse::BadRequest().finish();
    }
    let Some(base) = crate::paths::app_data_dir() else {
        return HttpResponse::NotFound().finish();
    };
    let Ok(base_canon) = std::fs::canonicalize(&base) else {
        return HttpResponse::NotFound().finish();
    };
    let Ok(candidate) = std::fs::canonicalize(base_canon.join(&rel)) else {
        return HttpResponse::NotFound().finish();
    };
    if !candidate.starts_with(&base_canon) || !candidate.is_file() {
        return HttpResponse::Forbidden().finish();
    }
    let Ok(meta) = std::fs::metadata(&candidate) else {
        return HttpResponse::NotFound().finish();
    };
    if meta.len() > MEDIA_MAX_BYTES {
        return HttpResponse::PayloadTooLarge().finish();
    }
    match std::fs::read(&candidate) {
        Ok(bytes) => HttpResponse::Ok()
            .content_type(content_type_for(&candidate))
            .body(bytes),
        Err(_) => HttpResponse::InternalServerError().finish(),
    }
}

fn dist_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("WZREAD_DIST") {
        let path = PathBuf::from(dir);
        if path.is_dir() {
            return Some(path);
        }
    }
    let mut candidates = vec![PathBuf::from("../dist"), PathBuf::from("dist")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            candidates.push(parent.join("dist"));
            candidates.push(parent.join("../dist"));
        }
    }
    candidates.into_iter().find(|candidate| candidate.is_dir())
}

async fn spa(req: HttpRequest) -> HttpResponse {
    if !trusted_http(&req) {
        return HttpResponse::Forbidden().finish();
    }
    let path = req.uri().path().trim_start_matches('/').to_string();

    if let Some(app) = crate::extension::get_app_handle() {
        let resolver = app.asset_resolver();
        if !path.is_empty() {
            if let Some(asset) = resolver.get(path.clone()) {
                return HttpResponse::Ok()
                    .content_type(asset.mime_type.to_string())
                    .body(asset.bytes.to_vec());
            }
        }
        if let Some(asset) = resolver.get("index.html".to_string()) {
            return HttpResponse::Ok()
                .content_type(asset.mime_type.to_string())
                .body(asset.bytes.to_vec());
        }
    }

    if let Some(base) = dist_dir() {
        let base_canon = std::fs::canonicalize(&base).ok();
        if let Some(base_canon) = base_canon {
            if !path.is_empty() {
                if let Ok(candidate) = std::fs::canonicalize(base_canon.join(&path)) {
                    if candidate.starts_with(&base_canon) && candidate.is_file() {
                        if let Ok(bytes) = std::fs::read(&candidate) {
                            return HttpResponse::Ok()
                                .content_type(content_type_for(&candidate))
                                .body(bytes);
                        }
                    }
                }
            }
            let index = base_canon.join("index.html");
            if let Ok(bytes) = std::fs::read(&index) {
                return HttpResponse::Ok().content_type("text/html; charset=utf-8").body(bytes);
            }
        }
    }

    HttpResponse::NotFound().finish()
}