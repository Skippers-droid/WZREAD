use crate::db::DbConn;
use crate::db::DbPool;
use crate::extension::bus::ExtensionBus;
use crate::extension::provider::TACHIYOMI_PREFIX;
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

pub async fn get_active_source(
    pool: DbPool,
) -> Result<Option<crate::models::Source>, String> {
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

    let mut final_source_link = match source_link {
        Some(link) => link,
        None => {
            return Err("No source link provided".to_string());
        }
    };
    let lower_link = final_source_link.trim().to_ascii_lowercase();
    if lower_link.contains("lnreader-plugins") && !crate::commands::extensions::repositories::is_lnreader_link(&final_source_link) {
        let normalized = if lower_link.ends_with(".json") {
            final_source_link.trim().to_string()
        } else {
            wzsource::runtime::lnreader::LNREADER_DEFAULT_REPO_URL.to_string()
        };
        final_source_link = format!("lnreader:{}", normalized);
    }

    let is_cjs = is_cjs_link(&final_source_link);
    let is_external = crate::commands::extensions::repositories::is_external_source_link(&final_source_link);
    let sidecar = if is_cjs || is_external {
        None
    } else {
        Some(crate::suwayomi::client_ready().await.ok_or_else(|| {
            "Start Suwayomi in Settings".to_string()
        })?)
    };

    let normalized_link = if final_source_link.ends_with("index.pb") {
        final_source_link.replace("index.pb", "index.min.json")
    } else {
        final_source_link.clone()
    };

    let final_source_link = match &sidecar {
        Some(client) => match client.add_store(&normalized_link).await {
            Ok(url) => url,
            Err(e) => {
                let msg = e.to_string();
                let lower = msg.to_ascii_lowercase();
                if lower.contains("already") {
                    normalized_link
                } else if lower.contains("protobuf") || lower.contains("decoding") {
                    return Err(
                        "This extension repository could not be decoded by the bundled Suwayomi runtime. Use a repository index.min.json URL (Suwayomi does not support this .pb store format)."
                            .to_string(),
                    );
                } else {
                    return Err(msg);
                }
            }
        },
        None => normalized_link,
    };

    debug!(
        "Source link resolved: {}",
        redact_url(&final_source_link)
    );

    let source = {
        let conn = DbConn::get(pool).map_err(|e| {
            error!("Failed to get DB connection: {}", e);
            e.to_string()
        })?;
        SourceService::save_source(&conn, &source_name, &final_source_link, is_active).map_err(
            |e| {
                error!("Failed to save source: {}", e);
                e.to_string()
            },
        )?
    };

    info!("Source saved with ID: {}", source.id);

    if let Some(client) = &sidecar {
        if let Err(e) = client.refresh_extensions().await {
            warn!(
                "Source {}: failed to refresh sidecar extensions: {}",
                source.id, e
            );
        }
        match client.list_extensions(&final_source_link).await {
            Ok(entries) => {
                let extensions_list: Vec<crate::models::ExtensionListItem> = entries
                    .iter()
                    .map(|ext| crate::models::ExtensionListItem {
                        name: ext.name.clone(),
                        id: format!("{}{}", TACHIYOMI_PREFIX, ext.pkg_name),
                        version: ext.version_name.clone(),
                        description: String::new(),
                        author: String::new(),
                        cover: ext.icon_url.clone(),
                        is_active: false,
                        is_loaded: false,
                        download_status: "not_downloaded".to_string(),
                        source_name: source.source_name.clone(),
                        source_id: Some(source.id),
                        kind: "comic".to_string(),
                        extension_type: "suwayomi".to_string(),
                    })
                    .collect();
                let mut conn = DbConn::get(pool).map_err(|e| {
                    error!("Failed to get DB connection: {}", e);
                    e.to_string()
                })?;
                if let Err(e) =
                    SourceService::save_loaded_extensions(&mut conn, source.id, &extensions_list)
                {
                    warn!(
                        "Failed to save loaded extensions for source {}: {}",
                        source.id, e
                    );
                } else {
                    info!("Suwayomi store extensions saved for source: {}", source.id);
                }
            }
            Err(e) => {
                warn!(
                    "Source {}: could not list extensions from the sidecar store ({}). Source saved without extensions.",
                    source.id, e
                );
            }
        }
    } else {
        let handler = ExtensionHandler::new(final_source_link.clone(), pool.clone(), bus.clone());
        match handler.get_source_extensions().await {
            Ok(extensions_result) => {
                if let Some(extensions) = extensions_result
                    .get("extensions")
                    .and_then(|v| v.as_array())
                {
                    debug!(
                        "Source {}: WZRead manifest loaded with {} extensions",
                        source.id,
                        extensions.len()
                    );
                    match serde_json::from_value::<Vec<crate::models::ExtensionListItem>>(
                        serde_json::to_value(extensions).unwrap_or(serde_json::Value::Null),
                    ) {
                        Ok(extensions_list) => {
                            let mut conn = DbConn::get(pool).map_err(|e| {
                                error!("Failed to get DB connection: {}", e);
                                e.to_string()
                            })?;
                            if let Err(e) = SourceService::save_loaded_extensions(
                                &mut conn,
                                source.id,
                                &extensions_list,
                            ) {
                                warn!(
                                    "Failed to save loaded extensions for source {}: {}",
                                    source.id, e
                                );
                            } else {
                                info!("Extensions saved successfully for source: {}", source.id);
                            }
                        }
                        Err(e) => {
                            warn!("Failed to parse extensions for source {}: {}", source.id, e)
                        }
                    }
                }
            }
            Err(e) => warn!(
                "Failed to load extensions from manifest for source {}: {}",
                source.id, e
            ),
        }
    }

    serde_json::to_value(source).map_err(|e| {
        error!("Failed to serialize source: {}", e);
        e.to_string()
    })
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

    let source_link = {
        let conn = DbConn::get(&pool).map_err(|e| {
            error!("Failed to get DB connection: {}", e);
            e.to_string()
        })?;
        SourceService::get_all_sources(&conn)
            .map_err(|e| {
                error!("Failed to get sources: {}", e);
                e.to_string()
            })?
            .into_iter()
            .find(|s| s.id == id)
            .ok_or_else(|| format!("Source ID {} not found", id))?
            .source_link
    };

    if !is_cjs_link(&source_link) {
        if let Some(client) = crate::suwayomi::client_ready().await {
            if let Err(e) = client.remove_store(&source_link).await {
                warn!(
                    "Failed to remove sidecar store for {}: {}",
                    redact_url(&source_link),
                    e
                );
            }
        }
    }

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

    pub(crate) fn apply_source_filters(
        result: Value,
        args: Option<&GetSourceExtensionsArgs>,
    ) -> Value {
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
                    Some(q) => ["name", "id", "description"]
                        .iter()
                        .any(|field| {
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

pub(crate) fn serialize_paginated_opt(
    result: Value,
    page: i64,
    limit: i64,
) -> Value {
    let page = page.max(1);
    let limit = limit.clamp(1, 200);
    paginate(result, page as i64, limit as i64)
}

pub(crate) fn serialize_paginated(
    result: Value,
    args: Option<GetSourceExtensionsArgs>,
) -> Value {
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

fn paginate(result: Value, page: i64, limit: i64) -> Value {
    let Some(obj) = result.as_object() else {
        return result;
    };
    let extensions = obj.get("extensions").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let total = extensions.len();
    let limit_usize = limit as usize;
    let total_pages = ((total as u32).saturating_add(limit_usize as u32 - 1) / limit_usize as u32).max(1);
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

async fn store_catalog_entries(
    sources: &[crate::models::SourceWithExtensions],
) -> (Vec<Value>, bool) {
    if sources.is_empty() {
        return (Vec::new(), true);
    }
    let Some(client) = crate::suwayomi::client_ready().await else {
        for source in sources {
            warn!(
                "Suwayomi sidecar is not running — skipping store catalog for source {}",
                source.source_name
            );
        }
        return (Vec::new(), false);
    };
    let mut entries = Vec::new();
    for source in sources {
        let list = match client.list_extensions(&source.source_link).await {
            Ok(entries) => entries,
            Err(e) => {
                warn!(
                    "Failed to list extensions for source {}: {}",
                    source.source_name, e
                );
                continue;
            }
        };
        for ext in list {
            let item = crate::models::ExtensionListItem {
                name: ext.name.clone(),
                id: format!("{}{}", TACHIYOMI_PREFIX, ext.pkg_name),
                version: ext.version_name.clone(),
                description: String::new(),
                author: String::new(),
                cover: ext.icon_url.clone(),
                is_active: false,
                is_loaded: false,
                download_status: "not_downloaded".to_string(),
                source_name: source.source_name.clone(),
                source_id: Some(source.id),
                kind: "comic".to_string(),
                extension_type: "suwayomi".to_string(),
            };
            entries.push(serde_json::to_value(item).unwrap_or_default());
        }
    }
    (entries, true)
}

pub(crate) async fn get_source_extensions_with(
    pool: &DbPool,
    bus: &Arc<ExtensionBus>,
) -> Result<Value, String> {
    if let Some(cached) = cached_catalog(pool.account_id()) {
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
            s.is_active
                && crate::commands::extensions::repositories::is_aidoku_link(&s.source_link)
        })
        .cloned()
        .collect();
    let store_sources: Vec<crate::models::SourceWithExtensions> = sources
        .iter()
        .filter(|s| {
            s.is_active
                && !is_cjs_link(&s.source_link)
                && !crate::commands::extensions::repositories::is_external_source_link(
                    &s.source_link,
                )
        })
        .cloned()
        .collect();

    let manifest_fut = async {
        match cjs_source {
            Some(source) => {
                let handler =
                    ExtensionHandler::new(source.source_link.clone(), pool.clone(), bus.clone());
                handler.get_source_extensions().await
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
    let store_fut = store_catalog_entries(&store_sources);
    let allow_adult = {
        let conn = DbConn::get(pool).ok();
        conn.and_then(|conn| {
            crate::services::SettingsService::get_setting::<bool>(&conn, "show_adult_sources")
                .ok()
                .flatten()
        })
        .unwrap_or(false)
    };
    let external_fut = async {
        let mut entries: Vec<Value> = Vec::new();
        for source in &lnreader_sources {
            entries.extend(
                crate::commands::extensions::repositories::lnreader_catalog_entries(
                    &source.source_name,
                    source.id,
                    &source.source_link,
                )
                .await,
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
                .await,
            );
        }
        entries
    };

    let (cjs_result, (store_entries, complete), external_entries) =
        tokio::join!(manifest_fut, store_fut, external_fut);
    let mut result = cjs_result.map_err(|e| {
        error!("Failed to get source extensions: {}", e);
        e.to_string()
    })?;
    let mut external_entries = external_entries;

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

    if complete {
        if let Ok(mut guard) = catalog_cache().lock() {
            guard.insert(pool.account_id(), (std::time::Instant::now(), result.clone()));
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
    Ok(())
}

pub async fn uninstall_extension(
    pool: DbPool,
    extension_id: String,
) -> Result<(), String> {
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