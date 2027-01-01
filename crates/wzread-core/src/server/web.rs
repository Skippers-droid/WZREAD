use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use actix_web::{web, HttpRequest, HttpResponse};
use futures_util::stream::StreamExt;
use once_cell::sync::Lazy;
use serde_json::{json, Value};

use wzread_core::accounts;
use wzread_core::accounts::system as system_db;
use wzread_core::db::DbConn;

use super::auth;

const PAIRING_TTL: Duration = Duration::from_secs(120);
const MAX_PAIR_ATTEMPTS: u32 = 5;
pub const DEFAULT_WEB_PORT: u16 = 8787;
const MEDIA_MAX_BYTES: u64 = 64 * 1024 * 1024;
const AVATAR_MAX_BYTES: usize = 5 * 1024 * 1024;
const BACKUP_MAX_BYTES: usize = 64 * 1024 * 1024;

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

pub fn ensure_tables() -> Result<(), String> {
    let pool = system_db::pool()?;
    system_db::ensure_schema(&pool).map_err(|e| e.to_string())
}

pub fn create_device_token(name: &str) -> Result<(i64, String), String> {
    if cfg!(target_os = "android") {
        return Err("Web access is not available on Android".to_string());
    }
    ensure_tables()?;
    let token = auth::new_token();
    let hash = auth::sha256_hex(&token);
    let pool = system_db::pool()?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    conn.conn()
        .execute(
            "INSERT INTO web_devices (name, token_hash, created_at, revoked) VALUES (?1, ?2, ?3, 0)",
            rusqlite::params![name, hash, chrono::Utc::now().to_rfc3339()],
        )
        .map_err(|e| e.to_string())?;
    Ok((conn.conn().last_insert_rowid(), token))
}

pub fn list_devices() -> Result<Value, String> {
    if cfg!(target_os = "android") {
        return Err("Web access is not available on Android".to_string());
    }
    ensure_tables()?;
    let pool = system_db::pool()?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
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

pub fn revoke_device(id: i64) -> Result<(), String> {
    if cfg!(target_os = "android") {
        return Err("Web access is not available on Android".to_string());
    }
    ensure_tables()?;
    let pool = system_db::pool()?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    conn.conn()
        .execute("UPDATE web_devices SET revoked = 1 WHERE id = ?1", [id])
        .map_err(|e| e.to_string())?;
    drop(conn);
    accounts::sessions::close_device_sessions(id);
    super::hub().revoke_device_conns(id);
    Ok(())
}

pub fn create_pairing() -> Result<Value, String> {
    if cfg!(target_os = "android") {
        return Err("Web access is not available on Android".to_string());
    }
    ensure_tables()?;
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

pub fn apply(enabled: bool, port: u16) -> Result<Option<u16>, String> {
    if cfg!(target_os = "android") {
        return Err("Web access is not available on Android".to_string());
    }
    stop();
    if !enabled {
        return Ok(None);
    }
    ensure_tables()?;
    let port = if port == 0 { DEFAULT_WEB_PORT } else { port };
    let host_token = super::info()
        .map(|(_, token)| token)
        .ok_or_else(|| "Server not started yet".to_string())?;

    let (bound_port, handle) = serve_on("0.0.0.0", port, host_token)?;
    *WEB_SERVER.lock().unwrap() = Some(WebHandle {
        port: bound_port,
        handle,
    });
    tracing::info!("Web access server listening on 0.0.0.0:{}", bound_port);
    Ok(Some(bound_port))
}

pub fn serve_on(
    host: &str,
    port: u16,
    host_token: String,
) -> Result<(u16, actix_web::dev::ServerHandle), String> {
    let bind_host = host.to_string();
    let (tx, rx) = std::sync::mpsc::channel::<Result<(u16, actix_web::dev::ServerHandle), String>>();
    std::thread::Builder::new()
        .name("web-server".to_string())
        .spawn(move || {
            let system = actix_web::rt::System::new();
            system.block_on(async move {
                let token_data = host_token.clone();
                let server = match actix_web::HttpServer::new(move || {
                    actix_web::App::new()
                        .app_data(web::Data::new(token_data.clone()))
                        .route("/api/pair", web::post().to(pair_api))
                        .route("/api/media", web::get().to(media_api))
                        .route("/api/extension-fetch", web::post().to(extension_fetch_api))
                        .route(
                            "/api/extension-fetch",
                            web::method(actix_web::http::Method::OPTIONS)
                                .to(extension_fetch_preflight),
                        )
                        .route("/api/upload/avatar", web::post().to(upload_avatar_api))
                        .route("/api/upload/backup", web::post().to(upload_backup_api))
                        .route("/api/backup/export", web::get().to(backup_export_api))
                        .route("/media", web::get().to(super::media::index))
                        .route("/theme/{folder}/{tail:.*}", web::get().to(theme_asset))
                        .route("/ws", web::get().to(super::ws::index))
                        .route("/{tail:.*}", web::get().to(spa))
                })
                .disable_signals()
                .bind((bind_host.as_str(), port))
                {
                    Ok(server) => server,
                    Err(e) => {
                        let _ = tx.send(Err(format!(
                            "Failed to bind {}:{}: {}",
                            bind_host, port, e
                        )));
                        return;
                    }
                };
                let bound_port = server.addrs().first().map(|addr| addr.port()).unwrap_or(port);
                let running = server.run();
                let _ = tx.send(Ok((bound_port, running.handle())));
                let _ = running.await;
            });
        })
        .map_err(|e| e.to_string())?;
    rx.recv()
        .map_err(|_| "Web server thread failed to start".to_string())?
}

pub fn stop() {
    if let Some(web_handle) = WEB_SERVER.lock().unwrap().take() {
        let stop_future = web_handle.handle.stop(true);
        futures::executor::block_on(stop_future);
    }
}

fn trusted_http(req: &HttpRequest) -> bool {
    let host = req
        .headers()
        .get(actix_web::http::header::HOST)
        .and_then(|v| v.to_str().ok());
    let explicit = auth::host_explicitly_allowed(host);
    if !auth::private_peer(req.peer_addr()) && !explicit {
        return false;
    }
    if !auth::host_is_local(host) && !explicit {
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

async fn pair_api(body: web::Json<Value>, req: HttpRequest) -> HttpResponse {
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

    match create_device_token(&device_name) {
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

fn request_session(req: &HttpRequest, query: &HashMap<String, String>) -> Option<String> {
    query
        .get("session")
        .cloned()
        .or_else(|| {
            req.headers()
                .get("x-wzread-session")
                .and_then(|v| v.to_str().ok())
                .map(|value| value.to_string())
        })
        .filter(|value| !value.is_empty())
}

fn authorize_request(
    req: &HttpRequest,
    query: &HashMap<String, String>,
) -> Result<(), HttpResponse> {
    if !trusted_http(req) {
        return Err(HttpResponse::Forbidden().finish());
    }
    let Some(token) = request_token(req).or_else(|| query.get("token").cloned()) else {
        return Err(HttpResponse::Unauthorized().finish());
    };
    let host_token = super::info().map(|(_, t)| t);
    let authorized =
        host_token.as_deref() == Some(token.as_str()) || auth::token_device_id(&token).is_some();
    if !authorized {
        return Err(HttpResponse::Unauthorized().finish());
    }
    Ok(())
}

async fn read_body_limited(mut payload: web::Payload, max: usize) -> Result<Vec<u8>, HttpResponse> {
    let mut bytes: Vec<u8> = Vec::new();
    while let Some(chunk) = payload.next().await {
        let chunk = match chunk {
            Ok(chunk) => chunk,
            Err(_) => return Err(HttpResponse::BadRequest().finish()),
        };
        if bytes.len().saturating_add(chunk.len()) > max {
            return Err(
                HttpResponse::PayloadTooLarge().json(json!({ "error": "Payload too large" }))
            );
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn cors_origin(req: &HttpRequest) -> Option<String> {
    req.headers()
        .get(actix_web::http::header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .filter(|origin| auth::origin_is_local(Some(origin)))
        .map(|origin| origin.to_string())
}

fn with_cors(mut response: HttpResponse, req: &HttpRequest) -> HttpResponse {
    if let Some(origin) = cors_origin(req) {
        if let Ok(value) = actix_web::http::header::HeaderValue::from_str(&origin) {
            response
                .headers_mut()
                .insert(actix_web::http::header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
            response.headers_mut().insert(
                actix_web::http::header::VARY,
                actix_web::http::header::HeaderValue::from_static("Origin"),
            );
        }
    }
    response
}

pub(crate) async fn extension_fetch_preflight(req: HttpRequest) -> HttpResponse {
    let mut builder = HttpResponse::NoContent();
    builder.insert_header(("Access-Control-Allow-Methods", "POST, OPTIONS"));
    builder.insert_header((
        "Access-Control-Allow-Headers",
        "content-type, x-wzread-token, x-wzread-session, authorization",
    ));
    builder.insert_header(("Access-Control-Max-Age", "600"));
    with_cors(builder.finish(), &req)
}

pub async fn extension_fetch_api(
    body: web::Json<Value>,
    query: web::Query<HashMap<String, String>>,
    req: HttpRequest,
) -> HttpResponse {
    if let Err(response) = authorize_request(&req, &query) {
        return response;
    }
    let id = body
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let extension_id = body
        .get("extension_id")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .trim()
        .to_string();
    let url = body
        .get("url")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    if extension_id.is_empty() || url.is_empty() {
        return with_cors(
            HttpResponse::BadRequest()
                .json(json!({ "error": "extension_id and url are required" })),
            &req,
        );
    }
    let opts = body
        .get("opts")
        .filter(|value| !value.is_null())
        .cloned()
        .and_then(|value| serde_json::from_value(value).ok());
    let account_id = request_session(&req, &query)
        .as_deref()
        .and_then(accounts::context_for_session)
        .map(|ctx| ctx.account_id);
    let handle = tokio::task::spawn_blocking(move || {
        match wzread_core::extension::http_proxy::extension_fetch(id, extension_id, url, opts) {
            Ok(value) => serde_json::to_value(value)
                .map_err(|_| "extension fetch serialization failed".to_string()),
            Err(error) => Err(serde_json::to_value(error)
                .map(|value| value.to_string())
                .unwrap_or_else(|_| "extension fetch failed".to_string())),
        }
    });
    let joined = match account_id {
        Some(account_id) => {
            wzread_core::context::CURRENT_ACCOUNT
                .scope(account_id, handle)
                .await
        }
        None => handle.await,
    };
    let response = match joined {
        Ok(Ok(value)) => HttpResponse::Ok().json(value),
        Ok(Err(message)) => HttpResponse::BadGateway().json(json!({ "error": message })),
        Err(_) => HttpResponse::InternalServerError()
            .json(json!({ "error": "extension fetch task failed" })),
    };
    with_cors(response, &req)
}

pub async fn upload_avatar_api(
    payload: web::Payload,
    query: web::Query<HashMap<String, String>>,
    req: HttpRequest,
) -> HttpResponse {
    if let Err(response) = authorize_request(&req, &query) {
        return response;
    }
    let Some(session) = request_session(&req, &query) else {
        return HttpResponse::Unauthorized().json(json!({ "error": "Sign in to a profile first" }));
    };
    let Some(ctx) = accounts::context_for_session(&session) else {
        return HttpResponse::Unauthorized()
            .json(json!({ "error": "Profile session is invalid or expired" }));
    };
    let bytes = match read_body_limited(payload, AVATAR_MAX_BYTES).await {
        Ok(bytes) => bytes,
        Err(response) => return response,
    };
    let account_id = ctx.account_id;
    let result = wzread_core::context::CURRENT_ACCOUNT
        .scope(
            account_id,
            tokio::task::spawn_blocking(move || {
                accounts::accounts_set_avatar_bytes(&session, &bytes)
            }),
        )
        .await;
    match result {
        Ok(Ok(value)) => HttpResponse::Ok().json(value),
        Ok(Err(message)) => HttpResponse::BadRequest().json(json!({ "error": message })),
        Err(_) => {
            HttpResponse::InternalServerError().json(json!({ "error": "Avatar upload failed" }))
        }
    }
}

pub async fn upload_backup_api(
    payload: web::Payload,
    query: web::Query<HashMap<String, String>>,
    req: HttpRequest,
) -> HttpResponse {
    if let Err(response) = authorize_request(&req, &query) {
        return response;
    }
    let Some(session) = request_session(&req, &query) else {
        return HttpResponse::Unauthorized().json(json!({ "error": "Sign in to a profile first" }));
    };
    let Some(ctx) = accounts::context_for_session(&session) else {
        return HttpResponse::Unauthorized()
            .json(json!({ "error": "Profile session is invalid or expired" }));
    };
    let bytes = match read_body_limited(payload, BACKUP_MAX_BYTES).await {
        Ok(bytes) => bytes,
        Err(response) => return response,
    };
    let pool = ctx.pool.clone();
    let result = wzread_core::context::CURRENT_ACCOUNT
        .scope(
            ctx.account_id,
            tokio::task::spawn_blocking(move || {
                wzread_core::commands::events::backup_event::import_backup_bytes(&pool, &bytes)
            }),
        )
        .await;
    match result {
        Ok(Ok(value)) => HttpResponse::Ok().json(value),
        Ok(Err(message)) => HttpResponse::BadRequest().json(json!({ "error": message })),
        Err(_) => {
            HttpResponse::InternalServerError().json(json!({ "error": "Backup import failed" }))
        }
    }
}

pub async fn backup_export_api(
    query: web::Query<HashMap<String, String>>,
    req: HttpRequest,
) -> HttpResponse {
    if let Err(response) = authorize_request(&req, &query) {
        return response;
    }
    let Some(session) = request_session(&req, &query) else {
        return HttpResponse::Unauthorized().json(json!({ "error": "Sign in to a profile first" }));
    };
    let Some(ctx) = accounts::context_for_session(&session) else {
        return HttpResponse::Unauthorized()
            .json(json!({ "error": "Profile session is invalid or expired" }));
    };
    let include = query.get("include").map(|value| {
        value
            .split(',')
            .map(|item| item.trim().to_string())
            .filter(|item| !item.is_empty())
            .collect::<Vec<String>>()
    });
    let include = include.filter(|items| !items.is_empty());
    let pool = ctx.pool.clone();
    let result = wzread_core::context::CURRENT_ACCOUNT
        .scope(
            ctx.account_id,
            tokio::task::spawn_blocking(move || {
                wzread_core::commands::events::backup_event::get_backup_data_value(
                    &pool,
                    include.as_deref(),
                )
            }),
        )
        .await;
    match result {
        Ok(Ok(value)) => HttpResponse::Ok().json(value),
        Ok(Err(message)) => HttpResponse::BadRequest().json(json!({ "error": message })),
        Err(_) => {
            HttpResponse::InternalServerError().json(json!({ "error": "Backup export failed" }))
        }
    }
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

enum MediaOwner {
    Account(i64),
    SharedProfile,
    System,
}

fn media_owner(base_canon: &std::path::Path, candidate: &std::path::Path) -> Option<MediaOwner> {
    let rel = candidate.strip_prefix(base_canon).ok()?;
    let mut comps = rel.components();
    let first = comps.next()?.as_os_str().to_string_lossy().to_string();
    if first == "accounts" {
        let id = comps.next()?.as_os_str().to_string_lossy().to_string();
        let account_id = id.parse::<i64>().ok()?;
        if comps.next().is_none() {
            return None;
        }
        return Some(MediaOwner::Account(account_id));
    }
    if comps.next().is_some() {
        return Some(MediaOwner::System);
    }
    if first.starts_with("profile.") || first.starts_with("profile-") {
        return Some(MediaOwner::SharedProfile);
    }
    Some(MediaOwner::System)
}

async fn media_api(
    query: web::Query<std::collections::HashMap<String, String>>,
    req: HttpRequest,
) -> HttpResponse {
    if !trusted_http(&req) {
        return HttpResponse::Forbidden().finish();
    }
    let Some(token) = request_token(&req).or_else(|| query.get("token").cloned()) else {
        return HttpResponse::Unauthorized().finish();
    };
    let host_token = super::info().map(|(_, t)| t);
    let authorized = host_token.as_deref() == Some(token.as_str())
        || auth::token_device_id(&token).is_some();
    if !authorized {
        return HttpResponse::Unauthorized().finish();
    }

    let session = query
        .get("session")
        .cloned()
        .or_else(|| {
            req.headers()
                .get("x-wzread-session")
                .and_then(|v| v.to_str().ok())
                .map(|value| value.to_string())
        });
    let account_ctx = session
        .as_deref()
        .and_then(accounts::context_for_session);

    let rel = query.get("path").cloned().unwrap_or_default();
    if rel.is_empty() || rel.contains("..") || rel.starts_with('/') || rel.starts_with('\\') {
        return HttpResponse::BadRequest().finish();
    }
    let Some(base) = wzread_core::paths::app_data_dir() else {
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
    let Some(owner) = media_owner(&base_canon, &candidate) else {
        return HttpResponse::Forbidden().finish();
    };
    let allowed = match owner {
        MediaOwner::Account(id) => account_ctx
            .as_ref()
            .map(|ctx| ctx.account_id == id)
            .unwrap_or(false),
        MediaOwner::SharedProfile => true,
        MediaOwner::System => false,
    };
    if !allowed {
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

    if !path.is_empty() {
        if let Some((mime_type, bytes)) = wzread_core::context::resolve_asset(&path) {
            return HttpResponse::Ok().content_type(mime_type).body(bytes);
        }
    }
    if let Some((mime_type, bytes)) = wzread_core::context::resolve_asset("index.html") {
        return HttpResponse::Ok().content_type(mime_type).body(bytes);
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

const THEME_BROWSER_CSP: &str = "sandbox allow-scripts; default-src 'self' http://theme.localhost theme:; script-src 'self' 'unsafe-inline' http://theme.localhost theme:; style-src 'self' 'unsafe-inline' http://theme.localhost theme:; img-src 'self' data: http://theme.localhost theme:; media-src 'self' http://theme.localhost theme:; font-src 'self' http://theme.localhost theme:; connect-src 'none'; frame-src 'none'; form-action 'none'; base-uri 'none'; object-src 'none';";

async fn theme_asset(req: HttpRequest) -> HttpResponse {
    if !trusted_http(&req) {
        return HttpResponse::Forbidden().finish();
    }
    let path = req.uri().path().trim_start_matches('/').to_string();
    let rest = path.strip_prefix("theme/").unwrap_or(&path);
    let response = wzread_core::theme::serve_theme_pack("GET", &format!("/{}", rest));
    HttpResponse::build(
        actix_web::http::StatusCode::from_u16(response.status)
            .unwrap_or(actix_web::http::StatusCode::OK),
    )
    .append_header(("Content-Type", response.content_type))
    .append_header(("Content-Security-Policy", THEME_BROWSER_CSP))
    .append_header(("Access-Control-Allow-Origin", "*"))
    .append_header(("Cache-Control", "no-store"))
    .append_header(("X-Content-Type-Options", "nosniff"))
    .body(response.body)
}