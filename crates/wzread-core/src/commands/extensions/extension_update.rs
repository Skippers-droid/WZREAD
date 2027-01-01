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

pub fn start_auto_update_task() {
    crate::context::spawn(async move {
        loop {
            if is_auto_update_enabled() {
                for ctx in crate::accounts::sessions::active_contexts() {
                    let result = crate::context::CURRENT_ACCOUNT
                        .scope(ctx.account_id, run_update_check(&ctx.pool))
                        .await;
                    if let Err(e) = result {
                        tracing::warn!(
                            "Auto-update check failed for account {}: {:#}",
                            ctx.account_id,
                            e
                        );
                    }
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

        if let Err(e) = check_compat_updates(pool, source_id, &source_link, &source_name).await
        {
            tracing::warn!(
                "Compatibility update check for source {} failed: {:#}",
                source_name, e
            );
        }

        if let Err(e) = check_cjs_updates(pool, source_id, &source_link, &source_name).await {
            tracing::warn!("CJS update check for source {} failed: {:#}", source_name, e);
        }
    }

    Ok(())
}

async fn check_compat_updates(
    pool: &DbPool,
    source_id: i64,
    source_link: &str,
    source_name: &str,
) -> anyhow::Result<()> {
    if !crate::commands::extensions::repositories::is_compat_link(source_link) {
        return Ok(());
    }
    let entries = crate::commands::extensions::repositories::fetch_compat_entries(source_link).await?;
    let conn = DbConn::get(pool)?;
    let loaded = SourceService::get_loaded_extensions(&conn, source_id)?;
    for ext in loaded {
        let Some(extension_id) = ext.extension_id else {
            continue;
        };
        if !crate::extension::provider::is_compat(&extension_id) {
            continue;
        }
        let native_id = crate::commands::extensions::repositories::compat_native_id(&extension_id);
        let Some(entry) = entries
            .iter()
            .find(|entry| {
                crate::commands::extensions::repositories::compat_native_id(&entry.id)
                    .eq_ignore_ascii_case(&native_id)
            })
        else {
            continue;
        };
        let installed_version = ext.version.unwrap_or_default();
        let has_update = if let Some(repo_code) = entry.version_code {
            // Try to parse installed version as a version code for numeric comparison
            installed_version
                .parse::<i64>()
                .map(|installed_code| repo_code > installed_code)
                .unwrap_or_else(|_| entry.version != installed_version)
        } else {
            entry.version != installed_version
        };
        if !has_update {
            continue;
        }
        tracing::info!("Compatibility update available for {} in {}", native_id, source_name);
        crate::commands::extensions::extension::emit_extension_installing(
            &extension_id,
            &ext.extension_name,
            true,
        );
        if let Err(error) = crate::commands::extension::install_external_package(
            pool,
            &extension_id,
            Some(source_id).map(|id| id.to_string()).as_deref(),
            true,
        )
        .await
        {
            tracing::warn!("Compatibility update for {} failed: {}", native_id, error);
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
        if ext
            .extension_id
            .as_deref()
            .map(crate::extension::provider::is_compat)
            .unwrap_or(false)
        {
            continue;
        }
        let ext_id = &ext.extension_name;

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

    crate::context::spawn(async move {
        let _ = handler_clone.download_extension(&ext_id, &worker_id_clone, None).await;
    });

    Ok(())
}

pub async fn get_auto_update_enabled() -> bool {
    is_auto_update_enabled()
}

pub async fn set_auto_update_enabled_cmd(enabled: bool) {
    set_auto_update_enabled(enabled);
}