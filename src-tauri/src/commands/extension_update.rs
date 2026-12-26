use crate::db::DbConn;
use crate::db::DbPool;
use crate::services::SourceService;
use serde_json::Value;
use std::time::Duration;

const AUTO_UPDATE_INTERVAL: Duration = Duration::from_secs(3600);

static AUTO_UPDATE_ENABLED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(true);

pub fn set_auto_update_enabled(enabled: bool) {
    AUTO_UPDATE_ENABLED.store(enabled, std::sync::atomic::Ordering::SeqCst);
}

pub fn is_auto_update_enabled() -> bool {
    AUTO_UPDATE_ENABLED.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn start_auto_update_task(pool: DbPool) {
    tauri::async_runtime::spawn(async move {
        loop {
            if is_auto_update_enabled() {
                if let Err(e) = run_update_check(&pool).await {
                    tracing::warn!("Auto-update check failed: {:#}", e);
                }
            }
            tokio::time::sleep(AUTO_UPDATE_INTERVAL).await;
        }
    });
}

async fn run_update_check(pool: &DbPool) -> anyhow::Result<()> {
    let conn = DbConn::get(pool)?;
    let sources = SourceService::get_all_sources(&conn)?;

    for source in sources {
        let source_id = source.id;
        let source_link = source.source_link.clone();
        let source_name = source.source_name.clone();

        if let Err(e) = check_tachiyomi_updates(pool, source_id, &source_link, &source_name).await
        {
            tracing::warn!(
                "Tachiyomi update check for source {} failed: {:#}",
                source_name, e
            );
        }

        if let Err(e) = check_cjs_updates(pool, source_id, &source_link, &source_name).await {
            tracing::warn!("CJS update check for source {} failed: {:#}", source_name, e);
        }
    }

    Ok(())
}

async fn check_tachiyomi_updates(
    pool: &DbPool,
    source_id: i64,
    source_link: &str,
    _source_name: &str,
) -> anyhow::Result<()> {
    let conn = DbConn::get(pool)?;
    let loaded = SourceService::get_loaded_extensions(&conn, source_id)?;

    for ext in loaded {
        let ext_id = &ext.extension_name;

        let pkg = if ext_id.starts_with("tachiyomi:") {
            ext_id.trim_start_matches("tachiyomi:").to_string()
        } else if ext_id.starts_with("eu.kanade.tachiyomi.extension.") {
            ext_id.clone()
        } else {
            continue;
        };

        let stored_version_code: String = ext.version.clone().unwrap_or_default();

        let index_url = format!("{}/index.json", source_link.trim_end_matches('/'));
        let resp = reqwest::Client::new()
            .get(&index_url)
            .timeout(Duration::from_secs(30))
            .send()
            .await;

        let Ok(resp) = resp else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }

        let Ok(body) = resp.text().await else {
            continue;
        };
        let manifest: Value = match serde_json::from_str(&body) {
            Ok(v) => v,
            Err(_) => continue,
        };

        let extensions = match manifest
            .pointer("/extensionList/extensions")
            .and_then(|v| v.as_array())
        {
            Some(arr) => arr,
            None => continue,
        };

        for ext_entry in extensions {
            let pkg_name = ext_entry
                .get("packageName")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if pkg_name != pkg {
                continue;
            }

            let remote_version_code: String = ext_entry
                .get("versionCode")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            if !remote_version_code.is_empty() && remote_version_code != stored_version_code {
                tracing::info!(
                    "Tachiyomi update available for {}: {} -> {}",
                    ext_id,
                    stored_version_code,
                    remote_version_code
                );

                let _ = crate::commands::extension::install_keiyoushi_extension(
                    pool,
                    &pkg,
                    Some(source_id).map(|id| id.to_string()).as_deref(),
                )
                .await;
            }
            break;
        }
    }

    Ok(())
}

async fn check_cjs_updates(
    pool: &DbPool,
    source_id: i64,
    source_link: &str,
    _source_name: &str,
) -> anyhow::Result<()> {
    let conn = DbConn::get(pool)?;
    let loaded = SourceService::get_loaded_extensions(&conn, source_id)?;

    for ext in loaded {
        let ext_id = &ext.extension_name;

        if ext_id.starts_with("tachiyomi:") || ext_id.starts_with("eu.kanade.tachiyomi.extension.") {
            continue;
        }

        let buildstate_url = format!("{}/.buildstate.json", source_link.trim_end_matches('/'));
        let resp = reqwest::Client::new()
            .get(&buildstate_url)
            .timeout(Duration::from_secs(30))
            .send()
            .await;

        let Ok(resp) = resp else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }

        let Ok(body) = resp.text().await else {
            continue;
        };
        let buildstate: Value = match serde_json::from_str(&body) {
            Ok(v) => v,
            Err(_) => continue,
        };

        let ext_state = match buildstate.get(ext_id) {
            Some(v) => v,
            None => continue,
        };

        let remote_js_hash = ext_state
            .get("jsHash")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let stored_js_hash: String = ext.version.clone().unwrap_or_default();

        if !remote_js_hash.is_empty() && remote_js_hash != stored_js_hash {
            tracing::info!(
                "CJS update available for {}: hash changed",
                ext_id
            );

            let _ = reinstall_cjs_extension(pool, ext_id, source_id, _source_name).await;
        }
    }

    Ok(())
}

async fn reinstall_cjs_extension(
    pool: &DbPool,
    extension_id: &str,
    source_id: i64,
    _source_name: &str,
) -> anyhow::Result<()> {
    use crate::extension::ExtensionHandler;

    let conn = DbConn::get(pool)?;
    let sources = SourceService::get_all_sources(&conn)?;
    let source = sources
        .iter()
        .find(|s| s.id == source_id)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("source {} not found", source_id))?;

    let handler = ExtensionHandler::new(
        source.source_link,
        pool.clone(),
        std::sync::Arc::new(crate::extension::bus::ExtensionBus::new(
            std::path::PathBuf::new(),
            0,
        )),
    );
    let worker_id = handler.create_download_worker(extension_id).await;

    let handler_clone = handler.clone();
    let ext_id = extension_id.to_string();
    let worker_id_clone = worker_id.clone();

    tokio::spawn(async move {
        let _ = handler_clone.download_extension(&ext_id, &worker_id_clone, None).await;
    });

    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_auto_update_enabled() -> bool {
    is_auto_update_enabled()
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_auto_update_enabled_cmd(enabled: bool) {
    set_auto_update_enabled(enabled);
}
