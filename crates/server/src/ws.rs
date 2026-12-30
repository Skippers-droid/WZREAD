use std::future::Future;
use std::time::Duration;

use actix_ws::{Message, MessageStream, Session};
use futures_util::stream::StreamExt;

use super::protocol::{ClientFrame, ServerFrame};
use super::{auth, hub};
use wzread_core::accounts::{self, sessions, system as system_db, AccountContext};
use wzread_core::db::DbConn;

const DEFAULT_MAX_FRAME_BYTES: usize = 24 * 1024 * 1024;
const AUTH_TIMEOUT: Duration = Duration::from_secs(5);

fn restricted_operation(op: &str) -> bool {
    matches!(
        op,
        "save_source"
            | "delete_source"
            | "set_active_source"
            | "uninstall_extension"
            | "download_extension"
            | "delete_unregistered_extensions"
            | "save_tracker"
            | "wipe_database"
    )
}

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

fn require_account(conn_id: u64) -> Result<AccountContext, String> {
    hub().conn_account(conn_id)
        .map(|account| AccountContext {
            account_id: account.account_id,
            pool: account.pool,
        })
        .ok_or_else(|| "Sign in to a profile first".to_string())
}

fn spawn_reply(
    conn_id: u64,
    account_id: i64,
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
    let local_browser = req
        .peer_addr()
        .map(|peer| {
            peer.ip().is_loopback()
                || auth::primary_lan_ip()
                    .map(|ip| ip == peer.ip())
                    .unwrap_or(false)
        })
        .unwrap_or(false);
    actix_web::rt::spawn(handle_conn(
        session,
        msg_stream,
        token,
        max_frame,
        local_browser,
    ));
    Ok(response)
}

async fn handle_conn(
    mut session: Session,
    mut stream: MessageStream,
    token: String,
    max_frame: usize,
    _local_browser: bool,
) {
    let (direct_tx, mut direct_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let conn_id = hub().register_conn(direct_tx);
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

                    macro_rules! account {
                        () => {
                            match require_account(conn_id) {
                                Ok(acct) => acct,
                                Err(message) => {
                                    let _ = session
                                        .text(ServerFrame::error(
                                            frame.id.clone(),
                                            "login_required",
                                            &message,
                                        ))
                                        .await;
                                    continue;
                                }
                            }
                        };
                    }
                    let is_host = hub().is_host_conn(conn_id);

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
                        "suwayomi.status.get" => {
                            let status = wzread_core::suwayomi::status().await;
                            if session
                                .text(ServerFrame::reply(frame.id, "suwayomi.status", Some(status)))
                                .await
                                .is_err()
                            {
                                break;
                            }
                        }
                        "search.start" => {
                            let acct = account!();
                            let extension_id = frame
                                .payload
                                .get("extension_id")
                                .and_then(|v| v.as_str())
                                .unwrap_or("all")
                                .to_string();
                            let query_type = frame
                                .payload
                                .get("query_type")
                                .and_then(|v| v.as_str())
                                .unwrap_or("search")
                                .to_string();
                            let query = frame
                                .payload
                                .get("query")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string());
                            let page = frame.payload.get("page").and_then(|v| v.as_i64());
                            let kind = frame
                                .payload
                                .get("kind")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string());
                            let Some(ctx) = super::context() else {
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
                            };
                            let search_id = super::search::run(
                                &ctx.bus,
                                &acct,
                                conn_id,
                                &extension_id,
                                &query_type,
                                query,
                                page,
                                kind,
                            )
                            .await;
                            if session
                                .text(ServerFrame::reply(
                                    frame.id,
                                    "search.started",
                                    Some(serde_json::json!({ "search_id": search_id })),
                                ))
                                .await
                                .is_err()
                            {
                                break;
                            }
                        }
                        "search.cancel" => {
                            let search_id = frame
                                .payload
                                .get("search_id")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string();
                            super::search::cancel(&search_id, conn_id);
                            if session
                                .text(ServerFrame::reply(frame.id, "ok", Some(serde_json::json!({ "cancelled": true }))))
                                .await
                                .is_err()
                            {
                                break;
                            }
                        }
                        "media.play" => {
                            let acct = account!();
                            let Some(ctx) = super::context() else {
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
                            };
                            let extension_id = frame
                                .payload
                                .get("extension_id")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string();
                            let book_id = frame
                                .payload
                                .get("id")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string();
                            let chapter = frame
                                .payload
                                .get("chapter")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string();
                            let pool = acct.pool.clone();
                            let bus = ctx.bus.clone();
                            let device = hub().device_of_conn(conn_id);
                            let id = frame.id.clone();
                            spawn_reply(conn_id, acct.account_id, id, "media.session", async move {
                                let handler = wzread_core::extension::ExtensionHandler::new(
                                    String::new(),
                                    pool,
                                    bus,
                                );
                                let streams = handler
                                    .get_episode_streams(&extension_id, &book_id, &chapter)
                                    .await
                                    .map_err(|e| e.to_string())?;
                                Ok(super::media::create_session(
                                    acct.account_id,
                                    device,
                                    &streams.streams,
                                ))
                            });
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
                        "extension.fetch" => {
                            let id = frame.id.clone();
                            let payload = frame.payload.clone();
                            let bound = payload
                                .get("extension_id")
                                .and_then(|v| v.as_str())
                                .and_then(|ext| super::hub().bound_extension_for_conn(conn_id, ext));
                            let account_id = require_account(conn_id)
                                .map(|acct| acct.account_id)
                                .unwrap_or(0);
                            spawn_reply(conn_id, account_id, id, "extension.fetch.result", async move {
                                match bound {
                                    Some(extension_id) => {
                                        run_extension_fetch(payload, Some(extension_id)).await
                                    }
                                    None => Err("No pending extension request for this fetch".to_string()),
                                }
                            });
                        }
                        "extension.download" => {
                            let acct = account!();
                            let Some(ctx) = super::context() else {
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
                            };
                            let id = frame.id.clone();
                            let pool = acct.pool.clone();
                            let bus = ctx.bus.clone();
                            let extension_id = frame
                                .payload
                                .get("extension_id")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string();
                            let source_id = frame
                                .payload
                                .get("source_id")
                                .map(|v| match v {
                                    serde_json::Value::Number(n) => n.to_string(),
                                    serde_json::Value::String(s) => s.clone(),
                                    _ => v.to_string(),
                                })
                                .filter(|s| !s.is_empty() && s != "null");
                            let source_name = frame
                                .payload
                                .get("source_name")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string());
                            spawn_reply(conn_id, acct.account_id, id, "ok", async move {
                                wzread_core::commands::extension::download_extension_with(
                                    &pool,
                                    &bus,
                                    extension_id,
                                    source_id,
                                    source_name,
                                )
                                .await
                            });
                        }
                        "extension.download.status" => {
                            let acct = account!();
                            let Some(ctx) = super::context() else {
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
                            };
                            let worker_id = frame
                                .payload
                                .get("worker_id")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string();
                            let handler = wzread_core::extension::ExtensionHandler::new(
                                String::new(),
                                acct.pool.clone(),
                                ctx.bus.clone(),
                            );
                            let outgoing = if let Some(worker) =
                                handler.get_worker_status(&worker_id).await
                            {
                                ServerFrame::reply(
                                    frame.id,
                                    "download.status",
                                    Some(serde_json::json!({
                                        "success": true,
                                        "worker_id": worker.id,
                                        "extension_id": worker.extension_id,
                                        "status": worker.status,
                                        "message": worker.message,
                                        "completed": worker.completed,
                                        "error": worker.error,
                                    })),
                                )
                            } else {
                                ServerFrame::reply(
                                    frame.id,
                                    "download.status",
                                    Some(serde_json::json!({
                                        "success": false,
                                        "error": "Worker not found"
                                    })),
                                )
                            };
                            if session.text(outgoing).await.is_err() {
                                break;
                            }
                        }
                        "extension.browse" => {
                            let acct = account!();
                            let Some(ctx) = super::context() else {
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
                            };
                            let id = frame.id.clone();
                            let pool = acct.pool.clone();
                            let bus = ctx.bus.clone();
                            let extension_id = frame
                                .payload
                                .get("extension_id")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string();
                            let mut query_type = frame
                                .payload
                                .get("queryType")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string();
                            if query_type.is_empty() {
                                query_type = frame
                                    .payload
                                    .get("query_type")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or_default()
                                    .to_string();
                            }
                            let query = frame
                                .payload
                                .get("query")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string();
                            let page = frame
                                .payload
                                .get("page")
                                .and_then(|v| v.as_i64())
                                .unwrap_or(1);
                            spawn_reply(conn_id, acct.account_id, id, "browse.result", async move {
                                wzread_core::commands::events::extension_event::browse_with(
                                    &pool,
                                    &bus,
                                    extension_id,
                                    query_type,
                                    query,
                                    page,
                                )
                                .await
                            });
                        }
                        "chapter.download" => {
                            let acct = account!();
                            let Some(ctx) = super::context() else {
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
                            };
                            match serde_json::from_value::<wzread_core::models::DownloadChapterInput>(
                                frame.payload.get("input").cloned().unwrap_or(serde_json::Value::Null),
                            ) {
                                Ok(input) => {
                                    let id = frame.id.clone();
                                    let pool = acct.pool.clone();
                                    let bus = ctx.bus.clone();
                                    spawn_reply(conn_id, acct.account_id, id, "chapter.download.result", async move {
                                        wzread_core::commands::chapter::download_chapter_with(
                                            &pool,
                                            &bus,
                                            input,
                                        )
                                        .await
                                    });
                                }
                                Err(message) => {
                                    if session
                                        .text(ServerFrame::error(
                                            frame.id,
                                            "chapter_download_failed",
                                            &format!("Invalid chapter input: {}", message),
                                        ))
                                        .await
                                        .is_err()
                                    {
                                        break;
                                    }
                                }
                            }
                        }
                        "chapter.downloads" => {
                            let acct = account!();
                            let comic_title = frame
                                .payload
                                .get("comic_title")
                                .and_then(|v| v.as_str())
                                .or_else(|| frame.payload.get("title").and_then(|v| v.as_str()))
                                .unwrap_or_default()
                                .to_string();
                            let outgoing = ServerFrame::reply(
                                frame.id,
                                "chapter.downloads",
                                Some(wzread_core::commands::events::chapters_event::chapter_downloads_value(
                                    &acct.pool,
                                    &comic_title,
                                )),
                            );
                            if session.text(outgoing).await.is_err() {
                                break;
                            }
                        }
                        "reading_history" => {
                            let acct = account!();
                            let Some(ctx) = super::context() else {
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
                            };
                            let outgoing = if let Some(operation) = frame
                                .payload
                                .get("operation")
                                .and_then(|v| v.as_str())
                            {
                                let inner = frame
                                    .payload
                                    .get("payload")
                                    .cloned()
                                    .unwrap_or(serde_json::Value::Null);
                                match wzread_core::commands::events::history_event::dispatch(
                                    operation,
                                    &inner,
                                    &acct.pool,
                                    &ctx.bus,
                                )
                                .await
                                {
                                    Ok(value) => ServerFrame::reply(
                                        frame.id,
                                        "reading_history.result",
                                        Some(value),
                                    ),
                                    Err(message) => {
                                        ServerFrame::error(frame.id, "history_failed", &message)
                                    }
                                }
                            } else {
                                match wzread_core::commands::events::history_event::reading_history_with(
                                    &acct.pool,
                                    &frame.payload,
                                ) {
                                    Ok(value) => {
                                        ServerFrame::reply(frame.id, "ok", Some(value))
                                    }
                                    Err(message) => ServerFrame::error(
                                        frame.id,
                                        "history_failed",
                                        &message,
                                    ),
                                }
                            };
                            if session.text(outgoing).await.is_err() {
                                break;
                            }
                        }
                        "events" => {
                            let acct = account!();
                            let Some(ctx) = super::context() else {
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
                            };
                            let id = frame.id.clone();
                            let pool = acct.pool.clone();
                            let bus = ctx.bus.clone();
                            let payload = frame.payload.clone();
                            let account_id = acct.account_id;
                            spawn_reply(conn_id, account_id, id, "events", async move {
                                if let Some(ops) = payload
                                    .get("operations")
                                    .and_then(|v| v.as_array())
                                {
                                    let mut results = Vec::new();
                                    for op in ops {
                                        let op_name = op
                                            .get("operation")
                                            .and_then(|v| v.as_str())
                                            .unwrap_or("");
                                        let op_payload = op
                                            .get("payload")
                                            .cloned()
                                            .unwrap_or(serde_json::Value::Null);
                                        if !is_host && restricted_operation(op_name) {
                                            results.push(serde_json::json!({
                                                "operation": op_name,
                                                "error": "This action is only allowed on the host",
                                            }));
                                            continue;
                                        }
                                        match wzread_core::commands::events::dispatch_operation(
                                            op_name,
                                            &op_payload,
                                            &pool,
                                            &bus,
                                        )
                                        .await
                                        {
                                            Ok(result) => results.push(serde_json::json!({
                                                "operation": op_name,
                                                "result": result,
                                            })),
                                            Err(error) => results.push(serde_json::json!({
                                                "operation": op_name,
                                                "error": error,
                                            })),
                                        }
                                    }
                                    Ok(serde_json::Value::Array(results))
                                } else {
                                    let operation = payload
                                        .get("operation")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or_default();
                                    let op_payload = payload
                                        .get("payload")
                                        .cloned()
                                        .unwrap_or(serde_json::Value::Null);
                                    if !is_host && restricted_operation(operation) {
                                        return Err(
                                            "This action is only allowed on the host".to_string(),
                                        );
                                    }
                                    wzread_core::commands::events::dispatch_operation(
                                        operation,
                                        &op_payload,
                                        &pool,
                                        &bus,
                                    )
                                    .await
                                }
                            });
                        }
                        "invoke" => {
                            let Some(ctx) = super::context() else {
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
                            };
                            let id = frame.id.clone();
                            let account = require_account(conn_id);
                            let pool = account.as_ref().ok().map(|acct| acct.pool.clone());
                            let account_id = account.as_ref().ok().map(|acct| acct.account_id).unwrap_or(0);
                            let bus = ctx.bus.clone();
                            let command = frame
                                .payload
                                .get("command")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string();
                            let args = frame
                                .payload
                                .get("args")
                                .cloned()
                                .unwrap_or(serde_json::Value::Null);
                            let device_id = hub().device_of_conn(conn_id);
                            spawn_reply(conn_id, account_id, id, "ok", async move {
                                crate::dispatch::dispatch(
                                    pool.as_ref(),
                                    &bus,
                                    is_host,
                                    device_id,
                                    &command,
                                    args,
                                )
                                .await
                            });
                        }
                        "updates.latest" => {
                            let acct = account!();
                            let outgoing = match
                                wzread_core::commands::events::comics_event::latest_updates_value(&acct.pool)
                                    .await
                            {
                                Ok(value) => {
                                    ServerFrame::reply(frame.id, "updates.latest", Some(value))
                                }
                                Err(message) => {
                                    ServerFrame::error(frame.id, "updates_failed", &message)
                                }
                            };
                            if session.text(outgoing).await.is_err() {
                                break;
                            }
                        }
                        "tracked.comics" => {
                            let acct = account!();
                            let outgoing = match DbConn::get(&acct.pool)
                                .map_err(|e| e.to_string())
                                .and_then(|conn| {
                                    wzread_core::commands::events::settings_event::tracked_comics_value(&conn)
                                }) {
                                Ok(value) => {
                                    ServerFrame::reply(frame.id, "tracked.comics", Some(value))
                                }
                                Err(message) => {
                                    ServerFrame::error(frame.id, "tracked_failed", &message)
                                }
                            };
                            if session.text(outgoing).await.is_err() {
                                break;
                            }
                        }
                        "sync.status" => {
                            let acct = account!();
                            let status = wzread_core::commands::system::sync::sync_status_value(&acct.pool).await;
                            let outgoing = match status {
                                Ok(value) => {
                                    ServerFrame::reply(frame.id, "sync.status", Some(value))
                                }
                                Err(message) => {
                                    ServerFrame::error(frame.id, "sync_failed", &message)
                                }
                            };
                            if session.text(outgoing).await.is_err() {
                                break;
                            }
                        }
                        "sync.start_host" => {
                            let acct = account!();
                            if !is_host {
                                if session
                                    .text(ServerFrame::error(
                                        frame.id,
                                        "forbidden",
                                        "Only the host can start sync hosting",
                                    ))
                                    .await
                                    .is_err()
                                {
                                    break;
                                }
                                continue;
                            }
                            let pool = acct.pool.clone();
                            let port = frame
                                .payload
                                .get("port")
                                .and_then(|v| v.as_u64())
                                .map(|v| v as u16);
                            let id = frame.id.clone();
                            spawn_reply(conn_id, acct.account_id, id, "ok", async move {
                                wzread_core::commands::system::sync::sync_start_host_value(&pool, port)
                                    .await
                            });
                        }
                        "sync.stop_host" => {
                            let _ = account!();
                            if !is_host {
                                if session
                                    .text(ServerFrame::error(
                                        frame.id,
                                        "forbidden",
                                        "Only the host can stop sync hosting",
                                    ))
                                    .await
                                    .is_err()
                                {
                                    break;
                                }
                                continue;
                            }
                            let outgoing = match wzread_core::commands::system::sync::sync_stop_host_value().await {
                                Ok(value) => ServerFrame::reply(frame.id, "ok", Some(value)),
                                Err(message) => {
                                    ServerFrame::error(frame.id, "sync_failed", &message)
                                }
                            };
                            if session.text(outgoing).await.is_err() {
                                break;
                            }
                        }
                        "sync.connect" => {
                            let acct = account!();
                            if !is_host {
                                if session
                                    .text(ServerFrame::error(
                                        frame.id,
                                        "forbidden",
                                        "Only the host can connect to sync hosts",
                                    ))
                                    .await
                                    .is_err()
                                {
                                    break;
                                }
                                continue;
                            }
                            let pool = acct.pool.clone();
                            let peer_address = frame
                                .payload
                                .get("peer_address")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string();
                            let code = frame
                                .payload
                                .get("code")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string();
                            let id = frame.id.clone();
                            spawn_reply(conn_id, acct.account_id, id, "ok", async move {
                                wzread_core::commands::system::sync::sync_connect_value(
                                    &pool,
                                    peer_address,
                                    code,
                                )
                                .await
                            });
                        }
                        "settings.get" => {
                            let acct = account!();
                            let outgoing = match read_setting(Some(&acct.pool), &frame.payload, is_host).await {
                                Ok(value) => {
                                    ServerFrame::reply(frame.id, "settings.value", Some(value))
                                }
                                Err(message) => {
                                    ServerFrame::error(frame.id, "settings_failed", &message)
                                }
                            };
                            if session.text(outgoing).await.is_err() {
                                break;
                            }
                        }
                        "settings.set" => {
                            let acct = account!();
                            let outgoing = match write_setting(Some(&acct.pool), &frame.payload, is_host).await {
                                Ok(()) => ServerFrame::reply(
                                    frame.id,
                                    "ok",
                                    Some(serde_json::json!({ "success": true })),
                                ),
                                Err(message) => {
                                    ServerFrame::error(frame.id, "settings_failed", &message)
                                }
                            };
                            if session.text(outgoing).await.is_err() {
                                break;
                            }
                        }
                        other => {
                            if session
                                .text(ServerFrame::error(
                                    frame.id,
                                    "unknown_type",
                                    &format!("unknown message type: {}", other),
                                ))
                                .await
                                .is_err()
                            {
                                break;
                            }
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

async fn run_extension_fetch(
    payload: serde_json::Value,
    bound_extension_id: Option<String>,
) -> Result<serde_json::Value, String> {
    let id = payload
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let extension_id = bound_extension_id.unwrap_or_else(|| {
        payload
            .get("extension_id")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string()
    });
    let url = payload
        .get("url")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let opts = payload
        .get("opts")
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok());

    let handle = tokio::task::spawn_blocking(move || {
        wzread_core::extension::http_proxy::extension_fetch(id, extension_id, url, opts)
            .map(|result| serde_json::to_value(result).unwrap_or(serde_json::Value::Null))
            .map_err(|error| {
                serde_json::to_value(error)
                    .map(|v| v.to_string())
                    .unwrap_or_else(|_| "extension fetch failed".to_string())
            })
    });
    handle
        .await
        .map_err(|e| format!("extension fetch task failed: {}", e))?
}