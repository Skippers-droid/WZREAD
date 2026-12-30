use crate::models::NovelChapterResult;
use crate::runtime::{
    unsupported, BookInfo, Capabilities, ChapterImagesResult, EngineKind, PageResult,
    SourceFuture, SourceId, SourceResult, SourceRuntime,
};
use crate::runtime::{SourceError, EpisodeStreamsResult};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const SCRIPT_TTL: Duration = Duration::from_secs(600);
pub const LNREADER_DEFAULT_REPO_URL: &str =
    "https://raw.githubusercontent.com/LNReader/lnreader-plugins/plugins/v3.0.0/.dist/plugins.min.json";

struct ScriptEntry {
    at: Instant,
    script: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LnReaderEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub site: String,
    #[serde(default)]
    pub lang: String,
    #[serde(default)]
    pub version: String,
    pub url: String,
    #[serde(default, rename = "iconUrl")]
    pub icon_url: Option<String>,
}

pub struct LnReaderRuntime {
    pub extensions_dir: PathBuf,
    scripts: Mutex<HashMap<String, ScriptEntry>>,
    chapter_maps: Mutex<HashMap<String, HashMap<String, String>>>,
}

impl LnReaderRuntime {
    pub fn new_default() -> Self {
        Self::new(crate::paths::extensions_dir().unwrap_or_default())
    }

    pub fn new(extensions_dir: PathBuf) -> Self {
        Self {
            extensions_dir,
            scripts: Mutex::new(HashMap::new()),
            chapter_maps: Mutex::new(HashMap::new()),
        }
    }

    pub fn index_path(&self) -> PathBuf {
        self.extensions_dir.join("lnreader").join("sources.json")
    }

    fn metadata(&self, native_id: &str) -> SourceResult<LnReaderEntry> {
        let bytes = std::fs::read(self.index_path()).map_err(|_| {
            SourceError::Other(format!("LNReader plugin '{}' is not installed", native_id))
        })?;
        let map: HashMap<String, Value> = serde_json::from_slice(&bytes)
            .map_err(|e| SourceError::Other(format!("Invalid LNReader source index: {}", e)))?;
        let value = map
            .get(native_id)
            .or_else(|| {
                map.iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(native_id))
                    .map(|(_, v)| v)
            })
            .ok_or_else(|| {
                SourceError::Other(format!("LNReader plugin '{}' is not installed", native_id))
            })?;
        serde_json::from_value(value.clone())
            .map_err(|e| SourceError::Other(format!("Invalid LNReader entry: {}", e)))
    }

    fn script_for(&self, native_id: &str) -> SourceResult<String> {
        if let Ok(guard) = self.scripts.lock() {
            if let Some(entry) = guard.get(native_id) {
                if entry.at.elapsed() < SCRIPT_TTL {
                    return Ok(entry.script.clone());
                }
            }
        }
        let meta = self.metadata(native_id)?;
        let fetched = crate::net::fetch_blocking(
            &format!("lnreader:{}", native_id),
            reqwest::Method::GET,
            &meta.url,
            &[],
            None,
            None,
        )
        .map_err(|e| SourceError::Other(format!("Failed to load LNReader plugin: {}", e)))?;
        if fetched.status >= 400 {
            return Err(SourceError::Other(format!(
                "Failed to load LNReader plugin: HTTP {}",
                fetched.status
            )));
        }
        let plugin_source = String::from_utf8_lossy(&fetched.body).to_string();
        let wrapper = build_wrapper(&plugin_source, &meta);
        if let Ok(mut guard) = self.scripts.lock() {
            guard.insert(
                native_id.to_string(),
                ScriptEntry {
                    at: Instant::now(),
                    script: wrapper.clone(),
                },
            );
        }
        Ok(wrapper)
    }

    fn book_key(src: &SourceId, book: &str) -> String {
        format!("{}:{}", src.0, book)
    }

    fn remember_chapters(&self, src: &SourceId, book: &str, info: &BookInfo) {
        let mut map = HashMap::new();
        for ch in &info.chapters {
            let path = if !ch.id.is_empty() {
                ch.id.clone()
            } else {
                ch.url.clone()
            };
            if path.is_empty() {
                continue;
            }
            map.insert(ch.id.clone(), path.clone());
            if !ch.slug.is_empty() {
                map.insert(ch.slug.clone(), path);
            }
        }
        if let Ok(mut guard) = self.chapter_maps.lock() {
            guard.insert(Self::book_key(src, book), map);
        }
    }

    fn resolve_chapter(&self, src: &SourceId, book: &str, ch: &str) -> String {
        if let Ok(guard) = self.chapter_maps.lock() {
            if let Some(map) = guard.get(&Self::book_key(src, book)) {
                if let Some(found) = map.get(ch) {
                    return found.clone();
                }
            }
        }
        ch.to_string()
    }

    async fn call(
        &self,
        src: &SourceId,
        method: &str,
        params: Vec<Value>,
    ) -> SourceResult<Value> {
        let native = src.native_id();
        let script = self.script_for(&native)?;
        let bridge = crate::bridge::get_js_bridge()
            .ok_or_else(|| SourceError::Other("Extension bridge not initialized".into()))?;
        let extension_id = format!("lnreader:{}", native);
        bridge
            .execute(&extension_id, method, params, script, 90)
            .await
            .map_err(|e| SourceError::Other(e.to_string()))
    }
}

impl SourceRuntime for LnReaderRuntime {
    fn kind(&self) -> EngineKind {
        EngineKind::LnReader
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            search: true,
            popular: true,
            latest: true,
            filtered: true,
            pagination: true,
            manga_info: true,
            chapter_images: false,
            novel_chapter: true,
            episode_streams: false,
            filters: true,
            settings: true,
            image_request: false,
        }
    }

    fn unload_idle(&self, max_idle: Duration) -> usize {
        let mut removed = 0;
        if let Ok(mut guard) = self.scripts.lock() {
            let before = guard.len();
            guard.retain(|_, entry| entry.at.elapsed() < max_idle.min(SCRIPT_TTL));
            removed += before - guard.len();
        }
        removed
    }

    fn search<'a>(&'a self, src: &'a SourceId, query: &'a str) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let value = self.call(src, "search", vec![json!(query)]).await?;
            serde_json::from_value(value)
                .map_err(|e| SourceError::Other(format!("Invalid LNReader search result: {}", e)))
        })
    }

    fn popular<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let value = self.call(src, "getPopular", vec![json!(page)]).await?;
            serde_json::from_value(value)
                .map_err(|e| SourceError::Other(format!("Invalid LNReader list result: {}", e)))
        })
    }

    fn latest<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let value = self.call(src, "getLatest", vec![json!(page)]).await?;
            serde_json::from_value(value)
                .map_err(|e| SourceError::Other(format!("Invalid LNReader list result: {}", e)))
        })
    }

    fn filtered<'a>(
        &'a self,
        src: &'a SourceId,
        filter: &'a str,
        page: i64,
    ) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let query = filter
                .split('&')
                .find_map(|kv| kv.strip_prefix("search="))
                .unwrap_or_default()
                .to_string();
            let value = self.call(src, "search", vec![json!(query), json!(page)]).await?;
            serde_json::from_value(value)
                .map_err(|e| SourceError::Other(format!("Invalid LNReader search result: {}", e)))
        })
    }

    fn pagination<'a>(&'a self, src: &'a SourceId, page: i64) -> SourceFuture<'a, PageResult> {
        Box::pin(async move {
            let value = self.call(src, "getPopular", vec![json!(page)]).await?;
            serde_json::from_value(value)
                .map_err(|e| SourceError::Other(format!("Invalid LNReader list result: {}", e)))
        })
    }

    fn manga_info<'a>(&'a self, src: &'a SourceId, book: &'a str) -> SourceFuture<'a, BookInfo> {
        Box::pin(async move {
            let value = self.call(src, "manga_info", vec![json!(book)]).await?;
            let info: BookInfo = serde_json::from_value(value)
                .map_err(|e| SourceError::Other(format!("Invalid LNReader novel info: {}", e)))?;
            self.remember_chapters(src, book, &info);
            Ok(info)
        })
    }

    fn chapter_images<'a>(
        &'a self,
        _src: &'a SourceId,
        _book: &'a str,
        _ch: &'a str,
        _page: i64,
        _per_page: i64,
    ) -> SourceFuture<'a, ChapterImagesResult> {
        Box::pin(async { unsupported("chapter_images") })
    }

    fn novel_chapter<'a>(
        &'a self,
        src: &'a SourceId,
        book: &'a str,
        ch: &'a str,
    ) -> SourceFuture<'a, NovelChapterResult> {
        Box::pin(async move {
            let path = self.resolve_chapter(src, book, ch);
            let value = self
                .call(src, "get_novel_chapter", vec![json!(book), json!(path)])
                .await?;
            serde_json::from_value(value).map_err(|e| {
                SourceError::Other(format!("Invalid LNReader chapter result: {}", e))
            })
        })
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
        Box::pin(async move { self.call(src, "filters", vec![]).await })
    }

    fn settings<'a>(&'a self, src: &'a SourceId) -> SourceFuture<'a, Value> {
        Box::pin(async move { self.call(src, "settings", vec![]).await })
    }
}

fn build_wrapper(plugin_source: &str, meta: &LnReaderEntry) -> String {
    let source_json = serde_json::to_string(plugin_source).unwrap_or_else(|_| "\"\"".to_string());
    let site_json = serde_json::to_string(&meta.site).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r#"(function(){{
var __PLUGIN_SOURCE = {source_json};
var __PLUGIN_SITE = {site_json};
var __storageData = {{}};
function __sel(els, prev) {{ this.els = els || []; this.prev = prev || null; this.length = this.els.length; }}
__sel.prototype.get = function(i) {{ if (i === undefined) return this.els.slice(); var e = this.els[i < 0 ? this.length + i : i]; return e; }};
__sel.prototype.first = function() {{ return new __sel(this.els.slice(0, 1), this); }};
__sel.prototype.last = function() {{ return new __sel(this.els.slice(-1), this); }};
__sel.prototype.eq = function(i) {{ var e = this.els[i < 0 ? this.length + i : i]; return new __sel(e ? [e] : [], this); }};
__sel.prototype.slice = function(a, b) {{ return new __sel(this.els.slice(a, b), this); }};
__sel.prototype.each = function(fn) {{ for (var i = 0; i < this.els.length; i++) {{ if (fn.call(this.els[i], i, this.els[i]) === false) break; }} return this; }};
__sel.prototype.map = function(fn) {{ var out = []; for (var i = 0; i < this.els.length; i++) {{ var v = fn.call(this.els[i], i, this.els[i]); if (v !== null && v !== undefined) out.push(v); }} return {{ get: function() {{ return out; }}, toArray: function() {{ return out; }} }}; }};
__sel.prototype.toArray = function() {{ return this.els.slice(); }};
__sel.prototype.get_raw = function(i) {{ return this.els[i]; }};
__sel.prototype.text = function() {{ var out = ''; for (var i = 0; i < this.els.length; i++) out += (this.els[i].textContent || ''); return out; }};
__sel.prototype.html = function() {{ if (arguments.length) {{ for (var i = 0; i < this.els.length; i++) this.els[i].innerHTML = arguments[0]; return this; }} return this.els.length ? (this.els[0].innerHTML || '') : ''; }};
__sel.prototype.outerHtml = function() {{ return this.els.length ? this.els[0].outerHTML : ''; }};
__sel.prototype.attr = function(name, value) {{
  if (value === undefined) return this.els.length ? (this.els[0].getAttribute(name) === null ? undefined : this.els[0].getAttribute(name)) : undefined;
  if (value === null) {{ for (var i = 0; i < this.els.length; i++) this.els[i].removeAttribute(name); return this; }}
  for (var j = 0; j < this.els.length; j++) this.els[j].setAttribute(name, value);
  return this;
}};
__sel.prototype.prop = function(name, value) {{ if (value === undefined) return this.els.length ? this.els[0][name] : undefined; for (var i = 0; i < this.els.length; i++) this.els[i][name] = value; return this; }};
__sel.prototype.removeAttr = function(name) {{ for (var i = 0; i < this.els.length; i++) this.els[i].removeAttribute(name); return this; }};
__sel.prototype.find = function(selector) {{
  var out = [];
  for (var i = 0; i < this.els.length; i++) {{
    var el = this.els[i];
    if (!el || !el.querySelectorAll) continue;
    var found = el.querySelectorAll(selector);
    for (var j = 0; j < found.length; j++) out.push(found[j]);
  }}
  return new __sel(out, this);
}};
__sel.prototype.children = function(selector) {{
  var out = [];
  for (var i = 0; i < this.els.length; i++) {{
    var ch = this.els[i] && this.els[i].children ? this.els[i].children : [];
    for (var j = 0; j < ch.length; j++) if (!selector || ch[j].matches(selector)) out.push(ch[j]);
  }}
  return new __sel(out, this);
}};
__sel.prototype.contents = function() {{
  var out = [];
  for (var i = 0; i < this.els.length; i++) {{
    var nodes = this.els[i] && this.els[i].childNodes ? this.els[i].childNodes : [];
    for (var j = 0; j < nodes.length; j++) {{
      var n = nodes[j];
      if (n.nodeType === 8) n.type = 'comment';
      else if (n.nodeType === 3) n.type = 'text';
      else n.type = 'tag';
      out.push(n);
    }}
  }}
  return new __sel(out, this);
}};
__sel.prototype.parent = function() {{ var out = []; for (var i = 0; i < this.els.length; i++) if (this.els[i].parentElement) out.push(this.els[i].parentElement); return new __sel(out, this); }};
__sel.prototype.parents = function(selector) {{ var out = []; for (var i = 0; i < this.els.length; i++) {{ var p = this.els[i].parentElement; while (p) {{ if (!selector || p.matches(selector)) out.push(p); p = p.parentElement; }} }} return new __sel(out, this); }};
__sel.prototype.closest = function(selector) {{ var out = []; for (var i = 0; i < this.els.length; i++) {{ var p = this.els[i]; while (p) {{ if (p.matches && p.matches(selector)) {{ out.push(p); break; }} p = p.parentElement; }} }} return new __sel(out, this); }};
__sel.prototype.next = function(selector) {{ var out = []; for (var i = 0; i < this.els.length; i++) {{ var n = this.els[i].nextElementSibling; if (n && (!selector || n.matches(selector))) out.push(n); }} return new __sel(out, this); }};
__sel.prototype.prev = function(selector) {{ var out = []; for (var i = 0; i < this.els.length; i++) {{ var n = this.els[i].previousElementSibling; if (n && (!selector || n.matches(selector))) out.push(n); }} return new __sel(out, this); }};
__sel.prototype.siblings = function(selector) {{ var out = []; for (var i = 0; i < this.els.length; i++) {{ var p = this.els[i].parentElement; if (!p) continue; for (var j = 0; j < p.children.length; j++) if (p.children[j] !== this.els[i] && (!selector || p.children[j].matches(selector))) out.push(p.children[j]); }} return new __sel(out, this); }};
__sel.prototype.addBack = function() {{ var out = this.prev ? this.prev.els.concat(this.els) : this.els.slice(); return new __sel(out, this); }};
__sel.prototype.filter = function(fnOrSelector) {{
  var out = [];
  for (var i = 0; i < this.els.length; i++) {{
    var el = this.els[i];
    var keep = typeof fnOrSelector === 'function' ? fnOrSelector.call(el, i, el) : (el.matches && el.matches(fnOrSelector));
    if (keep) out.push(el);
  }}
  return new __sel(out, this);
}};
__sel.prototype.not = function(selector) {{ return this.filter(function(i, el) {{ return !el.matches(selector); }}); }};
__sel.prototype.has = function(selector) {{ return this.filter(function(i, el) {{ return el.querySelector(selector) !== null; }}); }};
__sel.prototype.is = function(selector) {{ for (var i = 0; i < this.els.length; i++) if (this.els[i].matches && this.els[i].matches(selector)) return true; return false; }};
__sel.prototype.hasClass = function(name) {{ for (var i = 0; i < this.els.length; i++) if (this.els[i].classList && this.els[i].classList.contains(name)) return true; return false; }};
__sel.prototype.addClass = function(name) {{ for (var i = 0; i < this.els.length; i++) if (this.els[i].classList) this.els[i].classList.add(name); return this; }};
__sel.prototype.removeClass = function(name) {{ for (var i = 0; i < this.els.length; i++) if (this.els[i].classList) this.els[i].classList.remove(name); return this; }};
__sel.prototype.remove = function() {{ for (var i = 0; i < this.els.length; i++) if (this.els[i].parentNode) this.els[i].parentNode.removeChild(this.els[i]); return this; }};
__sel.prototype.val = function(v) {{ if (v === undefined) return this.els.length ? this.els[0].value : undefined; for (var i = 0; i < this.els.length; i++) this.els[i].value = v; return this; }};
__sel.prototype.append = function(content) {{ for (var i = 0; i < this.els.length; i++) this.els[i].insertAdjacentHTML('beforeend', String(content)); return this; }};
__sel.prototype.prepend = function(content) {{ for (var i = 0; i < this.els.length; i++) this.els[i].insertAdjacentHTML('afterbegin', String(content)); return this; }};
__sel.prototype.toString = function() {{ return this.html(); }};
function __cheerio(html) {{
  var doc = new DOMParser().parseFromString(String(html || ''), 'text/html');
  function $(sel) {{
    if (sel === undefined || sel === null) return new __sel([]);
    if (sel instanceof __sel) return sel;
    if (typeof sel === 'string') {{
      var trimmed = sel.trim();
      if (trimmed.startsWith('<')) {{
        var holder = doc.createElement('div');
        holder.innerHTML = trimmed;
        return new __sel([].slice.call(holder.children));
      }}
      return new __sel([].slice.call(doc.querySelectorAll(sel)));
    }}
    if (sel.nodeType) return new __sel([sel]);
    if (sel.els) return new __sel(sel.els, sel.prev);
    return new __sel([]);
  }}
  $.html = function() {{ return doc.documentElement ? doc.documentElement.outerHTML : ''; }};
  $.text = function() {{ return doc.body ? doc.body.textContent : ''; }};
  $.root = function() {{ return new __sel([doc.body || doc.documentElement]); }};
  $.load = function() {{ return $; }};
  return $;
}}
function __fetchApi(url, init) {{ return fetch(url, init || {{}}); }}
function __fetchText(url, init) {{ return fetch(url, init || {{}}).then(function(r) {{ return r.ok ? r.text() : ''; }}).catch(function() {{ return ''; }}); }}
function __dayjs(d) {{
  var date = d ? new Date(d) : new Date();
  var api = {{
    format: function() {{ return isNaN(date.getTime()) ? '' : date.toISOString().slice(0, 10); }},
    fromNow: function() {{ return isNaN(date.getTime()) ? '' : date.toISOString(); }},
    diff: function(other, unit) {{ return date.getTime() - new Date(other).getTime(); }},
    toDate: function() {{ return date; }},
    isValid: function() {{ return !isNaN(date.getTime()); }}
  }};
  api.add = function(n, unit) {{ var ms = unit === 'days' ? 86400000 : unit === 'months' ? 2592000000 : 1000; return __dayjs(date.getTime() + n * ms); }};
  api.subtract = function(n, unit) {{ return api.add(-n, unit); }};
  return api;
}}
function __require(name) {{
  if (name === 'cheerio') return {{ load: __cheerio }};
  if (name === '@libs/fetch') {{
    return {{ fetchApi: __fetchApi, fetchText: __fetchText, fetchProto: function() {{ return Promise.reject(new Error('fetchProto is not supported in WZRead')); }}, fetchViaWebview: function() {{ return Promise.reject(new Error('fetchViaWebview is not supported in WZRead')); }} }};
  }}
  if (name === '@libs/filterInputs') {{
    return {{ FilterTypes: {{ Picker: 'Picker', Text: 'Text', Checkbox: 'Checkbox', Switch: 'Switch', Exclude: 'Exclude', Select: 'Select' }} }};
  }}
  if (name === '@libs/novelStatus') {{
    return {{ NovelStatus: {{ Ongoing: 'Ongoing', Completed: 'Completed', Hiatus: 'Hiatus', Unknown: 'Unknown', Cancelled: 'Cancelled' }} }};
  }}
  if (name === '@libs/storage') {{
    var storage = {{
      set: function(k, v) {{ __storageData[k] = v; }},
      get: function(k) {{ return __storageData[k]; }},
      delete: function(k) {{ delete __storageData[k]; }},
      clearAll: function() {{ __storageData = {{}}; }},
      getAllKeys: function() {{ return Object.keys(__storageData); }}
    }};
    return {{ storage: storage, localStorage: {{ get: function(k) {{ return __storageData[k]; }} }}, sessionStorage: {{ get: function(k) {{ return __storageData[k]; }} }} }};
  }}
  if (name === '@libs/isAbsoluteUrl') return {{ isUrlAbsolute: function(u) {{ return /^(https?:)?\/\//i.test(String(u || '')); }} }};
  if (name === '@libs/pluginError') {{
    function PluginError(message, code) {{ this.message = message || 'Plugin error'; this.code = code; this.isPluginError = true; }}
    PluginError.prototype = Object.create(Error.prototype);
    return {{ PluginError: PluginError, checkResponse: function(r) {{ return r; }}, createPluginError: function(m) {{ return new PluginError(m); }}, httpError: function(s) {{ return new Error('HTTP ' + s); }}, isChallengeHtml: function() {{ return false; }}, assertNoChallenge: function() {{}}, isPluginError: function(e) {{ return Boolean(e && e.isPluginError); }} }};
  }}
  if (name === '@libs/utils') {{
    return {{ utf8ToBytes: function(s) {{ return new TextEncoder().encode(s); }}, bytesToUtf8: function(b) {{ return new TextDecoder().decode(b); }} }};
  }}
  if (name === '@libs/aes') return {{ gcm: function() {{ throw new Error('AES gcm is not supported in WZRead'); }} }};
  if (name === 'dayjs') return __dayjs;
  if (name === 'urlencode') return {{ encode: encodeURIComponent, decode: decodeURIComponent }};
  if (name === 'htmlparser2') return {{ Parser: function() {{ throw new Error('htmlparser2 is not supported in WZRead'); }} }};
  throw new Error("require('" + name + "') is not available in the LNReader runtime");
}}
var __mod = {{ exports: {{}} }};
(function(module, exports, require) {{
  var fn = new Function('module', 'exports', 'require', __PLUGIN_SOURCE);
  fn(module, exports, require);
}})(__mod, __mod.exports, __require);
var __plugin = __mod.exports.default || __mod.exports;
function __abs(path) {{
  if (!path) return '';
  var p = String(path);
  if (/^(https?:)?\/\//i.test(p)) return p;
  try {{ return new URL(p, __PLUGIN_SITE || 'https://localhost/').toString(); }} catch (e) {{ return p; }}
}}
function __pageResult(list, page) {{
  var items = Array.isArray(list) ? list : [];
  return {{
    data: items.map(function(n) {{
      return {{ id: n.path || n.url || n.name || '', slug: n.path || n.url || n.name || '', title: n.name || n.title || '', cover: __abs(n.cover || n.image || ''), status: '', type: 'novel', kind: 'novel', description: '', author: '' }};
    }}),
    total: items.length,
    page: page || 1,
    per_page: items.length,
    has_more: items.length > 0
  }};
}}
function __bookResult(info, path) {{
  var genres = info.genres;
  if (typeof genres === 'string') genres = genres.split(',').map(function(g) {{ return g.trim(); }}).filter(Boolean);
  if (!Array.isArray(genres)) genres = [];
  var chapters = Array.isArray(info.chapters) ? info.chapters : [];
  return {{
    id: path,
    slug: path,
    title: info.name || info.title || path,
    alt_title: '',
    description: info.summary || info.description || '',
    cover: __abs(info.cover || info.image || ''),
    author: info.author || '',
    artist: info.artist || '',
    status: String(info.status || ''),
    type: 'novel',
    genres: genres,
    chapters: chapters.map(function(ch, i) {{
      var num = ch.chapterNumber !== undefined && ch.chapterNumber !== null ? Number(ch.chapterNumber) : i + 1;
      var chPath = ch.path || ch.url || String(ch.chapterNumber || i + 1);
      var date = '';
      if (ch.releaseTime) {{
        var d = new Date(ch.releaseTime);
        if (!isNaN(d.getTime())) date = d.toISOString();
      }}
      return {{ id: chPath, number: isNaN(num) ? i + 1 : num, slug: String(ch.chapterNumber !== undefined && ch.chapterNumber !== null ? ch.chapterNumber : (isNaN(num) ? i + 1 : num)), title: ch.name || ch.title || '', date: date, url: chPath, is_locked: false, read: false }};
    }})
  }};
}}
var __client = {{
  call: async function(method, params) {{
    params = params || [];
    if (method === 'search') {{
      var list = await __plugin.searchNovels(String(params[0] || ''), Number(params[1] || 1));
      return __pageResult(list, Number(params[1] || 1));
    }}
    if (method === 'getPopular' || method === 'getLatest' || method === 'getPagination') {{
      var page = Number(params[0] || 1);
      var filters = {{}};
      if (__plugin.filters) {{ for (var k in __plugin.filters) {{ filters[k] = {{ value: __plugin.filters[k].value }}; }} }}
      var list = await __plugin.popularNovels(page, {{ showLatestNovels: method === 'getLatest', filters: filters }});
      return __pageResult(list, page);
    }}
    if (method === 'manga_info') {{
      var info = await __plugin.parseNovel(String(params[0] || ''));
      return __bookResult(info, String(params[0] || ''));
    }}
    if (method === 'get_novel_chapter') {{
      var html = await __plugin.parseChapter(String(params[1] || params[0] || ''));
      var pre = String(html || '').replace(/<br\s*\/?>/gi, '\n').replace(/<\/(p|div|h[1-6]|li)>/gi, '\n');
      var doc = new DOMParser().parseFromString(pre, 'text/html');
      var styleNodes = doc.querySelectorAll('script,style');
      for (var i = 0; i < styleNodes.length; i++) styleNodes[i].remove();
      var text = doc.body ? (doc.body.textContent || '') : '';
      var paragraphs = text.replace(/\r/g, '').split(/\n+/).map(function(s) {{ return s.trim(); }}).filter(function(s) {{ return s.length > 0; }});
      return {{ slug: String(params.length > 1 ? params[1] : ''), number: 0, title: '', paragraphs: paragraphs, text: paragraphs.join('\n\n'), is_locked: false }};
    }}
    if (method === 'filters') {{
      var out = [];
      if (__plugin.filters) {{ for (var key in __plugin.filters) {{ var f = __plugin.filters[key]; out.push({{ id: key, label: f.label || key, type: f.type || 'Text', options: f.options || [], value: f.value }}); }} }}
      return out;
    }}
    if (method === 'settings') {{
      var out = [];
      if (__plugin.pluginSettings) {{ for (var key in __plugin.pluginSettings) {{ var s = __plugin.pluginSettings[key]; out.push({{ id: key, label: s.label || key, type: s.type || 'Text', value: s.value }}); }} }}
      return out;
    }}
    throw new Error('Method not implemented: ' + method);
  }}
}};
module.exports.default = __client;
}})();"#
    )
}