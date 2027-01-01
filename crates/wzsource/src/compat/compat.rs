use crate::compat::app;
use crate::compat::package::Package;
use crate::compat::value::Value;
use crate::compat::engine::execute_package;
use crate::compat::vm::VmLimits;
use crate::compat::Host;
use crate::core::models::{ChapterImagesResult, EpisodeStreamsResult, NovelChapterResult};
use crate::compat::{
    BookInfo, Capabilities, EngineKind, PageResult, SourceError, SourceFuture, SourceId,
    SourceResult, SourceRuntime,
};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug)]
enum Operation {
    Search,
    Popular,
    Latest,
    Filtered,
    MangaInfo,
    ChapterImages,
    NovelChapter,
    EpisodeStreams,
}

struct OperationInput<'a> {
    query: &'a str,
    book: &'a str,
    chapter: &'a str,
    page: i64,
    per_page: i64,
}

struct EntryPoint {
    class_name: String,
    name: String,
    descriptor: String,
    parameter_types: Vec<String>,
    is_static: bool,
}

pub struct CompatRuntime {
    packages: Mutex<HashMap<String, Arc<Package>>>,
    package_paths: Mutex<HashMap<String, std::path::PathBuf>>,
    last_used: Mutex<HashMap<String, Instant>>,
    limits: VmLimits,
}

impl Default for CompatRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl CompatRuntime {
    pub fn new() -> Self {
        Self {
            packages: Mutex::new(HashMap::new()),
            package_paths: Mutex::new(HashMap::new()),
            last_used: Mutex::new(HashMap::new()),
            limits: VmLimits::mobile(),
        }
    }

    pub fn with_limits(mut self, limits: VmLimits) -> Self {
        self.limits = limits;
        self
    }

    pub fn register_package(&self, id: &str, package: Package) -> SourceResult<()> {
        let id = normalize_id(id);
        if id.is_empty() {
            return Err(SourceError::Other(
                "Compatibility package id is empty".into(),
            ));
        }
        self.packages
            .lock()
            .map_err(|_| SourceError::Other("Compatibility package lock poisoned".into()))?
            .insert(id.clone(), Arc::new(package));
        self.touch(&id);
        Ok(())
    }

    pub fn register_path(&self, id: &str, path: &Path) -> SourceResult<()> {
        let id = normalize_id(id);
        let package = Package::load(path).map_err(|error| SourceError::Other(error.to_string()))?;
        if let Ok(mut paths) = self.package_paths.lock() {
            paths.insert(id.clone(), path.to_path_buf());
        }
        self.register_package(&id, package)
    }

    pub fn unregister(&self, id: &str) -> bool {
        let id = normalize_id(id);
        let removed = self
            .packages
            .lock()
            .map(|mut packages| packages.remove(&id).is_some())
            .unwrap_or(false);
        if let Ok(mut paths) = self.package_paths.lock() {
            paths.remove(&id);
        }
        if let Ok(mut used) = self.last_used.lock() {
            used.remove(&id);
        }
        removed
    }

    pub fn installed_ids(&self) -> Vec<String> {
        self.packages
            .lock()
            .map(|packages| packages.keys().cloned().collect())
            .unwrap_or_default()
    }

    pub fn execute_named(
        &self,
        src: &SourceId,
        class_name: &str,
        name: &str,
        descriptor: Option<&str>,
        receiver: Option<Value>,
        args: Vec<Value>,
        host: &dyn Host,
    ) -> SourceResult<Value> {
        let package = self.package_for(src)?;
        self.touch(&normalize_id(&src.0));
        execute_package(
            &package,
            host,
            self.limits,
            class_name,
            name,
            descriptor,
            receiver,
            args,
        )
        .map_err(SourceError::from)
    }

    fn package_for(&self, src: &SourceId) -> SourceResult<Arc<Package>> {
        let native = normalize_id(&src.0);
        {
            let packages = self
                .packages
                .lock()
                .map_err(|_| SourceError::Other("Compatibility package lock poisoned".into()))?;
            if let Some(package) = packages.get(&native).or_else(|| packages.get(&src.0)) {
                return Ok(package.clone());
            }
        }
        // Package was unloaded from memory - try to reload from the stored path
        let path = self
            .package_paths
            .lock()
            .map_err(|_| SourceError::Other("Compatibility package lock poisoned".into()))?
            .get(&native)
            .cloned();
        if let Some(path) = path {
            if path.exists() {
                let package = Package::load(&path)
                    .map_err(|error| SourceError::Other(error.to_string()))?;
                let package = Arc::new(package);
                if let Ok(mut packages) = self.packages.lock() {
                    packages.insert(native.clone(), package.clone());
                }
                self.touch(&native);
                return Ok(package);
            }
        }
        Err(SourceError::Other(format!(
            "Compatibility package '{}' is not installed",
            src.native_id()
        )))
    }

    fn touch(&self, id: &str) {
        if let Ok(mut used) = self.last_used.lock() {
            used.insert(id.to_string(), Instant::now());
        }
    }

    fn unload_idle(&self, max_idle: Duration) -> usize {
        let cutoff = Instant::now()
            .checked_sub(max_idle)
            .unwrap_or_else(Instant::now);
        let stale = self
            .last_used
            .lock()
            .map(|used| {
                used.iter()
                    .filter(|(_, at)| **at < cutoff)
                    .map(|(id, _)| id.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut removed = 0;
        if let Ok(mut packages) = self.packages.lock() {
            for id in stale {
                removed += usize::from(packages.remove(&id).is_some());
            }
        }
        if let Ok(mut used) = self.last_used.lock() {
            used.retain(|_, at| *at >= cutoff);
        }
        removed
    }

    fn run_operation(
        &self,
        src: &SourceId,
        operation: Operation,
        input: OperationInput<'_>,
    ) -> SourceResult<Value> {
        if src.native_id().to_ascii_lowercase().starts_with("ireader.") {
            return Err(SourceError::Unsupported(
                "IReader Kotlin coroutine sources require an unsupported coroutine runtime".into(),
            ));
        }
        let package = self.package_for(src)?;
        self.touch(&normalize_id(&src.0));
        let host = crate::compat::wzread_host(src.native_id());
        let create_entries = entries(&package, &["createSources"])?;
        if create_entries.is_empty()
            && (has_suspend_entry(&package, &["createSources"])
                || has_suspend_entry(&package, operation_names(operation)))
        {
            return Err(SourceError::Unsupported(
                "Kotlin coroutine compatibility sources are not supported".into(),
            ));
        }
        let mut last_error = None;
        for create in create_entries
            .into_iter()
            .filter(|entry| entry.parameter_types.is_empty())
        {
            let receiver = if create.is_static {
                None
            } else {
                Some(Value::object(&create.class_name))
            };
            let sources = match self.execute_entry(&package, &create, receiver, Vec::new(), &host) {
                Ok(sources) => sources,
                Err(error) => {
                    last_error = Some(error);
                    continue;
                }
            };
            let source = select_source(&sources, &src.native_id());
            let names = operation_names(operation);
            let candidates = entries(&package, &names)?;
            if candidates.is_empty() && has_suspend_entry(&package, &names) {
                return Err(SourceError::Unsupported(
                    "Kotlin coroutine source operations are not supported".into(),
                ));
            }
            for candidate in candidates {
                let Some(args) = arguments_for(&candidate, operation, &input) else {
                    continue;
                };
                let receiver = if candidate.is_static {
                    None
                } else {
                    source
                        .clone()
                        .or_else(|| Some(Value::object(&candidate.class_name)))
                };
                match self.execute_entry(&package, &candidate, receiver, args, &host) {
                    Ok(value) => return Ok(value),
                    Err(error) => last_error = Some(error),
                }
            }
            return Err(last_error.unwrap_or_else(|| {
                SourceError::Unsupported(format!("compatibility operation {:?}", operation))
            }));
        }
        Err(last_error.unwrap_or_else(|| {
            SourceError::Unsupported("createSources entry point was not found".into())
        }))
    }

    fn execute_entry(
        &self,
        package: &Package,
        entry: &EntryPoint,
        receiver: Option<Value>,
        args: Vec<Value>,
        host: &dyn Host,
    ) -> SourceResult<Value> {
        execute_package(
            package,
            host,
            self.limits,
            &entry.class_name,
            &entry.name,
            Some(&entry.descriptor),
            receiver,
            args,
        )
        .map_err(SourceError::from)
    }
}

impl SourceRuntime for CompatRuntime {
    fn kind(&self) -> EngineKind {
        EngineKind::Compat
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::all()
    }

    fn unload_idle(&self, max_idle: Duration) -> usize {
        self.unload_idle(max_idle)
    }

    fn search<'a>(&'a self, src: &'a SourceId, query: &'a str) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let value = self.run_operation(
                src,
                Operation::Search,
                OperationInput {
                    query,
                    book: "",
                    chapter: "",
                    page: 1,
                    per_page: 0,
                },
            )?;
            Ok(app::page_result(&value, 1)?)
        })
    }

    fn popular<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let value = self.run_operation(
                src,
                Operation::Popular,
                OperationInput {
                    query: "",
                    book: "",
                    chapter: "",
                    page,
                    per_page: 0,
                },
            )?;
            Ok(app::page_result(&value, page)?)
        })
    }

    fn latest<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let value = self.run_operation(
                src,
                Operation::Latest,
                OperationInput {
                    query: "",
                    book: "",
                    chapter: "",
                    page,
                    per_page: 0,
                },
            )?;
            Ok(app::page_result(&value, page)?)
        })
    }

    fn filtered<'a>(
        &'a self,
        src: &'a SourceId,
        filter: &'a str,
        page: i64,
    ) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let value = self.run_operation(
                src,
                Operation::Filtered,
                OperationInput {
                    query: filter,
                    book: "",
                    chapter: "",
                    page,
                    per_page: 0,
                },
            )?;
            Ok(app::page_result(&value, page)?)
        })
    }

    fn pagination<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        self.popular(src, page)
    }

    fn manga_info<'a>(&'a self, src: &'a SourceId, book: &'a str) -> SourceFuture<'a, BookInfo> {
        Box::pin(async move {
            let value = self.run_operation(
                src,
                Operation::MangaInfo,
                OperationInput {
                    query: "",
                    book,
                    chapter: "",
                    page: 1,
                    per_page: 0,
                },
            )?;
            Ok(app::book_info(&value)?)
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
            let value = self.run_operation(
                src,
                Operation::ChapterImages,
                OperationInput {
                    query: "",
                    book,
                    chapter: ch,
                    page,
                    per_page,
                },
            )?;
            Ok(app::chapter_images(&value, page, per_page)?)
        })
    }

    fn novel_chapter<'a>(
        &'a self,
        src: &'a SourceId,
        book: &'a str,
        ch: &'a str,
    ) -> SourceFuture<'a, NovelChapterResult> {
        Box::pin(async move {
            let value = self.run_operation(
                src,
                Operation::NovelChapter,
                OperationInput {
                    query: "",
                    book,
                    chapter: ch,
                    page: 1,
                    per_page: 0,
                },
            )?;
            Ok(app::novel_chapter(&value, ch)?)
        })
    }

    fn episode_streams<'a>(
        &'a self,
        src: &'a SourceId,
        book: &'a str,
        ch: &'a str,
    ) -> SourceFuture<'a, EpisodeStreamsResult> {
        Box::pin(async move {
            let value = self.run_operation(
                src,
                Operation::EpisodeStreams,
                OperationInput {
                    query: "",
                    book,
                    chapter: ch,
                    page: 1,
                    per_page: 0,
                },
            )?;
            Ok(app::episode_streams(&value)?)
        })
    }
}

fn normalize_id(raw: &str) -> String {
    let mut value = raw.trim();
    for prefix in [
        "compat:",
        "tachiyomi:",
        "mihon:",
        "ireader:",
        "aniyomi:",
        "apk:",
    ] {
        if value
            .get(..prefix.len())
            .map(|candidate| candidate.eq_ignore_ascii_case(prefix))
            .unwrap_or(false)
        {
            value = value[prefix.len()..].trim();
            break;
        }
    }
    value.to_string()
}

fn has_suspend_entry(package: &Package, names: &[&str]) -> bool {
    let use_java = match crate::compat::layer::compat_layer() {
        crate::compat::layer::CompatLayer::Java => true,
        crate::compat::layer::CompatLayer::Apk => false,
        crate::compat::layer::CompatLayer::Auto => package.dex_files.is_empty(),
    };
    if !use_java && !package.dex_files.is_empty() {
        return package.dex_files.iter().any(|dex| {
            dex.methods().iter().any(|method| {
                names.iter().any(|name| method.name == *name)
                    && method
                        .parameter_types
                        .iter()
                        .any(|parameter| parameter.contains("Continuation"))
            })
        });
    }
    package
        .parsed_java_classes()
        .map(|classes| {
            classes.iter().any(|class| {
                class.methods.iter().any(|method| {
                    names.iter().any(|name| method.name == *name)
                        && parse_parameters(&method.descriptor)
                            .iter()
                            .any(|parameter| parameter.contains("Continuation"))
                })
            })
        })
        .unwrap_or(false)
}

fn entries(package: &Package, names: &[&str]) -> SourceResult<Vec<EntryPoint>> {
    let mut result = Vec::new();
    let use_java = match crate::compat::layer::compat_layer() {
        crate::compat::layer::CompatLayer::Java => true,
        crate::compat::layer::CompatLayer::Apk => false,
        crate::compat::layer::CompatLayer::Auto => package.dex_files.is_empty(),
    };
    if !use_java && !package.dex_files.is_empty() {
        for dex in &package.dex_files {
            for (index, method) in dex.methods().iter().enumerate() {
                if !names.iter().any(|name| method.name == *name)
                    || method
                        .parameter_types
                        .iter()
                        .any(|parameter| parameter.contains("Continuation"))
                {
                    continue;
                }
                let encoded = dex.encoded_method(index as u32);
                if encoded
                    .and_then(|method| method.code.as_ref())
                    .is_none()
                {
                    continue;
                }
                result.push(EntryPoint {
                    class_name: method.class_name.clone(),
                    name: method.name.clone(),
                    descriptor: method.descriptor.clone(),
                    parameter_types: method.parameter_types.clone(),
                    is_static: encoded.map(|method| method.is_static()).unwrap_or(false),
                });
            }
        }
    } else {
        for class in package.parsed_java_classes().map_err(SourceError::from)? {
            for method in &class.methods {
                if method.code.is_none()
                    || !names.iter().any(|name| method.name == *name)
                    || parse_parameters(&method.descriptor)
                        .iter()
                        .any(|parameter| parameter.contains("Continuation"))
                {
                    continue;
                }
                result.push(EntryPoint {
                    class_name: class.name.clone(),
                    name: method.name.clone(),
                    descriptor: method.descriptor.clone(),
                    parameter_types: method.parameter_types(),
                    is_static: method.is_static(),
                });
            }
        }
    }
    result.sort_by_key(|entry| {
        if entry.class_name.contains("Generated") || entry.class_name.contains("Extension") {
            0
        } else {
            1
        }
    });
    Ok(result)
}

fn parse_parameters(descriptor: &str) -> Vec<String> {
    let Some(close) = descriptor.find(')') else {
        return Vec::new();
    };
    if !descriptor.starts_with('(') {
        return Vec::new();
    }
    let mut result = Vec::new();
    let mut rest = &descriptor[1..close];
    while !rest.is_empty() {
        let length = if rest.starts_with('L') {
            rest.find(';').map(|index| index + 1).unwrap_or(rest.len())
        } else if rest.starts_with('[') {
            let mut length = 1;
            while rest.as_bytes().get(length) == Some(&b'[') {
                length += 1;
            }
            if rest.as_bytes().get(length) == Some(&b'L') {
                length += rest[length..]
                    .find(';')
                    .map(|index| index + 1)
                    .unwrap_or(rest.len() - length);
            } else {
                length += 1;
            }
            length.min(rest.len())
        } else {
            1
        };
        result.push(rest[..length].to_string());
        rest = &rest[length..];
    }
    result
}

fn operation_names(operation: Operation) -> &'static [&'static str] {
    match operation {
        Operation::Search | Operation::Filtered => &[
            "search",
            "searchManga",
            "getSearchManga",
            "searchAnime",
            "searchNovels",
            "searchBooks",
        ],
        Operation::Popular => &[
            "getPopular",
            "getPopularManga",
            "getPopularAnime",
            "popular",
        ],
        Operation::Latest => &[
            "getLatest",
            "getLatestManga",
            "getLatestUpdates",
            "getLatestAnime",
            "latest",
        ],
        Operation::MangaInfo => &[
            "getMangaDetails",
            "getManga",
            "getMangaUpdate",
            "getAnimeDetails",
            "getBookDetails",
            "getNovelDetails",
        ],
        Operation::ChapterImages => &["getPageList", "getChapterPages", "getPages", "getImageList"],
        Operation::NovelChapter => &["getNovelChapter", "getChapterText", "getNovelText"],
        Operation::EpisodeStreams => &[
            "getEpisodeStreams",
            "getVideoList",
            "getStreams",
            "getEpisodes",
        ],
    }
}

fn arguments_for(
    entry: &EntryPoint,
    operation: Operation,
    input: &OperationInput<'_>,
) -> Option<Vec<Value>> {
    if entry
        .parameter_types
        .iter()
        .any(|parameter| parameter.contains("Continuation"))
    {
        return None;
    }
    let mut args = Vec::with_capacity(entry.parameter_types.len());
    let mut string_index = 0;
    let mut int_index = 0;
    for parameter in &entry.parameter_types {
        let value = match parameter.as_str() {
            "I" | "S" | "B" | "Z" => {
                let value = if matches!(operation, Operation::ChapterImages) && int_index > 0 {
                    input.per_page
                } else {
                    input.page
                };
                int_index += 1;
                Value::Int(value as i32)
            }
            "J" => {
                let value = if matches!(operation, Operation::ChapterImages) && int_index > 0 {
                    input.per_page
                } else {
                    input.page
                };
                int_index += 1;
                Value::Long(value as i64)
            }
            "Ljava/lang/String;" => {
                let value = match operation {
                    Operation::Search | Operation::Filtered => {
                        if string_index == 0 {
                            input.query
                        } else {
                            ""
                        }
                    }
                    Operation::Popular | Operation::Latest => "",
                    Operation::MangaInfo => {
                        if string_index == 0 {
                            input.book
                        } else {
                            input.chapter
                        }
                    }
                    Operation::ChapterImages
                    | Operation::NovelChapter
                    | Operation::EpisodeStreams => {
                        if string_index == 0 {
                            input.book
                        } else {
                            input.chapter
                        }
                    }
                };
                string_index += 1;
                Value::String(value.to_string())
            }
            _ if parameter.contains("FilterList") || parameter == "Ljava/util/List;" => {
                Value::List(Vec::new())
            }
            _ if parameter.contains("Chapter") => Value::object(parameter.clone())
                .with_field("id", Value::String(input.chapter.to_string()))
                .with_field("url", Value::String(input.chapter.to_string())),
            _ if parameter.contains("Manga")
                || parameter.contains("Anime")
                || parameter.contains("Book")
                || parameter.contains("Novel") =>
            {
                Value::object(parameter.clone())
                    .with_field("id", Value::String(input.book.to_string()))
            }
            _ => return None,
        };
        args.push(value);
    }
    Some(args)
}

fn select_source(sources: &Value, native_id: &str) -> Option<Value> {
    let values = match sources {
        Value::List(values) => values.clone(),
        Value::Object(object) => object
            .fields
            .get("sources")
            .and_then(|value| match value {
                Value::List(values) => Some(values.clone()),
                _ => None,
            })
            .unwrap_or_else(|| vec![sources.clone()]),
        _ => vec![sources.clone()],
    };
    let wanted = native_id.to_ascii_lowercase();
    values
        .iter()
        .find(|value| {
            let class_match = match value {
                Value::Object(object) => object.class_name.to_ascii_lowercase().contains(&wanted),
                _ => false,
            };
            let field_match = ["id", "name"].iter().any(|field| {
                value
                    .field(field)
                    .map(|value| {
                        value
                            .display_string()
                            .to_ascii_lowercase()
                            .contains(&wanted)
                    })
                    .unwrap_or(false)
            });
            class_match || field_match
        })
        .cloned()
        .or_else(|| values.into_iter().next())
}
