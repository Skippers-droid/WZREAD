pub mod abi;
pub mod host;
pub mod package;

use crate::core::models::{ChapterImagesResult, EpisodeStreamsResult, NovelChapterResult};
use crate::compat::{
    unsupported, BookInfo, Capabilities, ChapterInfo, EngineKind, ListItem, PageResult,
    SourceError, SourceFuture, SourceId, SourceResult, SourceRuntime,
};
use abi::{Chapter, Manga, MangaPageResult, MangaStatus, Page, PageContent};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use wasmi::{Config, Engine as WasmiEngine, Instance, Linker, Memory, Module, Store, Value as WasmiValue};

const FUEL_PER_CALL: u64 = 200_000_000;
const MODULE_IDLE: Duration = Duration::from_secs(600);
const INSTANCE_IDLE: Duration = Duration::from_secs(300);

pub fn sanitize_source_id(id: &str) -> String {
    let cleaned: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect();
    if cleaned.is_empty() || cleaned.starts_with('.') {
        "source".to_string()
    } else {
        cleaned
    }
}

pub fn is_aidoku_package_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("aix"))
        .unwrap_or(false)
}

struct CachedModule {
    module: Module,
    last_used: Mutex<Instant>,
}

struct ActiveInstance {
    store: Store<host::HostState>,
    instance: Instance,
    memory: Memory,
    last_used: Instant,
}

pub struct AidokuRuntime {
    pub extensions_dir: PathBuf,
    engine: WasmiEngine,
    modules: Mutex<HashMap<String, Arc<CachedModule>>>,
    instances: Mutex<HashMap<String, ActiveInstance>>,
}

impl AidokuRuntime {
    pub fn new_default() -> Self {
        Self::new(crate::core::paths::extensions_dir().unwrap_or_default())
    }

    pub fn new(extensions_dir: PathBuf) -> Self {
        let mut config = Config::default();
        config.consume_fuel(true);
        Self {
            extensions_dir,
            engine: WasmiEngine::new(&config),
            modules: Mutex::new(HashMap::new()),
            instances: Mutex::new(HashMap::new()),
        }
    }

    fn packages_root(&self) -> PathBuf {
        self.extensions_dir.join("aidoku")
    }

    fn module_for(&self, native_id: &str, source_key: &str) -> SourceResult<Arc<CachedModule>> {
        let mut modules = self
            .modules
            .lock()
            .map_err(|_| SourceError::Other("Aidoku module cache lock poisoned".into()))?;
        if let Some(module) = modules.get(source_key).cloned() {
            if let Ok(mut at) = module.last_used.lock() {
                *at = Instant::now();
            }
            return Ok(module);
        }
        let package = package::load_installed(&self.packages_root(), native_id)
            .map_err(|e| SourceError::Other(e.to_string()))?;
        let module = Module::new(&self.engine, &package.wasm[..])
            .map_err(|e| SourceError::Other(format!("Failed to compile Aidoku wasm: {}", e)))?;
        check_abi(&module)?;
        let cached = Arc::new(CachedModule {
            module,
            last_used: Mutex::new(Instant::now()),
        });
        modules.insert(source_key.to_string(), cached.clone());
        Ok(cached)
    }

    fn create_instance(
        &self,
        source_key: &str,
        native_id: &str,
    ) -> SourceResult<ActiveInstance> {
        let cached = self.module_for(native_id, source_key)?;
        let mut linker: Linker<host::HostState> =
            Linker::new(&self.engine);
        host::register_imports(&mut linker).map_err(SourceError::Other)?;
        let mut store = Store::new(&self.engine, host::HostState::new(source_key.to_string()));
        store.limiter(|state| &mut state.limiter);
        store
            .add_fuel(FUEL_PER_CALL)
            .map_err(|e| SourceError::Other(format!("Fuel setup failed: {}", e)))?;
        let pre = linker
            .instantiate(&mut store, &cached.module)
            .map_err(|e| SourceError::Other(format!("Aidoku instantiate failed: {}", e)))?;
        let instance = pre
            .start(&mut store)
            .map_err(|e| SourceError::Other(format!("Aidoku start section failed: {}", e)))?;
        let memory = instance
            .get_memory(&store, "memory")
            .ok_or_else(|| SourceError::Other("Aidoku module has no memory export".into()))?;
        let start = instance
            .get_typed_func::<(), ()>(&store, "start")
            .map_err(|e| SourceError::Other(format!("Aidoku start signature is invalid: {}", e)))?;
        start
            .call(&mut store, ())
            .map_err(|e| SourceError::Other(format!("Aidoku start failed: {}", e)))?;
        Ok(ActiveInstance {
            store,
            instance,
            memory,
            last_used: Instant::now(),
        })
    }

    fn load_state(&self, src: &SourceId) -> SourceResult<()> {
        let native = src.native_id();
        let safe = sanitize_source_id(&native);
        package::load_installed(&self.packages_root(), &safe)
            .map(|_| ())
            .map_err(|e| SourceError::Other(e.to_string()))
    }

    fn with_instance<T>(
        &self,
        src: &SourceId,
        f: impl FnOnce(&mut ActiveInstance, &Arc<CachedModule>) -> SourceResult<T>,
    ) -> SourceResult<T> {
        let native = src.native_id();
        let safe = sanitize_source_id(&native);
        let cached = self.module_for(&native, &src.0)?;
        let mut instances = self
            .instances
            .lock()
            .map_err(|_| SourceError::Other("Aidoku instance cache lock poisoned".into()))?;
        if !instances.contains_key(&src.0) {
            let instance = self.create_instance(&src.0, &safe)?;
            instances.insert(src.0.clone(), instance);
        }
        let instance = instances
            .get_mut(&src.0)
            .ok_or_else(|| SourceError::Other("Aidoku instance missing".into()))?;
        instance.last_used = Instant::now();
        f(instance, &cached)
    }

    fn invoke(
        &self,
        src: &SourceId,
        export: &str,
        descriptors: Vec<Vec<u8>>,
    ) -> SourceResult<Vec<u8>> {
        self.with_instance(src, |active, _| {
            let store = &mut active.store;
            let memory = active.memory;
            let mut params = Vec::with_capacity(descriptors.len());
            for data in descriptors {
                let ptr = write_descriptor(store, memory, &data)?;
                params.push(WasmiValue::I32(ptr as i32));
            }
            active.last_used = Instant::now();
            let func = active
                .instance
                .get_func(&*store, export)
                .ok_or_else(|| SourceError::Unsupported(format!("aidoku export {}", export)))?;
            store
                .add_fuel(FUEL_PER_CALL)
                .map_err(|e| SourceError::Other(format!("Fuel failed: {}", e)))?;
            let mut results = [WasmiValue::I32(0)];
            func.call(&mut *store, &params, &mut results)
                .map_err(|e| SourceError::Other(format!("Aidoku {} trapped: {}", export, e)))?;
            let code = results[0]
                .i32()
                .ok_or_else(|| SourceError::Other("Aidoku export returned a non-i32 value".into()))?;
            let payload = read_result(&mut active.store, active.memory, active.instance, code)?;
            Ok(payload)
        })
    }

    fn invoke_no_args(&self, src: &SourceId, export: &str) -> SourceResult<Vec<u8>> {
        self.invoke(src, export, Vec::new())
    }

    fn chapter_map_path(&self, src: &SourceId, book: &str) -> PathBuf {
        let safe_book: String = book
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
            .collect();
        let base = if safe_book.is_empty() || safe_book.starts_with('.') {
            "book".to_string()
        } else {
            safe_book
        };
        self.packages_root()
            .join(sanitize_source_id(&src.native_id()))
            .join("chapters")
            .join(format!("{}.json", base))
    }

    fn remember_chapters(&self, src: &SourceId, book: &str, chapters: &[ChapterInfo]) {
        let path = self.chapter_map_path(src, book);
        let mut map: HashMap<String, String> = HashMap::new();
        for ch in chapters {
            if !ch.id.is_empty() {
                map.insert(ch.id.clone(), ch.id.clone());
                if !ch.slug.is_empty() {
                    map.insert(ch.slug.clone(), ch.id.clone());
                }
            }
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(bytes) = serde_json::to_vec(&map) {
            let _ = std::fs::write(&path, bytes);
        }
    }

    fn resolve_chapter(&self, src: &SourceId, book: &str, ch: &str) -> String {
        let path = self.chapter_map_path(src, book);
        if let Ok(bytes) = std::fs::read(&path) {
            if let Ok(map) = serde_json::from_slice::<HashMap<String, String>>(&bytes) {
                if let Some(found) = map.get(ch) {
                    return found.clone();
                }
                if let Some(found) = map
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(ch))
                    .map(|(_, value)| value)
                {
                    return found.clone();
                }
            }
        }
        ch.to_string()
    }
}

fn write_descriptor(
    store: &mut Store<host::HostState>,
    memory: Memory,
    bytes: &[u8],
) -> SourceResult<u32> {
    let pages = u32::from(memory.current_pages(&*store)) as usize * 65536;
    let total = 8 + bytes.len();
    let grow = ((total + 65535) / 65536).max(1) as u32;
    let additional = wasmi::core::Pages::new(grow)
        .ok_or_else(|| SourceError::Other("Descriptor is too large".into()))?;
    memory
        .grow(&mut *store, additional)
        .map_err(|e| SourceError::Other(format!("Memory grow failed: {}", e)))?;
    let mut buf = vec![0u8; total];
    buf[0..4].copy_from_slice(&(total as i32).to_le_bytes());
    buf[4..8].copy_from_slice(&(total as i32).to_le_bytes());
    buf[8..].copy_from_slice(bytes);
    memory
        .write(&mut *store, pages, &buf)
        .map_err(|e| SourceError::Other(format!("Memory write failed: {}", e)))?;
    Ok(pages as u32)
}

fn read_result(
    store: &mut Store<host::HostState>,
    memory: Memory,
    instance: Instance,
    ptr: i32,
) -> SourceResult<Vec<u8>> {
    if ptr < 0 {
        return Err(map_export_error(ptr));
    }
    let ptr = ptr as usize;
    let data = memory.data(&*store);
    if ptr + 12 > data.len() {
        return Err(SourceError::Other("Aidoku result pointer out of bounds".into()));
    }
    let first = i32::from_le_bytes([
        data[ptr],
        data[ptr + 1],
        data[ptr + 2],
        data[ptr + 3],
    ]);
    let total = i32::from_le_bytes([
        data[ptr],
        data[ptr + 1],
        data[ptr + 2],
        data[ptr + 3],
    ]);
    let payload = if first == -1 {
        let len = i32::from_le_bytes([
            data[ptr + 8],
            data[ptr + 9],
            data[ptr + 10],
            data[ptr + 11],
        ]) as usize;
        let end = (ptr + len).min(data.len());
        let message = String::from_utf8_lossy(&data[(ptr + 12)..end]).to_string();
        let result = Err(SourceError::Other(message));
        free_result(store, instance, ptr as i32);
        return result;
    } else {
        let len = total as usize;
        let end = (ptr + len).min(data.len());
        if len <= 8 || end < ptr + 8 {
            Vec::new()
        } else {
            data[(ptr + 8)..end].to_vec()
        }
    };
    free_result(store, instance, ptr as i32);
    Ok(payload)
}

fn free_result(store: &mut Store<host::HostState>, instance: Instance, ptr: i32) {
    if let Some(func) = instance.get_func(&*store, "free_result") {
        let mut results = [];
        let _ = func.call(&mut *store, &[WasmiValue::I32(ptr)], &mut results);
    }
}

fn map_export_error(code: i32) -> SourceError {
    let message = match code {
        -1 => "source returned an invalid descriptor error",
        -2 => "source returned an unimplemented error",
        -3 => "source returned a request error",
        -4 => "source returned an HTML error",
        -5 => "source returned a JavaScript error",
        -6 => "source returned a canvas error",
        -7 => "source returned a UTF-8 error",
        -8 => "source returned a JSON parse error",
        -9 => "source returned a deserialize error",
        -10 => "source returned a request error",
        _ => "source returned an unknown error",
    };
    SourceError::Other(message.to_string())
}

pub fn validate_wasm(bytes: &[u8]) -> SourceResult<()> {
    let mut config = Config::default();
    config.consume_fuel(true);
    let engine = WasmiEngine::new(&config);
    let module = Module::new(&engine, bytes)
        .map_err(|error| SourceError::Other(format!("Failed to compile Aidoku wasm: {}", error)))?;
    check_abi(&module)
}

fn check_abi(module: &Module) -> SourceResult<()> {
    let imports: Vec<String> = module
        .imports()
        .map(|import| import.module().to_string())
        .collect();
    if imports.iter().any(|m| m == "http") || !imports.iter().any(|m| m == "net") {
        return Err(SourceError::Other(
            "Unsupported older Aidoku ABI: this package targets a legacy interface. Only the current ABI is supported.".into(),
        ));
    }
    let exports: Vec<String> = module
        .exports()
        .map(|export| export.name().to_string())
        .collect();
    for required in ["start", "free_result", "get_search_manga_list"] {
        if !exports.iter().any(|e| e == required) {
            return Err(SourceError::Other(format!(
                "Unsupported Aidoku package: missing export '{}'",
                required
            )));
        }
    }
    Ok(())
}

fn status_string(status: MangaStatus) -> String {
    match status {
        MangaStatus::Ongoing => "Ongoing",
        MangaStatus::Completed => "Completed",
        MangaStatus::Cancelled => "Cancelled",
        MangaStatus::Hiatus => "On Hiatus",
        MangaStatus::Unknown => "",
    }
    .to_string()
}

fn format_number(n: f32) -> String {
    if (n.fract()).abs() < f32::EPSILON {
        format!("{}", n as i64)
    } else {
        format!("{}", n)
    }
}

fn chapter_date(timestamp: Option<i64>) -> String {
    timestamp
        .filter(|t| *t > 0)
        .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_default()
}

fn manga_to_item(manga: &Manga) -> ListItem {
    ListItem {
        id: manga.key.clone(),
        slug: manga.key.clone(),
        title: manga.title.clone(),
        cover: manga.cover.clone().unwrap_or_default(),
        status: status_string(manga.status),
        type_: "manga".to_string(),
        kind: "comic".to_string(),
        description: manga.description.clone().unwrap_or_default(),
        author: manga
            .authors
            .as_ref()
            .map(|a| a.join(", "))
            .unwrap_or_default(),
    }
}

fn manga_to_book(manga: &Manga) -> BookInfo {
    let chapters = manga
        .chapters
        .as_ref()
        .map(|list| {
            list.iter()
                .map(|ch| {
                    let number = ch.chapter_number.unwrap_or(0.0) as f64;
                    ChapterInfo {
                        id: ch.key.clone(),
                        number,
                        slug: format_number(ch.chapter_number.unwrap_or(0.0)),
                        title: ch.title.clone().unwrap_or_default(),
                        date: chapter_date(ch.date_uploaded),
                        url: ch.url.clone().unwrap_or_default(),
                        is_locked: ch.locked,
                        read: false,
                    }
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    BookInfo {
        id: manga.key.clone(),
        slug: manga.key.clone(),
        title: manga.title.clone(),
        alt_title: String::new(),
        description: manga.description.clone().unwrap_or_default(),
        cover: manga.cover.clone().unwrap_or_default(),
        author: manga
            .authors
            .as_ref()
            .map(|a| a.join(", "))
            .unwrap_or_default(),
        artist: manga
            .artists
            .as_ref()
            .map(|a| a.join(", "))
            .unwrap_or_default(),
        status: status_string(manga.status),
        type_: "manga".to_string(),
        genres: manga.tags.clone().unwrap_or_default(),
        chapters,
    }
}

fn book_to_manga(book: &str) -> Manga {
    Manga {
        key: book.to_string(),
        ..Default::default()
    }
}

fn decode_pages(payload: &[u8]) -> SourceResult<Vec<Page>> {
    postcard::from_bytes::<Vec<Page>>(payload)
        .map_err(|e| SourceError::Other(format!("Failed to decode Aidoku pages: {}", e)))
}

impl SourceRuntime for AidokuRuntime {
    fn kind(&self) -> EngineKind {
        EngineKind::Aidoku
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            search: true,
            popular: true,
            latest: true,
            filtered: true,
            pagination: true,
            manga_info: true,
            chapter_images: true,
            novel_chapter: false,
            episode_streams: false,
            filters: true,
            settings: true,
            image_request: true,
        }
    }

    fn unload_idle(&self, max_idle: Duration) -> usize {
        let mut unloaded = 0;
        if let Ok(mut instances) = self.instances.lock() {
            let before = instances.len();
            instances.retain(|_, inst| inst.last_used.elapsed() < max_idle.min(INSTANCE_IDLE));
            unloaded += before - instances.len();
        }
        if let Ok(mut modules) = self.modules.lock() {
            modules.retain(|_, module| {
                module
                    .last_used
                    .lock()
                    .map(|at| at.elapsed() < max_idle.max(MODULE_IDLE))
                    .unwrap_or(false)
            });
            unloaded += 0;
        }
        unloaded
    }

    fn search<'a>(&'a self, src: &'a SourceId, query: &'a str) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            self.load_state(src)?;
            // Aidoku's search export reads a raw UTF-8 string descriptor;
            // Option<String> is the trait-level API, not the wire format.
            let query_desc = query.as_bytes().to_vec();
            let filters_desc = abi::encode(&Vec::<abi::FilterValue>::new());
            let payload = self.with_instance(src, |active, _| {
                let store = &mut active.store;
                let memory = active.memory;
                let query_ptr = write_descriptor(store, memory, &query_desc)?;
                let filters_ptr = write_descriptor(store, memory, &filters_desc)?;
                let func = active
                    .instance
                    .get_func(&*store, "get_search_manga_list")
                    .ok_or_else(|| SourceError::Unsupported("search".into()))?;
                store
                    .add_fuel(FUEL_PER_CALL)
                    .map_err(|e| SourceError::Other(e.to_string()))?;
                let mut results = [WasmiValue::I32(0)];
                func.call(
                    &mut *store,
                    &[
                        WasmiValue::I32(query_ptr as i32),
                        WasmiValue::I32(1),
                        WasmiValue::I32(filters_ptr as i32),
                    ],
                    &mut results,
                )
                .map_err(|e| SourceError::Other(format!("Aidoku search trapped: {}", e)))?;
                let code = results[0]
                    .i32()
                    .ok_or_else(|| SourceError::Other("Aidoku search returned bad value".into()))?;
                read_result(&mut active.store, active.memory, active.instance, code)
            })?;
            let result: MangaPageResult = postcard::from_bytes(&payload)
                .map_err(|e| SourceError::Other(format!("Failed to decode Aidoku search result: {}", e)))?;
            let data: Vec<ListItem> = result.entries.iter().map(manga_to_item).collect();
            let total = data.len() as i64;
            Ok(PageResult {
                data,
                total,
                page: 1,
                per_page: total,
                has_more: result.has_next_page,
            })
        })
    }

    fn popular<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        Box::pin(async move { self.listing(src, "popular", page).await })
    }

    fn latest<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        Box::pin(async move { self.listing(src, "latest", page).await })
    }

    fn filtered<'a>(
        &'a self,
        src: &'a SourceId,
        _filter: &'a str,
        page: i64,
    ) -> SourceFuture<'a, PageResult> {
        Box::pin(async move { self.listing(src, "popular", page).await })
    }

    fn pagination<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        Box::pin(async move { self.listing(src, "popular", page).await })
    }

    fn manga_info<'a>(&'a self, src: &'a SourceId, book: &'a str) -> SourceFuture<'a, BookInfo> {
        Box::pin(async move {
            self.load_state(src)?;
            let manga_desc = abi::encode(&book_to_manga(book));
            let payload = self.with_instance(src, |active, _| {
                let mem = active.memory;
                let ptr = write_descriptor(&mut active.store, mem, &manga_desc)?;
                let func = active
                    .instance
                    .get_func(&active.store, "get_manga_update")
                    .ok_or_else(|| SourceError::Unsupported("manga_info".into()))?;
                let _ = active.store.add_fuel(FUEL_PER_CALL);
                let mut results = [WasmiValue::I32(0)];
                func.call(
                    &mut active.store,
                    &[WasmiValue::I32(ptr as i32), WasmiValue::I32(1), WasmiValue::I32(1)],
                    &mut results,
                )
                .map_err(|e| SourceError::Other(format!("Aidoku manga update trapped: {}", e)))?;
                let code = results[0]
                    .i32()
                    .ok_or_else(|| SourceError::Other("Aidoku manga update returned bad value".into()))?;
                read_result(&mut active.store, active.memory, active.instance, code)
            })?;
            let manga: Manga = postcard::from_bytes(&payload)
                .map_err(|e| SourceError::Other(format!("Failed to decode Aidoku manga: {}", e)))?;
            let info = manga_to_book(&manga);
            self.remember_chapters(src, book, &info.chapters);
            Ok(info)
        })
    }

    fn chapter_images<'a>(
        &'a self,
        src: &'a SourceId,
        book: &'a str,
        ch: &'a str,
        page: i64,
        per_page: i64,
    ) -> SourceFuture<'a, ChapterImagesResult> {
        Box::pin(async move {
            self.load_state(src)?;
            let chapter_key = self.resolve_chapter(src, book, ch);
            let manga_desc = abi::encode(&book_to_manga(book));
            let chapter_desc = abi::encode(&Chapter {
                key: chapter_key,
                ..Default::default()
            });
            let payload = self.with_instance(src, |active, _| {
                let mem = active.memory;
                let manga_ptr = write_descriptor(&mut active.store, mem, &manga_desc)?;
                let chapter_ptr = write_descriptor(&mut active.store, mem, &chapter_desc)?;
                let func = active
                    .instance
                    .get_func(&active.store, "get_page_list")
                    .ok_or_else(|| SourceError::Unsupported("chapter_images".into()))?;
                let _ = active.store.add_fuel(FUEL_PER_CALL);
                let mut results = [WasmiValue::I32(0)];
                func.call(
                    &mut active.store,
                    &[
                        WasmiValue::I32(manga_ptr as i32),
                        WasmiValue::I32(chapter_ptr as i32),
                    ],
                    &mut results,
                )
                .map_err(|e| SourceError::Other(format!("Aidoku page list trapped: {}", e)))?;
                let code = results[0]
                    .i32()
                    .ok_or_else(|| SourceError::Other("Aidoku page list returned bad value".into()))?;
                read_result(&mut active.store, active.memory, active.instance, code)
            })?;
            let pages = decode_pages(&payload)?;
            let images: Vec<String> = pages
                .iter()
                .filter_map(|page| match &page.content {
                    PageContent::Url(url, _) => Some(url.clone()),
                    _ => None,
                })
                .collect();
            let total = images.len() as i64;
            let per_page = if per_page <= 0 { total.max(1) } else { per_page };
            let page = if page <= 0 { 1 } else { page };
            let start = ((page - 1) * per_page).max(0) as usize;
            let end = (start + per_page as usize).min(images.len());
            let slice = if start <= images.len() {
                images[start..end].to_vec()
            } else {
                Vec::new()
            };
            Ok(ChapterImagesResult {
                images: slice,
                total,
                page,
                per_page,
                has_more: end < images.len(),
            })
        })
    }

    fn novel_chapter<'a>(
        &'a self,
        _src: &'a SourceId,
        _book: &'a str,
        _ch: &'a str,
    ) -> SourceFuture<'a, NovelChapterResult> {
        Box::pin(async { unsupported("novel_chapter") })
    }

    fn episode_streams<'a>(
        &'a self,
        _src: &'a SourceId,
        _book: &'a str,
        _ch: &'a str,
    ) -> SourceFuture<'a, EpisodeStreamsResult> {
        Box::pin(async { unsupported("episode_streams") })
    }

    fn filters<'a>(&'a self, src: &'a SourceId) -> SourceFuture<'a, Value> {
        Box::pin(async move {
            self.load_state(src)?;
            let payload = self.invoke_no_args(src, "get_filters")?;
            Ok(postcard_to_json(&payload).unwrap_or(Value::Array(Vec::new())))
        })
    }

    fn settings<'a>(&'a self, src: &'a SourceId) -> SourceFuture<'a, Value> {
        Box::pin(async move {
            self.load_state(src)?;
            let payload = self.invoke_no_args(src, "get_settings")?;
            if let Some(value) = postcard_to_json(&payload) {
                return Ok(value);
            }
            let package = package::load_installed(&self.packages_root(), &sanitize_source_id(&src.native_id()))
                .map_err(|e| SourceError::Other(e.to_string()))?;
            if let Some(settings) = package.settings {
                if let Ok(value) = serde_json::from_str::<Value>(&settings) {
                    return Ok(value);
                }
            }
            Ok(Value::Array(Vec::new()))
        })
    }

    fn image_request<'a>(
        &'a self,
        src: &'a SourceId,
        book: &'a str,
        ch: &'a str,
        page: i64,
    ) -> SourceFuture<'a, Value> {
        Box::pin(async move {
            let _ = page;
            let result = self.chapter_images(src, book, ch, 1, 1000).await?;
            let items: Vec<Value> = result
                .images
                .iter()
                .map(|url| json!({ "url": url }))
                .collect();
            Ok(json!({ "images": items }))
        })
    }
}

fn postcard_to_json(payload: &[u8]) -> Option<Value> {
    if let Ok(value) = postcard::from_bytes::<Value>(payload) {
        if !value.is_null() {
            return Some(value);
        }
    }
    None
}

impl AidokuRuntime {
    async fn listing(&self, src: &SourceId, listing_id: &str, page: i64) -> SourceResult<PageResult> {
        self.load_state(src)?;
        let listing_name = match listing_id {
            "popular" => "Popular",
            "latest" => "Latest Updates",
            "new" => "New Releases",
            "trending" => "Trending",
            other => other,
        };
        let listing_desc = abi::encode(&abi::Listing {
            id: listing_id.to_string(),
            name: listing_name.to_string(),
            kind: abi::ListingKind::Default,
        });
        let payload = self.with_instance(src, |active, _| {
            let mem = active.memory;
            let ptr = write_descriptor(&mut active.store, mem, &listing_desc)?;
            let Some(func) = active.instance.get_func(&active.store, "get_manga_list") else {
                return Err(SourceError::Unsupported("listing".into()));
            };
            let _ = active.store.add_fuel(FUEL_PER_CALL);
            let mut results = [WasmiValue::I32(0)];
            func.call(
                &mut active.store,
                &[WasmiValue::I32(ptr as i32), WasmiValue::I32(page as i32)],
                &mut results,
            )
            .map_err(|e| SourceError::Other(format!("Aidoku listing trapped: {}", e)))?;
            let code = results[0]
                .i32()
                .ok_or_else(|| SourceError::Other("Aidoku listing returned bad value".into()))?;
            read_result(&mut active.store, active.memory, active.instance, code)
        })?;
        let result: MangaPageResult = postcard::from_bytes(&payload)
            .map_err(|e| SourceError::Other(format!("Failed to decode Aidoku listing: {}", e)))?;
        let data: Vec<ListItem> = result.entries.iter().map(manga_to_item).collect();
        let total = data.len() as i64;
        Ok(PageResult {
            data,
            total,
            page,
            per_page: total,
            has_more: result.has_next_page,
        })
    }
}