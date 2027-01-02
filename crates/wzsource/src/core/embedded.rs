use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use base64::Engine;
use crate::js_engine::{Context, Function, Runtime};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::bridge::{BridgeFuture, JsBridge};

const WORKER_COUNT: usize = 2;
const MEMORY_LIMIT_BYTES: usize = 64 * 1024 * 1024;
const STACK_LIMIT_BYTES: usize = 1024 * 1024;
const CONTEXT_IDLE_LIMIT: Duration = Duration::from_secs(600);

pub struct EmbeddedBridge;

impl EmbeddedBridge {
    pub fn new() -> Self {
        Self
    }
}

enum Cmd {
    Execute {
        extension_id: String,
        method: String,
        params_json: String,
        script: String,
        timeout_seconds: u64,
        reply: Sender<Result<Value, String>>,
    },
}

struct ContextEntry {
    script_hash: String,
    last_used: Instant,
    runtime: Runtime,
    context: Context,
}

fn workers() -> &'static Vec<Sender<Cmd>> {
    static WORKERS: OnceLock<Vec<Sender<Cmd>>> = OnceLock::new();
    WORKERS.get_or_init(|| {
        let mut senders = Vec::with_capacity(WORKER_COUNT);
        for index in 0..WORKER_COUNT {
            let (tx, rx) = std::sync::mpsc::channel::<Cmd>();
            let spawned = std::thread::Builder::new()
                .name(format!("wzsource-cjs-{}", index))
                .spawn(move || worker_loop(rx));
            if spawned.is_ok() {
                senders.push(tx);
            }
        }
        senders
    })
}

fn sender_for(extension_id: &str) -> Option<&'static Sender<Cmd>> {
    let list = workers();
    if list.is_empty() {
        return None;
    }
    let mut hash: usize = 5381;
    for byte in extension_id.as_bytes() {
        hash = hash.wrapping_mul(33).wrapping_add(*byte as usize);
    }
    list.get(hash % list.len())
}

impl JsBridge for EmbeddedBridge {
    fn execute<'a>(
        &'a self,
        extension_id: &'a str,
        method: &'a str,
        params: Vec<Value>,
        script: String,
        timeout_seconds: u64,
    ) -> BridgeFuture<'a> {
        Box::pin(async move {
            let sender = sender_for(extension_id)
                .ok_or_else(|| anyhow!("Embedded extension worker is unavailable"))?;
            let params_json = serde_json::to_string(&params)?;
            let (reply_tx, reply_rx) = std::sync::mpsc::channel();
            sender
                .send(Cmd::Execute {
                    extension_id: extension_id.to_string(),
                    method: method.to_string(),
                    params_json,
                    script,
                    timeout_seconds,
                    reply: reply_tx,
                })
                .map_err(|_| anyhow!("Embedded extension worker stopped"))?;
            let outcome = tokio::task::spawn_blocking(move || reply_rx.recv())
                .await
                .map_err(|e| anyhow!("Embedded extension worker failed: {}", e))?;
            match outcome {
                Ok(Ok(value)) => Ok(value),
                Ok(Err(message)) => Err(anyhow!(message)),
                Err(_) => Err(anyhow!("Embedded extension worker stopped")),
            }
        })
    }

    fn available(&self) -> bool {
        !workers().is_empty()
    }
}

fn worker_loop(rx: Receiver<Cmd>) {
    let mut contexts: HashMap<String, ContextEntry> = HashMap::new();
    while let Ok(cmd) = rx.recv() {
        match cmd {
            Cmd::Execute {
                extension_id,
                method,
                params_json,
                script,
                timeout_seconds,
                reply,
            } => {
                let result = execute_in_worker(
                    &mut contexts,
                    &extension_id,
                    &method,
                    &params_json,
                    &script,
                    timeout_seconds,
                );
                let _ = reply.send(result);
            }
        }
        contexts.retain(|_, entry| entry.last_used.elapsed() < CONTEXT_IDLE_LIMIT);
    }
}

fn script_hash(script: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(script.as_bytes());
    format!("{:x}", hasher.finalize())
}

fn execute_in_worker(
    contexts: &mut HashMap<String, ContextEntry>,
    extension_id: &str,
    method: &str,
    params_json: &str,
    script: &str,
    timeout_seconds: u64,
) -> std::result::Result<Value, String> {
    let hash = script_hash(script);
    let needs_load = match contexts.get(extension_id) {
        Some(entry) => entry.script_hash != hash,
        None => true,
    };
    if needs_load {
        let entry = load_context(extension_id, script, &hash)?;
        contexts.insert(extension_id.to_string(), entry);
    }
    let entry = contexts
        .get_mut(extension_id)
        .ok_or_else(|| "Extension context is not loaded".to_string())?;
    entry.last_used = Instant::now();
    let timeout = Duration::from_secs(timeout_seconds.clamp(1, 300));
    let deadline = Instant::now() + timeout;
    entry
        .runtime
        .set_interrupt_handler(Some(Box::new(move || Instant::now() > deadline)));

    let code = format!(
        "__wz_call({}, {})",
        serde_json::to_string(method).map_err(|e| e.to_string())?,
        serde_json::to_string(params_json).map_err(|e| e.to_string())?
    );
    let raw = entry
        .context
        .with(|ctx| {
            let promise = ctx
                .eval::<crate::js_engine::Promise, _>(code.as_bytes())
                .map_err(|e| e.to_string())?;
            promise.finish::<String>().map_err(|e| e.to_string())
        })?;
    let parsed: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    let ok = parsed.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    if ok {
        Ok(parsed.get("result").cloned().unwrap_or(Value::Null))
    } else {
        Err(parsed
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Extension call failed")
            .to_string())
    }
}

fn load_context(
    extension_id: &str,
    script: &str,
    hash: &str,
) -> std::result::Result<ContextEntry, String> {
    let runtime = Runtime::new().map_err(|e| e.to_string())?;
    runtime.set_memory_limit(MEMORY_LIMIT_BYTES);
    runtime.set_max_stack_size(STACK_LIMIT_BYTES);
    let context = Context::full(&runtime).map_err(|e| e.to_string())?;
    register_natives(&context, extension_id);
    let wrapped = format!(
        "(function() {{\n{}\n{}\n}})();",
        BOOTSTRAP_JS,
        format!(
            "const __wz_module = {{ exports: {{}} }};\n(function(module, exports, require) {{\n{}\n}})(__wz_module, __wz_module.exports, __wz_require);\nconst __wz_client = __wz_module.exports && (__wz_module.exports.default || __wz_module.exports);\nif (!__wz_client || typeof __wz_client.call !== 'function') throw new Error('Extension does not export a callable client');\nglobalThis.__wz_client = __wz_client;",
            script
        )
    );
    context
        .with(|ctx| ctx.eval::<(), _>(wrapped.as_bytes()).map_err(|e| e.to_string()))?;
    Ok(ContextEntry {
        script_hash: hash.to_string(),
        last_used: Instant::now(),
        runtime,
        context,
    })
}

fn register_natives(context: &Context, extension_id: &str) {
    let source_id = Arc::new(extension_id.to_string());
    let _ = context.with(|ctx| {
        let fetch_source = source_id.clone();
        if let Ok(func) = Function::new(
            ctx.clone(),
            move |url: String,
                  method: String,
                  headers_json: String,
                  body: String|
                  -> String {
                native_fetch(&fetch_source, &url, &method, &headers_json, &body)
            },
        ) {
            let _ = ctx.globals().set("__wz_native_fetch", func);
        }
        if let Ok(func) = Function::new(ctx.clone(), |level: String, message: String| {
            match level.as_str() {
                "error" => tracing::error!("[js] {}", message),
                "warn" => tracing::warn!("[js] {}", message),
                _ => tracing::info!("[js] {}", message),
            }
        }) {
            let _ = ctx.globals().set("__wz_log", func);
        }
        if let Ok(func) = Function::new(ctx.clone(), |len: i32| -> String {
            use rand::RngCore;
            let size = len.clamp(0, 1024 * 1024) as usize;
            let mut bytes = vec![0u8; size];
            rand::rng().fill_bytes(&mut bytes);
            base64::engine::general_purpose::STANDARD.encode(bytes)
        }) {
            let _ = ctx.globals().set("__wz_random_b64", func);
        }
        if let Ok(func) = Function::new(ctx.clone(), |alg: String, data_b64: String| -> String {
            native_digest(&alg, &data_b64)
        }) {
            let _ = ctx.globals().set("__wz_digest", func);
        }
        if let Ok(func) = Function::new(
            ctx.clone(),
            |key_b64: String, iv_b64: String, data_b64: String| -> String {
                native_aes_cbc_decrypt(&key_b64, &iv_b64, &data_b64)
            },
        ) {
            let _ = ctx.globals().set("__wz_aes_cbc_decrypt", func);
        }
    });
}

fn native_fetch(extension_id: &str, url: &str, method: &str, headers_json: &str, body: &str) -> String {
    use base64::engine::general_purpose::STANDARD;
    let parsed_method = reqwest::Method::from_bytes(method.to_ascii_uppercase().as_bytes())
        .unwrap_or(reqwest::Method::GET);
    let headers: HashMap<String, String> = serde_json::from_str(headers_json).unwrap_or_default();
    let header_list: Vec<(String, String)> = headers.into_iter().collect();
    let payload = if body.is_empty() {
        None
    } else {
        Some(body.as_bytes().to_vec())
    };
    match super::net::fetch_blocking(
        extension_id,
        parsed_method,
        url,
        &header_list,
        payload,
        Some(Duration::from_secs(30)),
    ) {
        Ok(fetched) => {
            let mut normalized = HashMap::new();
            for (key, value) in fetched.headers {
                normalized.insert(key.to_ascii_lowercase(), value);
            }
            json!({
                "status": fetched.status,
                "url": fetched.url,
                "headers": normalized,
                "body_b64": STANDARD.encode(&fetched.body),
                "error": Value::Null,
            })
            .to_string()
        }
        Err(error) => json!({
            "status": 0,
            "url": url,
            "headers": {},
            "body_b64": "",
            "error": error.to_string(),
        })
        .to_string(),
    }
}

fn native_digest(alg: &str, data_b64: &str) -> String {
    use base64::engine::general_purpose::STANDARD;
    let data = match STANDARD.decode(data_b64.as_bytes()) {
        Ok(bytes) => bytes,
        Err(e) => return json!({ "ok": false, "error": e.to_string() }).to_string(),
    };
    let digest = match alg.to_ascii_uppercase().as_str() {
        "SHA-256" => {
            let mut hasher = Sha256::new();
            hasher.update(&data);
            hasher.finalize().to_vec()
        }
        "SHA-384" => {
            use sha2::Sha384;
            let mut hasher = Sha384::new();
            hasher.update(&data);
            hasher.finalize().to_vec()
        }
        "SHA-512" => {
            use sha2::Sha512;
            let mut hasher = Sha512::new();
            hasher.update(&data);
            hasher.finalize().to_vec()
        }
        other => {
            return json!({ "ok": false, "error": format!("Unsupported digest {}", other) })
                .to_string()
        }
    };
    json!({ "ok": true, "b64": STANDARD.encode(digest) }).to_string()
}

fn native_aes_cbc_decrypt(key_b64: &str, iv_b64: &str, data_b64: &str) -> String {
    use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
    use base64::engine::general_purpose::STANDARD;
    let key = match STANDARD.decode(key_b64.as_bytes()) {
        Ok(bytes) => bytes,
        Err(e) => return json!({ "ok": false, "error": e.to_string() }).to_string(),
    };
    let iv = match STANDARD.decode(iv_b64.as_bytes()) {
        Ok(bytes) => bytes,
        Err(e) => return json!({ "ok": false, "error": e.to_string() }).to_string(),
    };
    let mut data = match STANDARD.decode(data_b64.as_bytes()) {
        Ok(bytes) => bytes,
        Err(e) => return json!({ "ok": false, "error": e.to_string() }).to_string(),
    };
    if iv.len() != 16 || data.is_empty() || data.len() % 16 != 0 {
        return json!({ "ok": false, "error": "Invalid AES-CBC input" }).to_string();
    }
    let decrypted: std::result::Result<Vec<u8>, _> = match key.len() {
        16 => cbc::Decryptor::<aes::Aes128>::new_from_slices(&key, &iv)
            .map_err(|e| e.to_string())
            .and_then(|decryptor| {
                decryptor
                    .decrypt_padded_mut::<Pkcs7>(&mut data)
                    .map(|slice| slice.to_vec())
                    .map_err(|e| e.to_string())
            }),
        32 => cbc::Decryptor::<aes::Aes256>::new_from_slices(&key, &iv)
            .map_err(|e| e.to_string())
            .and_then(|decryptor| {
                decryptor
                    .decrypt_padded_mut::<Pkcs7>(&mut data)
                    .map(|slice| slice.to_vec())
                    .map_err(|e| e.to_string())
            }),
        _ => Err("Unsupported AES key length".to_string()),
    };
    match decrypted {
        Ok(bytes) => json!({ "ok": true, "b64": STANDARD.encode(bytes) }).to_string(),
        Err(error) => json!({ "ok": false, "error": error }).to_string(),
    }
}

const BOOTSTRAP_JS: &str = r##"
function __wz_require(name) {
  throw new Error("require('" + name + "') is not available in the embedded extension runtime");
}
globalThis.__wz_require = __wz_require;
const __wz_console = {
  log: (...args) => __wz_log('log', args.map(String).join(' ')),
  info: (...args) => __wz_log('log', args.map(String).join(' ')),
  warn: (...args) => __wz_log('warn', args.map(String).join(' ')),
  error: (...args) => __wz_log('error', args.map(String).join(' ')),
  debug: (...args) => __wz_log('log', args.map(String).join(' ')),
};
globalThis.console = __wz_console;

const __WZ_B64 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
function atob(input) {
  const cleaned = String(input).replace(/[^A-Za-z0-9+/=]/g, '');
  let out = '';
  for (let i = 0; i < cleaned.length; i += 4) {
    const c0 = __WZ_B64.indexOf(cleaned[i]);
    const c1 = __WZ_B64.indexOf(cleaned[i + 1]);
    const c2 = __WZ_B64.indexOf(cleaned[i + 2]);
    const c3 = __WZ_B64.indexOf(cleaned[i + 3]);
    out += String.fromCharCode((c0 << 2) | (c1 >> 4));
    if (c2 >= 0 && cleaned[i + 2] !== '=') out += String.fromCharCode(((c1 & 15) << 4) | (c2 >> 2));
    if (c3 >= 0 && cleaned[i + 3] !== '=') out += String.fromCharCode(((c2 & 3) << 6) | c3);
  }
  return out;
}
function btoa(input) {
  const str = String(input);
  let out = '';
  for (let i = 0; i < str.length; i += 3) {
    const a = str.charCodeAt(i);
    const b = i + 1 < str.length ? str.charCodeAt(i + 1) : NaN;
    const c = i + 2 < str.length ? str.charCodeAt(i + 2) : NaN;
    out += __WZ_B64[a >> 2];
    out += __WZ_B64[((a & 3) << 4) | (isNaN(b) ? 0 : b >> 4)];
    out += isNaN(b) ? '=' : __WZ_B64[((b & 15) << 2) | (isNaN(c) ? 0 : c >> 6)];
    out += isNaN(c) ? '=' : __WZ_B64[c & 63];
  }
  return out;
}
globalThis.atob = atob;
globalThis.btoa = btoa;

function __wz_b64_to_bytes(b64) {
  const bin = atob(b64 || '');
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i += 1) bytes[i] = bin.charCodeAt(i);
  return bytes;
}
function __wz_bytes_to_b64(bytes) {
  const arr = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  let bin = '';
  for (let i = 0; i < arr.length; i += 1) bin += String.fromCharCode(arr[i]);
  return btoa(bin);
}

class TextEncoder {
  constructor() { this.encoding = 'utf-8'; }
  encode(value) {
    const str = value === undefined ? '' : String(value);
    const out = [];
    for (let i = 0; i < str.length; i += 1) {
      let code = str.charCodeAt(i);
      if (code < 0x80) out.push(code);
      else if (code < 0x800) out.push(0xc0 | (code >> 6), 0x80 | (code & 0x3f));
      else if (code >= 0xd800 && code <= 0xdbff && i + 1 < str.length) {
        const next = str.charCodeAt(++i);
        const cp = 0x10000 + ((code - 0xd800) << 10) + (next - 0xdc00);
        out.push(0xf0 | (cp >> 18), 0x80 | ((cp >> 12) & 0x3f), 0x80 | ((cp >> 6) & 0x3f), 0x80 | (cp & 0x3f));
      } else {
        out.push(0xe0 | (code >> 12), 0x80 | ((code >> 6) & 0x3f), 0x80 | (code & 0x3f));
      }
    }
    return new Uint8Array(out);
  }
}
class TextDecoder {
  constructor() { this.encoding = 'utf-8'; }
  decode(bytes) {
    const arr = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes || []);
    let i = 0;
    let out = '';
    while (i < arr.length) {
      const b = arr[i++];
      if (b < 0x80) out += String.fromCharCode(b);
      else if (b < 0xe0) out += String.fromCharCode(((b & 0x1f) << 6) | (arr[i++] & 0x3f));
      else if (b < 0xf0) out += String.fromCharCode(((b & 0x0f) << 12) | ((arr[i++] & 0x3f) << 6) | (arr[i++] & 0x3f));
      else {
        const cp = ((b & 7) << 18) | ((arr[i++] & 0x3f) << 12) | ((arr[i++] & 0x3f) << 6) | (arr[i++] & 0x3f);
        const u = cp - 0x10000;
        out += String.fromCharCode(0xd800 + (u >> 10), 0xdc00 + (u & 0x3ff));
      }
    }
    return out;
  }
}
globalThis.TextEncoder = TextEncoder;
globalThis.TextDecoder = TextDecoder;

class Headers {
  constructor(init) {
    this.__map = {};
    if (!init) return;
    if (init instanceof Headers) {
      init.forEach((value, key) => { this.__map[String(key).toLowerCase()] = String(value); });
    } else if (Array.isArray(init)) {
      for (const pair of init) this.set(pair[0], pair[1]);
    } else if (typeof init === 'object') {
      for (const key of Object.keys(init)) this.set(key, init[key]);
    }
  }
  set(key, value) { this.__map[String(key).toLowerCase()] = String(value); }
  append(key, value) {
    const k = String(key).toLowerCase();
    this.__map[k] = this.__map[k] ? this.__map[k] + ', ' + String(value) : String(value);
  }
  get(key) {
    const value = this.__map[String(key).toLowerCase()];
    return value === undefined ? null : value;
  }
  has(key) { return this.get(key) !== null; }
  delete(key) { delete this.__map[String(key).toLowerCase()]; }
  forEach(fn) { for (const key of Object.keys(this.__map)) fn(this.__map[key], key, this); }
  entries() { return Object.keys(this.__map).map((key) => [key, this.__map[key]]); }
  toJSON() { return Object.assign({}, this.__map); }
}
globalThis.Headers = Headers;

class URL {
  constructor(input, base) {
    let href = String(input);
    if (base !== undefined && !/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(href)) {
      const baseStr = String(base);
      if (href.startsWith('//')) href = baseStr.slice(0, baseStr.indexOf('://') + 1) + href;
      else if (href.startsWith('/')) {
        const schemeEnd = baseStr.indexOf('://') + 3;
        const pathStart = baseStr.indexOf('/', schemeEnd);
        href = baseStr.slice(0, pathStart < 0 ? baseStr.length : pathStart) + href;
      } else {
        href = baseStr.slice(0, baseStr.lastIndexOf('/') + 1) + href;
      }
    }
    const match = href.match(/^([a-zA-Z][a-zA-Z0-9+.-]*:)\/\/([^/?#]*)([^?#]*)(\?[^#]*)?(#.*)?$/);
    if (!match) throw new TypeError('Invalid URL: ' + href);
    this.protocol = match[1].toLowerCase();
    this.host = match[2];
    this.hostname = this.host.replace(/:\d+$/, '');
    this.pathname = match[3] || '/';
    this.search = match[4] || '';
    this.hash = match[5] || '';
    this.origin = this.protocol + '//' + this.host;
    this.href = this.origin + this.pathname + this.search + this.hash;
    const self = this;
    const params = {
      get(name) {
        const pairs = (self.search || '').replace(/^\?/, '').split('&').filter(Boolean);
        for (const pair of pairs) {
          const [key, value] = pair.split('=');
          if (decodeURIComponent(key) === name) return decodeURIComponent(value || '');
        }
        return null;
      },
      set(name, value) {
        const pairs = (self.search || '').replace(/^\?/, '').split('&').filter(Boolean);
        const kept = pairs.filter((pair) => decodeURIComponent(pair.split('=')[0]) !== name);
        kept.push(encodeURIComponent(name) + '=' + encodeURIComponent(value));
        self.search = '?' + kept.join('&');
        self.href = self.origin + self.pathname + self.search + self.hash;
      },
      toString() { return self.search.replace(/^\?/, ''); },
    };
    this.searchParams = params;
  }
  toString() { return this.href; }
  toJSON() { return this.href; }
}
globalThis.URL = URL;

function fetch(input, init) {
  return new Promise((resolve, reject) => {
    const options = init || {};
    const url = typeof input === 'string' ? input : (input && (input.url || String(input)));
    if (!url) {
      reject(new TypeError('Failed to fetch: invalid URL'));
      return;
    }
    const method = String(options.method || (input && input.method) || 'GET').toUpperCase();
    const rawHeaders = options.headers !== undefined ? options.headers : (input && input.headers);
    const headers = rawHeaders instanceof Headers ? rawHeaders : new Headers(rawHeaders);
    const bodyValue = options.body;
    let body = '';
    if (bodyValue !== undefined && bodyValue !== null) {
      body = typeof bodyValue === 'string' ? bodyValue : String(bodyValue);
    }
    let payload;
    try {
      payload = JSON.parse(__wz_native_fetch(url, method, JSON.stringify(headers.toJSON()), body));
    } catch (err) {
      reject(new TypeError(err && err.message ? err.message : String(err)));
      return;
    }
    if (payload.error) {
      reject(new TypeError(payload.error));
      return;
    }
    const bytes = __wz_b64_to_bytes(payload.body_b64);
    const responseHeaders = new Headers(payload.headers || {});
    const status = typeof payload.status === 'number' ? payload.status : 200;
    const text = () => Promise.resolve(new TextDecoder().decode(bytes));
    const response = {
      ok: status >= 200 && status < 300,
      status,
      statusText: '',
      url: payload.url || url,
      headers: responseHeaders,
      bodyUsed: false,
      text,
      json: () => text().then((value) => JSON.parse(value)),
      arrayBuffer: () => Promise.resolve(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength)),
      bytes: () => Promise.resolve(bytes),
      clone() {
        return {
          ok: this.ok,
          status: this.status,
          statusText: this.statusText,
          url: this.url,
          headers: this.headers,
          text: this.text,
          json: this.json,
          arrayBuffer: this.arrayBuffer,
          bytes: this.bytes,
        };
      },
    };
    resolve(response);
  });
}
globalThis.fetch = fetch;

const __wz_crypto = {
  getRandomValues(array) {
    const bytes = __wz_b64_to_bytes(__wz_random_b64(array.length || array.byteLength || 0));
    for (let i = 0; i < bytes.length; i += 1) array[i] = bytes[i];
    return array;
  },
  randomUUID() {
    const bytes = new Uint8Array(16);
    this.getRandomValues(bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = '';
    for (let i = 0; i < 16; i += 1) hex += (bytes[i] + 0x100).toString(16).slice(1);
    return hex.slice(0, 8) + '-' + hex.slice(8, 12) + '-' + hex.slice(12, 16) + '-' + hex.slice(16, 20) + '-' + hex.slice(20);
  },
  subtle: {
    digest(algName, data) {
      try {
        const bytes = data instanceof Uint8Array ? data : new Uint8Array(data);
        const result = JSON.parse(__wz_digest(algName, __wz_bytes_to_b64(bytes)));
        if (!result.ok) return Promise.reject(new Error(result.error || 'Digest failed'));
        const digest = __wz_b64_to_bytes(result.b64);
        return Promise.resolve(digest.buffer.slice(digest.byteOffset, digest.byteOffset + digest.byteLength));
      } catch (err) {
        return Promise.reject(err);
      }
    },
    importKey(format, keyData, algorithm, extractable, usages) {
      if (format !== 'raw') return Promise.reject(new Error('Unsupported key format'));
      const bytes = keyData instanceof Uint8Array ? keyData : new Uint8Array(keyData);
      return Promise.resolve({ type: 'raw', raw: bytes, algorithm: algorithm || {}, usages: usages || [] });
    },
    decrypt(algorithm, key, data) {
      try {
        if (!algorithm || String(algorithm.name).toUpperCase() !== 'AES-CBC') {
          return Promise.reject(new Error('Unsupported decrypt algorithm'));
        }
        const iv = algorithm.iv instanceof Uint8Array ? algorithm.iv : new Uint8Array(algorithm.iv);
        const encrypted = data instanceof Uint8Array ? data : new Uint8Array(data);
        const keyBytes = key && key.raw ? key.raw : (key || new Uint8Array());
        const result = JSON.parse(__wz_aes_cbc_decrypt(__wz_bytes_to_b64(keyBytes), __wz_bytes_to_b64(iv), __wz_bytes_to_b64(encrypted)));
        if (!result.ok) return Promise.reject(new Error(result.error || 'Decrypt failed'));
        const plain = __wz_b64_to_bytes(result.b64);
        return Promise.resolve(plain.buffer.slice(plain.byteOffset, plain.byteOffset + plain.byteLength));
      } catch (err) {
        return Promise.reject(err);
      }
    },
  },
};
globalThis.crypto = __wz_crypto;

async function __wz_call(method, paramsJson) {
  try {
    const params = JSON.parse(paramsJson);
    const result = await globalThis.__wz_client.call(method, Array.isArray(params) ? params : []);
    return JSON.stringify({ ok: true, result: result === undefined ? null : result });
  } catch (err) {
    return JSON.stringify({ ok: false, error: (err && err.message) ? err.message : String(err) });
  }
}
globalThis.__wz_call = __wz_call;
"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_extension_runs_with_boa() {
        let script = r#"
            module.exports = {
                call(method, params) {
                    return Promise.resolve({ method, params });
                }
            };
        "#;
        let mut contexts = HashMap::new();
        let result = execute_in_worker(
            &mut contexts,
            "test",
            "echo",
            "[1,\"two\"]",
            script,
            5,
        )
        .unwrap();
        assert_eq!(result["method"], "echo");
        assert_eq!(result["params"][0], 1);
        assert_eq!(result["params"][1], "two");
    }
}
