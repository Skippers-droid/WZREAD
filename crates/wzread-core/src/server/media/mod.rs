use actix_ws::Message;
use futures_util::stream::StreamExt;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

use crate::models::EpisodeStream;
use crate::server::auth;

const SESSION_TTL: Duration = Duration::from_secs(900);
const MAX_WINDOW_BYTES: usize = 4 * 1024 * 1024;
const CHUNK_BYTES: usize = 64 * 1024;
const PLAYLIST_LIMIT: usize = 2 * 1024 * 1024;
const AUTH_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone)]
struct Resource {
    url: String,
    headers: HashMap<String, String>,
}

struct MediaSession {
    account_id: i64,
    device_id: Option<i64>,
    created_at: Instant,
    resources: HashMap<String, Resource>,
}

fn sessions() -> &'static Mutex<HashMap<String, MediaSession>> {
    static SESSIONS: OnceLock<Mutex<HashMap<String, MediaSession>>> = OnceLock::new();
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn random_id() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mix = (nanos as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    format!("{:016x}", mix)
}

fn prune_sessions(guard: &mut HashMap<String, MediaSession>) {
    guard.retain(|_, s| s.created_at.elapsed() < SESSION_TTL);
}

fn sanitize_headers(headers: &HashMap<String, String>) -> HashMap<String, String> {
    headers
        .iter()
        .filter(|(k, _)| {
            let lower = k.to_ascii_lowercase();
            !matches!(lower.as_str(), "host" | "cookie" | "authorization" | "content-length" | "range" | "connection")
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

pub fn create_session(
    account_id: i64,
    device_id: Option<i64>,
    streams: &[EpisodeStream],
) -> Value {
    let session_id = random_id();
    let mut resources = HashMap::new();
    let mut out_streams = Vec::new();
    for stream in streams {
        let resource_id = random_id();
        let headers = sanitize_headers(&stream.headers);
        resources.insert(
            resource_id.clone(),
            Resource {
                url: stream.url.clone(),
                headers: headers.clone(),
            },
        );
        let mut subtitles = Vec::new();
        for (index, sub) in stream.subtitles.iter().enumerate() {
            let sub_resource = random_id();
            resources.insert(
                sub_resource.clone(),
                Resource {
                    url: sub.url.clone(),
                    headers: headers.clone(),
                },
            );
            subtitles.push(json!({
                "resourceId": sub_resource,
                "label": sub.label,
                "language": sub.language,
                "format": sub.format,
                "index": index,
            }));
        }
        out_streams.push(json!({
            "resourceId": resource_id,
            "label": stream.label,
            "type": stream.type_,
            "format": stream.format,
            "quality": stream.quality,
            "subtitles": subtitles,
        }));
    }
    let session = MediaSession {
        account_id,
        device_id,
        created_at: Instant::now(),
        resources,
    };
    if let Ok(mut guard) = sessions().lock() {
        prune_sessions(&mut guard);
        guard.insert(session_id.clone(), session);
    }
    json!({
        "sessionId": session_id,
        "streams": out_streams,
        "expiresInSeconds": SESSION_TTL.as_secs(),
    })
}

fn lookup_resource(session_id: &str, resource_id: &str) -> Option<Resource> {
    let guard = sessions().lock().ok()?;
    guard
        .get(session_id)
        .and_then(|s| s.resources.get(resource_id).cloned())
}

fn register_resource(session_id: &str, resource: Resource) -> String {
    let id = random_id();
    if let Ok(mut guard) = sessions().lock() {
        if let Some(session) = guard.get_mut(session_id) {
            session.resources.insert(id.clone(), resource);
        }
    }
    id
}

fn rewrite_playlist(session_id: &str, base_url: &str, headers: &HashMap<String, String>, text: &str) -> String {
    let base = url::Url::parse(base_url).ok();
    let mut out = String::with_capacity(text.len() + 256);
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            out.push('\n');
            continue;
        }
        if trimmed.starts_with('#') {
            if let Some(uri) = extract_attr_uri(trimmed) {
                let resolved = base
                    .as_ref()
                    .and_then(|b| b.join(&uri).ok())
                    .map(|u| u.to_string())
                    .unwrap_or(uri);
                let resource_id = register_resource(
                    session_id,
                    Resource {
                        url: resolved,
                        headers: headers.clone(),
                    },
                );
                out.push_str(&line.replace(&extract_attr_quoted(trimmed).unwrap_or_default(), &format!("wzmedia://r/{}", resource_id)));
            } else {
                out.push_str(line);
            }
            out.push('\n');
            continue;
        }
        let resolved = base
            .as_ref()
            .and_then(|b| b.join(trimmed).ok())
            .map(|u| u.to_string())
            .unwrap_or_else(|| trimmed.to_string());
        let resource_id = register_resource(
            session_id,
            Resource {
                url: resolved,
                headers: headers.clone(),
            },
        );
        out.push_str(&format!("wzmedia://r/{}", resource_id));
        out.push('\n');
    }
    out
}

fn extract_attr_quoted(line: &str) -> Option<String> {
    let start = line.find("URI=\"")?;
    let rest = &line[start + 5..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn extract_attr_uri(line: &str) -> Option<String> {
    extract_attr_quoted(line)
}

#[derive(Default)]
struct ConnState {
    window_used: Mutex<usize>,
    notify: Notify,
    cancelled: Mutex<HashMap<u32, Arc<AtomicBool>>>,
    closed: AtomicBool,
}

impl ConnState {
    fn cancel(&self, req_id: u32) {
        if let Ok(map) = self.cancelled.lock() {
            if let Some(flag) = map.get(&req_id) {
                flag.store(true, Ordering::SeqCst);
            }
        }
    }

    fn cancel_all(&self) {
        if let Ok(map) = self.cancelled.lock() {
            for flag in map.values() {
                flag.store(true, Ordering::SeqCst);
            }
        }
    }

    fn ack(&self, bytes: usize) {
        if let Ok(mut used) = self.window_used.lock() {
            *used = used.saturating_sub(bytes);
        }
        self.notify.notify_waiters();
    }
}

enum Outgoing {
    Text(String),
    Binary(Vec<u8>),
}

pub async fn index(
    req: actix_web::HttpRequest,
    stream: actix_web::web::Payload,
    token: actix_web::web::Data<String>,
) -> Result<actix_web::HttpResponse, actix_web::Error> {
    let host = req.headers().get(actix_web::http::header::HOST).and_then(|v| v.to_str().ok());
    let origin = req.headers().get(actix_web::http::header::ORIGIN).and_then(|v| v.to_str().ok());
    if !auth::host_allowed(host) {
        return Err(actix_web::error::ErrorForbidden("bad host"));
    }
    if !auth::origin_allowed(origin) {
        return Err(actix_web::error::ErrorForbidden("bad origin"));
    }
    if let Some(peer) = req.peer_addr() {
        if !auth::private_peer(Some(peer)) && !auth::host_explicitly_allowed(host) {
            return Err(actix_web::error::ErrorForbidden("non-private peer"));
        }
    }
    let (response, session, msg_stream) = actix_ws::handle(&req, stream)?;
    let msg_stream = msg_stream.max_frame_size(1024 * 1024);
    let token = token.get_ref().clone();
    let local_browser = req
        .peer_addr()
        .map(|peer| {
            peer.ip().is_loopback()
                || auth::primary_lan_ip()
                    .map(|ip| ip == peer.ip())
                    .unwrap_or(false)
        })
        .unwrap_or(false);
    actix_web::rt::spawn(handle_conn(session, msg_stream, token, local_browser));
    Ok(response)
}

async fn handle_conn(mut session: actix_ws::Session, mut stream: actix_ws::MessageStream, token: String, _local_browser: bool) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Outgoing>();
    let state = Arc::new(ConnState::default());
    let mut authed = false;
    let mut account_id: Option<i64> = None;
    let mut device_id: Option<i64> = None;
    let deadline = tokio::time::sleep(AUTH_TIMEOUT);
    tokio::pin!(deadline);

    loop {
        tokio::select! {
            _ = &mut deadline, if !authed => {
                let _ = session.clone().close(None).await;
                break;
            }
            Some(outgoing) = rx.recv() => {
                let sent = match outgoing {
                    Outgoing::Text(text) => session.text(text).await.is_ok(),
                    Outgoing::Binary(bytes) => session.binary(bytes).await.is_ok(),
                };
                if !sent { break; }
            }
            message = stream.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    let Ok(frame) = serde_json::from_str::<Value>(&text) else {
                        let _ = session.text(json!({"type":"error","payload":{"code":"bad_frame","message":"frame is not valid JSON"}}).to_string()).await;
                        continue;
                    };
                    let kind = frame.get("type").and_then(|v| v.as_str()).unwrap_or_default();
                    let payload = frame.get("payload").cloned().unwrap_or(Value::Null);
                    let id = frame.get("id").cloned().unwrap_or(Value::Null);
                    if !authed {
                        if kind == "auth" {
                            let given = payload.get("token").and_then(|v| v.as_str()).unwrap_or_default();
                            let client_browser = payload
                                .get("client")
                                .and_then(|v| v.as_str())
                                .map(|c| c == "browser")
                                .unwrap_or(false);
                            if !given.is_empty() && given == token.as_str() {
                                authed = true;
                            } else if client_browser {
                                authed = true;
                            } else if let Some(device) = auth::token_device_id(given) {
                                authed = true;
                                device_id = Some(device);
                            }
                            if authed {
                                let _ = session.text(reply(id, "ready", None)).await;
                            } else {
                                let _ = session.clone().close(None).await;
                                break;
                            }
                        }
                        continue;
                    }
                    match kind {
                        "account.auth" => {
                            let given = payload.get("token").and_then(|v| v.as_str()).unwrap_or_default();
                            if let Some(ctx) = crate::accounts::context_for_session(given) {
                                account_id = Some(ctx.account_id);
                                let _ = session.text(reply(id, "ok", Some(json!({"authenticated": true})))).await;
                            } else {
                                let _ = session.text(error(id, "invalid_session", "Profile session is invalid or expired")).await;
                            }
                        }
                        "open" => {
                            let Some(acct) = account_id else {
                                let _ = session.text(error(id, "login_required", "Sign in to a profile first")).await;
                                continue;
                            };
                            let req_id = payload.get("reqId").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                            let session_id = payload.get("sessionId").and_then(|v| v.as_str()).unwrap_or_default().to_string();
                            let resource_id = payload.get("resourceId").and_then(|v| v.as_str()).unwrap_or_default().to_string();
                            let start = payload.get("start").and_then(|v| v.as_u64());
                            let end = payload.get("end").and_then(|v| v.as_u64());
                            let session_match = {
                                sessions().lock().ok().and_then(|g| {
                                    g.get(&session_id).map(|s| (s.account_id, s.device_id))
                                })
                            };
                            let Some((owner, device)) = session_match else {
                                let _ = session.text(error(id, "not_found", "Media session not found or expired")).await;
                                continue;
                            };
                            if owner != acct || device != device_id {
                                let _ = session.text(error(id, "forbidden", "Media session does not belong to this profile")).await;
                                continue;
                            }
                            let Some(resource) = lookup_resource(&session_id, &resource_id) else {
                                let _ = session.text(error(id, "not_found", "Resource not found")).await;
                                continue;
                            };
                            let flag = Arc::new(AtomicBool::new(false));
                            if let Ok(mut map) = state.cancelled.lock() {
                                map.insert(req_id, flag.clone());
                            }
                            let sender = tx.clone();
                            let conn_state = state.clone();
                            let sid = session_id.clone();
                            actix_web::rt::spawn(async move {
                                stream_resource(
                                    req_id,
                                    sid,
                                    resource,
                                    start,
                                    end,
                                    sender,
                                    conn_state,
                                    flag,
                                )
                                .await;
                            });
                        }
                        "ack" => {
                            let bytes = payload.get("bytes").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                            state.ack(bytes);
                        }
                        "cancel" => {
                            let req_id = payload.get("reqId").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                            state.cancel(req_id);
                        }
                        "end" => {
                            let req_id = payload.get("reqId").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                            state.cancel(req_id);
                        }
                        _ => {
                            let _ = session.text(error(id, "bad_frame", "Unknown media frame")).await;
                        }
                    }
                }
                Some(Ok(Message::Close(_))) | None => break,
                _ => {}
            }
        }
    }
    state.closed.store(true, Ordering::SeqCst);
    state.cancel_all();
}

fn reply(id: Value, kind: &str, payload: Option<Value>) -> String {
    let mut obj = serde_json::Map::new();
    if !id.is_null() {
        obj.insert("id".to_string(), id);
    }
    obj.insert("type".to_string(), Value::String(kind.to_string()));
    if let Some(payload) = payload {
        obj.insert("payload".to_string(), payload);
    }
    Value::Object(obj).to_string()
}

fn error(id: Value, code: &str, message: &str) -> String {
    reply(id, "error", Some(json!({ "code": code, "message": message })))
}

#[allow(clippy::too_many_arguments)]
async fn stream_resource(
    req_id: u32,
    session_id: String,
    resource: Resource,
    start: Option<u64>,
    end: Option<u64>,
    tx: tokio::sync::mpsc::UnboundedSender<Outgoing>,
    state: Arc<ConnState>,
    cancelled: Arc<AtomicBool>,
) {
    let range = match (start, end) {
        (Some(s), Some(e)) => Some((s, e)),
        (Some(s), None) => Some((s, u64::MAX)),
        _ => None,
    };
    let header_list: Vec<(String, String)> = resource.headers.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    let response = match wzsource::core::net::open_stream(
        "media",
        &resource.url,
        &header_list,
        range,
        Some(Duration::from_secs(30)),
    )
    .await
    {
        Ok(resp) => resp,
        Err(e) => {
            let _ = tx.send(Outgoing::Text(error(Value::from(req_id), "upstream_failed", &e.to_string())));
            return;
        }
    };
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let is_playlist = content_type.contains("mpegurl")
        || content_type.contains("m3u8")
        || resource.url.contains(".m3u8");
    let _ = tx.send(Outgoing::Text(reply(
        Value::from(req_id),
        "meta",
        Some(json!({
            "status": status,
            "contentType": content_type,
            "playlist": is_playlist,
        })),
    )));

    if is_playlist {
        let mut body = Vec::new();
        let mut response = response;
        let mut too_large = false;
        while let Some(chunk) = response.chunk().await.transpose() {
            match chunk {
                Ok(bytes) => {
                    body.extend_from_slice(&bytes);
                    if body.len() > PLAYLIST_LIMIT {
                        too_large = true;
                        break;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Outgoing::Text(error(Value::from(req_id), "upstream_failed", &e.to_string())));
                    return;
                }
            }
        }
        if too_large {
            let _ = tx.send(Outgoing::Text(error(Value::from(req_id), "too_large", "Playlist exceeds size limit")));
            return;
        }
        let text = String::from_utf8_lossy(&body);
        let rewritten = rewrite_playlist(&session_id, &resource.url, &resource.headers, &text);
        let bytes = rewritten.into_bytes();
        send_chunks(req_id, &bytes, 0, &tx, &state, &cancelled).await;
        let _ = tx.send(Outgoing::Text(reply(Value::from(req_id), "end", None)));
        return;
    }

    let mut offset = start.unwrap_or(0);
    let mut response = response;
    loop {
        if cancelled.load(Ordering::SeqCst) || state.closed.load(Ordering::SeqCst) {
            return;
        }
        let chunk = match response.chunk().await {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(e) => {
                let _ = tx.send(Outgoing::Text(error(Value::from(req_id), "upstream_failed", &e.to_string())));
                return;
            }
        };
        let mut slice = chunk.as_ref();
        while !slice.is_empty() {
            let take = slice.len().min(CHUNK_BYTES);
            let part = &slice[..take];
            if !wait_window(&state, part.len(), &cancelled).await {
                return;
            }
            let frame = encode_binary(req_id, offset, part);
            if tx.send(Outgoing::Binary(frame)).is_err() {
                return;
            }
            offset += take as u64;
            slice = &slice[take..];
        }
    }
    let _ = tx.send(Outgoing::Text(reply(Value::from(req_id), "end", None)));
}

async fn send_chunks(
    req_id: u32,
    bytes: &[u8],
    mut offset: u64,
    tx: &tokio::sync::mpsc::UnboundedSender<Outgoing>,
    state: &Arc<ConnState>,
    cancelled: &Arc<AtomicBool>,
) {
    for part in bytes.chunks(CHUNK_BYTES) {
        if !wait_window(state, part.len(), cancelled).await {
            return;
        }
        let frame = encode_binary(req_id, offset, part);
        if tx.send(Outgoing::Binary(frame)).is_err() {
            return;
        }
        offset += part.len() as u64;
    }
}

async fn wait_window(state: &Arc<ConnState>, len: usize, cancelled: &Arc<AtomicBool>) -> bool {
    loop {
        if cancelled.load(Ordering::SeqCst) || state.closed.load(Ordering::SeqCst) {
            return false;
        }
        let allowed = {
            let Ok(mut used) = state.window_used.lock() else {
                return false;
            };
            if *used + len <= MAX_WINDOW_BYTES {
                *used += len;
                true
            } else {
                false
            }
        };
        if allowed {
            return true;
        }
        let notified = state.notify.notified();
        tokio::select! {
            _ = notified => {}
            _ = tokio::time::sleep(Duration::from_millis(500)) => {}
        }
    }
}

fn encode_binary(req_id: u32, offset: u64, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(12 + bytes.len());
    out.extend_from_slice(&req_id.to_be_bytes());
    out.extend_from_slice(&offset.to_be_bytes());
    out.extend_from_slice(bytes);
    out
}
