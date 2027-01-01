use crate::db::DbConn;
use crate::db::DbPool;
use crate::extension::bus::ExtensionBus;
use crate::extension::ExtensionHandler;
use crate::services::SourceService;
use serde_json::{json, Value};
use std::sync::Arc;
use tracing::{debug, error, info, warn};

pub async fn get_sources(pool: DbPool) -> Result<Value, String> {
    let conn = DbConn::get(&pool).map_err(|e| {
        error!("Failed to get DB connection: {}", e);
        e.to_string()
    })?;
    let sources = SourceService::get_all_sources(&conn).map_err(|e| {
        error!("Failed to get sources: {}", e);
        e.to_string()
    })?;
    serde_json::to_value(sources).map_err(|e| {
        error!("Failed to serialize sources: {}", e);
        e.to_string()
    })
}

pub async fn get_active_source(pool: DbPool) -> Result<Option<crate::models::Source>, String> {
    let conn = DbConn::get(&pool).map_err(|e| {
        error!("Failed to get DB connection: {}", e);
        e.to_string()
    })?;
    let source = SourceService::get_active_source(&conn).map_err(|e| {
        error!("Failed to get active source: {}", e);
        e.to_string()
    })?;
    Ok(source)
}

pub async fn save_source(
    pool: DbPool,
    bus: Arc<ExtensionBus>,
    source_name: String,
    source_link: Option<String>,
    is_active: bool,
) -> Result<Value, String> {
    save_source_with(&pool, &bus, source_name, source_link, is_active).await
}

pub(crate) async fn save_source_with(
    pool: &DbPool,
    bus: &Arc<ExtensionBus>,
    source_name: String,
    source_link: Option<String>,
    is_active: bool,
) -> Result<Value, String> {
    info!("Saving source: {} ({:?})", source_name, source_link);

    let source_link = source_link.ok_or_else(|| "No source link provided".to_string())?;
    let mut final_source_link =
        crate::commands::extensions::repositories::detect_source_link(&source_link).await;
    if crate::commands::extensions::repositories::is_lnreader_link(&final_source_link) {
        let manifest = crate::commands::extensions::repositories::lnreader_manifest_url(&final_source_link);
        if !manifest.to_ascii_lowercase().ends_with(".json") {
            return Err("LNReader manifest URL required: add the JSON plugin list URL, not a repository page".to_string());
        }
    }
    if final_source_link.ends_with("index.pb") {
        final_source_link = final_source_link.replace("index.pb", "index.min.json");
    }

    debug!("Source link resolved: {}", redact_url(&final_source_link));

    let source = {
        let conn = DbConn::get(pool).map_err(|error| {
            error!("Failed to get DB connection: {}", error);
            error.to_string()
        })?;
        SourceService::save_source(&conn, &source_name, &final_source_link, is_active).map_err(
            |error| {
                error!("Failed to save source: {}", error);
                error.to_string()
            },
        )?
    };

    info!("Source saved with ID: {}", source.id);

    if crate::commands::extensions::repositories::is_compat_link(&final_source_link) {
        let allow_adult = {
            let conn = DbConn::get(pool).ok();
            conn.and_then(|conn| {
                crate::services::SettingsService::get_setting::<bool>(&conn, "show_adult_sources")
                    .ok()
                    .flatten()
            })
            .unwrap_or(false)
        };
        let entries = crate::commands::extensions::repositories::compat_catalog_entries(
            &source.source_name,
            source.id,
            &final_source_link,
            allow_adult,
        )
        .await;
        let extensions_list =
            serde_json::from_value::<Vec<crate::models::ExtensionListItem>>(Value::Array(entries))
                .map_err(|error| error.to_string())?;
        let mut conn = DbConn::get(pool).map_err(|error| error.to_string())?;
        SourceService::save_loaded_extensions(&mut conn, source.id, &extensions_list)
            .map_err(|error| error.to_string())?;
    } else {
        let handler = ExtensionHandler::new(final_source_link.clone(), pool.clone(), bus.clone());
        match handler.get_source_extensions().await {
            Ok(extensions_result) => {
                if let Some(extensions) = extensions_result
                    .get("extensions")
                    .and_then(|value| value.as_array())
                {
                    let source_extensions: Vec<Value> = extensions
                        .iter()
                        .filter(|extension| {
                            extension.get("source_id").and_then(Value::as_i64) == Some(source.id)
                        })
                        .cloned()
                        .collect();
                    let extensions_list = serde_json::from_value::<
                        Vec<crate::models::ExtensionListItem>,
                    >(Value::Array(source_extensions))
                    .map_err(|error| error.to_string())?;
                    let mut conn = DbConn::get(pool).map_err(|error| error.to_string())?;
                    SourceService::save_loaded_extensions(&mut conn, source.id, &extensions_list)
                        .map_err(|error| error.to_string())?;
                }
            }
            Err(error) => warn!(
                "Failed to load extensions from manifest for source {}: {}",
                source.id, error
            ),
        }
    }

    serde_json::to_value(source).map_err(|error| error.to_string())
}

fn redact_url(url: &str) -> String {
    let trimmed = url.trim();
    if let Some((base, _)) = trimmed.split_once('?') {
        return base.to_string();
    }
    if let Some((base, _)) = trimmed.split_once('#') {
        return base.to_string();
    }
    trimmed.to_string()
}

pub async fn set_active_source(
    pool: DbPool,
    source_id: i64,
    is_active: Option<bool>,
) -> Result<(), String> {
    info!(
        "Setting active source ID: {}, is_active: {:?}",
        source_id, is_active
    );

    let conn = DbConn::get(&pool).map_err(|e| {
        error!("Failed to get DB connection: {}", e);
        e.to_string()
    })?;

    SourceService::set_active_source(&conn, source_id, is_active.unwrap_or(true)).map_err(|e| {
        error!("Failed to set active source: {}", e);
        e.to_string()
    })?;

    info!("Active source set to ID: {}", source_id);
    Ok(())
}

pub async fn delete_source(pool: DbPool, id: i64) -> Result<(), String> {
    info!("Deleting source ID: {}", id);

    let conn = DbConn::get(&pool).map_err(|e| {
        error!("Failed to get DB connection: {}", e);
        e.to_string()
    })?;

    SourceService::delete_source(&conn, id).map_err(|e| {
        error!("Failed to delete source: {}", e);
        e.to_string()
    })?;

    info!("Source ID {} deleted", id);
    Ok(())
}

#[derive(serde::Deserialize)]
pub struct GetSourceExtensionsArgs {
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub nsfw: Option<bool>,
    #[serde(default)]
    pub source_id: Option<i64>,
}

pub async fn get_source_extensions(
    pool: DbPool,
    bus: Arc<ExtensionBus>,
    args: Option<GetSourceExtensionsArgs>,
) -> Result<Value, String> {
    let result = get_source_extensions_with(&pool, &bus).await?;
    let result = apply_source_filters(result, args.as_ref());
    Ok(serialize_paginated(result, args))
}

pub(crate) fn apply_source_filters(result: Value, args: Option<&GetSourceExtensionsArgs>) -> Value {
    let Some(args) = args else {
        return result;
    };
    let search = args
        .search
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(|q| q.to_lowercase());
    let kind = args
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .map(|k| {
            if k == "novel" || k == "anime" {
                k.to_string()
            } else {
                "comic".to_string()
            }
        });
    let include_nsfw = args.nsfw.unwrap_or(false);
    let source_id = args.source_id;

    let Some(obj) = result.as_object() else {
        return result;
    };
    let Some(extensions) = obj.get("extensions").and_then(|v| v.as_array()) else {
        return result;
    };

    let filtered: Vec<Value> = extensions
        .iter()
        .filter(|ext| {
            if let Some(wanted) = source_id {
                if ext.get("source_id").and_then(|v| v.as_i64()) != Some(wanted) {
                    return false;
                }
            }
            let is_nsfw = ext
                .get("is_nsfw")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if is_nsfw && !include_nsfw {
                return false;
            }
            if let Some(kind) = &kind {
                let ext_kind = ext.get("kind").and_then(|v| v.as_str()).unwrap_or("comic");
                let normalized = match ext_kind {
                    "novel" | "anime" => ext_kind,
                    _ => "comic",
                };
                if normalized != kind {
                    return false;
                }
            }
            match &search {
                None => true,
                Some(q) => ["name", "id", "description"].iter().any(|field| {
                    ext.get(*field)
                        .and_then(|v| v.as_str())
                        .map(|v| v.to_lowercase().contains(q))
                        .unwrap_or(false)
                }),
            }
        })
        .cloned()
        .collect();

    let mut out = obj.clone();
    out.insert("total".into(), Value::from(filtered.len() as u32));
    out.insert("extensions".into(), Value::Array(filtered));
    rebuild_kind_arrays(&mut out);
    Value::Object(out)
}

pub(crate) fn serialize_paginated_opt(result: Value, page: i64, limit: i64) -> Value {
    let page = page.max(1);
    let limit = limit.clamp(1, 200);
    paginate(result, page as i64, limit as i64)
}

pub(crate) fn serialize_paginated(result: Value, args: Option<GetSourceExtensionsArgs>) -> Value {
    let (page, limit) = match args {
        Some(a) => (
            a.page.unwrap_or(1).max(1) as i64,
            a.limit.unwrap_or(50).clamp(1, 200) as i64,
        ),
        None => (1, 50),
    };
    paginate(result, page, limit)
}

fn rebuild_kind_arrays(out: &mut serde_json::Map<String, Value>) {
    let extensions = out
        .get("extensions")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let kind_of = |v: &Value| -> String {
        v.get("kind")
            .and_then(|k| k.as_str())
            .unwrap_or("comic")
            .to_string()
    };
    out.insert(
        "anime".into(),
        Value::Array(
            extensions
                .iter()
                .filter(|e| kind_of(e) == "anime")
                .cloned()
                .collect(),
        ),
    );
    out.insert(
        "novel".into(),
        Value::Array(
            extensions
                .iter()
                .filter(|e| kind_of(e) == "novel")
                .cloned()
                .collect(),
        ),
    );
    out.insert(
        "comic".into(),
        Value::Array(
            extensions
                .iter()
                .filter(|e| {
                    let k = kind_of(e);
                    k != "anime" && k != "novel"
                })
                .cloned()
                .collect(),
        ),
    );
}

fn extension_state_key(id: &str) -> String {
    let lower = id.trim().to_ascii_lowercase();
    for prefix in [
        "lnreader:",
        "aidoku:",
        "paperback:",
        "compat:",
        "tachiyomi:",
        "mihon:",
        "ireader:",
        "aniyomi:",
        "apk:",
    ] {
        if lower.starts_with(prefix) {
            return lower[prefix.len()..].to_string();
        }
    }
    lower
}

fn is_filesystem_extension(entry: &Value) -> bool {
    let extension_type = entry
        .get("extension_type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(extension_type.as_str(), "lnreader" | "aidoku" | "paperback" | "compat")
        || ["lnreader:", "aidoku:", "paperback:", "compat:"]
            .iter()
            .any(|prefix| {
                entry
                    .get("id")
                    .and_then(Value::as_str)
                    .map(|id| id.to_ascii_lowercase().starts_with(prefix))
                    .unwrap_or(false)
            })
}

fn retain_active_source_extensions(result: &mut Value, pool: &DbPool) {
    let Ok(conn) = DbConn::get(pool) else {
        return;
    };
    let Ok(sources) = SourceService::get_all_sources(&conn) else {
        return;
    };
    let active_source_ids: std::collections::HashSet<i64> = sources
        .iter()
        .filter(|source| source.is_active)
        .map(|source| source.id)
        .collect();
    if let Some(entries) = result.get_mut("extensions").and_then(Value::as_array_mut) {
        entries.retain(|entry| {
            entry
                .get("source_id")
                .and_then(Value::as_i64)
                .map(|source_id| active_source_ids.contains(&source_id))
                .unwrap_or(true)
        });
    }
    if let Some(object) = result.as_object_mut() {
        rebuild_kind_arrays(object);
    }
}

fn synchronize_extension_state(result: &mut Value, pool: &DbPool) {
    let Ok(mut conn) = DbConn::get(pool) else {
        return;
    };
    let Ok(sources) = SourceService::get_all_sources(&conn) else {
        return;
    };
    let mut states = std::collections::HashMap::new();
    for source in &sources {
        if let Ok(extensions) = SourceService::get_loaded_extensions(&conn, source.id) {
            for extension in extensions {
                if let Some(id) = extension.extension_id {
                    states.insert(
                        (source.id, extension_state_key(&id)),
                        (extension.is_active, extension.download_status),
                    );
                }
            }
        }
    }

    let mut missing = Vec::new();
    if let Some(entries) = result.get_mut("extensions").and_then(Value::as_array_mut) {
        for entry in entries {
            let Some(source_id) = entry.get("source_id").and_then(Value::as_i64) else {
                continue;
            };
            let Some(id) = entry.get("id").and_then(Value::as_str) else {
                continue;
            };
            let key = (source_id, extension_state_key(id));
            let filesystem = is_filesystem_extension(entry);
            let installed = entry
                .get("download_status")
                .and_then(Value::as_str)
                == Some("completed");
            if let Some((active, status)) = states.get(&key).cloned() {
                let completed = installed || status == "completed";
                entry["is_active"] = Value::Bool(active);
                entry["is_loaded"] = Value::Bool(completed);
                entry["download_status"] = Value::String(if completed {
                    "completed".to_string()
                } else {
                    status
                });
            } else if filesystem && installed {
                // Migrate older filesystem-only LNReader/Aidoku installations into
                // the same registry used by settings, search, and activation.
                if let Ok(mut item) =
                    serde_json::from_value::<crate::models::ExtensionListItem>(entry.clone())
                {
                    item.source_id = Some(source_id);
                    item.is_loaded = true;
                    item.download_status = "completed".to_string();
                    states.insert(key, (item.is_active, item.download_status.clone()));
                    missing.push((source_id, item));
                }
            } else if filesystem {
                entry["is_active"] = Value::Bool(false);
            }
        }
    }
    for (source_id, item) in missing {
        let item_id = item.id.clone();
        if let Err(error) = SourceService::save_loaded_extensions(&mut conn, source_id, &[item]) {
            warn!("Failed to synchronize extension {}: {}", item_id, error);
        }
    }
    if let Some(object) = result.as_object_mut() {
        rebuild_kind_arrays(object);
    }
}

fn paginate(result: Value, page: i64, limit: i64) -> Value {
    let Some(obj) = result.as_object() else {
        return result;
    };
    let extensions = obj
        .get("extensions")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let total = extensions.len();
    let limit_usize = limit as usize;
    let total_pages =
        ((total as u32).saturating_add(limit_usize as u32 - 1) / limit_usize as u32).max(1);
    let start = ((page - 1) as usize) * limit_usize;
    let end = (start + limit_usize).min(total);
    let page_items = extensions[start.min(total)..end].to_vec();
    let mut out = obj.clone();
    out.insert("extensions".into(), Value::Array(page_items));
    out.insert("total".into(), Value::from(total as u32));
    out.insert("page".into(), Value::from(page));
    out.insert("limit".into(), Value::from(limit));
    out.insert("total_pages".into(), Value::from(total_pages));
    rebuild_kind_arrays(&mut out);
    Value::Object(out)
}

const CATALOG_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(300);

type CatalogCache = std::collections::HashMap<i64, (std::time::Instant, Value)>;

fn catalog_cache() -> &'static std::sync::Mutex<CatalogCache> {
    static CACHE: once_cell::sync::OnceCell<std::sync::Mutex<CatalogCache>> =
        once_cell::sync::OnceCell::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(CatalogCache::new()))
}

pub fn invalidate_catalog_cache() {
    if let Ok(mut guard) = catalog_cache().lock() {
        guard.clear();
    }
    crate::extension::loader::invalidate_manifest_cache();
}

fn cached_catalog(account_id: i64) -> Option<Value> {
    let guard = catalog_cache().lock().ok()?;
    guard
        .get(&account_id)
        .filter(|(at, _)| at.elapsed() < CATALOG_CACHE_TTL)
        .map(|(_, value)| value.clone())
}

fn cached_catalog_any(account_id: i64) -> Option<Value> {
    let guard = catalog_cache().lock().ok()?;
    guard.get(&account_id).map(|(_, value)| value.clone())
}

async fn store_catalog_entries(
    sources: &[crate::models::SourceWithExtensions],
    allow_adult: bool,
) -> (Vec<Value>, bool) {
    let mut entries = Vec::new();
    for source in sources {
        entries.extend(
            crate::commands::extensions::repositories::compat_catalog_entries(
                &source.source_name,
                source.id,
                &source.source_link,
                allow_adult,
            )
            .await,
        );
    }
    (entries, true)
}

pub(crate) async fn get_source_extensions_with(
    pool: &DbPool,
    bus: &Arc<ExtensionBus>,
) -> Result<Value, String> {
    let previous_catalog = cached_catalog_any(pool.account_id());
    if let Some(mut cached) = cached_catalog(pool.account_id()) {
        retain_active_source_extensions(&mut cached, pool);
        synchronize_extension_state(&mut cached, pool);
        return Ok(cached);
    }

    let sources: Vec<crate::models::SourceWithExtensions> = {
        let conn = DbConn::get(pool).map_err(|e| {
            error!("Failed to get DB connection: {}", e);
            e.to_string()
        })?;
        SourceService::get_all_sources(&conn).map_err(|e| {
            error!("Failed to get sources: {}", e);
            e.to_string()
        })?
    };

    let cjs_source = sources
        .iter()
        .find(|s| s.is_active && is_cjs_link(&s.source_link));
    let lnreader_sources: Vec<crate::models::SourceWithExtensions> = sources
        .iter()
        .filter(|s| {
            s.is_active
                && crate::commands::extensions::repositories::is_lnreader_link(&s.source_link)
        })
        .cloned()
        .collect();
    let aidoku_sources: Vec<crate::models::SourceWithExtensions> = sources
        .iter()
        .filter(|s| {
            s.is_active && crate::commands::extensions::repositories::is_aidoku_link(&s.source_link)
        })
        .cloned()
        .collect();
    let store_sources: Vec<crate::models::SourceWithExtensions> = sources
        .iter()
        .filter(|s| {
            s.is_active
                && !is_cjs_link(&s.source_link)
                && crate::commands::extensions::repositories::is_compat_link(&s.source_link)
                && !s
                    .source_link
                    .trim()
                    .to_ascii_lowercase()
                    .starts_with("paperback:")
        })
        .cloned()
        .collect();

    let manifest_fut = async {
        match cjs_source {
            Some(source) => {
                let handler =
                    ExtensionHandler::new(source.source_link.clone(), pool.clone(), bus.clone());
                handler.get_active_source_extensions().await
            }
            None => Ok(json!({
                "success": true,
                "extensions": [],
                "anime": [],
                "comic": [],
                "novel": [],
            })),
        }
    };
    let allow_adult = {
        let conn = DbConn::get(pool).ok();
        conn.and_then(|conn| {
            crate::services::SettingsService::get_setting::<bool>(&conn, "show_adult_sources")
                .ok()
                .flatten()
        })
        .unwrap_or(false)
    };
    let has_external_sources = !lnreader_sources.is_empty() || !aidoku_sources.is_empty();
    let store_fut = store_catalog_entries(&store_sources, allow_adult);
    let external_fut = async {
        let mut entries: Vec<Value> = Vec::new();
        for source in &lnreader_sources {
            entries.extend(
                crate::commands::extensions::repositories::lnreader_catalog_entries(
                    &source.source_name,
                    source.id,
                    &source.source_link,
                )
                .await?,
            );
        }
        for source in &aidoku_sources {
            entries.extend(
                crate::commands::extensions::repositories::aidoku_catalog_entries(
                    &source.source_name,
                    source.id,
                    &source.source_link,
                    allow_adult,
                )
                .await?,
            );
        }
        Ok::<Vec<Value>, String>(entries)
    };

    let (cjs_result, (store_entries, complete), external_result) =
        tokio::join!(manifest_fut, store_fut, external_fut);
    let mut result = cjs_result.map_err(|e| {
        error!("Failed to get source extensions: {}", e);
        e.to_string()
    })?;
    let mut external_entries = match external_result {
        Ok(entries) => entries,
        Err(error) => {
            if let Some(mut cached) = previous_catalog {
                retain_active_source_extensions(&mut cached, pool);
                synchronize_extension_state(&mut cached, pool);
                return Ok(cached);
            }
            return Err(error);
        }
    };
    let external_has_entries = !external_entries.is_empty();

    if let Some(arr) = result.get_mut("extensions").and_then(|v| v.as_array_mut()) {
        for entry in store_entries {
            let id = entry.get("id").and_then(|i| i.as_str()).unwrap_or_default();
            if arr
                .iter()
                .any(|v| v.get("id").and_then(|i| i.as_str()) == Some(id))
            {
                continue;
            }
            arr.push(entry);
        }
        for entry in external_entries.drain(..) {
            let id = entry.get("id").and_then(|i| i.as_str()).unwrap_or_default();
            if arr
                .iter()
                .any(|v| v.get("id").and_then(|i| i.as_str()) == Some(id))
            {
                continue;
            }
            arr.push(entry);
        }
    }
    if let Some(obj) = result.as_object_mut() {
        rebuild_kind_arrays(obj);
    }

    synchronize_extension_state(&mut result, pool);
    retain_active_source_extensions(&mut result, pool);

    if complete && (!has_external_sources || external_has_entries) {
        if let Ok(mut guard) = catalog_cache().lock() {
            guard.insert(
                pool.account_id(),
                (std::time::Instant::now(), result.clone()),
            );
        }
    }

    Ok(result)
}

pub async fn set_active_extension(
    pool: DbPool,
    extension_id: String,
    is_active: bool,
) -> Result<(), String> {
    info!("Setting extension {} active: {}", extension_id, is_active);

    let mut conn = DbConn::get(&pool).map_err(|e| {
        error!("Failed to get DB connection: {}", e);
        e.to_string()
    })?;

    SourceService::set_active_extension(&mut conn, &extension_id, is_active).map_err(|e| {
        error!("Failed to set active extension: {}", e);
        e.to_string()
    })?;

    info!(
        "Extension {} active status set to: {}",
        extension_id, is_active
    );
    crate::extension::ExtensionHandler::invalidate_runtime().await;
    Ok(())
}

pub async fn uninstall_extension(pool: DbPool, extension_id: String) -> Result<(), String> {
    info!("Uninstalling extension: {}", extension_id);
    if extension_id.starts_with("lnreader:") {
        crate::commands::extensions::repositories::uninstall_lnreader_plugin(&extension_id)
            .map_err(|e| e.to_string())?;
        return Ok(());
    }
    if extension_id.starts_with("aidoku:") {
        crate::commands::extensions::repositories::uninstall_aidoku_extension(&extension_id)
            .map_err(|e| e.to_string())?;
        return Ok(());
    }
    if crate::extension::provider::is_compat(&extension_id) {
        crate::commands::extensions::repositories::uninstall_compat_extension(&extension_id)
            .map_err(|e| e.to_string())?;
    }

    let mut conn = DbConn::get(&pool).map_err(|e| {
        error!("Failed to get DB connection: {}", e);
        e.to_string()
    })?;

    SourceService::uninstall_extension(&mut conn, &extension_id).map_err(|e| {
        error!("Failed to uninstall extension: {}", e);
        e.to_string()
    })?;

    info!("Extension {} uninstalled", extension_id);
    Ok(())
}

pub(crate) fn is_cjs_link(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.contains("mf.json") || lower.starts_with("builtin:")
}
