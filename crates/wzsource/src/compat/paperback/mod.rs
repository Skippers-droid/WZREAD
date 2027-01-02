use crate::core::models::{ChapterImagesResult, EpisodeStreamsResult, NovelChapterResult};
use crate::compat::{
    unsupported, BookInfo, Capabilities, ChapterInfo, EngineKind, ListItem, PageResult,
    SourceError, SourceFuture, SourceId, SourceResult, SourceRuntime,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const IDLE_LIMIT: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaperbackSourceEntry {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub language: String,
    #[serde(default, rename = "contentRating")]
    pub content_rating: String,
    #[serde(default)]
    pub capabilities: Vec<u32>,
    pub resolved_icon_url: Option<String>,
    pub resolved_script_url: String,
}

#[derive(Debug, Clone, Deserialize)]
struct VersioningFile {
    #[serde(default)]
    pub sources: Vec<RawSourceEntry>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawSourceEntry {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    language: String,
    #[serde(default, rename = "contentRating")]
    content_rating: String,
    #[serde(default)]
    capabilities: Vec<u32>,
}

pub fn parse_versioning(body: &str, base_url: &str) -> anyhow::Result<Vec<PaperbackSourceEntry>> {
    let file: VersioningFile = serde_json::from_str(body)?;
    let base = url::Url::parse(base_url)?;
    let mut out = Vec::new();
    for raw in file.sources {
        let script = base.join(&format!("{}/index.js", raw.id))?;
        let icon = raw.icon.as_deref().and_then(|icon| base.join(icon).ok());
        out.push(PaperbackSourceEntry {
            id: raw.id,
            name: if raw.name.is_empty() { String::new() } else { raw.name },
            description: raw.description,
            version: raw.version,
            icon: raw.icon,
            language: raw.language,
            content_rating: raw.content_rating,
            capabilities: raw.capabilities,
            resolved_icon_url: icon.map(|u| u.to_string()),
            resolved_script_url: script.to_string(),
        });
    }
    Ok(out)
}

pub fn visible_in_catalog(entry: &PaperbackSourceEntry, allow_adult: bool) -> bool {
    let rating = entry.content_rating.to_ascii_uppercase();
    !(rating == "ADULT" || rating == "NSFW") || allow_adult
}

pub async fn fetch_versioning(registry_url: &str) -> anyhow::Result<Vec<PaperbackSourceEntry>> {
    crate::compat::aidoku::package::require_https(registry_url)?;
    let bytes = crate::core::net::fetch_simple(registry_url, 4 * 1024 * 1024).await?;
    let body = String::from_utf8_lossy(&bytes);
    parse_versioning(&body, registry_url)
}

enum JsCommand {
    Load {
        source_id: String,
        script: String,
        bootstrap: String,
        reply: std::sync::mpsc::Sender<Result<(), String>>,
    },
    Call {
        source_id: String,
        code: String,
        reply: std::sync::mpsc::Sender<Result<String, String>>,
    },
    Prune,
}

struct ContextEntry {
    at: Instant,
    runtime: crate::js_engine::Runtime,
    context: crate::js_engine::Context,
}

fn js_worker() -> &'static std::sync::mpsc::Sender<JsCommand> {
    static TX: OnceLock<std::sync::mpsc::Sender<JsCommand>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<JsCommand>();
        std::thread::Builder::new()
            .name("wzsource-paperback".to_string())
            .spawn(move || {
                let mut contexts: HashMap<String, ContextEntry> = HashMap::new();
                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        JsCommand::Load {
                            source_id,
                            script,
                            bootstrap,
                            reply,
                        } => {
                            let result = load_context(&mut contexts, &source_id, &script, &bootstrap);
                            let _ = reply.send(result);
                        }
                        JsCommand::Call {
                            source_id,
                            code,
                            reply,
                        } => {
                            let result = contexts.get_mut(&source_id).map_or_else(
                                || Err("Paperback source context is not loaded".to_string()),
                                |entry| call_context(entry, &code),
                            );
                            let _ = reply.send(result);
                        }
                        JsCommand::Prune => {
                            contexts.retain(|_, entry| entry.at.elapsed() < IDLE_LIMIT);
                        }
                    }
                    contexts.retain(|_, entry| entry.at.elapsed() < IDLE_LIMIT);
                }
            })
            .ok();
        tx
    })
}

fn native_functions(context: &crate::js_engine::Context) {
    use crate::js_engine::Function;
    let _ = context.with(|ctx| {
        let native_request = Function::new(
            ctx.clone(),
            |url: String, method: String, headers_json: String, body_b64: String| -> String {
                native_request(&url, &method, &headers_json, &body_b64)
            },
        );
        if let Ok(func) = native_request {
            let _ = ctx.globals().set("__wz_native_request", func);
        }
        if let Ok(func) = Function::new(ctx.clone(), |input: String| -> String {
            use md5::{Digest, Md5};
            let mut hasher = Md5::new();
            hasher.update(input.as_bytes());
            format!("{:x}", hasher.finalize())
        }) {
            let _ = ctx.globals().set("__wz_md5", func);
        }
        if let Ok(func) = Function::new(ctx.clone(), |input: String| -> String {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.encode(input.as_bytes())
        }) {
            let _ = ctx.globals().set("__z_base64_encode", func);
        }
        if let Ok(func) = Function::new(ctx.clone(), |input: String| -> String {
            use base64::Engine;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(input.as_bytes())
                .unwrap_or_default();
            String::from_utf8_lossy(&bytes).to_string()
        }) {
            let _ = ctx.globals().set("__z_base64_decode", func);
        }
        if let Ok(func) = Function::new(ctx.clone(), |key: String| -> String {
            state_get(&key).unwrap_or_default()
        }) {
            let _ = ctx.globals().set("__wz_state_get", func);
        }
        if let Ok(func) = Function::new(ctx.clone(), |key: String, value: String| {
            state_set(&key, &value)
        }) {
            let _ = ctx.globals().set("__wz_state_set", func);
        }
        if let Ok(func) = Function::new(ctx.clone(), |key: String| -> String {
            crate::compat::paperback::secure_get(&key).unwrap_or_default()
        }) {
            let _ = ctx.globals().set("__wz_secure_get", func);
        }
        if let Ok(func) = Function::new(ctx.clone(), |key: String, value: String| {
            crate::compat::paperback::secure_set(&key, &value)
        }) {
            let _ = ctx.globals().set("__wz_secure_set", func);
        }
        if let Ok(func) = Function::new(
            ctx.clone(),
            |html: String, selector: String| -> String {
                select_html(&html, &selector)
            },
        ) {
            let _ = ctx.globals().set("__wz_select", func);
        }

    });
}

fn select_html(html: &str, selector: &str) -> String {
    let doc = scraper::Html::parse_document(html);
    let Ok(sel) = scraper::Selector::parse(selector) else {
        return "[]".to_string();
    };
    let items: Vec<Value> = doc
        .select(&sel)
        .map(|el| {
            json!({
                "text": el.text().collect::<Vec<_>>().join(""),
                "html": el.html(),
                "attrs": el.value().attrs().map(|(k, v)| (k.to_string(), v.to_string())).collect::<HashMap<_, _>>(),
            })
        })
        .collect();
    serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_string())
}

static STATE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

fn state_map() -> &'static Mutex<HashMap<String, String>> {
    STATE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn state_get(key: &str) -> Option<String> {
    state_map().lock().ok().and_then(|g| g.get(key).cloned())
}

fn state_set(key: &str, value: &str) {
    if let Ok(mut guard) = state_map().lock() {
        guard.insert(key.to_string(), value.to_string());
    }
}

pub trait SecureStoreBridge: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: &str);
}

static SECURE: OnceLock<Arc<dyn SecureStoreBridge>> = OnceLock::new();

pub fn set_secure_store(bridge: Arc<dyn SecureStoreBridge>) {
    let _ = SECURE.set(bridge);
}

fn secure_get(key: &str) -> Option<String> {
    SECURE.get().and_then(|store| store.get(key))
}

fn secure_set(key: &str, value: &str) {
    if let Some(store) = SECURE.get() {
        store.set(key, value);
    }
}

fn native_request(url: &str, method: &str, headers_json: &str, body_b64: &str) -> String {
    use base64::Engine;
    let method_parsed = reqwest::Method::from_bytes(method.to_ascii_uppercase().as_bytes())
        .unwrap_or(reqwest::Method::GET);
    let headers: HashMap<String, String> = serde_json::from_str(headers_json).unwrap_or_default();
    let header_list: Vec<(String, String)> = headers.into_iter().collect();
    let body = if body_b64.is_empty() {
        None
    } else {
        base64::engine::general_purpose::STANDARD.decode(body_b64).ok()
    };
    match crate::core::net::fetch_blocking("paperback", method_parsed, url, &header_list, body, None) {
        Ok(fetched) => json!({
            "status": fetched.status,
            "url": fetched.url,
            "headers": fetched.headers,
            "body": base64::engine::general_purpose::STANDARD.encode(&fetched.body),
            "error": Value::Null,
        })
        .to_string(),
        Err(e) => json!({
            "status": 0,
            "url": url,
            "headers": {},
            "body": "",
            "error": e.to_string(),
        })
        .to_string(),
    }
}

fn load_context(
    contexts: &mut HashMap<String, ContextEntry>,
    source_id: &str,
    script: &str,
    bootstrap: &str,
) -> Result<(), String> {
    contexts.remove(source_id);
    let runtime = crate::js_engine::Runtime::new().map_err(|e| e.to_string())?;
    runtime.set_memory_limit(32 * 1024 * 1024);
    runtime.set_max_stack_size(512 * 1024);
    let deadline = Instant::now() + Duration::from_millis(5000);
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() > deadline)));
    let context = crate::js_engine::Context::full(&runtime).map_err(|e| e.to_string())?;
    native_functions(&context);
    let result = context.with(|ctx| {
        ctx.eval::<(), _>(bootstrap.as_bytes())
            .map_err(|e| e.to_string())?;
        ctx.eval::<(), _>(script.as_bytes())
            .map_err(|e| e.to_string())?;
        Ok::<(), String>(())
    });
    if let Err(e) = result {
        return Err(format!("Failed to load Paperback bundle '{}': {}", source_id, e));
    }
    contexts.insert(
        source_id.to_string(),
        ContextEntry {
            at: Instant::now(),
            runtime,
            context,
        },
    );
    Ok(())
}

fn call_context(entry: &mut ContextEntry, code: &str) -> Result<String, String> {
    entry.at = Instant::now();
    let deadline = Instant::now() + Duration::from_millis(10_000);
    entry
        .runtime
        .set_interrupt_handler(Some(Box::new(move || Instant::now() > deadline)));
    entry.context.with(|ctx| {
        let promise = ctx
            .eval::<crate::js_engine::Promise, _>(code.as_bytes())
            .map_err(|e| e.to_string())?;
        promise.finish::<String>().map_err(|e| e.to_string())
    })
}

pub fn application_bootstrap(source_id: &str) -> String {
    let user_agent = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36";
    format!(
        r#"
const __sourceId = {source_id_js};
function __b64ToBytes(b64) {{
  const bin = atob(b64) || '';
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return bytes;
}}
function __bytesToB64(bytes) {{
  let bin = '';
  const arr = new Uint8Array(bytes);
  for (let i = 0; i < arr.length; i++) bin += String.fromCharCode(arr[i]);
  return btoa(bin);
}}
if (typeof atob === 'undefined') {{
  globalThis.atob = function (s) {{ return __z_base64_decode(s); }};
  globalThis.btoa = function (s) {{ return __z_base64_encode(s); }};
}}
const __stateStore = {{}};
const __secureStore = {{}};
globalThis.Application = {{
  scheduleRequest: async function (request) {{
    const headers = request && request.headers ? request.headers : {{}};
    const body = request && request.body !== undefined && request.body !== null
      ? __bytesToB64(request.body) : '';
    const raw = JSON.parse(__wz_native_request(
      String(request.url || request),
      String(request.method || 'GET'),
      JSON.stringify(headers),
      body
    ));
    if (raw.error) throw new Error(raw.error);
    return {{
      data: __b64ToBytes(raw.body).buffer,
      status: raw.status,
      headers: raw.headers || {{}},
      url: raw.url,
    }};
  }},
  arrayBufferToUTF8String: function (buf) {{ return new TextDecoder().decode(new Uint8Array(buf)); }},
  arrayBufferToASCIIString: function (buf) {{
    const arr = new Uint8Array(buf); let out = '';
    for (let i = 0; i < arr.length; i++) out += String.fromCharCode(arr[i]);
    return out;
  }},
  base64Encode: function (s) {{ return __z_base64_encode(s); }},
  base64Decode: function (s) {{ return __z_base64_decode(s); }},
  decodeHTMLEntities: function (s) {{
    return String(s).replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&')
      .replace(/&quot;/g, '"').replace(/&#39;/g, "'");
  }},
  crypto_md5Hash: async function (s) {{ return __wz_md5(String(s)); }},
  getDefaultUserAgent: function () {{ return {user_agent_js}; }},
  sleep: function (ms) {{ return new Promise(r => setTimeout(r, ms)); }},
  formDidChange: function () {{}},
  invalidateDiscoverSections: function () {{}},
  resetAllState: function () {{}},
  isResourceLimited: function () {{ return true; }},
  executeInWebView: function () {{
    return Promise.reject(new Error('executeInWebView is not available in WZRead; this source needs an isolated webview'));
  }},
  get state() {{ return new Proxy({{}}, {{
    get: (_, key) => __wz_state_get(String(key)),
    set: (_, key, value) => {{ __wz_state_set(String(key), String(value)); return true; }},
  }}); }},
  get secureState() {{ return new Proxy({{}}, {{
    get: (_, key) => __wz_secure_get(String(key)),
    set: (_, key, value) => {{ __wz_secure_set(String(key), String(value)); return true; }},
  }}); }},
}};
class Selector {{
  constructor(selector) {{ this.selector = selector; }}
}}
class SelectorRegistry {{
  parse(html) {{
    return {{
      select: (sel) => JSON.parse(__wz_select(String(html), String(sel))),
      querySelector: (sel) => JSON.parse(__wz_select(String(html), String(sel)))[0] || null,
      querySelectorAll: (sel) => JSON.parse(__wz_select(String(html), String(sel))),
    }};
  }}
}}
globalThis.Selector = Selector;
globalThis.SelectorRegistry = SelectorRegistry;
var state = Application.state;
var secureState = Application.secureState;
globalThis.state = state;
globalThis.secureState = secureState;
var source = {{}};
globalThis.source = source;
"#
        , source_id_js = serde_json::to_string(source_id).unwrap_or_else(|_| "\"\"".to_string()),
        user_agent_js = serde_json::to_string(user_agent).unwrap_or_else(|_| "\"\"".to_string()),
    )
}

fn ensure_loaded(runtime: &PaperbackRuntime, src: &SourceId) -> SourceResult<String> {
    let native = src.native_id();
    let script = load_bundle(runtime, &native)?;
    let bootstrap = application_bootstrap(&native);
    let (reply, rx) = std::sync::mpsc::channel();
    js_worker()
        .send(JsCommand::Load {
            source_id: native.clone(),
            script: script.clone(),
            bootstrap,
            reply,
        })
        .map_err(|_| SourceError::Other("Paperback worker unavailable".into()))?;
    match rx.recv() {
        Ok(Ok(())) => Ok(native),
        Ok(Err(message)) => Err(SourceError::Other(message)),
        Err(_) => Err(SourceError::Other("Paperback worker did not respond".into())),
    }
}

fn load_bundle(runtime: &PaperbackRuntime, native_id: &str) -> SourceResult<String> {
    let index_path = runtime.scripts_dir().join("sources.json");
    let bytes = std::fs::read(&index_path).map_err(|_| {
        SourceError::Other(format!("Paperback source '{}' is not installed", native_id))
    })?;
    let map: serde_json::Map<String, Value> = serde_json::from_slice(&bytes)
        .map_err(|e| SourceError::Other(format!("Invalid Paperback source index: {}", e)))?;
    let entry = map
        .get(native_id)
        .or_else(|| map.iter().find(|(k, _)| k.eq_ignore_ascii_case(native_id)).map(|(_, v)| v))
        .ok_or_else(|| SourceError::Other(format!("Paperback source '{}' is not installed", native_id)))?;
    let script_url = entry
        .get("script_url")
        .and_then(|v| v.as_str())
        .ok_or_else(|| SourceError::Other("Paperback source has no script URL".to_string()))?;
    let fetched = crate::core::net::fetch_blocking(
        "paperback",
        reqwest::Method::GET,
        script_url,
        &[],
        None,
        None,
    )
    .map_err(|e| SourceError::Other(format!("Failed to load Paperback bundle: {}", e)))?;
    Ok(String::from_utf8_lossy(&fetched.body).to_string())
}

pub fn sanitize_id(id: &str) -> String {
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

fn call_method(runtime: &PaperbackRuntime, src: &SourceId, method: &str, args: &Value) -> SourceResult<Value> {
    let native = ensure_loaded(runtime, src)?;
    let args_json = serde_json::to_string(args).unwrap_or_else(|_| "[]".to_string());
    let code = format!(
        r#"(async () => {{
  const __s = globalThis.source[{}];
  if (!__s) throw new Error('Paperback source {} did not register itself');
  const __m = __s[{}];
  if (typeof __m !== 'function') throw new Error('Method not implemented: ' + {});
  const __r = await __m.apply(__s, {});
  return JSON.stringify(__r === undefined ? null : __r);
}})()"#,
        serde_json::to_string(&native).unwrap_or_default(),
        native,
        serde_json::to_string(method).unwrap_or_default(),
        serde_json::to_string(method).unwrap_or_default(),
        args_json
    );
    let (reply, rx) = std::sync::mpsc::channel();
    js_worker()
        .send(JsCommand::Call {
            source_id: native,
            code,
            reply,
        })
        .map_err(|_| SourceError::Other("Paperback worker unavailable".into()))?;
    match rx.recv() {
        Ok(Ok(text)) => {
            let value: Value = serde_json::from_str(&text)
                .map_err(|e| SourceError::Other(format!("Invalid Paperback JSON: {}", e)))?;
            Ok(value)
        }
        Ok(Err(message)) => {
            if message.contains("Method not implemented") {
                Err(SourceError::Unsupported(method.to_string()))
            } else {
                Err(SourceError::Other(message))
            }
        }
        Err(_) => Err(SourceError::Other("Paperback worker did not respond".into())),
    }
}

fn str_of(value: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(|v| v.as_str()))
        .unwrap_or_default()
        .to_string()
}

fn search_items(value: &Value, page: i64) -> PageResult {
    let items = value
        .get("manga")
        .or_else(|| value.get("results"))
        .or_else(|| value.get("data"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let data: Vec<ListItem> = items
        .iter()
        .map(|item| {
            let id = item.get("id").or_else(|| item.get("mangaId")).map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            }).unwrap_or_default();
            ListItem {
                slug: id.clone(),
                id,
                title: str_of(item, &["title", "name"]),
                cover: str_of(item, &["image", "thumbnail", "cover"]),
                status: str_of(item, &["status"]),
                type_: "manga".to_string(),
                kind: "comic".to_string(),
                description: str_of(item, &["synopsis", "description"]),
                author: str_of(item, &["author"]),
            }
        })
        .collect();
    let has_more = value
        .get("hasNextPage")
        .or_else(|| value.get("has_more"))
        .and_then(|v| v.as_bool())
        .or_else(|| value.get("hasNextPage").and_then(|v| v.as_bool()))
        .unwrap_or(false);
    let total = data.len() as i64;
    PageResult {
        data,
        total,
        page,
        per_page: total,
        has_more,
    }
}

fn book_from_value(value: &Value) -> BookInfo {
    let id = value.get("id").or_else(|| value.get("mangaId")).map(|v| match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }).unwrap_or_default();
    let chapters = value
        .get("chapters")
        .and_then(|v| v.as_array())
        .map(|list| {
            list.iter()
                .map(|ch| {
                    let chapter_id = ch.get("id").or_else(|| ch.get("chapterId")).map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    }).unwrap_or_default();
                    ChapterInfo {
                        id: chapter_id.clone(),
                        number: ch
                            .get("chapNum")
                            .or_else(|| ch.get("chapterNumber"))
                            .or_else(|| ch.get("number"))
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0),
                        slug: {
                            let s = str_of(ch, &["slug"]);
                            if s.is_empty() { chapter_id } else { s }
                        },
                        title: str_of(ch, &["name", "title"]),
                        date: str_of(ch, &["time", "date"]),
                        url: str_of(ch, &["url"]),
                        is_locked: false,
                        read: false,
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let genres = value
        .get("tags")
        .or_else(|| value.get("genres"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    BookInfo {
        slug: id.clone(),
        id,
        title: str_of(value, &["title"]),
        alt_title: str_of(value, &["altTitle"]),
        description: str_of(value, &["synopsis", "description"]),
        cover: str_of(value, &["image", "thumbnail", "cover"]),
        author: str_of(value, &["author"]),
        artist: str_of(value, &["artist"]),
        status: str_of(value, &["status"]),
        type_: "manga".to_string(),
        genres,
        chapters,
    }
}

pub struct PaperbackRuntime {
    pub extensions_dir: PathBuf,
    pub allow_adult: bool,
}

impl PaperbackRuntime {
    pub fn new_default() -> Self {
        Self {
            extensions_dir: crate::core::paths::extensions_dir().unwrap_or_default(),
            allow_adult: false,
        }
    }

    pub fn new(extensions_dir: PathBuf) -> Self {
        Self {
            extensions_dir,
            allow_adult: false,
        }
    }

    pub fn scripts_dir(&self) -> PathBuf {
        self.extensions_dir.join("paperback")
    }
}

impl SourceRuntime for PaperbackRuntime {
    fn kind(&self) -> EngineKind {
        EngineKind::Paperback
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            search: true,
            popular: true,
            latest: true,
            filtered: true,
            pagination: false,
            manga_info: true,
            chapter_images: true,
            novel_chapter: false,
            episode_streams: false,
            filters: false,
            settings: false,
            image_request: false,
        }
    }

    fn unload_idle(&self, _max_idle: Duration) -> usize {
        let _ = js_worker().send(JsCommand::Prune);
        0
    }

    fn search<'a>(&'a self, src: &'a SourceId, query: &'a str) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let value = call_method(self, src, "getSearchResults", &json!([query, 1]))?;
            Ok(search_items(&value, 1))
        })
    }

    fn popular<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let value = call_method(self, src, "getPopular", &json!([page]))
                .or_else(|_| call_method(self, src, "getSearchResults", &json!([])))?;
            Ok(search_items(&value, page))
        })
    }

    fn latest<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let value = call_method(self, src, "getLatest", &json!([page]))
                .or_else(|_| call_method(self, src, "getSearchResults", &json!([])))?;
            Ok(search_items(&value, page))
        })
    }

    fn filtered<'a>(
        &'a self,
        src: &'a SourceId,
        filter: &'a str,
        page: i64,
    ) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let mut params: Vec<Value> = vec![json!(""), json!(page)];
            if let Some(query) = filter.split('&').find_map(|kv| kv.strip_prefix("search=")) {
                params[0] = json!(query);
            }
            let value = match call_method(self, src, "getSearchResults", &json!(params)) {
                Ok(v) => v,
                Err(_) => call_method(self, src, "getSearchResults", &json!([[""], page]))?,
            };
            Ok(search_items(&value, page))
        })
    }

    fn pagination<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let value = call_method(self, src, "getSearchResults", &json!(["", page]))?;
            Ok(search_items(&value, page))
        })
    }

    fn manga_info<'a>(&'a self, src: &'a SourceId, book: &'a str) -> SourceFuture<'a, BookInfo> {
        Box::pin(async move {
            let details = call_method(self, src, "getMangaDetails", &json!([book]))?;
            let mut info = book_from_value(&details);
            if info.id.is_empty() {
                info.id = book.to_string();
            }
            if let Ok(chapters) = call_method(self, src, "getChapters", &json!([book])) {
                if let Some(list) = chapters.as_array() {
                    info.chapters = book_from_value(&json!({ "chapters": list })).chapters;
                }
            }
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
            let details = call_method(self, src, "getChapterDetails", &json!([book, ch]))?;
            let images: Vec<String> = details
                .get("pages")
                .or_else(|| details.get("images"))
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|item| {
                            item.as_str()
                                .map(|s| s.to_string())
                                .or_else(|| str_of(item, &["url"]).into())
                        })
                        .filter(|s: &String| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let total = images.len() as i64;
            let per_page = if per_page <= 0 { total.max(1) } else { per_page };
            let page = if page <= 0 { 1 } else { page };
            let start = ((page - 1) * per_page).max(0) as usize;
            let end = (start + per_page as usize).min(images.len());
            let slice = if start <= images.len() { images[start..end].to_vec() } else { Vec::new() };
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
}