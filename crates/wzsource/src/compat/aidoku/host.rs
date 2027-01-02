use ego_tree::NodeId;
use reqwest::Method;
use scraper::{ElementRef, Html, Selector};
use std::collections::HashMap;
use std::time::Duration;
use wasmi::core::{F32, F64};
use wasmi::{Caller, ResourceLimiter, StoreLimits, StoreLimitsBuilder};

use crate::net;

pub const DEFAULT_USER_AGENT: &str = "Aidoku/1 CFNetwork/3826.500.131 Darwin/24.5.0";

#[derive(Debug, Clone)]
pub struct NetRequest {
    pub method: Method,
    pub url: Option<String>,
    pub headers: HashMap<String, String>,
    pub body: Option<Vec<u8>>,
    pub timeout: Option<Duration>,
    pub response: Option<NetResponse>,
}

impl NetRequest {
    fn new(method: Method) -> Self {
        Self {
            method,
            url: None,
            headers: HashMap::new(),
            body: None,
            timeout: None,
            response: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct NetResponse {
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub data: Vec<u8>,
    pub url: String,
}

#[derive(Debug, Clone)]
pub struct ImageData {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

pub enum StoreItem {
    Encoded(Vec<u8>),
    NodeList(Vec<(i32, NodeId)>),
    Request(Box<NetRequest>),
    Response(NetResponse),
    Image(ImageData),
}

pub struct SendHtml(pub Html);

impl std::ops::Deref for SendHtml {
    type Target = Html;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for SendHtml {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

unsafe impl Send for SendHtml {}

pub struct HostState {
    pub source_id: String,
    pub rid_counter: i32,
    pub store: HashMap<i32, StoreItem>,
    pub optional: HashMap<i32, i32>,
    pub docs: HashMap<i32, SendHtml>,
    pub nodes: HashMap<i32, (i32, NodeId)>,
    pub next_doc: i32,
    pub defaults: HashMap<String, Vec<u8>>,
    pub partial_results: Vec<serde_json::Value>,
    pub limiter: StoreLimits,
    pub stdout: String,
}

impl HostState {
    pub fn new(source_id: String) -> Self {
        Self {
            source_id,
            rid_counter: 1,
            store: HashMap::new(),
            optional: HashMap::new(),
            docs: HashMap::new(),
            nodes: HashMap::new(),
            next_doc: 1,
            defaults: HashMap::new(),
            partial_results: Vec::new(),
            limiter: StoreLimitsBuilder::new()
                .memory_size(64 * 1024 * 1024)
                .instances(4)
                .tables(16)
                .build(),
            stdout: String::new(),
        }
    }

    fn next_rid(&mut self) -> i32 {
        let rid = self.rid_counter;
        self.rid_counter += 1;
        rid
    }

    pub fn store_encoded(&mut self, bytes: Vec<u8>) -> i32 {
        let rid = self.next_rid();
        self.store.insert(rid, StoreItem::Encoded(bytes));
        rid
    }

    pub fn store_string(&mut self, value: &str) -> i32 {
        self.store_encoded(value.as_bytes().to_vec())
    }
}

impl ResourceLimiter for HostState {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> Result<bool, wasmi::errors::MemoryError> {
        self.limiter.memory_growing(current, desired, maximum)
    }

    fn memory_grow_failed(&mut self, error: &wasmi::errors::MemoryError) {
        self.limiter.memory_grow_failed(error)
    }

    fn table_growing(
        &mut self,
        current: u32,
        desired: u32,
        maximum: Option<u32>,
    ) -> Result<bool, wasmi::errors::TableError> {
        self.limiter.table_growing(current, desired, maximum)
    }

    fn table_grow_failed(&mut self, error: &wasmi::errors::TableError) {
        self.limiter.table_grow_failed(error)
    }

    fn instances(&self) -> usize {
        self.limiter.instances()
    }

    fn tables(&self) -> usize {
        self.limiter.tables()
    }

    fn memories(&self) -> usize {
        self.limiter.memories()
    }
}

fn memory(caller: &Caller<'_, HostState>) -> Option<wasmi::Memory> {
    caller.get_export("memory").and_then(|e| e.into_memory())
}

fn read_memory(caller: &Caller<'_, HostState>, ptr: u32, len: u32) -> Vec<u8> {
    let Some(mem) = memory(caller) else {
        return Vec::new();
    };
    let bytes = mem.data(caller);
    let start = ptr as usize;
    let end = start.saturating_add(len as usize);
    if end <= bytes.len() {
        bytes[start..end].to_vec()
    } else {
        Vec::new()
    }
}

fn read_raw_string(caller: &Caller<'_, HostState>, ptr: u32, len: u32) -> String {
    String::from_utf8_lossy(&read_memory(caller, ptr, len)).to_string()
}

fn read_descriptor(caller: &Caller<'_, HostState>, ptr: u32) -> Vec<u8> {
    let header = read_memory(caller, ptr, 8);
    if header.len() < 8 {
        return Vec::new();
    }
    let len = i32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    if len <= 8 {
        return Vec::new();
    }
    read_memory(caller, ptr + 8, (len - 8) as u32)
}

fn read_postcard<T: serde::de::DeserializeOwned>(
    caller: &Caller<'_, HostState>,
    ptr: u32,
) -> Option<T> {
    let bytes = read_descriptor(caller, ptr);
    postcard::from_bytes(&bytes).ok()
}

fn write_memory(caller: &mut Caller<'_, HostState>, ptr: u32, bytes: &[u8]) -> bool {
    let Some(mem) = memory(caller) else {
        return false;
    };
    mem.write(caller, ptr as usize, bytes).is_ok()
}

fn buffer_bytes(caller: &Caller<'_, HostState>, rid: i32) -> Option<Vec<u8>> {
    if rid <= 0 {
        return None;
    }
    if caller.data().store.contains_key(&rid) {
        return match caller.data().store.get(&rid) {
            Some(StoreItem::Encoded(bytes)) => Some(bytes.clone()),
            _ => None,
        };
    }

    // Export arguments are descriptors in Wasm memory. Host-returned strings
    // use RIDs, so accept both representations in the std buffer imports.
    let ptr = rid as u32;
    let header = read_memory(caller, ptr, 8);
    if header.len() < 8 {
        return None;
    }
    let len = i32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    if len < 8 {
        return None;
    }
    let payload_len = (len - 8) as u32;
    let payload_ptr = ptr.checked_add(8)?;
    let payload = read_memory(caller, payload_ptr, payload_len);
    if payload.len() != payload_len as usize {
        return None;
    }
    Some(payload)
}

pub fn register_imports(linker: &mut wasmi::Linker<HostState>) -> Result<(), String> {
    linker
        .func_wrap("env", "abort", |mut caller: Caller<'_, HostState>| {
            caller.data_mut().stdout.push_str("abort called\n");
        })
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "env",
            "print",
            |mut caller: Caller<'_, HostState>, ptr: i32, len: i32| {
                let text = read_raw_string(&caller, ptr as u32, len as u32);
                caller.data_mut().stdout.push_str(&text);
                caller.data_mut().stdout.push('\n');
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "env",
            "sleep",
            |_caller: Caller<'_, HostState>, seconds: i32| {
                std::thread::sleep(Duration::from_secs(seconds.max(0) as u64));
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "env",
            "send_partial_result",
            |mut caller: Caller<'_, HostState>, ptr: i32| {
                if let Some(value) = read_postcard::<serde_json::Value>(&caller, ptr as u32) {
                    caller.data_mut().partial_results.push(value);
                }
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "std",
            "destroy",
            |mut caller: Caller<'_, HostState>, rid: i32| {
                caller.data_mut().store.remove(&rid);
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "std",
            "buffer_len",
            |caller: Caller<'_, HostState>, rid: i32| -> i32 {
                buffer_bytes(&caller, rid)
                    .map(|data| data.len() as i32)
                    .unwrap_or(-1)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "std",
            "read_buffer",
            |mut caller: Caller<'_, HostState>, rid: i32, ptr: i32, size: i32| -> i32 {
                let Some(data) = buffer_bytes(&caller, rid) else {
                    return -1;
                };
                if size < 0 || size as usize > data.len() {
                    return -3;
                }
                let slice = &data[..size as usize];
                if write_memory(&mut caller, ptr as u32, slice) {
                    0
                } else {
                    -3
                }
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap("std", "current_date", |_caller: Caller<'_, HostState>| -> F64 {
            F64::from(chrono::Utc::now().timestamp() as f64)
        })
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap("std", "utc_offset", |_caller: Caller<'_, HostState>| -> i64 {
            chrono::Local::now().offset().local_minus_utc() as i64
        })
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "std",
            "parse_date",
            |caller: Caller<'_, HostState>,
             s_ptr: i32,
             s_len: i32,
             f_ptr: i32,
             f_len: i32,
             _l_ptr: i32,
             _l_len: i32,
             tz_ptr: i32,
             tz_len: i32|
             -> F64 {
                let input = read_raw_string(&caller, s_ptr as u32, s_len as u32);
                let format = read_raw_string(&caller, f_ptr as u32, f_len as u32);
                let tz = if tz_len > 0 {
                    read_raw_string(&caller, tz_ptr as u32, tz_len as u32)
                } else {
                    "UTC".to_string()
                };
                F64::from(parse_swift_date(&input, &format, &tz).unwrap_or(-5.0))
            },
        )
        .map_err(|e| e.to_string())?;

    register_defaults(linker)?;
    register_net(linker)?;
    register_html(linker)?;
    register_js(linker)?;
    register_canvas(linker)?;
    Ok(())
}

fn swift_format_to_chrono(format: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = format.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let mut count = 1;
        while i + count < chars.len() && chars[i + count] == c {
            count += 1;
        }
        match c {
            'y' => out.push_str(if count == 2 { "%y" } else { "%Y" }),
            'M' => out.push_str(match count {
                1 | 2 => "%m",
                3 => "%b",
                _ => "%B",
            }),
            'd' => out.push_str("%d"),
            'H' => out.push_str("%H"),
            'h' => out.push_str("%I"),
            'm' => out.push_str("%M"),
            's' => out.push_str("%S"),
            'a' => out.push_str("%p"),
            'Z' => out.push_str("%z"),
            '\'' => {
                i += 1;
                while i < chars.len() && chars[i] != '\'' {
                    out.push(chars[i]);
                    i += 1;
                }
                i += 1;
                continue;
            }
            _ => out.push(c),
        }
        i += count;
    }
    out
}

fn parse_swift_date(input: &str, format: &str, _tz: &str) -> Option<f64> {
    let chrono_format = swift_format_to_chrono(format);
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(input, &chrono_format) {
        return Some(dt.and_utc().timestamp() as f64);
    }
    if let Ok(date) = chrono::NaiveDate::parse_from_str(input, &chrono_format) {
        return Some(date.and_hms_opt(0, 0, 0)?.and_utc().timestamp() as f64);
    }
    None
}

fn register_defaults(linker: &mut wasmi::Linker<HostState>) -> Result<(), String> {
    linker
        .func_wrap(
            "defaults",
            "get",
            |mut caller: Caller<'_, HostState>, ptr: i32, len: i32| -> i32 {
                let key = read_raw_string(&caller, ptr as u32, len as u32);
                let value = caller.data().defaults.get(&key).cloned();
                match value {
                    Some(bytes) => caller.data_mut().store_encoded(bytes),
                    None => -1,
                }
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "defaults",
            "set",
            |mut caller: Caller<'_, HostState>,
             ptr: i32,
             len: i32,
             kind: i32,
             value_ptr: i32|
             -> i32 {
                let key = read_raw_string(&caller, ptr as u32, len as u32);
                let bytes = match kind {
                    6 => Vec::new(),
                    0..=5 => read_descriptor(&caller, value_ptr as u32),
                    _ => return -1,
                };
                caller.data_mut().defaults.insert(key, bytes);
                0
            },
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn http_method(value: i32) -> Option<Method> {
    match value {
        0 => Some(Method::GET),
        1 => Some(Method::POST),
        2 => Some(Method::PUT),
        3 => Some(Method::HEAD),
        4 => Some(Method::DELETE),
        5 => Some(Method::PATCH),
        6 => Some(Method::OPTIONS),
        7 => Some(Method::CONNECT),
        8 => Some(Method::TRACE),
        _ => None,
    }
}

fn send_request(caller: &mut Caller<'_, HostState>, rid: i32) -> i32 {
    let (source, method, url, headers, body, timeout) = {
        let Some(StoreItem::Request(req)) = caller.data().store.get(&rid) else {
            return -1;
        };
        let Some(url) = req.url.clone() else {
            return -4;
        };
        let mut headers: Vec<(String, String)> = req
            .headers
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if !req.headers.keys().any(|k| k.eq_ignore_ascii_case("user-agent")) {
            headers.push(("user-agent".to_string(), DEFAULT_USER_AGENT.to_string()));
        }
        (
            caller.data().source_id.clone(),
            req.method.clone(),
            url,
            headers,
            req.body.clone(),
            req.timeout,
        )
    };
    let fetched = net::fetch_blocking(&source, method.clone(), &url, &headers, body, timeout);
    match fetched {
        Ok(fetched) => {
            let response = NetResponse {
                status: fetched.status,
                headers: fetched.headers,
                data: fetched.body,
                url: fetched.url,
            };
            if let Some(StoreItem::Request(req)) = caller.data_mut().store.get_mut(&rid) {
                req.response = Some(response.clone());
            }
            let resp_rid = caller.data_mut().store_encoded(response.data.clone());
            caller.data_mut().optional.insert(resp_rid, rid);
            0
        }
        Err(error) => {
            tracing::warn!(
                "Aidoku request failed for source {} (rid {}): {} {}",
                source,
                rid,
                method,
                url
            );
            tracing::debug!("Aidoku request error: {}", error);
            -10
        },
    }
}

fn response_of<'a>(caller: &'a Caller<'_, HostState>, rid: i32) -> Option<&'a NetResponse> {
    match caller.data().store.get(&rid) {
        Some(StoreItem::Request(req)) => req.response.as_ref(),
        Some(StoreItem::Response(resp)) => Some(resp),
        _ => None,
    }
}

fn register_net(linker: &mut wasmi::Linker<HostState>) -> Result<(), String> {
    linker
        .func_wrap(
            "net",
            "init",
            |mut caller: Caller<'_, HostState>, method: i32| -> i32 {
                let Some(method) = http_method(method) else {
                    return -3;
                };
                let rid = caller.data_mut().next_rid();
                caller
                    .data_mut()
                    .store
                    .insert(rid, StoreItem::Request(Box::new(NetRequest::new(method))));
                rid
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "net",
            "set_url",
            |mut caller: Caller<'_, HostState>, rid: i32, ptr: i32, len: i32| -> i32 {
                let url = read_raw_string(&caller, ptr as u32, len as u32);
                if url::Url::parse(&url).is_err() {
                    return -4;
                }
                if let Some(StoreItem::Request(req)) = caller.data_mut().store.get_mut(&rid) {
                    req.url = Some(url);
                    0
                } else {
                    -1
                }
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "net",
            "set_header",
            |mut caller: Caller<'_, HostState>,
             rid: i32,
             k_ptr: i32,
             k_len: i32,
             v_ptr: i32,
             v_len: i32|
             -> i32 {
                let key = read_raw_string(&caller, k_ptr as u32, k_len as u32);
                let value = read_raw_string(&caller, v_ptr as u32, v_len as u32);
                if let Some(StoreItem::Request(req)) = caller.data_mut().store.get_mut(&rid) {
                    req.headers.insert(key, value);
                    0
                } else {
                    -1
                }
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "net",
            "set_body",
            |mut caller: Caller<'_, HostState>, rid: i32, ptr: i32, len: i32| -> i32 {
                let bytes = read_memory(&caller, ptr as u32, len as u32);
                if let Some(StoreItem::Request(req)) = caller.data_mut().store.get_mut(&rid) {
                    req.body = Some(bytes);
                    0
                } else {
                    -1
                }
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "net",
            "set_timeout",
            |mut caller: Caller<'_, HostState>, rid: i32, value: F64| -> i32 {
                if let Some(StoreItem::Request(req)) = caller.data_mut().store.get_mut(&rid) {
                    req.timeout = Some(Duration::from_secs_f64(value.to_float().max(0.1)));
                    0
                } else {
                    -1
                }
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "net",
            "send",
            |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
                send_request(&mut caller, rid)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "net",
            "send_all",
            |mut caller: Caller<'_, HostState>, ptr: i32, len: i32| -> i32 {
                let raw = read_memory(&caller, ptr as u32, (len.max(0) as u32) * 4);
                let mut rids = Vec::new();
                for chunk in raw.chunks_exact(4) {
                    rids.push(i32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
                }
                let mut results = Vec::new();
                let mut failed = false;
                for rid in rids {
                    let result = send_request(&mut caller, rid);
                    if result != 0 {
                        failed = true;
                    }
                    results.push(result);
                }
                let mut out = Vec::new();
                for r in results {
                    out.extend_from_slice(&r.to_le_bytes());
                }
                if !write_memory(&mut caller, ptr as u32, &out) {
                    return -11;
                }
                if failed { -10 } else { 0 }
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "net",
            "data_len",
            |caller: Caller<'_, HostState>, rid: i32| -> i32 {
                response_of(&caller, rid)
                    .map(|r| r.data.len() as i32)
                    .unwrap_or(-8)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "net",
            "read_data",
            |mut caller: Caller<'_, HostState>, rid: i32, ptr: i32, size: i32| -> i32 {
                let data = match response_of(&caller, rid) {
                    Some(r) => r.data.clone(),
                    None => return -8,
                };
                if size < 0 || size as usize > data.len() {
                    return -6;
                }
                if write_memory(&mut caller, ptr as u32, &data[..size as usize]) {
                    0
                } else {
                    -11
                }
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "net",
            "get_image",
            |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
                let data = match response_of(&caller, rid) {
                    Some(r) => r.data.clone(),
                    None => return -8,
                };
                match image::load_from_memory(&data) {
                    Ok(img) => {
                        let width = img.width();
                        let height = img.height();
                        let rid = caller.data_mut().next_rid();
                        caller.data_mut().store.insert(
                            rid,
                            StoreItem::Image(ImageData {
                                data,
                                width,
                                height,
                            }),
                        );
                        rid
                    }
                    Err(_) => -12,
                }
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "net",
            "get_header",
            |mut caller: Caller<'_, HostState>, rid: i32, ptr: i32, len: i32| -> i32 {
                let key = read_raw_string(&caller, ptr as u32, len as u32).to_ascii_lowercase();
                let value = response_of(&caller, rid)
                    .and_then(|r| r.headers.get(&key).cloned());
                match value {
                    Some(v) => caller.data_mut().store_string(&v),
                    None => -8,
                }
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "net",
            "get_status_code",
            |caller: Caller<'_, HostState>, rid: i32| -> i32 {
                response_of(&caller, rid)
                    .map(|r| r.status as i32)
                    .unwrap_or(-8)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "net",
            "get_url",
            |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
                let url = response_of(&caller, rid)
                    .map(|r| r.url.clone())
                    .unwrap_or_default();
                caller.data_mut().store_string(&url)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "net",
            "html",
            |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
                let data = match response_of(&caller, rid) {
                    Some(r) => r.data.clone(),
                    None => return -8,
                };
                let html = String::from_utf8_lossy(&data).to_string();
                create_document(&mut caller, &html)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "net",
            "set_rate_limit",
            |_caller: Caller<'_, HostState>, _permits: i32, _period: i32, _unit: i32| {},
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn create_document(caller: &mut Caller<'_, HostState>, html: &str) -> i32 {
    let doc = Html::parse_document(html);
    let root = doc.root_element().id();
    let dom_id = caller.data().next_doc;
    let node_rid = caller.data_mut().next_rid();
    caller.data_mut().next_doc += 1;
    caller.data_mut().docs.insert(dom_id, SendHtml(doc));
    caller.data_mut().nodes.insert(node_rid, (dom_id, root));
    caller.data_mut().optional.insert(node_rid, dom_id);
    node_rid
}

fn node_rid_for(caller: &mut Caller<'_, HostState>, dom_id: i32, node: NodeId) -> i32 {
    let rid = caller.data_mut().next_rid();
    caller.data_mut().nodes.insert(rid, (dom_id, node));
    rid
}

fn with_element<F>(caller: &Caller<'_, HostState>, rid: i32, f: F) -> Option<String>
where
    F: FnOnce(ElementRef<'_>) -> String,
{
    let (dom_id, node) = *caller.data().nodes.get(&rid)?;
    let doc = caller.data().docs.get(&dom_id)?;
    let element = ElementRef::wrap(doc.tree.get(node)?)?;
    Some(f(element))
}

fn with_node<F>(caller: &Caller<'_, HostState>, rid: i32, f: F) -> Option<String>
where
    F: FnOnce(&scraper::Node) -> String,
{
    let (dom_id, node) = *caller.data().nodes.get(&rid)?;
    let doc = caller.data().docs.get(&dom_id)?;
    let node = doc.tree.get(node)?;
    Some(f(node.value()))
}

fn html_children(
    caller: &mut Caller<'_, HostState>,
    rid: i32,
    elements_only: bool,
) -> i32 {
    let list = {
        let Some((dom_id, node_id)) = caller.data().nodes.get(&rid).copied() else {
            return -1;
        };
        let Some(doc) = caller.data().docs.get(&dom_id) else {
            return -1;
        };
        let Some(tree_node) = doc.tree.get(node_id) else {
            return -1;
        };
        tree_node
            .children()
            .filter(|child| {
                !elements_only || matches!(child.value(), scraper::Node::Element(_))
            })
            .map(|child| (dom_id, child.id()))
            .collect::<Vec<_>>()
    };
    let list_rid = caller.data_mut().next_rid();
    let len = list.len() as i32;
    caller
        .data_mut()
        .store
        .insert(list_rid, StoreItem::NodeList(list));
    caller.data_mut().optional.insert(list_rid, len);
    list_rid
}

fn register_html(linker: &mut wasmi::Linker<HostState>) -> Result<(), String> {
    linker
        .func_wrap(
            "html",
            "parse",
            |mut caller: Caller<'_, HostState>, p: i32, l: i32, _b: i32, _bl: i32| -> i32 {
                let html = read_raw_string(&caller, p as u32, l as u32);
                create_document(&mut caller, &html)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "parse_fragment",
            |mut caller: Caller<'_, HostState>, p: i32, l: i32, _b: i32, _bl: i32| -> i32 {
                let html = read_raw_string(&caller, p as u32, l as u32);
                create_document(&mut caller, &html)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "escape",
            |mut caller: Caller<'_, HostState>, p: i32, l: i32| -> i32 {
                let text = read_raw_string(&caller, p as u32, l as u32);
                let escaped = text
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;");
                caller.data_mut().store_string(&escaped)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "unescape",
            |mut caller: Caller<'_, HostState>, p: i32, l: i32| -> i32 {
                let text = read_raw_string(&caller, p as u32, l as u32);
                let unescaped = text
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&amp;", "&")
                    .replace("&quot;", "\"")
                    .replace("&#39;", "'");
                caller.data_mut().store_string(&unescaped)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "text",
            |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
                let text = with_element(&caller, rid, |el| {
                    el.text().collect::<Vec<_>>().join("")
                })
                .unwrap_or_default();
                caller.data_mut().store_string(text.trim())
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "untrimmed_text",
            |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
                let text = with_element(&caller, rid, |el| {
                    el.text().collect::<Vec<_>>().join("")
                })
                .unwrap_or_default();
                caller.data_mut().store_string(&text)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "own_text",
            |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
                let text = with_element(&caller, rid, |el| el.text().collect()).unwrap_or_default();
                caller.data_mut().store_string(&text)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "attr",
            |mut caller: Caller<'_, HostState>, rid: i32, p: i32, l: i32| -> i32 {
                let key = read_raw_string(&caller, p as u32, l as u32);
                match with_element(&caller, rid, |el| el.attr(&key).unwrap_or_default().to_string())
                {
                    Some(v) => caller.data_mut().store_string(&v),
                    None => -3,
                }
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "has_attr",
            |caller: Caller<'_, HostState>, rid: i32, p: i32, l: i32| -> i32 {
                let key = read_raw_string(&caller, p as u32, l as u32);
                with_element(&caller, rid, |el| {
                    if el.attr(&key).is_some() { "1" } else { "0" }.to_string()
                })
                .map(|v| if v == "1" { 1 } else { 0 })
                .unwrap_or(0)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "has_class",
            |caller: Caller<'_, HostState>, rid: i32, p: i32, l: i32| -> i32 {
                let class = read_raw_string(&caller, p as u32, l as u32);
                with_element(&caller, rid, |el| {
                    if el.value().classes().any(|c| c == class) { "1" } else { "0" }.to_string()
                })
                .map(|v| if v == "1" { 1 } else { 0 })
                .unwrap_or(0)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "id",
            |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
                let value = with_element(&caller, rid, |el| {
                    el.attr("id").unwrap_or_default().to_string()
                })
                .unwrap_or_default();
                caller.data_mut().store_string(&value)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "tag_name",
            |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
                let value = with_element(&caller, rid, |el| el.value().name().to_string())
                    .unwrap_or_default();
                caller.data_mut().store_string(&value)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "class_name",
            |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
                let value = with_element(&caller, rid, |el| {
                    el.attr("class").unwrap_or_default().to_string()
                })
                .unwrap_or_default();
                caller.data_mut().store_string(&value)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "base_uri",
            |mut caller: Caller<'_, HostState>, _rid: i32| -> i32 {
                let value = String::new();
                caller.data_mut().store_string(&value)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "data",
            |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
                let text = with_node(&caller, rid, |node| match node {
                    scraper::Node::Text(t) => t.text.to_string(),
                    scraper::Node::Comment(c) => c.comment.to_string(),
                    _ => String::new(),
                })
                .unwrap_or_default();
                caller.data_mut().store_string(&text)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "outer_html",
            |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
                let text = with_element(&caller, rid, |el| el.html()).unwrap_or_default();
                caller.data_mut().store_string(&text)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "html",
            |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
                let text = with_element(&caller, rid, |el| el.inner_html()).unwrap_or_default();
                caller.data_mut().store_string(&text)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "select",
            |mut caller: Caller<'_, HostState>, rid: i32, p: i32, l: i32| -> i32 {
                let query = read_raw_string(&caller, p as u32, l as u32);
                let Ok(selector) = Selector::parse(&query) else {
                    return -4;
                };
                let (dom_id, node) = match caller.data().nodes.get(&rid).copied() {
                    Some(pair) => pair,
                    None => return -1,
                };
                let selected: Vec<(i32, NodeId)> = {
                    let Some(doc) = caller.data().docs.get(&dom_id) else {
                        return -1;
                    };
                    let Some(root) = doc.tree.get(node) else {
                        return -1;
                    };
                    ElementRef::wrap(root)
                        .map(|el| {
                            el.select(&selector)
                                .map(|child| (dom_id, child.id()))
                                .collect()
                        })
                        .unwrap_or_default()
                };
                let list_rid = caller.data_mut().next_rid();
                let list_len = selected.len() as i32;
                caller
                    .data_mut()
                    .store
                    .insert(list_rid, StoreItem::NodeList(selected));
                caller.data_mut().optional.insert(list_rid, list_len);
                list_rid
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "select_first",
            |mut caller: Caller<'_, HostState>, rid: i32, p: i32, l: i32| -> i32 {
                let query = read_raw_string(&caller, p as u32, l as u32);
                let Ok(selector) = Selector::parse(&query) else {
                    return -4;
                };
                let (dom_id, node) = match caller.data().nodes.get(&rid).copied() {
                    Some(pair) => pair,
                    None => return -1,
                };
                let found: Option<(i32, NodeId)> = {
                    let Some(doc) = caller.data().docs.get(&dom_id) else {
                        return -1;
                    };
                    let Some(root) = doc.tree.get(node) else {
                        return -1;
                    };
                    ElementRef::wrap(root)
                        .and_then(|el| el.select(&selector).next())
                        .map(|child| (dom_id, child.id()))
                };
                match found {
                    Some((dom, node_id)) => node_rid_for(&mut caller, dom, node_id),
                    None => -5,
                }
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "size",
            |caller: Caller<'_, HostState>, rid: i32| -> i32 {
                match caller.data().store.get(&rid) {
                    Some(StoreItem::NodeList(list)) => list.len() as i32,
                    _ => -1,
                }
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "get",
            |mut caller: Caller<'_, HostState>, rid: i32, index: i32| -> i32 {
                let item = match caller.data().store.get(&rid) {
                    Some(StoreItem::NodeList(list)) => list.get(index as usize).copied(),
                    _ => None,
                };
                match item {
                    Some((dom, node)) => node_rid_for(&mut caller, dom, node),
                    None => -1,
                }
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "first",
            |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
                let item = match caller.data().store.get(&rid) {
                    Some(StoreItem::NodeList(list)) => list.first().copied(),
                    _ => None,
                };
                match item {
                    Some((dom, node)) => node_rid_for(&mut caller, dom, node),
                    None => -1,
                }
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "last",
            |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
                let item = match caller.data().store.get(&rid) {
                    Some(StoreItem::NodeList(list)) => list.last().copied(),
                    _ => None,
                };
                match item {
                    Some((dom, node)) => node_rid_for(&mut caller, dom, node),
                    None => -1,
                }
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "parent",
            |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
                let parent = caller.data().nodes.get(&rid).and_then(|(dom, node)| {
                    let doc = caller.data().docs.get(dom)?;
                    let tree_node = doc.tree.get(*node)?;
                    tree_node.parent().map(|p| (*dom, p.id()))
                });
                match parent {
                    Some((dom, node)) => node_rid_for(&mut caller, dom, node),
                    None => -1,
                }
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "children",
            |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
                html_children(&mut caller, rid, true)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "child_nodes",
            |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
                html_children(&mut caller, rid, false)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "kind",
            |caller: Caller<'_, HostState>, rid: i32| -> i32 {
                if matches!(caller.data().store.get(&rid), Some(StoreItem::NodeList(_))) {
                    return 6;
                }
                let Some((dom_id, node_id)) = caller.data().nodes.get(&rid).copied() else {
                    return -1;
                };
                let Some(doc) = caller.data().docs.get(&dom_id) else {
                    return -1;
                };
                let Some(tree_node) = doc.tree.get(node_id) else {
                    return -1;
                };
                match tree_node.value() {
                    scraper::Node::Document => 7,
                    scraper::Node::Fragment => 7,
                    scraper::Node::Element(_) => 5,
                    scraper::Node::Text(_) => 2,
                    scraper::Node::Comment(_) => 4,
                    _ => 1,
                }
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "set_attr",
            |_c: Caller<'_, HostState>, _r: i32, _a: i32, _b: i32, _d: i32, _e: i32| -> i32 { -6 },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "html",
            "remove_attr",
            |_c: Caller<'_, HostState>, _r: i32, _a: i32, _b: i32| -> i32 { -6 },
        )
        .map_err(|e| e.to_string())?;
    for name in [
        "set_text",
        "set_html",
        "prepend",
        "append",
        "add_class",
        "remove_class",
    ] {
        linker
            .func_wrap(
                "html",
                name,
                |_c: Caller<'_, HostState>, _r: i32, _a: i32, _b: i32| -> i32 { -6 },
            )
            .map(|_| ())
            .map_err(|e| e.to_string())?;
    }
    for name in ["siblings", "next", "previous", "remove"] {
        linker
            .func_wrap(
                "html",
                name,
                |_c: Caller<'_, HostState>, _r: i32| -> i32 { -6 },
            )
            .map(|_| ())
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

enum JsCommand {
    Create(std::sync::mpsc::Sender<Option<i32>>),
    Eval {
        rid: i32,
        code: String,
        reply: std::sync::mpsc::Sender<Option<String>>,
    },
    Get {
        rid: i32,
        name: String,
        reply: std::sync::mpsc::Sender<Option<String>>,
    },
}

struct JsContextEntry {
    at: std::time::Instant,
    runtime: crate::js_engine::Runtime,
    context: crate::js_engine::Context,
}

fn js_worker() -> &'static std::sync::mpsc::Sender<JsCommand> {
    static TX: std::sync::OnceLock<std::sync::mpsc::Sender<JsCommand>> = std::sync::OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<JsCommand>();
        std::thread::Builder::new()
            .name("wzsource-js".to_string())
            .spawn(move || {
                use crate::js_engine::{Context as JsContext, Runtime as JsRuntime};
                let mut contexts: HashMap<i32, JsContextEntry> = HashMap::new();
                let mut next_rid = 1i32;
                while let Ok(cmd) = rx.recv() {
                    contexts.retain(|_, entry| entry.at.elapsed() < Duration::from_secs(300));
                    match cmd {
                        JsCommand::Create(reply) => {
                            let result = (|| {
                                let runtime = JsRuntime::new().ok()?;
                                runtime.set_memory_limit(16 * 1024 * 1024);
                                runtime.set_max_stack_size(256 * 1024);
                                let deadline = std::time::Instant::now() + Duration::from_millis(2000);
                                runtime.set_interrupt_handler(Some(Box::new(move || {
                                    std::time::Instant::now() > deadline
                                })));
                                let context = JsContext::full(&runtime).ok()?;
                                let rid = next_rid;
                                next_rid = next_rid.saturating_add(1);
                                contexts.insert(
                                    rid,
                                    JsContextEntry {
                                        at: std::time::Instant::now(),
                                        runtime,
                                        context,
                                    },
                                );
                                Some(rid)
                            })();
                            let _ = reply.send(result);
                        }
                        JsCommand::Eval { rid, code, reply } => {
                            let result = contexts.get_mut(&rid).and_then(|entry| {
                                entry.at = std::time::Instant::now();
                                let deadline =
                                    std::time::Instant::now() + Duration::from_millis(2000);
                                entry.runtime.set_interrupt_handler(Some(Box::new(move || {
                                    std::time::Instant::now() > deadline
                                })));
                                entry
                                    .context
                                    .with(|ctx| ctx.eval::<String, _>(code.as_bytes()).ok())
                            });
                            let _ = reply.send(result);
                        }
                        JsCommand::Get { rid, name, reply } => {
                            let result = contexts.get_mut(&rid).and_then(|entry| {
                                entry.at = std::time::Instant::now();
                                let code = format!(
                                    "JSON.stringify(typeof {} !== 'undefined' ? {} : null)",
                                    name, name
                                );
                                entry
                                    .context
                                    .with(|ctx| ctx.eval::<String, _>(code.as_bytes()).ok())
                            });
                            let _ = reply.send(result);
                        }
                    }
                }
            })
            .ok();
        tx
    })
}

fn js_create() -> Option<i32> {
    let (reply, rx) = std::sync::mpsc::channel();
    js_worker().send(JsCommand::Create(reply)).ok()?;
    rx.recv().ok().flatten()
}

fn js_eval(rid: i32, code: String) -> Option<String> {
    let (reply, rx) = std::sync::mpsc::channel();
    js_worker()
        .send(JsCommand::Eval { rid, code, reply })
        .ok()?;
    rx.recv().ok().flatten()
}

fn js_get(rid: i32, name: String) -> Option<String> {
    let (reply, rx) = std::sync::mpsc::channel();
    js_worker()
        .send(JsCommand::Get { rid, name, reply })
        .ok()?;
    rx.recv().ok().flatten()
}

fn register_js(linker: &mut wasmi::Linker<HostState>) -> Result<(), String> {
    linker
        .func_wrap(
            "js",
            "context_create",
            |_caller: Caller<'_, HostState>| -> i32 {
                match js_create() {
                    Some(rid) => rid,
                    None => -1,
                }
            },
        )
        .map_err(|e| e.to_string())?;
    for name in ["context_eval", "context_eval_async"] {
        linker
            .func_wrap(
                "js",
                name,
                |mut caller: Caller<'_, HostState>, rid: i32, ptr: i32, len: i32| -> i32 {
                    let code = read_raw_string(&caller, ptr as u32, len as u32);
                    match js_eval(rid, code) {
                        Some(text) => caller.data_mut().store_string(&text),
                        None => -1,
                    }
                },
            )
            .map(|_| ())
            .map_err(|e| e.to_string())?;
    }
    linker
        .func_wrap(
            "js",
            "context_get",
            |mut caller: Caller<'_, HostState>, rid: i32, ptr: i32, len: i32| -> i32 {
                let name = read_raw_string(&caller, ptr as u32, len as u32);
                match js_get(rid, name) {
                    Some(text) => caller.data_mut().store_string(&text),
                    None => -1,
                }
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap("js", "webview_create", |_c: Caller<'_, HostState>| -> i32 { -1 })
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "js",
            "webview_set_rule_list",
            |_c: Caller<'_, HostState>, _r: i32, _p: i32, _l: i32| -> i32 { -1 },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "js",
            "webview_load",
            |_c: Caller<'_, HostState>, _r: i32, _q: i32| -> i32 { -1 },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "js",
            "webview_load_html",
            |_c: Caller<'_, HostState>, _r: i32, _p: i32, _l: i32, _u: i32, _ul: i32| -> i32 { -1 },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "js",
            "webview_wait_for_load",
            |_c: Caller<'_, HostState>, _r: i32| -> i32 { -1 },
        )
        .map_err(|e| e.to_string())?;
    for name in ["webview_eval", "webview_eval_async"] {
        linker
            .func_wrap(
                "js",
                name,
                |_c: Caller<'_, HostState>, _r: i32, _p: i32, _l: i32| -> i32 { -1 },
            )
            .map(|_| ())
            .map_err(|e| e.to_string())?;
    }
    linker
        .func_wrap(
            "js",
            "webview_add_user_script",
            |_c: Caller<'_, HostState>, _r: i32, _p: i32, _l: i32, _a: i32, _b: i32| -> i32 { -1 },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "js",
            "webview_get_cookies",
            |_c: Caller<'_, HostState>, _r: i32| -> i32 { -1 },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "js",
            "webview_delete_cookie",
            |_c: Caller<'_, HostState>,
             _r: i32,
             _a: i32,
             _b: i32,
             _c2: i32,
             _d: i32,
             _e: i32,
             _f: i32|
             -> i32 { -1 },
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn register_canvas(linker: &mut wasmi::Linker<HostState>) -> Result<(), String> {
    linker
        .func_wrap(
            "canvas",
            "new_image",
            |mut caller: Caller<'_, HostState>, ptr: i32, len: i32| -> i32 {
                let data = read_memory(&caller, ptr as u32, len as u32);
                match image::load_from_memory(&data) {
                    Ok(img) => {
                        let rid = caller.data_mut().next_rid();
                        let image = ImageData {
                            width: img.width(),
                            height: img.height(),
                            data,
                        };
                        caller.data_mut().store.insert(rid, StoreItem::Image(image));
                        rid
                    }
                    Err(_) => -3,
                }
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "canvas",
            "get_image_width",
            |caller: Caller<'_, HostState>, rid: i32| -> F32 {
                F32::from(match caller.data().store.get(&rid) {
                    Some(StoreItem::Image(img)) => img.width as f32,
                    _ => 0.0,
                })
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "canvas",
            "get_image_height",
            |caller: Caller<'_, HostState>, rid: i32| -> F32 {
                F32::from(match caller.data().store.get(&rid) {
                    Some(StoreItem::Image(img)) => img.height as f32,
                    _ => 0.0,
                })
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "canvas",
            "get_image_data",
            |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
                let data = match caller.data().store.get(&rid) {
                    Some(StoreItem::Image(img)) => img.data.clone(),
                    _ => return -3,
                };
                caller.data_mut().store_encoded(data)
            },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "canvas",
            "new_context",
            |_c: Caller<'_, HostState>, _w: F32, _h: F32| -> i32 { -1 },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "canvas",
            "set_transform",
            |_c: Caller<'_, HostState>, _r: i32, _a: F32, _b: F32, _c2: F32, _d: F32, _e: F32| -> i32 { -1 },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "canvas",
            "copy_image",
            |_c: Caller<'_, HostState>,
             _r: i32,
             _i: i32,
             _a: F32,
             _b: F32,
             _c2: F32,
             _d: F32,
             _e: F32,
             _f: F32,
             _g: F32,
             _h: F32|
             -> i32 { -1 },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "canvas",
            "draw_image",
            |_c: Caller<'_, HostState>, _r: i32, _i: i32, _a: F32, _b: F32, _c2: F32, _d: F32| -> i32 { -1 },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "canvas",
            "fill",
            |_c: Caller<'_, HostState>, _r: i32, _p: i32, _a: F32, _b: F32, _c2: F32, _d: F32| -> i32 { -1 },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "canvas",
            "stroke",
            |_c: Caller<'_, HostState>, _r: i32, _p: i32, _s: i32| -> i32 { -1 },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "canvas",
            "draw_text",
            |_c: Caller<'_, HostState>,
             _r: i32,
             _p: i32,
             _l: i32,
             _s: F32,
             _x: F32,
             _y: F32,
             _f: i32,
             _a: F32,
             _b: F32,
             _c2: F32,
             _d: F32|
             -> i32 { -1 },
        )
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap(
            "canvas",
            "get_image",
            |_c: Caller<'_, HostState>, _r: i32| -> i32 { -1 },
        )
        .map_err(|e| e.to_string())?;
    for name in ["new_font", "load_font"] {
        linker
            .func_wrap(
                "canvas",
                name,
                |_c: Caller<'_, HostState>, _p: i32, _l: i32| -> i32 { -1 },
            )
            .map(|_| ())
            .map_err(|e| e.to_string())?;
    }
    linker
        .func_wrap(
            "canvas",
            "system_font",
            |_c: Caller<'_, HostState>, _w: i32| -> i32 { -1 },
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}