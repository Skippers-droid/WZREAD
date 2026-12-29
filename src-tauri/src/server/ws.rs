use std::future::Future;
use std::time::Duration;

use actix_ws::{Message, MessageStream, Session};
use futures_util::stream::StreamExt;
use tokio::sync::broadcast::error::RecvError;

use super::protocol::{ClientFrame, ServerFrame};
use super::{auth, hub};
use crate::db::DbConn;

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
    let Some(ctx) = super::context() else {
        return DEFAULT_MAX_FRAME_BYTES;
    };
    let Ok(conn) = DbConn::get(&ctx.pool) else {
        return DEFAULT_MAX_FRAME_BYTES;
    };
    let mb = crate::services::SettingsService::get_setting::<serde_json::Value>(
        &conn,
        "max_frame_bytes_mb",
    )
    .ok()
    .flatten()
    .and_then(|value| {
        value
            .as_u64()
            .or_else(|| value.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
            .or_else(|| value.as_f64().map(|f| f.max(0.0) as u64))
    })
    .unwrap_or(24);
    if mb == 0 {
        DEFAULT_MAX_FRAME_BYTES
    } else {
        (mb as usize).saturating_mul(1024 * 1024)
    }
}

fn spawn_reply(
    conn_id: u64,
    id: Option<String>,
    kind: &'static str,
    fut: impl Future<Output = Result<serde_json::Value, String>> + Send + 'static,
) {
    actix_web::rt::spawn(async move {
        let outgoing = match super::CURRENT_CONN.scope(Some(conn_id), fut).await {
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
        if !auth::private_peer(Some(peer)) {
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
    let (direct_tx, mut direct_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let conn_id = hub().register_conn(direct_tx);
    let mut rx = hub().subscribe();
    let mut authed = false;
    let mut guest = false;
    let deadline = tokio::time::sleep(AUTH_TIMEOUT);
    tokio::pin!(deadline);

    loop {
        tokio::select! {
            _ = &mut deadline, if !authed => {
                let _ = session.close(None).await;
                break;
            }

            Some(text) = direct_rx.recv() => {
                if session.text(text).await.is_err() {
                    break;
                }
            }

            frame = rx.recv(), if authed => match frame {
                Ok(text) => {
                    if session.text(text).await.is_err() {
                        break;
                    }
                }
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => {
                    let _ = session.close(None).await;
                    break;
                }
            },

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
                                if given == token.as_str() {
                                    hub().set_host_conn(conn_id);
                                    guest = false;
                                    Some(())
                                } else if let Some(device_id) = super::context()
                                    .and_then(|ctx| super::auth::token_device_id(&ctx.pool, given))
                                {
                                    hub().set_device_conn(conn_id, device_id);
                                    guest = false;
                                    Some(())
                                } else if given.is_empty() {
                                    hub().set_device_conn(conn_id, 0);
                                    guest = true;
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
                            let status = crate::suwayomi::status().await;
                            if session.text(ServerFrame::push("suwayomi.status", status)).await.is_err() {
                                break;
                            }
                        } else {
                            let _ = session.close(None).await;
                            break;
                        }
                        continue;
                    }

                    if guest {
                        let allowed = match frame.kind.as_str() {
                            "ping" | "account.auth" => true,
                            "invoke" => matches!(
                                frame
                                    .payload
                                    .get("command")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or_default(),
                                "accounts_list"
                                    | "accounts_create"
                                    | "accounts_unlock"
                                    | "accounts_set_avatar"
                                    | "get_storage_dir"
                                    | "get_app_state"
                            ),
                            _ => false,
                        };
                        if !allowed {
                            if session
                                .text(ServerFrame::error(
                                    frame.id,
                                    "login_required",
                                    "Sign in to a profile first",
                                ))
                                .await
                                .is_err()
                            {
                                break;
                            }
                            continue;
                        }
                    }

                    match frame.kind.as_str() {
                        "account.auth" => {
                            let session_token = frame
                                .payload
                                .get("token")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default();
                            let valid = crate::commands::accounts::session_account_id(session_token).is_some();
                            if valid {
                                guest = false;
                                hub().set_device_conn(conn_id, 0);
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
                            let status = crate::suwayomi::status().await;
                            if session
                                .text(ServerFrame::reply(frame.id, "suwayomi.status", Some(status)))
                                .await
                                .is_err()
                            {
                                break;
                            }
                        }
                        "search.start" => match super::context() {
                            Some(ctx) => {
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
                                let search_id = super::search::run(
                                    ctx,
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
                            }
                        },
                        "search.cancel" => {
                            let search_id = frame
                                .payload
                                .get("search_id")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string();
                            super::search::cancel(&search_id);
                            if session
                                .text(ServerFrame::reply(frame.id, "ok", Some(serde_json::json!({ "cancelled": true }))))
                                .await
                                .is_err()
                            {
                                break;
                            }
                        }
                        "extension.response" => {
                            if let Some(request_id) = frame.id.clone() {
                                match super::hub().claim_response(&request_id, conn_id) {
                                    Some(_) => crate::extension::webview_bridge::dispatch_response(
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
                            spawn_reply(conn_id, id, "extension.fetch.result", async move {
                                match bound {
                                    Some(extension_id) => {
                                        run_extension_fetch(payload, Some(extension_id)).await
                                    }
                                    None => Err("No pending extension request for this fetch".to_string()),
                                }
                            });
                        }
                        "extension.download" => match super::context() {
                            Some(ctx) => {
                                let id = frame.id.clone();
                                let pool = ctx.pool.clone();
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
                                spawn_reply(conn_id, id, "ok", async move {
                                    crate::commands::extension::download_extension_with(
                                        &pool,
                                        &bus,
                                        extension_id,
                                        source_id,
                                        source_name,
                                    )
                                    .await
                                });
                            }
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
                            }
                        },
                        "extension.download.status" => match super::context() {
                            Some(ctx) => {
                                let worker_id = frame
                                    .payload
                                    .get("worker_id")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or_default()
                                    .to_string();
                                let handler =
                                    crate::extension::ExtensionHandler::new(String::new(), ctx.pool.clone(), ctx.bus.clone());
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
                            }
                        },
                        "extension.browse" => match super::context() {
                            Some(ctx) => {
                                let id = frame.id.clone();
                                let pool = ctx.pool.clone();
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
                                spawn_reply(conn_id, id, "browse.result", async move {
                                    crate::commands::events::extension_event::browse_with(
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
                            }
                        },
                        "chapter.download" => match super::context() {
                            Some(ctx) => match serde_json::from_value::<crate::models::DownloadChapterInput>(
                                frame.payload.get("input").cloned().unwrap_or(serde_json::Value::Null),
                            ) {
                                Ok(input) => {
                                    let id = frame.id.clone();
                                    let pool = ctx.pool.clone();
                                    let bus = ctx.bus.clone();
                                    spawn_reply(conn_id, id, "chapter.download.result", async move {
                                        crate::commands::chapter::download_chapter_with(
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
                            },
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
                            }
                        },
                        "chapter.downloads" => {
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
                                Some(crate::commands::events::chapters_event::chapter_downloads_value(
                                    &comic_title,
                                )),
                            );
                            if session.text(outgoing).await.is_err() {
                                break;
                            }
                        }
                        "reading_history" => match super::context() {
                            Some(ctx) => {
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
                                    match crate::commands::events::history_event::dispatch(
                                        operation,
                                        &inner,
                                        &ctx.pool,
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
                                    match crate::commands::events::history_event::reading_history_with(
                                        &ctx.pool,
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
                            }
                        },
                        "events" => match super::context() {
                            Some(ctx) => {
                                let id = frame.id.clone();
                                let pool = ctx.pool.clone();
                                let bus = ctx.bus.clone();
                                let payload = frame.payload.clone();
                                let is_host = super::hub().is_host_conn(conn_id);
                                spawn_reply(conn_id, id, "events", async move {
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
                                            match crate::commands::events::dispatch_operation(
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
                                        crate::commands::events::dispatch_operation(
                                            operation,
                                            &op_payload,
                                            &pool,
                                            &bus,
                                        )
                                        .await
                                    }
                                });
                            }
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
                            }
                        },
                        "invoke" => match super::context() {
                            Some(ctx) => {
                                let id = frame.id.clone();
                                let pool = ctx.pool.clone();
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
                                let is_host = super::hub().is_host_conn(conn_id);
                                spawn_reply(conn_id, id, "ok", async move {
                                    crate::commands::ws_invoke::dispatch(
                                        &pool, &bus, is_host, &command, args,
                                    )
                                    .await
                                });
                            }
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
                            }
                        },
                        "updates.latest" => match super::context() {
                            Some(ctx) => {
                                let outgoing = match
                                    crate::commands::events::comics_event::latest_updates_value(&ctx.pool)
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
                            }
                        },
                        "tracked.comics" => match super::context() {
                            Some(ctx) => {
                                let outgoing = match DbConn::get(&ctx.pool)
                                    .map_err(|e| e.to_string())
                                    .and_then(|conn| {
                                        crate::commands::events::settings_event::tracked_comics_value(&conn)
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
                            }
                        },
                        "sync.status" => match super::context() {
                            Some(ctx) => {
                                let status = crate::commands::system::sync::sync_status_value(&ctx.pool).await;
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
                            }
                        },
                        "sync.start_host" => match super::context() {
                            Some(ctx) => {
                                let pool = ctx.pool.clone();
                                let port = frame
                                    .payload
                                    .get("port")
                                    .and_then(|v| v.as_u64())
                                    .map(|v| v as u16);
                                let id = frame.id.clone();
                                spawn_reply(conn_id, id, "ok", async move {
                                    crate::commands::system::sync::sync_start_host_value(&pool, port)
                                        .await
                                });
                            }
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
                            }
                        },
                        "sync.stop_host" => {
                            let outgoing = match super::context() {
                                Some(_) => {
                                    match crate::commands::system::sync::sync_stop_host_value().await {
                                        Ok(value) => ServerFrame::reply(frame.id, "ok", Some(value)),
                                        Err(message) => {
                                            ServerFrame::error(frame.id, "sync_failed", &message)
                                        }
                                    }
                                }
                                None => ServerFrame::error(
                                    frame.id,
                                    "unavailable",
                                    "Server context unavailable",
                                ),
                            };
                            if session.text(outgoing).await.is_err() {
                                break;
                            }
                        }
                        "sync.connect" => match super::context() {
                            Some(ctx) => {
                                let pool = ctx.pool.clone();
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
                                spawn_reply(conn_id, id, "ok", async move {
                                    crate::commands::system::sync::sync_connect_value(
                                        &pool,
                                        peer_address,
                                        code,
                                    )
                                    .await
                                });
                            }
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
                            }
                        },
                        "settings.get" => {
                            let outgoing = match super::context() {
                                Some(ctx) => match read_setting(ctx, &frame.payload, super::hub().is_host_conn(conn_id)).await {
                                    Ok(value) => {
                                        ServerFrame::reply(frame.id, "settings.value", Some(value))
                                    }
                                    Err(message) => {
                                        ServerFrame::error(frame.id, "settings_failed", &message)
                                    }
                                },
                                None => ServerFrame::error(
                                    frame.id,
                                    "unavailable",
                                    "Server context unavailable",
                                ),
                            };
                            if session.text(outgoing).await.is_err() {
                                break;
                            }
                        }
                        "settings.set" => {
                            let outgoing = match super::context() {
                                Some(ctx) => match write_setting(ctx, &frame.payload, super::hub().is_host_conn(conn_id)).await {
                                    Ok(()) => ServerFrame::reply(
                                        frame.id,
                                        "ok",
                                        Some(serde_json::json!({ "success": true })),
                                    ),
                                    Err(message) => {
                                        ServerFrame::error(frame.id, "settings_failed", &message)
                                    }
                                },
                                None => ServerFrame::error(
                                    frame.id,
                                    "unavailable",
                                    "Server context unavailable",
                                ),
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
    for request_id in orphaned {
        crate::extension::webview_bridge::dispatch_response(
            request_id,
            serde_json::json!({ "error": "requesting device disconnected" }),
        );
    }
}

pub(crate) async fn read_setting(ctx: &super::ServerCtx, payload: &serde_json::Value, is_host: bool) -> Result<serde_json::Value, String> {
    if !is_host {
        if let Some(key) = payload.get("key").and_then(|v| v.as_str()) {
            if crate::services::store::is_sensitive_key(key)
                || key.starts_with("suwayomi")
                || key == "sync_port"
            {
                return Ok(serde_json::Value::Null);
            }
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
        return crate::commands::settings::get_settings_section(&ctx.pool, section, include.as_deref());
    }
    if let Some(key) = payload.get("key").and_then(|v| v.as_str()) {
        let conn = crate::db::DbConn::get(&ctx.pool).map_err(|e| e.to_string())?;
        if crate::services::store::is_sensitive_key(key) {
            if let Ok(Some(v)) = crate::services::SettingsService::get_setting::<serde_json::Value>(&conn, key) {
                let plain = v.as_str().unwrap_or("").to_string();
                if !plain.is_empty() {
                    if let Some(app) = crate::extension::get_app_handle() {
                        if crate::services::store::get_sensitive_string(app, key).is_empty() {
                            let _ = crate::services::store::set_sensitive(
                                app,
                                key,
                                serde_json::Value::String(plain),
                            );
                        }
                    }
                    let _ = crate::services::SettingsService::set_setting(&conn, key, &"");
                }
            }
            let stored = crate::extension::get_app_handle()
                .map(|app| crate::services::store::get_sensitive_string(app, key))
                .unwrap_or_default();
            return Ok(serde_json::Value::String(stored));
        }
        let value = crate::services::SettingsService::get_setting::<serde_json::Value>(&conn, key)
            .map_err(|e| e.to_string())?;
        return Ok(value.unwrap_or(serde_json::Value::Null));
    }
    Err("settings.get requires a section or key".to_string())
}

pub(crate) async fn write_setting(ctx: &super::ServerCtx, payload: &serde_json::Value, is_host: bool) -> Result<(), String> {
    let key = payload
        .get("key")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    if key.is_empty() {
        return Err("settings.set requires a key".to_string());
    }
    if !is_host
        && matches!(
            key.as_str(),
            "web_access_enabled"
                | "web_port"
                | "allow_unchecked_extension_sites"
                | "sync_port"
                | "sync_enabled"
        )
    {
        return Err("Only the host can change this setting".to_string());
    }
    let mut value = payload.get("value").cloned().unwrap_or(serde_json::Value::Null);
    if key == "comic_reading_setting" || key == "novel_reading_setting" {
        let sensitive_key = if key == "comic_reading_setting" {
            "comic_translate_api_key"
        } else {
            "novel_translate_api_key"
        };
        if let Some(obj) = value.as_object_mut() {
            if let Some(serde_json::Value::String(api_key)) = obj.remove("translateApiKey") {
                if let Some(app) = crate::extension::get_app_handle() {
                    crate::services::store::set_sensitive(
                        app,
                        sensitive_key,
                        serde_json::Value::String(api_key),
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
            obj.insert(
                "translateApiKey".to_string(),
                serde_json::Value::String(String::new()),
            );
        }
    }
    let conn = crate::db::DbConn::get(&ctx.pool).map_err(|e| e.to_string())?;
    if crate::services::store::is_sensitive_key(&key) {
        if value.as_str().map(|s| !s.is_empty()).unwrap_or(false) {
            if let Some(app) = crate::extension::get_app_handle() {
                crate::services::store::set_sensitive(app, &key, value)
                    .map_err(|e| e.to_string())?;
            }
        }
        return Ok(());
    }
    crate::services::SettingsService::set_setting(&conn, &key, &value).map_err(|e| e.to_string())?;
    if key == "allow_unchecked_extension_sites" {
        crate::commands::settings::apply_extension_site_policy(&conn);
    }
    Ok(())
}

async fn run_extension_fetch(
    payload: serde_json::Value,
    bound_extension_id: Option<String>,
) -> Result<serde_json::Value, String> {
    let app = crate::extension::get_app_handle().ok_or_else(|| "App handle unavailable".to_string())?;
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
        crate::extension::http_proxy::extension_fetch(app.clone(), id, extension_id, url, opts)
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
