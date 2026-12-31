use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use actix_ws::{Message, MessageStream, Session};
use futures_util::stream::StreamExt;

use super::protocol::{ClientFrame, ServerFrame};
use super::{auth, hub};
use wzread_core::accounts::{self, sessions, system as system_db, AccountContext};

const DEFAULT_MAX_FRAME_BYTES: usize = 24 * 1024 * 1024;
const AUTH_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_INFLIGHT: usize = 8;
const OUTBOUND_BUFFER: usize = 256;

fn max_frame_bytes() -> usize {
    let Some(value) = system_db::get_host_setting("max_frame_bytes_mb").ok().flatten() else {
        return DEFAULT_MAX_FRAME_BYTES;
    };
    let mb = value
        .as_u64()
        .or_else(|| value.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
        .or_else(|| value.as_f64().map(|f| f.max(0.0) as u64))
        .unwrap_or(24);
    if mb == 0 {
        DEFAULT_MAX_FRAME_BYTES
    } else {
        (mb as usize).saturating_mul(1024 * 1024)
    }
}

fn spawn_reply(
    conn_id: u64,
    account_id: i64,
    inflight: Arc<AtomicUsize>,
    id: Option<String>,
    kind: &'static str,
    fut: impl Future<Output = Result<serde_json::Value, String>> + Send + 'static,
) {
    actix_web::rt::spawn(async move {
        let outgoing = match super::CURRENT_ACCOUNT
            .scope(
                account_id,
                super::CURRENT_CONN.scope(Some(conn_id), fut),
            )
            .await
        {
            Ok(value) => ServerFrame::reply(id, kind, Some(value)),
            Err(message) => ServerFrame::error(id, "request_failed", &message),
        };
        inflight.fetch_sub(1, Ordering::Relaxed);
        super::hub().send_to_conn(conn_id, outgoing);
    });
}

pub async fn index(
    req: actix_web::HttpRequest,
    stream: actix_web::web::Payload,
    token: actix_web::web::Data<String>,
) -> Result<actix_web::HttpResponse, actix_web::Error> {
    let host = req
        .headers()
        .get(actix_web::http::header::HOST)
        .and_then(|v| v.to_str().ok());
    let origin = req
        .headers()
        .get(actix_web::http::header::ORIGIN)
        .and_then(|v| v.to_str().ok());

    if !auth::host_allowed(host) {
        tracing::warn!("WebSocket upgrade refused: bad host");
        return Err(actix_web::error::ErrorForbidden("bad host"));
    }
    if !auth::origin_allowed(origin) {
        tracing::warn!("WebSocket upgrade refused: bad origin");
        return Err(actix_web::error::ErrorForbidden("bad origin"));
    }
    if let Some(peer) = req.peer_addr() {
        if !auth::private_peer(Some(peer)) && !auth::host_explicitly_allowed(host) {
            tracing::warn!("WebSocket upgrade refused: non-private peer {}", peer);
            return Err(actix_web::error::ErrorForbidden("non-private peer"));
        }
    }

    let (response, session, msg_stream) = actix_ws::handle(&req, stream)?;
    let max_frame = max_frame_bytes();
    let msg_stream = msg_stream.max_frame_size(max_frame);
    let token = token.get_ref().clone();
    actix_web::rt::spawn(handle_conn(session, msg_stream, token, max_frame));
    Ok(response)
}

async fn handle_conn(
    mut session: Session,
    mut stream: MessageStream,
    token: String,
    max_frame: usize,
) {
    let (direct_tx, mut direct_rx) = tokio::sync::mpsc::channel::<String>(OUTBOUND_BUFFER);
    let conn_id = hub().register_conn(direct_tx);
    let inflight = Arc::new(AtomicUsize::new(0));
    let mut authed = false;
    let deadline = tokio::time::sleep(AUTH_TIMEOUT);
    tokio::pin!(deadline);

    loop {
        tokio::select! {
            _ = &mut deadline, if !authed => {
                let _ = session.close(None).await;
                break;
            }

            Some(text) = direct_rx.recv() => {
                if text == super::hub::CLOSE_SENTINEL {
                    let _ = session.close(None).await;
                    break;
                }
                if session.text(text).await.is_err() {
                    break;
                }
            }

            message = stream.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    if text.len() > max_frame {
                        let _ = session
                            .text(ServerFrame::error(None, "too_large", "frame exceeds size limit"))
                            .await;
                        continue;
                    }

                    let frame = match serde_json::from_str::<ClientFrame>(&text) {
                        Ok(frame) => frame,
                        Err(_) => {
                            let _ = session
                                .text(ServerFrame::error(None, "bad_frame", "frame is not valid JSON"))
                                .await;
                            continue;
                        }
                    };

                    if !authed {
                        let authenticated = match frame.kind.as_str() {
                            "auth" => {
                                let given = frame
                                    .payload
                                    .get("token")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or_default();
                                let client_browser = frame
                                    .payload
                                    .get("client")
                                    .and_then(|v| v.as_str())
                                    .map(|c| c == "browser")
                                    .unwrap_or(false);
                                if !given.is_empty() && given == token.as_str() {
                                    hub().set_host_conn(conn_id);
                                    Some(())
                                } else if client_browser {
                                    hub().set_host_conn(conn_id);
                                    Some(())
                                } else if let Some(device_id) =
                                    super::auth::token_device_id(given)
                                {
                                    hub().set_device_conn(conn_id, device_id);
                                    Some(())
                                } else {
                                    None
                                }
                            }
                            _ => None,
                        };
                        if authenticated.is_some() {
                            authed = true;
                            if session.text(ServerFrame::reply(frame.id, "ready", None)).await.is_err() {
                                break;
                            }
                            let status = wzread_core::suwayomi::status().await;
                            if session.text(ServerFrame::push("suwayomi.status", status)).await.is_err() {
                                break;
                            }
                            if hub().is_host_conn(conn_id) {
                                let legacy = system_db::legacy_status();
                                if legacy.get("pending").and_then(|value| value.as_bool()) == Some(true) {
                                    if session
                                        .text(ServerFrame::push("legacy.data.pending", legacy))
                                        .await
                                        .is_err()
                                    {
                                        break;
                                    }
                                }
                            }
                        } else {
                            let _ = session.close(None).await;
                            break;
                        }
                        continue;
                    }

                    match frame.kind.as_str() {
                        "account.auth" => {
                            let session_token = frame
                                .payload
                                .get("token")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string();
                            let conn_device = hub().device_of_conn(conn_id);
                            let context = if sessions::session_matches_connection(
                                &session_token,
                                conn_device,
                            ) {
                                accounts::context_for_session(&session_token)
                            } else {
                                None
                            };
                            if let Some(ctx) = context {
                                hub().set_conn_account(
                                    conn_id,
                                    hub::ConnAccount {
                                        account_id: ctx.account_id,
                                        session: session_token,
                                        pool: ctx.pool,
                                    },
                                );
                                if session
                                    .text(ServerFrame::reply(frame.id, "ok", Some(serde_json::json!({ "authenticated": true }))))
                                    .await
                                    .is_err()
                                {
                                    break;
                                }
                            } else if session
                                .text(ServerFrame::error(
                                    frame.id,
                                    "invalid_session",
                                    "Profile session is invalid or expired",
                                ))
                                .await
                                .is_err()
                            {
                                break;
                            }
                        }
                        "ping" => {
                            if session
                                .text(ServerFrame::reply(frame.id, "pong", Some(frame.payload)))
                                .await
                                .is_err()
                            {
                                break;
                            }
                        }
                        "extension.response" => {
                            if let Some(request_id) = frame.id.clone() {
                                match super::hub().claim_response(&request_id, conn_id) {
                                    Some(_) => wzread_core::context::dispatch_extension_response(
                                        request_id,
                                        frame.payload,
                                    ),
                                    None => {
                                        tracing::warn!(
                                            "Ignored extension.response for unknown or foreign request {}",
                                            request_id
                                        );
                                    }
                                }
                            }
                        }
                        kind => {
                            let Some(entry) = super::router::lookup(kind) else {
                                if session
                                    .text(ServerFrame::error(
                                        frame.id,
                                        "unknown_type",
                                        &format!("unknown message type: {}", kind),
                                    ))
                                    .await
                                    .is_err()
                                {
                                    break;
                                }
                                continue;
                            };
                            let is_host = hub().is_host_conn(conn_id);
                            let account = hub().conn_account(conn_id);
                            if let Err(denied) = super::router::check_access(
                                is_host,
                                account.is_some(),
                                entry.access,
                            ) {
                                if session
                                    .text(ServerFrame::error(frame.id, denied.code, denied.message))
                                    .await
                                    .is_err()
                                {
                                    break;
                                }
                                continue;
                            }
                            if inflight.load(Ordering::Relaxed) >= MAX_INFLIGHT {
                                if session
                                    .text(ServerFrame::error(
                                        frame.id,
                                        "busy",
                                        "Too many concurrent requests on this connection",
                                    ))
                                    .await
                                    .is_err()
                                {
                                    break;
                                }
                                continue;
                            }
                            let bus = match super::context() {
                                Some(ctx) => ctx.bus.clone(),
                                None => {
                                    if session
                                        .text(ServerFrame::error(
                                            frame.id,
                                            "unavailable",
                                            "Server context unavailable",
                                        ))
                                        .await
                                        .is_err()
                                    {
                                        break;
                                    }
                                    continue;
                                }
                            };
                            inflight.fetch_add(1, Ordering::Relaxed);
                            let kind = entry.reply;
                            let name = frame.kind.clone();
                            let id = frame.id.clone();
                            let payload = frame.payload.clone();
                            let device = hub().device_of_conn(conn_id);
                            let conn_session = account.as_ref().map(|a| a.session.clone());
                            let account = account.map(|a| AccountContext {
                                account_id: a.account_id,
                                pool: a.pool,
                            });
                            let account_id = account
                                .as_ref()
                                .map(|a| a.account_id)
                                .unwrap_or(0);
                            spawn_reply(conn_id, account_id, inflight.clone(), id, kind, async move {
                                let ctx = super::router::Ctx {
                                    conn_id: Some(conn_id),
                                    is_host,
                                    device_id: device,
                                    session: conn_session,
                                    account,
                                    bus,
                                };
                                super::router::call(&ctx, &name, payload).await
                            });
                        }
                    }
                }
                Some(Ok(Message::Ping(bytes))) => {
                    if session.pong(&bytes).await.is_err() {
                        break;
                    }
                }
                Some(Ok(Message::Close(_))) | None => break,
                Some(Ok(_)) => {}
                Some(Err(_)) => break,
            },
        }
    }

    let orphaned = hub().unregister_conn(conn_id);
    super::search::cancel_for_conn(conn_id);
    for request_id in orphaned {
        wzread_core::context::dispatch_extension_response(
            request_id,
            serde_json::json!({ "error": "requesting device disconnected" }),
        );
    }
}

pub(crate) async fn read_setting(
    pool: Option<&wzread_core::db::DbPool>,
    payload: &serde_json::Value,
    is_host: bool,
) -> Result<serde_json::Value, String> {
    if let Some(key) = payload.get("key").and_then(|v| v.as_str()) {
        if system_db::is_host_setting(key) {
            if !is_host {
                return Ok(serde_json::Value::Null);
            }
            return system_db::get_host_setting(key)
                .map(|value| value.unwrap_or(serde_json::Value::Null));
        }
        if !is_host
            && (wzread_core::services::store::is_sensitive_key(key) || key.starts_with("suwayomi"))
        {
            return Ok(serde_json::Value::Null);
        }
    }
    if let Some(section) = payload.get("section").and_then(|v| v.as_str()) {
        let include: Option<Vec<String>> = payload
            .get("include")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            });
        let pool = pool.ok_or_else(|| "Sign in to a profile first".to_string())?;
        return wzread_core::commands::settings::get_settings_section(pool, section, include.as_deref());
    }
    if let Some(key) = payload.get("key").and_then(|v| v.as_str()) {
        let pool = pool.ok_or_else(|| "Sign in to a profile first".to_string())?;
        let conn = wzread_core::db::DbConn::get(pool).map_err(|e| e.to_string())?;
        if wzread_core::services::store::is_sensitive_key(key) {
            let stored = accounts::sensitive_get(pool, key)?;
            return Ok(serde_json::Value::String(stored));
        }
        let value = wzread_core::services::SettingsService::get_setting::<serde_json::Value>(&conn, key)
            .map_err(|e| e.to_string())?;
        return Ok(value.unwrap_or(serde_json::Value::Null));
    }
    Err("settings.get requires a section or key".to_string())
}

pub(crate) async fn write_setting(
    pool: Option<&wzread_core::db::DbPool>,
    payload: &serde_json::Value,
    is_host: bool,
) -> Result<(), String> {
    let key = payload
        .get("key")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    if key.is_empty() {
        return Err("settings.set requires a key".to_string());
    }
    let mut value = payload.get("value").cloned().unwrap_or(serde_json::Value::Null);
    if wzread_core::services::store::is_sensitive_key(&key) {
        let pool = pool.ok_or_else(|| "Sign in to a profile first".to_string())?;
        let plain = value.as_str().map(|s| s.to_string()).unwrap_or_default();
        accounts::sensitive_set(pool, &key, &plain)?;
        return Ok(());
    }
    if system_db::is_host_setting(&key) {
        if !is_host {
            return Err("Only the host can change this setting".to_string());
        }
        system_db::set_host_setting(&key, &value)?;
        if key == "allow_unchecked_extension_sites" || key == "web_access_enabled" {
            wzread_core::commands::settings::apply_extension_site_policy();
        }
        return Ok(());
    }
    if key == "comic_reading_setting" || key == "novel_reading_setting" {
        let sensitive_key = if key == "comic_reading_setting" {
            "comic_translate_api_key"
        } else {
            "novel_translate_api_key"
        };
        if let Some(obj) = value.as_object_mut() {
            if let Some(serde_json::Value::String(api_key)) = obj.remove("translateApiKey") {
                let pool = pool.ok_or_else(|| "Sign in to a profile first".to_string())?;
                accounts::sensitive_set(pool, sensitive_key, &api_key)?;
            }
            obj.insert(
                "translateApiKey".to_string(),
                serde_json::Value::String(String::new()),
            );
        }
    }
    let pool = pool.ok_or_else(|| "Sign in to a profile first".to_string())?;
    let conn = wzread_core::db::DbConn::get(pool).map_err(|e| e.to_string())?;
    wzread_core::services::SettingsService::set_setting(&conn, &key, &value).map_err(|e| e.to_string())?;
    Ok(())
}
