use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tracing::{info, warn};

pub use wzsource::core::bus::ExtensionBus;

pub fn start_update_check_task(bus: Arc<ExtensionBus>) {
    crate::context::spawn(async move {
        loop {
            for ctx in crate::accounts::sessions::active_contexts() {
                let result = crate::context::CURRENT_ACCOUNT
                    .scope(ctx.account_id, run_update_check(&ctx.pool, &bus))
                    .await;
                if let Err(e) = result {
                    warn!("Update check failed for account {}: {}", ctx.account_id, e);
                }
            }
            tokio::time::sleep(Duration::from_secs(3600)).await;
        }
    });
}

async fn run_update_check(pool: &crate::db::DbPool, bus: &Arc<ExtensionBus>) -> anyhow::Result<()> {
    use crate::db::DbConn;
    use crate::extension::ExtensionHandler;
    use crate::services::{ComicService, SourceService};

    let (source_link, due) = {
        let conn = DbConn::get(pool)?;
        let Some(source) = SourceService::get_active_source(&conn)? else {
            return Ok(());
        };
        (source.source_link, ComicService::get_due_for_check(&conn)?)
    };
    if due.is_empty() {
        return Ok(());
    }

    let handler = ExtensionHandler::new(source_link, pool.clone(), bus.clone());
    let mut dead_extensions = std::collections::HashSet::new();

    for comic in due {
        if dead_extensions.contains(&comic.extension_id) {
            continue;
        }
        if comic.extension_id == "mangabaka" || comic.extension_id == "local-library" {
            continue;
        }
        let _kind = {
            let extensions = handler.extensions.lock().await;
            extensions
                .get(&comic.extension_id)
                .map(|info| info.kind.clone())
                .unwrap_or_else(crate::models::default_extension_kind)
        };
        let info = match handler.manga_info(&comic.extension_id, &comic.ext_id).await {
            Ok(v) if v.get("error").is_none() => v,
            Ok(v) => {
                let err = v
                    .get("error")
                    .and_then(|e| e.as_str())
                    .unwrap_or("unknown")
                    .to_string();
                if err.contains("EOF") || err.contains("Failed to decode") {
                    dead_extensions.insert(comic.extension_id.clone());
                }
                warn!("Update check for {} returned error: {}", comic.ext_id, err);
                continue;
            }
            Err(e) => {
                let msg = e.to_string();
                if msg.contains("EOF") || msg.contains("Failed to decode") {
                    dead_extensions.insert(comic.extension_id.clone());
                }
                warn!("Update check for {} failed: {}", comic.ext_id, msg);
                continue;
            }
        };

        let parsed_status = status_of(&info);
        let status = if parsed_status == "Unknown" {
            comic
                .status
                .clone()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Unknown".to_string())
        } else {
            parsed_status
        };

        let chapters: Vec<&Value> = info
            .get("chapters")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().collect())
            .unwrap_or_default();

        let mut dated: Vec<(f64, chrono::NaiveDate)> = chapters
            .iter()
            .filter_map(|item| Some((chapter_number_of(item)?, chapter_date_of(item)?)))
            .collect();
        dated.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

        let latest_number = chapters
            .iter()
            .filter_map(|item| chapter_number_of(item))
            .fold(None::<f64>, |acc, n| Some(acc.map_or(n, |a: f64| a.max(n))));
        let latest_date = dated
            .iter()
            .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(_, d)| *d);
        let latest_chapter = latest_number.map(|n| n as i64);

        let interval_days: i64 = {
            let mut cadence: Option<i64> = None;
            if dated.len() >= 2 {
                let mut prev: Option<chrono::NaiveDate> = None;
                for (_, d) in &dated {
                    if let Some(p) = prev {
                        let diff = (*d - p).num_days();
                        if diff > 0 {
                            cadence = Some(diff.clamp(1, 31));
                        }
                    }
                    prev = Some(*d);
                }
            }
            cadence.unwrap_or(match status.as_str() {
                "Completed" => 365,
                "Hiatus" => 30,
                _ => 7,
            })
        };

        let is_new_chapter = matches!(
            (comic.latest_chapter, latest_chapter),
            (Some(old), Some(new)) if new > old
        );

        let updated = {
            let conn = DbConn::get(pool)?;
            ComicService::record_check(
                &conn,
                &comic,
                status,
                latest_chapter,
                latest_date,
                interval_days,
            )?
        };

        if is_new_chapter {
            let event = json!({
                "jsonrpc": "2.0",
                "method": "comic_updated",
                "params": crate::commands::comic::build_comic_data(&updated)
            });
            crate::context::push_app_event(event);
            info!(
                "New chapter detected for {}: latest now {:?}",
                comic.ext_id, updated.latest_chapter
            );
        }

        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    Ok(())
}

fn chapter_number_of(item: &Value) -> Option<f64> {
    item.get("number")
        .and_then(|v| v.as_f64())
        .or_else(|| item.get("chapter").and_then(|v| v.as_f64()))
        .or_else(|| {
            item.get("id")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<f64>().ok())
        })
}

fn chapter_date_of(item: &Value) -> Option<chrono::NaiveDate> {
    for key in [
        "date",
        "release_date",
        "released_at",
        "published_at",
        "datetime",
        "time",
        "chapter_date",
        "updated_at",
    ] {
        if let Some(s) = item.get(key).and_then(|v| v.as_str()) {
            if let Some(d) = crate::services::parse_comic_date(s) {
                return Some(d);
            }
        }
    }
    None
}

fn status_of(info: &Value) -> String {
    for key in ["status", "publication_status", "state", "release_status"] {
        if let Some(s) = info.get(key).and_then(|v| v.as_str()) {
            let normalized = crate::services::normalize_status(Some(s));
            if normalized != "Unknown" {
                return normalized;
            }
        }
    }
    "Unknown".to_string()
}