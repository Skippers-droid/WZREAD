use anyhow::Result;
use wzsource::compat::SourceRuntime;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;
use tracing::{info, warn};

use crate::db::DbPool;
use crate::extension::bus::ExtensionBus;
use crate::extension::helpers::{
    ensure_extension_script, extension_script_exists, remove_stale_extension_scripts,
};
use crate::extension::http_proxy::register_extension_sites;
use crate::extension::loader::{
    fetch_manifest, find_extension_in_manifest, manifest_extension_id, sanitize_dir_name,
    unwrap_manifest_url,
};
use crate::extension::worker::{DownloadWorker, WorkerManager};
use crate::models::{default_extension_kind, manifest_extension_type, manifest_kind};
use crate::models::*;
use crate::services::{SettingsService, SourceService};

static LOADED_FLAGS: once_cell::sync::OnceCell<std::sync::Mutex<HashMap<i64, Arc<Mutex<bool>>>>> =
    once_cell::sync::OnceCell::new();

fn loaded_registry() -> &'static std::sync::Mutex<HashMap<i64, Arc<Mutex<bool>>>> {
    LOADED_FLAGS.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

#[derive(Clone)]
pub struct ExtensionHandler {
    pub source_path: String,
    pub extensions: Arc<Mutex<HashMap<String, ExtensionInfo>>>,
    pub extension_paths: Arc<Mutex<HashMap<String, PathBuf>>>,
    pub active_extension_ids: Arc<Mutex<Vec<String>>>,
    pub loaded: Arc<Mutex<bool>>,
    pub pool: DbPool,
    pub extensions_dir: PathBuf,
    pub worker_manager: WorkerManager,
    pub bus: Arc<ExtensionBus>,
}

impl ExtensionHandler {
    pub fn global_worker_manager() -> WorkerManager {
        static MANAGER: once_cell::sync::OnceCell<WorkerManager> = once_cell::sync::OnceCell::new();
        MANAGER.get_or_init(WorkerManager::new).clone()
    }

    fn shared_extensions(account_id: i64) -> Arc<Mutex<HashMap<String, ExtensionInfo>>> {
        static STATE: once_cell::sync::OnceCell<
            std::sync::Mutex<HashMap<i64, Arc<Mutex<HashMap<String, ExtensionInfo>>>>>,
        > = once_cell::sync::OnceCell::new();
        let mut registry = STATE
            .get_or_init(|| std::sync::Mutex::new(HashMap::new()))
            .lock()
            .unwrap();
        registry
            .entry(account_id)
            .or_insert_with(|| Arc::new(Mutex::new(HashMap::new())))
            .clone()
    }

    fn shared_extension_paths(account_id: i64) -> Arc<Mutex<HashMap<String, PathBuf>>> {
        static STATE: once_cell::sync::OnceCell<
            std::sync::Mutex<HashMap<i64, Arc<Mutex<HashMap<String, PathBuf>>>>>,
        > = once_cell::sync::OnceCell::new();
        let mut registry = STATE
            .get_or_init(|| std::sync::Mutex::new(HashMap::new()))
            .lock()
            .unwrap();
        registry
            .entry(account_id)
            .or_insert_with(|| Arc::new(Mutex::new(HashMap::new())))
            .clone()
    }

    fn shared_active_ids(account_id: i64) -> Arc<Mutex<Vec<String>>> {
        static STATE: once_cell::sync::OnceCell<
            std::sync::Mutex<HashMap<i64, Arc<Mutex<Vec<String>>>>>,
        > = once_cell::sync::OnceCell::new();
        let mut registry = STATE
            .get_or_init(|| std::sync::Mutex::new(HashMap::new()))
            .lock()
            .unwrap();
        registry
            .entry(account_id)
            .or_insert_with(|| Arc::new(Mutex::new(Vec::new())))
            .clone()
    }

    fn shared_loaded(account_id: i64) -> Arc<Mutex<bool>> {
        let mut registry = loaded_registry().lock().unwrap();
        registry
            .entry(account_id)
            .or_insert_with(|| Arc::new(Mutex::new(false)))
            .clone()
    }

    pub async fn invalidate_runtime() {
        let flags: Vec<Arc<Mutex<bool>>> = loaded_registry()
            .lock()
            .unwrap()
            .values()
            .cloned()
            .collect();
        for flag in flags {
            *flag.lock().await = false;
        }
        ExtensionBus::invalidate_cache();
        crate::extension::provider::invalidate_provider_cache();
        wzsource::core::cache::invalidate_all();
    }

    pub async fn invalidate() {
        Self::invalidate_runtime().await;
        crate::commands::events::comics_event::invalidate_manga_info_cache();
        crate::commands::source::invalidate_catalog_cache();
    }

    pub fn new(source_path: String, pool: DbPool, bus: Arc<ExtensionBus>) -> Self {
        let extensions_dir = crate::paths::extensions_dir().unwrap_or_else(PathBuf::new);
        let account_id = pool.account_id();

        Self {
            source_path,
            extensions: Self::shared_extensions(account_id),
            extension_paths: Self::shared_extension_paths(account_id),
            active_extension_ids: Self::shared_active_ids(account_id),
            loaded: Self::shared_loaded(account_id),
            pool,
            extensions_dir,
            worker_manager: Self::global_worker_manager(),
            bus,
        }
    }

    pub fn with_worker_manager(mut self, worker_manager: WorkerManager) -> Self {
        self.worker_manager = worker_manager;
        self
    }

    pub fn bus(&self) -> Arc<ExtensionBus> {
        Arc::clone(&self.bus)
    }

    pub async fn get_worker_status(&self, worker_id: &str) -> Option<DownloadWorker> {
        self.worker_manager.get_worker(worker_id).await
    }

    pub async fn create_download_worker(&self, extension_id: &str) -> String {
        self.worker_manager.create_worker(extension_id).await
    }

    pub async fn update_worker_status(&self, worker_id: &str, status: &str, message: &str) {
        self.worker_manager
            .update_worker(worker_id, status, message)
            .await
    }

    pub async fn complete_worker(&self, worker_id: &str, error: Option<String>) {
        self.worker_manager.complete_worker(worker_id, error).await
    }

    pub async fn emit_warning(&self, worker_id: &str, warning: String) {
        self.worker_manager.emit_warning(worker_id, warning).await
    }

    pub async fn load_extensions(&self) -> Result<()> {
        crate::commands::settings::apply_compatibility_layer(&self.pool);
        let mut loaded = self.loaded.lock().await;
        if *loaded {
            return Ok(());
        }

        let (active_extensions, sources) = {
            let conn = crate::db::DbConn::get(&self.pool)?;
            let active_extensions: Vec<_> = SourceService::get_active_extensions(&conn)?
                .into_iter()
                .filter(|ext| match ext.extension_id.as_deref() {
                    Some(id) if crate::extension::builtin::find(id).is_some() => ext.is_active,
                    _ => true,
                })
                .collect();
            let sources = SourceService::get_all_sources(&conn).unwrap_or_default();
            (active_extensions, sources)
        };

        let mut active_ids = Vec::new();
        for ext in &active_extensions {
            if let Some(ref id) = ext.extension_id {
                active_ids.push(id.clone());
            }
        }

        let active_links: Vec<String> = sources
            .iter()
            .filter(|s| s.is_active && crate::commands::source::is_cjs_link(&s.source_link))
            .map(|s| s.source_link.clone())
            .collect();
        let fetched = futures_util::future::join_all(active_links.into_iter().map(|link| async move {
            match fetch_manifest(&link).await {
                Ok(manifest) => Ok((link, manifest)),
                Err(e) => Err((link, e)),
            }
        }))
        .await;
        let mut manifests: Vec<(String, Manifest)> = Vec::new();
        for outcome in fetched {
            match outcome {
                Ok(entry) => manifests.push(entry),
                Err((link, e)) => {
                    warn!(
                        "Failed to fetch manifest from {} while loading extensions: {}",
                        link, e
                    );
                }
            }
        }

        let mut extensions_map = self.extensions.lock().await;
        let mut paths_map = self.extension_paths.lock().await;

        if !self.extensions_dir.exists() {
            std::fs::create_dir_all(&self.extensions_dir)?;
        }

        for active_ext in &active_extensions {
            let Some(ext_id) = active_ext.extension_id.as_ref() else {
                continue;
            };

            let safe_ext_id = sanitize_dir_name(ext_id);

            if let Some(builtin) = crate::extension::builtin::find(ext_id) {
                let ext_sites: Vec<String> =
                    builtin.sites.iter().map(|site| site.to_string()).collect();
                let info = ExtensionInfo {
                    name: builtin.name.to_string(),
                    version: builtin.version.to_string(),
                    description: builtin.description.to_string(),
                    author: String::new(),
                    kind: "anime".to_string(),
                    site: ext_sites.first().cloned(),
                    sites: Some(ext_sites.clone()),
                };
                extensions_map.insert(ext_id.clone(), info);
                register_extension_sites(ext_id, &ext_sites);
                let ext_dir = self.extensions_dir.join(&safe_ext_id);
                if !ext_dir.exists() {
                    std::fs::create_dir_all(&ext_dir)?;
                }
                if let Err(e) = crate::extension::builtin::ensure_script_installed(builtin) {
                    warn!("Failed to install built-in extension {}: {}", ext_id, e);
                }
                paths_map.insert(ext_id.clone(), ext_dir);
                info!("Extension ready: {} (built-in)", ext_id);
                continue;
            }

            let (manifest_source_link, ext_info) = manifests
                .iter()
                .find_map(|(link, manifest)| {
                    find_extension_in_manifest(manifest, ext_id)
                        .map(|found| (link.as_str(), found))
                })
                .map_or((None, None), |(link, found)| (Some(link), Some(found)));

            let installed_version = active_ext.version.clone().filter(|v| !v.trim().is_empty());
            let manifest_info = ext_info;
            let manifest_version = manifest_info.map(|e| e.version.clone());

            let ext_sites: Vec<String> = ext_info
                .as_ref()
                .and_then(|e| e.sites.clone())
                .or_else(|| {
                    ext_info
                        .as_ref()
                        .and_then(|e| e.site.clone().map(|s| vec![s]))
                })
                .unwrap_or_default()
                .into_iter()
                .map(|s| unwrap_manifest_url(&s))
                .filter(|s| !s.trim().is_empty())
                .collect();
            if ext_sites.is_empty() {
                warn!(
                    "Extension '{}' has no `site` configured; loading it without an origin allow-list",
                    ext_id
                );
            }
            let ext_site = ext_sites.first().cloned();

            let info = ExtensionInfo {
                name: ext_info
                    .map(|e| e.name.clone())
                    .unwrap_or_else(|| active_ext.extension_name.clone()),
                version: installed_version
                    .clone()
                    .or_else(|| manifest_version.clone())
                    .unwrap_or_else(|| "1.0.0".to_string()),
                description: ext_info
                    .and_then(|e| e.description.clone())
                    .unwrap_or_default(),
                author: ext_info.and_then(|e| e.author.clone()).unwrap_or_default(),
                kind: ext_info
                    .map(manifest_kind)
                    .unwrap_or_else(default_extension_kind),
                site: ext_site.clone(),
                sites: Some(ext_sites.clone()),
            };

            extensions_map.insert(ext_id.clone(), info);

            register_extension_sites(ext_id, &ext_sites);

            if crate::extension::provider::is_compat(ext_id) {
                if let Err(error) =
                    crate::commands::extensions::repositories::register_compat_package(ext_id)
                {
                    warn!("Failed to register compatibility extension {}: {}", ext_id, error);
                }
                paths_map.insert(ext_id.clone(), PathBuf::new());
                info!("Extension ready: {}", ext_id);
                continue;
            }

            let ext_dir = self.extensions_dir.join(&safe_ext_id);
            if !ext_dir.exists() {
                std::fs::create_dir_all(&ext_dir)?;
            }

            let needs_refresh = !extension_script_exists(&ext_dir, &safe_ext_id)
                        || manifest_version.is_some() && installed_version != manifest_version;
                    if needs_refresh {
                        match ensure_extension_script(
                            manifest_source_link.unwrap_or(self.source_path.as_str()),
                            &safe_ext_id,
                            &self.extensions_dir,
                            manifest_info.and_then(|e| e.script_path.as_deref()),
                            true,
                            manifest_info.and_then(|e| e.kind.as_deref()),
                            manifest_info.and_then(|e| e.sha256.as_deref()),
                            manifest_info.and_then(|e| e.jar_url.as_deref()),
                        )
                        .await
                        {
                            Ok(script_path) => {
                                remove_stale_extension_scripts(&ext_dir, &script_path);
                                if let (Some(manifest_ext), Some(version)) =
                                    (manifest_info, &manifest_version)
                                {
                                    if let Ok(conn) = crate::db::DbConn::get(&self.pool) {
                                        if let Err(e) = SourceService::update_extension_metadata(
                                            &conn,
                                            active_ext.source_id,
                                            ext_id,
                                            &manifest_ext.name,
                                            manifest_ext.description.as_deref().unwrap_or_default(),
                                            version,
                                        ) {
                                            warn!(
                                                "Failed to persist updated metadata for extension {}: {}",
                                                ext_id, e
                                            );
                                        }
                                    }
                                }
                            }
                            Err(e) => {
                                warn!(
                                    "Failed to download script for extension {} while loading: {}",
                                    ext_id, e
                                );
                            }
                        }
                    }

            paths_map.insert(ext_id.clone(), ext_dir);
            info!("Extension ready: {}", ext_id);
        }

        let mut active_ids_store = self.active_extension_ids.lock().await;
        *active_ids_store = active_ids;

        *loaded = true;
        Ok(())
    }

    pub async fn get_source_extensions(&self) -> Result<Value> {
        self.get_source_extensions_inner(false).await
    }

    pub async fn get_active_source_extensions(&self) -> Result<Value> {
        self.get_source_extensions_inner(true).await
    }

    async fn get_source_extensions_inner(&self, active_only: bool) -> Result<Value> {
        let conn = crate::db::DbConn::get(&self.pool)?;
        let sources = SourceService::get_all_sources(&conn)?;

        let mut all_extensions: Vec<ExtensionListItem> = Vec::new();
        let mut nsfw_flags: Vec<bool> = Vec::new();
        let mut seen_ids: std::collections::HashSet<String> = std::collections::HashSet::new();

        for source in &sources {
            if active_only && !source.is_active {
                continue;
            }
            if let Some(builtin_id) = crate::extension::builtin::builtin_id_from_link(&source.source_link) {
                if let Some(builtin) = crate::extension::builtin::find(builtin_id) {
                    if seen_ids.insert(builtin.id.to_string()) {
                        nsfw_flags.push(false);
                        all_extensions.push(ExtensionListItem {
                            name: builtin.name.to_string(),
                            id: builtin.id.to_string(),
                            version: builtin.version.to_string(),
                            description: builtin.description.to_string(),
                            author: String::new(),
                            cover: None,
                            is_active: false,
                            is_loaded: false,
                            download_status: "not_downloaded".to_string(),
                            source_name: source.source_name.clone(),
                            source_id: Some(source.id),
                            kind: "anime".to_string(),
                            extension_type: "cjs".to_string(),
                        });
                    }
                }
                continue;
            }

            if !crate::commands::source::is_cjs_link(&source.source_link) {
                continue;
            }

            match fetch_manifest(&source.source_link).await {
                Ok(manifest) => {
                    for ext in &manifest.extensions {
                        let id = manifest_extension_id(ext);
                        if !seen_ids.insert(id.clone()) {
                            continue;
                        }
                        let is_nsfw = ext
                            .content_warning
                            .as_deref()
                            .map(|w| w.to_uppercase().contains("NSFW"))
                            .unwrap_or(false)
                            || ext
                                .description
                                .as_deref()
                                .map(|d| d.to_uppercase().contains("NSFW"))
                                .unwrap_or(false);
                        nsfw_flags.push(is_nsfw);
                        all_extensions.push(ExtensionListItem {
                            name: ext.name.clone(),
                            id: id.clone(),
                            version: ext.version.clone(),
                            description: ext.description.clone().unwrap_or_default(),
                            author: ext.author.clone().unwrap_or_default(),
                            cover: ext
                                .cover
                                .as_deref()
                                .map(unwrap_manifest_url)
                                .and_then(|value| absolute_cover_url(&source.source_link, &value))
                                .or_else(|| {
                                    ext.icon
                                        .as_deref()
                                        .map(unwrap_manifest_url)
                                        .and_then(|value| absolute_cover_url(&source.source_link, &value))
                                }),
                            is_active: false,
                            is_loaded: false,
                            download_status: "not_downloaded".to_string(),
                            source_name: source.source_name.clone(),
                            source_id: Some(source.id),
                            kind: manifest_kind(ext),
                            extension_type: manifest_extension_type(ext),
                        });
                    }
                }
                Err(e) => {
                    warn!(
                        "Failed to fetch manifest from {}: {}",
                        source.source_link, e
                    );
                }
            }
        }

        let extensions_json: Vec<Value> = all_extensions
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let mut v = serde_json::to_value(e).unwrap_or(Value::Null);
                if let Some(obj) = v.as_object_mut() {
                    obj.insert("is_nsfw".to_string(), Value::Bool(nsfw_flags[i]));
                }
                v
            })
            .collect();
        let kind_of = |v: &Value| -> String {
            v.get("kind")
                .and_then(|k| k.as_str())
                .unwrap_or("comic")
                .to_string()
        };

        Ok(json!({
            "success": true,
            "extensions": extensions_json,
            "anime": extensions_json.iter().filter(|e| kind_of(e) == "anime").cloned().collect::<Vec<_>>(),
            "comic": extensions_json.iter().filter(|e| kind_of(e) != "anime" && kind_of(e) != "novel").cloned().collect::<Vec<_>>(),
            "novel": extensions_json.iter().filter(|e| kind_of(e) == "novel").cloned().collect::<Vec<_>>(),
        }))
    }

    pub(crate) async fn execute_extension_rpc(
        &self,
        extension_id: &str,
        function: &str,
        params: Vec<Value>,
    ) -> Result<Value> {
        self.bus.execute(extension_id, function, params).await
    }

    pub(crate) async fn get_user_agent(&self) -> Result<String> {
        let conn = crate::db::DbConn::get(&self.pool)?;
        SettingsService::get_user_agent(&conn)
    }
}
fn page_json(page: wzsource::compat::PageResult) -> Value {
    serde_json::to_value(page).unwrap_or_else(|_| json!({ "error": "serialization failed", "data": [] }))
}

fn absolute_cover_url(source_link: &str, raw: &str) -> Option<String> {
    let value = raw.trim();
    if value.is_empty() {
        return None;
    }
    if value.starts_with("http://") || value.starts_with("https://") {
        return Some(value.to_string());
    }
    if let Some(rest) = value.strip_prefix("//") {
        return Some(format!("https://{}", rest));
    }
    let base = url::Url::parse(source_link.trim()).ok()?;
    base.join(value).ok().map(|url| url.to_string())
}

fn book_json(info: wzsource::compat::BookInfo) -> Value {
    serde_json::to_value(info).unwrap_or_else(|_| json!({ "error": "serialization failed" }))
}

impl ExtensionHandler {
    pub(crate) async fn runtime_search(&self, extension_id: &str, query: &str) -> Result<Value> {
        let agent = self.get_user_agent().await.unwrap_or_else(|_| {
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_string()
        });
        wzsource::compat::set_user_agent(&agent);
        let src = wzsource::compat::SourceId::new(extension_id);
        let page = wzsource::compat::registry().search(&src, query).await?;
        Ok(page_json(page))
    }

    pub(crate) async fn runtime_popular(&self, extension_id: &str, page: i64) -> Result<Value> {
        let agent = self.get_user_agent().await.unwrap_or_else(|_| {
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_string()
        });
        wzsource::compat::set_user_agent(&agent);
        let src = wzsource::compat::SourceId::new(extension_id);
        let result = wzsource::compat::registry().popular(&src, page).await?;
        Ok(page_json(result))
    }

    pub(crate) async fn runtime_latest(&self, extension_id: &str, page: i64) -> Result<Value> {
        let agent = self.get_user_agent().await.unwrap_or_else(|_| {
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_string()
        });
        wzsource::compat::set_user_agent(&agent);
        let src = wzsource::compat::SourceId::new(extension_id);
        let result = wzsource::compat::registry().latest(&src, page).await?;
        Ok(page_json(result))
    }

    pub(crate) async fn runtime_filtered(&self, extension_id: &str, filter: &str, page: i64) -> Result<Value> {
        let agent = self.get_user_agent().await.unwrap_or_else(|_| {
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_string()
        });
        wzsource::compat::set_user_agent(&agent);
        let src = wzsource::compat::SourceId::new(extension_id);
        let result = wzsource::compat::registry().filtered(&src, filter, page).await?;
        Ok(page_json(result))
    }

    pub(crate) async fn runtime_pagination(&self, extension_id: &str, page: i64) -> Result<Value> {
        let agent = self.get_user_agent().await.unwrap_or_else(|_| {
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_string()
        });
        wzsource::compat::set_user_agent(&agent);
        let src = wzsource::compat::SourceId::new(extension_id);
        let result = wzsource::compat::registry().pagination(&src, page).await?;
        Ok(page_json(result))
    }

    pub(crate) async fn runtime_book(&self, extension_id: &str, book: &str) -> Result<Value> {
        let src = wzsource::compat::SourceId::new(extension_id);
        let info = wzsource::compat::registry().manga_info(&src, book).await?;
        Ok(book_json(info))
    }
}