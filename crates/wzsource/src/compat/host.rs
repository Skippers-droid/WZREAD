use crate::compat::value::{Object, Value};
use anyhow::{bail, Context, Result};
use once_cell::sync::OnceCell;
use reqwest::blocking::Client;
use reqwest::header::{HeaderName, HeaderValue};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Read;
use std::net::{IpAddr, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

thread_local! {
    static CONTINUATION_RESULT: RefCell<Option<Value>> = const { RefCell::new(None) };
}

pub fn set_continuation_result(value: Value) {
    CONTINUATION_RESULT.with(|slot| *slot.borrow_mut() = Some(value));
}

pub fn take_continuation_result() -> Option<Value> {
    CONTINUATION_RESULT.with(|slot| slot.borrow_mut().take())
}

pub fn clear_continuation_result() {
    CONTINUATION_RESULT.with(|slot| *slot.borrow_mut() = None);
}

#[derive(Clone, Debug)]
pub struct HostCall {
    pub class_name: String,
    pub name: String,
    pub descriptor: String,
    pub receiver: Option<Value>,
    pub args: Vec<Value>,
}

impl HostCall {
    pub fn normalized_class(&self) -> String {
        dot_class(&self.class_name)
    }
}

pub trait Host: Send + Sync {
    fn invoke(&self, call: HostCall) -> Result<Value>;
}

#[derive(Clone, Debug)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub body: Option<Vec<u8>>,
    pub timeout: Option<Duration>,
}

impl HttpRequest {
    pub fn new(method: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            method: method.into(),
            url: url.into(),
            headers: BTreeMap::new(),
            body: None,
            timeout: None,
        }
    }

    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.insert(name.into(), value.into());
        self
    }

    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = Some(body.into());
        self
    }
}

#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
    pub url: String,
}

pub trait HttpTransport: Send + Sync {
    fn execute(&self, request: HttpRequest) -> Result<HttpResponse>;
}

pub struct ReqwestHost {
    client: OnceCell<Client>,
    max_response_bytes: usize,
    allow_private: bool,
    transport: Option<Arc<dyn HttpTransport>>,
}

impl ReqwestHost {
    pub fn new() -> Self {
        Self {
            client: OnceCell::new(),
            max_response_bytes: 8 * 1024 * 1024,
            allow_private: false,
            transport: None,
        }
    }

    pub fn with_client(client: Client) -> Self {
        let host = Self::new();
        let _ = host.client.set(client);
        host
    }

    fn client(&self) -> &Client {
        self.client.get_or_init(|| {
            Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(30))
                .redirect(reqwest::redirect::Policy::limited(5))
                .user_agent("WZRead-compat/0.1")
                .build()
                .unwrap_or_else(|_| Client::new())
        })
    }

    pub fn with_response_limit(mut self, limit: usize) -> Self {
        self.max_response_bytes = limit;
        self
    }

    pub fn with_private_network(mut self, allowed: bool) -> Self {
        self.allow_private = allowed;
        self
    }

    pub fn with_transport<T>(mut self, transport: T) -> Self
    where
        T: HttpTransport + 'static,
    {
        self.transport = Some(Arc::new(transport));
        self
    }

    pub fn execute(&self, request: HttpRequest) -> Result<HttpResponse> {
        if let Some(transport) = &self.transport {
            return transport.execute(request);
        }
        execute_http(
            self.client(),
            request,
            self.max_response_bytes,
            self.allow_private,
        )
    }
}

impl Default for ReqwestHost {
    fn default() -> Self {
        Self::new()
    }
}

impl Host for ReqwestHost {
    fn invoke(&self, call: HostCall) -> Result<Value> {
        let class = call.normalized_class();
        match class.as_str() {
            "java.lang.String" => invoke_string(&call),
            "java.lang.StringBuilder" => invoke_string_builder(&call),
            "java.lang.Integer" | "java.lang.Long" | "java.lang.Short" | "java.lang.Byte" => {
                invoke_integer(&call)
            }
            "java.lang.Boolean" => invoke_boolean(&call),
            "java.lang.Double" | "java.lang.Float" => invoke_float(&call),
            "java.lang.Math" | "java.lang.StrictMath" => invoke_math(&call),
            "java.lang.Object" => invoke_object(&call),
            "java.lang.Class" => invoke_class(&call),
            "java.lang.reflect.Field" => invoke_reflect_field(&call),
            "java.lang.reflect.Method" => invoke_reflect_method(&call),
            "kotlin.coroutines.Continuation" => invoke_continuation(&call),
            "java.util.ArrayList"
            | "java.util.List"
            | "java.util.Collection"
            | "java.util.Arrays"
            | "java.util.Collections" => invoke_list(&call),
            "java.util.HashMap" | "java.util.Map" | "java.util.LinkedHashMap" => invoke_map(&call),
            "java.net.URL" | "java.net.URLConnection" => {
                invoke_url(&call, &|request| self.execute(request))
            }
            "java.io.ByteArrayInputStream" | "java.io.InputStream" => invoke_input_stream(&call),
            "okhttp3.RequestBody" | "okhttp3.MediaType" => invoke_okhttp_body(&call),
            "okhttp3.Request$Builder" | "okhttp3.Request" | "okhttp3.HttpUrl" => {
                invoke_okhttp_request(&call)
            }
            "okhttp3.OkHttpClient" | "okhttp3.Call" => {
                invoke_okhttp_call(&call, &|request| self.execute(request))
            }
            "okhttp3.Response" | "okhttp3.ResponseBody" => invoke_okhttp_response(&call),
            "okio.Okio" | "okio.BufferedSource" | "okio.Source" => invoke_okio(&call),
            "wzread.host.Http" => invoke_direct_http(&call, &|request| self.execute(request)),
            "eu.kanade.tachiyomi.source.online.HttpSource"
            | "eu.kanade.tachiyomi.source.Source"
            | "eu.kanade.tachiyomi.source.SimpleSource"
            | "eu.kanade.tachiyomi.source.ParsableSource"
            | "eu.kanade.tachiyomi.source.config.SourcePreference"
            | "eu.kanade.tachiyomi.source.model.Series"
            | "eu.kanade.tachiyomi.source.model.Chapter"
            | "eu.kanade.tachiyomi.source.model.Page"
            | "eu.kanade.tachiyomi.source.model.Filter"
            | "eu.kanade.tachiyomi.source.model.FilterList"
            | "eu.kanade.mihon.source.online.HttpSource"
            | "eu.kanade.mihon.source.Source"
            | "eu.kanade.mihon.source.SimpleSource"
            | "eu.kanade.mihon.source.ParsableSource" => invoke_tachiyomi(&call),
            _ => bail!("unsupported host method {}.{}", class, call.name),
        }
    }
}

pub fn execute_http(
    client: &Client,
    request: HttpRequest,
    max_response_bytes: usize,
    allow_private: bool,
) -> Result<HttpResponse> {
    validate_url(&request.url, allow_private)?;
    let method = reqwest::Method::from_bytes(request.method.as_bytes())
        .with_context(|| format!("invalid HTTP method {}", request.method))?;
    let mut builder = client.request(method, &request.url);
    for (name, value) in &request.headers {
        let header_name = HeaderName::from_bytes(name.as_bytes())
            .with_context(|| format!("invalid HTTP header name {}", name))?;
        let header_value = HeaderValue::from_str(value)
            .with_context(|| format!("invalid HTTP header value for {}", name))?;
        builder = builder.header(header_name, header_value);
    }
    if let Some(body) = request.body {
        builder = builder.body(body);
    }
    if let Some(timeout) = request.timeout {
        builder = builder.timeout(timeout);
    }
    let response = builder.send().context("HTTP request failed")?;
    let status = response.status().as_u16();
    let final_url = response.url().to_string();
    validate_url(&final_url, allow_private)?;
    let mut headers = BTreeMap::new();
    for (name, value) in response.headers() {
        if let Ok(value) = value.to_str() {
            headers.insert(name.as_str().to_ascii_lowercase(), value.to_string());
        }
    }
    let mut body = Vec::new();
    response
        .take(max_response_bytes as u64 + 1)
        .read_to_end(&mut body)
        .context("failed to read HTTP response body")?;
    if body.len() > max_response_bytes {
        bail!(
            "HTTP response exceeds the {} byte limit",
            max_response_bytes
        );
    }
    Ok(HttpResponse {
        status,
        headers,
        body,
        url: final_url,
    })
}

pub fn validate_url(raw: &str, allow_private: bool) -> Result<reqwest::Url> {
    let url = reqwest::Url::parse(raw).context("invalid URL")?;
    if url.scheme() != "http" && url.scheme() != "https" {
        bail!("unsupported URL scheme {}", url.scheme());
    }
    if !url.username().is_empty() || url.password().is_some() {
        bail!("URLs containing credentials are not allowed");
    }
    let host = url
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("URL has no host"))?;
    if !allow_private {
        let port = url.port_or_known_default().unwrap_or(80);
        let addresses = (host, port)
            .to_socket_addrs()
            .with_context(|| format!("could not resolve host {}", host))?;
        let mut found = false;
        for address in addresses {
            found = true;
            if is_private_ip(address.ip()) {
                bail!("URL host resolves to a private or loopback address");
            }
        }
        if !found {
            bail!("URL host did not resolve");
        }
    }
    Ok(url)
}

fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(value) => {
            value.is_loopback()
                || value.is_private()
                || value.is_link_local()
                || value.is_unspecified()
                || value.is_broadcast()
                || value.is_multicast()
                || value.octets()[0] == 0
        }
        IpAddr::V6(value) => {
            value.is_loopback()
                || value.is_unspecified()
                || value.is_multicast()
                || (value.segments()[0] & 0xfe00) == 0xfc00
                || (value.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

fn dot_class(raw: &str) -> String {
    let value = raw
        .strip_prefix('L')
        .and_then(|v| v.strip_suffix(';'))
        .unwrap_or(raw);
    value.replace('/', ".")
}

fn descriptor_class(raw: &str) -> String {
    if raw.starts_with('L') && raw.ends_with(';') {
        raw.to_string()
    } else {
        format!("L{};", raw.replace('.', "/"))
    }
}

fn object(class_name: &str, fields: impl IntoIterator<Item = (String, Value)>) -> Value {
    let mut object = Object::new(descriptor_class(class_name));
    object.fields.extend(fields);
    Value::Object(object)
}

fn receiver_object(call: &HostCall) -> Result<Object> {
    match call.receiver.clone().unwrap_or(Value::Null) {
        Value::Object(object) => Ok(object),
        Value::Null => Ok(Object::new(descriptor_class(&call.class_name))),
        _ => bail!("host method {} expects an object receiver", call.name),
    }
}

fn string_value(value: &Value) -> Result<String> {
    match value {
        Value::String(value) => Ok(value.clone()),
        Value::Null => Ok("null".to_string()),
        _ => Ok(value.display_string()),
    }
}

fn int_value(value: &Value) -> Result<i32> {
    value
        .as_i32()
        .ok_or_else(|| anyhow::anyhow!("expected an integer argument"))
}

fn bool_value(value: bool) -> Value {
    Value::Int(i32::from(value))
}

fn field_string(object: &Object, name: &str) -> Option<String> {
    object
        .fields
        .get(name)
        .map(string_value)
        .transpose()
        .ok()
        .flatten()
}

fn field_bytes(object: &Object, name: &str) -> Option<Vec<u8>> {
    match object.fields.get(name) {
        Some(Value::Bytes(value)) => Some(value.clone()),
        Some(Value::String(value)) => Some(value.as_bytes().to_vec()),
        _ => None,
    }
}

fn field_map(object: &Object, name: &str) -> BTreeMap<String, Value> {
    match object.fields.get(name) {
        Some(Value::Map(value)) => value.clone(),
        _ => BTreeMap::new(),
    }
}

fn invoke_string(call: &HostCall) -> Result<Value> {
    let args = &call.args;
    let receiver = call.receiver.clone().unwrap_or(Value::Null);
    match call.name.as_str() {
        "valueOf" => Ok(Value::String(
            args.first()
                .map(string_value)
                .transpose()?
                .unwrap_or_else(|| "null".to_string()),
        )),
        "isEmpty" => Ok(bool_value(receiver.as_str().unwrap_or_default().is_empty())),
        "length" => Ok(Value::Int(
            receiver.as_str().unwrap_or_default().encode_utf16().count() as i32,
        )),
        "charAt" => {
            let index = int_value(
                args.first()
                    .ok_or_else(|| anyhow::anyhow!("charAt needs an index"))?,
            )? as usize;
            let value = receiver
                .as_str()
                .and_then(|value| value.encode_utf16().nth(index))
                .ok_or_else(|| anyhow::anyhow!("string index out of bounds"))?;
            Ok(Value::Int(i32::from(value)))
        }
        "substring" => {
            let start = int_value(
                args.first()
                    .ok_or_else(|| anyhow::anyhow!("substring needs a start"))?,
            )? as usize;
            let end = args
                .get(1)
                .map(int_value)
                .transpose()?
                .map(|value| value as usize)
                .unwrap_or_else(|| receiver.as_str().unwrap_or_default().encode_utf16().count());
            let value = utf16_slice(receiver.as_str().unwrap_or_default(), start, end)?;
            Ok(Value::String(value))
        }
        "equals" => Ok(bool_value(
            args.first()
                .map(|value| value.as_str() == receiver.as_str())
                .unwrap_or(false),
        )),
        "equalsIgnoreCase" => Ok(bool_value(
            args.first()
                .and_then(Value::as_str)
                .map(|value| value.eq_ignore_ascii_case(receiver.as_str().unwrap_or_default()))
                .unwrap_or(false),
        )),
        "toString" => Ok(Value::String(receiver.display_string())),
        "concat" => Ok(Value::String(format!(
            "{}{}",
            receiver.as_str().unwrap_or_default(),
            args.first()
                .map(string_value)
                .transpose()?
                .unwrap_or_default()
        ))),
        "trim" => Ok(Value::String(
            receiver.as_str().unwrap_or_default().trim().to_string(),
        )),
        "toLowerCase" => Ok(Value::String(
            receiver.as_str().unwrap_or_default().to_lowercase(),
        )),
        "toUpperCase" => Ok(Value::String(
            receiver.as_str().unwrap_or_default().to_uppercase(),
        )),
        "startsWith" => Ok(bool_value(
            args.first()
                .and_then(Value::as_str)
                .map(|value| receiver.as_str().unwrap_or_default().starts_with(value))
                .unwrap_or(false),
        )),
        "endsWith" => Ok(bool_value(
            args.first()
                .and_then(Value::as_str)
                .map(|value| receiver.as_str().unwrap_or_default().ends_with(value))
                .unwrap_or(false),
        )),
        "contains" => Ok(bool_value(
            args.first()
                .and_then(Value::as_str)
                .map(|value| receiver.as_str().unwrap_or_default().contains(value))
                .unwrap_or(false),
        )),
        "replace" => {
            let from = args
                .first()
                .map(string_value)
                .transpose()?
                .unwrap_or_default();
            let to = args
                .get(1)
                .map(string_value)
                .transpose()?
                .unwrap_or_default();
            Ok(Value::String(
                receiver.as_str().unwrap_or_default().replace(&from, &to),
            ))
        }
        "split" => {
            let separator = args.first().and_then(Value::as_str).unwrap_or(",");
            Ok(Value::List(
                receiver
                    .as_str()
                    .unwrap_or_default()
                    .split(separator)
                    .map(|value| Value::String(value.to_string()))
                    .collect(),
            ))
        }
        "getBytes" => Ok(Value::Bytes(
            receiver.as_str().unwrap_or_default().as_bytes().to_vec(),
        )),
        "format" => {
            let pattern = args
                .first()
                .map(string_value)
                .transpose()?
                .unwrap_or_default();
            let mut output = pattern.clone();
            for arg in args.iter().skip(1) {
                if let Some(index) = output.find("%s").or_else(|| output.find("%d")) {
                    output.replace_range(index..index + 2, &arg.display_string());
                }
            }
            Ok(Value::String(output))
        }
        _ => bail!("unsupported java.lang.String method {}", call.name),
    }
}

fn utf16_slice(value: &str, start: usize, end: usize) -> Result<String> {
    let units = value.encode_utf16().collect::<Vec<_>>();
    if start > end || end > units.len() {
        bail!("string substring index out of bounds");
    }
    Ok(String::from_utf16_lossy(&units[start..end]))
}

fn invoke_string_builder(call: &HostCall) -> Result<Value> {
    let mut receiver = receiver_object(call)?;
    let current = field_string(&receiver, "value").unwrap_or_default();
    match call.name.as_str() {
        "<init>" => {
            let value = call
                .args
                .first()
                .map(string_value)
                .transpose()?
                .unwrap_or_default();
            receiver
                .fields
                .insert("value".to_string(), Value::String(value));
        }
        "append" => {
            let value = call
                .args
                .first()
                .map(string_value)
                .transpose()?
                .unwrap_or_default();
            receiver
                .fields
                .insert("value".to_string(), Value::String(current + &value));
            return Ok(Value::Object(receiver));
        }
        "toString" => return Ok(Value::String(current)),
        "length" => return Ok(Value::Int(current.encode_utf16().count() as i32)),
        "charAt" => {
            let index = int_value(
                call.args
                    .first()
                    .ok_or_else(|| anyhow::anyhow!("charAt needs an index"))?,
            )? as usize;
            let value = current
                .encode_utf16()
                .nth(index)
                .ok_or_else(|| anyhow::anyhow!("string index out of bounds"))?;
            return Ok(Value::Int(i32::from(value)));
        }
        "substring" => {
            let start = int_value(
                call.args
                    .first()
                    .ok_or_else(|| anyhow::anyhow!("substring needs a start"))?,
            )? as usize;
            let end = call
                .args
                .get(1)
                .map(int_value)
                .transpose()?
                .map(|value| value as usize)
                .unwrap_or_else(|| current.encode_utf16().count());
            return Ok(Value::String(utf16_slice(&current, start, end)?));
        }
        "insert" => {
            let index = int_value(
                call.args
                    .first()
                    .ok_or_else(|| anyhow::anyhow!("insert needs an index"))?,
            )? as usize;
            let value = call
                .args
                .get(1)
                .map(string_value)
                .transpose()?
                .unwrap_or_default();
            let mut chars = current.chars().collect::<Vec<_>>();
            if index > chars.len() {
                bail!("string index out of bounds");
            }
            chars.splice(index..index, value.chars());
            receiver.fields.insert(
                "value".to_string(),
                Value::String(chars.into_iter().collect()),
            );
            return Ok(Value::Object(receiver));
        }
        _ => bail!("unsupported java.lang.StringBuilder method {}", call.name),
    }
    Ok(Value::Object(receiver))
}

fn invoke_integer(call: &HostCall) -> Result<Value> {
    let args = &call.args;
    match call.name.as_str() {
        "parseInt" | "valueOf" => {
            if call.name == "valueOf" {
                if let Some(value) = args.first().and_then(Value::as_i64) {
                    return Ok(Value::Int(value as i32));
                }
            }
            let value = args
                .first()
                .map(string_value)
                .transpose()?
                .unwrap_or_default();
            let parsed = value.parse::<i32>().context("invalid integer")?;
            Ok(Value::Int(parsed))
        }
        "toString" => {
            if let Some(receiver) = call.receiver.clone() {
                return Ok(Value::String(receiver.display_string()));
            }
            let value = int_value(
                args.first()
                    .ok_or_else(|| anyhow::anyhow!("toString needs a value"))?,
            )?;
            Ok(Value::String(value.to_string()))
        }
        "intValue" | "longValue" | "shortValue" | "byteValue" => Ok(call
            .receiver
            .clone()
            .or_else(|| args.first().cloned())
            .and_then(|value| value.as_i64())
            .map(|value| Value::Int(value as i32))
            .unwrap_or(Value::Int(0))),
        "compare" => {
            let left = int_value(
                args.first()
                    .ok_or_else(|| anyhow::anyhow!("compare needs two values"))?,
            )?;
            let right = int_value(
                args.get(1)
                    .ok_or_else(|| anyhow::anyhow!("compare needs two values"))?,
            )?;
            Ok(Value::Int(left.cmp(&right) as i32))
        }
        _ => bail!("unsupported integer method {}", call.name),
    }
}

fn invoke_boolean(call: &HostCall) -> Result<Value> {
    match call.name.as_str() {
        "parseBoolean" => Ok(bool_value(
            call.args
                .first()
                .map(string_value)
                .transpose()?
                .unwrap_or_default()
                .eq_ignore_ascii_case("true"),
        )),
        "valueOf" => Ok(bool_value(
            call.args.first().map(Value::truthy).unwrap_or(false),
        )),
        "toString" => Ok(Value::String(
            call.receiver
                .clone()
                .unwrap_or(Value::Int(0))
                .truthy()
                .to_string(),
        )),
        "booleanValue" => Ok(bool_value(
            call.receiver.clone().unwrap_or(Value::Int(0)).truthy(),
        )),
        _ => bail!("unsupported java.lang.Boolean method {}", call.name),
    }
}

fn invoke_float(call: &HostCall) -> Result<Value> {
    let value = call
        .args
        .first()
        .or(call.receiver.as_ref())
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    match call.name.as_str() {
        "parseDouble" | "parseFloat" | "valueOf" => Ok(Value::Double(
            call.args
                .first()
                .map(string_value)
                .transpose()?
                .unwrap_or_default()
                .parse()
                .context("invalid float")?,
        )),
        "toString" => Ok(Value::String(value.to_string())),
        "doubleValue" | "floatValue" => Ok(Value::Double(value)),
        "isNaN" => Ok(bool_value(value.is_nan())),
        "isInfinite" => Ok(bool_value(value.is_infinite())),
        _ => bail!("unsupported floating point method {}", call.name),
    }
}

fn invoke_math(call: &HostCall) -> Result<Value> {
    let args = &call.args;
    let number = |index: usize| -> Result<f64> {
        args.get(index)
            .and_then(Value::as_f64)
            .ok_or_else(|| anyhow::anyhow!("Math argument {} must be numeric", index))
    };
    match call.name.as_str() {
        "min" => Ok(Value::Double(number(0)?.min(number(1)?))),
        "max" => Ok(Value::Double(number(0)?.max(number(1)?))),
        "abs" => Ok(Value::Double(number(0)?.abs())),
        "sqrt" => Ok(Value::Double(number(0)?.sqrt())),
        "floor" => Ok(Value::Double(number(0)?.floor())),
        "ceil" => Ok(Value::Double(number(0)?.ceil())),
        "round" => Ok(Value::Long(number(0)?.round() as i64)),
        _ => bail!("unsupported Math method {}", call.name),
    }
}

fn invoke_object(call: &HostCall) -> Result<Value> {
    match call.name.as_str() {
        "<init>" => Ok(call.receiver.clone().unwrap_or(Value::Null)),
        "toString" => Ok(Value::String(
            call.receiver
                .clone()
                .unwrap_or(Value::Null)
                .display_string(),
        )),
        "getClass" => Ok(Value::Class(
            call.receiver
                .as_ref()
                .and_then(Value::as_object)
                .map(|object| object.class_name.clone())
                .unwrap_or_else(|| "Ljava/lang/Object;".to_string()),
        )),
        "hashCode" => Ok(Value::Int(0)),
        _ => bail!("unsupported java.lang.Object method {}", call.name),
    }
}

fn invoke_class(call: &HostCall) -> Result<Value> {
    let class = call
        .receiver
        .as_ref()
        .and_then(|value| match value {
            Value::Class(value) => Some(value.clone()),
            Value::Object(object) => Some(object.class_name.clone()),
            _ => None,
        })
        .unwrap_or_default();
    match call.name.as_str() {
        "getName" => Ok(Value::String(dot_class(&class))),
        "getDescriptor" => Ok(Value::String(class)),
        "toString" => Ok(Value::String(class)),
        "getDeclaredField" | "getField" => {
            let name = call
                .args
                .first()
                .map(string_value)
                .transpose()?
                .unwrap_or_default();
            // Return a mock Field object with the name
            Ok(object(
                "java.lang.reflect.Field",
                [
                    ("name".to_string(), Value::String(name)),
                    ("declaringClass".to_string(), Value::Class(class)),
                ],
            ))
        }
        "getDeclaredMethod" | "getMethod" => {
            let name = call
                .args
                .first()
                .map(string_value)
                .transpose()?
                .unwrap_or_default();
            Ok(object(
                "java.lang.reflect.Method",
                [
                    ("name".to_string(), Value::String(name)),
                    ("declaringClass".to_string(), Value::Class(class)),
                ],
            ))
        }
        "getDeclaredFields" | "getFields" => Ok(Value::List(Vec::new())),
        "getDeclaredMethods" | "getMethods" => Ok(Value::List(Vec::new())),
        "getDeclaredConstructors" | "getConstructors" => Ok(Value::List(Vec::new())),
        "getInterfaces" => Ok(Value::List(Vec::new())),
        "getSuperclass" => Ok(Value::Class("Ljava/lang/Object;".to_string())),
        "isInterface" => Ok(bool_value(false)),
        "isArray" => Ok(bool_value(false)),
        "isPrimitive" => Ok(bool_value(false)),
        "isAssignableFrom" => Ok(bool_value(true)),
        "forName" => Ok(Value::Class(
            call.args
                .first()
                .map(string_value)
                .transpose()?
                .unwrap_or_default(),
        )),
        _ => bail!("unsupported java.lang.Class method {}", call.name),
    }
}

fn invoke_continuation(call: &HostCall) -> Result<Value> {
    match call.name.as_str() {
        "resumeWith" => {
            // Capture the result from the coroutine
            let result = call.args.first().cloned().unwrap_or(Value::Null);
            set_continuation_result(result);
            Ok(Value::Null)
        }
        "getContext" => {
            // Return a mock CoroutineContext
            Ok(object(
                "kotlin.coroutines.CoroutineContext",
                [("mock".to_string(), Value::Int(1))],
            ))
        }
        _ => bail!("unsupported kotlin.coroutines.Continuation method {}", call.name),
    }
}

fn invoke_reflect_field(call: &HostCall) -> Result<Value> {
    let receiver = receiver_object(call)?;
    match call.name.as_str() {
        "getName" => Ok(receiver
            .fields
            .get("name")
            .cloned()
            .unwrap_or(Value::String(String::new()))),
        "get" => {
            // Return null for field access (fields aren't actually stored)
            Ok(Value::Null)
        }
        "set" => Ok(Value::Null),
        "setAccessible" => Ok(Value::Null),
        "toString" => Ok(Value::String(
            field_string(&receiver, "name").unwrap_or_default(),
        )),
        _ => bail!("unsupported java.lang.reflect.Field method {}", call.name),
    }
}

fn invoke_reflect_method(call: &HostCall) -> Result<Value> {
    let receiver = receiver_object(call)?;
    match call.name.as_str() {
        "getName" => Ok(receiver
            .fields
            .get("name")
            .cloned()
            .unwrap_or(Value::String(String::new()))),
        "invoke" => {
            // Mock method invocation - return null
            Ok(Value::Null)
        }
        "setAccessible" => Ok(Value::Null),
        "toString" => Ok(Value::String(
            field_string(&receiver, "name").unwrap_or_default(),
        )),
        _ => bail!("unsupported java.lang.reflect.Method method {}", call.name),
    }
}

fn invoke_list(call: &HostCall) -> Result<Value> {
    let class = call.normalized_class();
    if class == "java.util.Arrays" && call.name == "asList" {
        return Ok(Value::List(call.args.clone()));
    }
    if class == "java.util.Collections" {
        return match call.name.as_str() {
            "emptyList" => Ok(Value::List(Vec::new())),
            "singletonList" => Ok(Value::List(
                call.args.first().cloned().into_iter().collect(),
            )),
            _ => bail!("unsupported java.util.Collections method {}", call.name),
        };
    }
    let mut receiver = match call.receiver.clone().unwrap_or(Value::Null) {
        Value::List(values) => Value::List(values),
        Value::Object(mut object) => {
            let values = match object.fields.get("items") {
                Some(Value::List(values)) => values.clone(),
                _ => Vec::new(),
            };
            object
                .fields
                .insert("items".to_string(), Value::List(values.clone()));
            Value::Object(object)
        }
        Value::Null => object(
            "java.util.ArrayList",
            [("items".to_string(), Value::List(Vec::new()))],
        ),
        _ => bail!("list method expects a list receiver"),
    };
    let values = match &mut receiver {
        Value::List(values) => values,
        Value::Object(object) => match object.fields.get_mut("items") {
            Some(Value::List(values)) => values,
            _ => bail!("list receiver has no items"),
        },
        _ => unreachable!(),
    };
    match call.name.as_str() {
        "<init>" => Ok(receiver),
        "add" => {
            values.push(call.args.first().cloned().unwrap_or(Value::Null));
            Ok(bool_value(true))
        }
        "addAll" => {
            if let Some(Value::List(additional)) = call.args.first() {
                values.extend(additional.clone());
            }
            Ok(bool_value(true))
        }
        "get" => Ok(values
            .get(int_value(
                call.args
                    .first()
                    .ok_or_else(|| anyhow::anyhow!("get needs an index"))?,
            )? as usize)
            .cloned()
            .unwrap_or(Value::Null)),
        "set" => {
            let index = int_value(
                call.args
                    .first()
                    .ok_or_else(|| anyhow::anyhow!("set needs an index"))?,
            )? as usize;
            let old = values.get(index).cloned().unwrap_or(Value::Null);
            if index < values.len() {
                values[index] = call.args.get(1).cloned().unwrap_or(Value::Null);
            }
            Ok(old)
        }
        "remove" => {
            let index = int_value(
                call.args
                    .first()
                    .ok_or_else(|| anyhow::anyhow!("remove needs an index"))?,
            )? as usize;
            Ok(if index < values.len() {
                values.remove(index)
            } else {
                Value::Null
            })
        }
        "size" => Ok(Value::Int(values.len() as i32)),
        "isEmpty" => Ok(bool_value(values.is_empty())),
        "clear" => {
            values.clear();
            Ok(Value::Null)
        }
        "toArray" => Ok(Value::List(values.clone())),
        "contains" => Ok(bool_value(
            call.args
                .first()
                .map(|needle| values.contains(needle))
                .unwrap_or(false),
        )),
        "toString" => Ok(Value::String(receiver.display_string())),
        _ => bail!("unsupported list method {}", call.name),
    }
}

fn invoke_map(call: &HostCall) -> Result<Value> {
    let mut receiver = match call.receiver.clone().unwrap_or(Value::Null) {
        Value::Map(values) => Value::Map(values),
        Value::Object(mut object) => {
            let values = field_map(&object, "map");
            object
                .fields
                .insert("map".to_string(), Value::Map(values.clone()));
            Value::Object(object)
        }
        Value::Null => object(
            "java.util.HashMap",
            [("map".to_string(), Value::Map(BTreeMap::new()))],
        ),
        _ => bail!("map method expects a map receiver"),
    };
    let values = match &mut receiver {
        Value::Map(values) => values,
        Value::Object(object) => match object.fields.get_mut("map") {
            Some(Value::Map(values)) => values,
            _ => bail!("map receiver has no entries"),
        },
        _ => unreachable!(),
    };
    let key = |index: usize| -> Result<String> {
        call.args
            .get(index)
            .map(string_value)
            .transpose()
            .map(|value| value.unwrap_or_default())
    };
    match call.name.as_str() {
        "<init>" => Ok(receiver),
        "put" => Ok(values
            .insert(key(0)?, call.args.get(1).cloned().unwrap_or(Value::Null))
            .unwrap_or(Value::Null)),
        "get" => Ok(values.get(&key(0)?).cloned().unwrap_or(Value::Null)),
        "remove" => Ok(values.remove(&key(0)?).unwrap_or(Value::Null)),
        "containsKey" => Ok(bool_value(values.contains_key(&key(0)?))),
        "containsValue" => Ok(bool_value(
            call.args
                .first()
                .map(|needle| values.values().any(|value| value == needle))
                .unwrap_or(false),
        )),
        "size" => Ok(Value::Int(values.len() as i32)),
        "isEmpty" => Ok(bool_value(values.is_empty())),
        "clear" => {
            values.clear();
            Ok(Value::Null)
        }
        "keySet" => Ok(Value::List(
            values.keys().cloned().map(Value::String).collect(),
        )),
        "values" => Ok(Value::List(values.values().cloned().collect())),
        "toString" => Ok(Value::String(receiver.display_string())),
        _ => bail!("unsupported map method {}", call.name),
    }
}

fn invoke_url(
    call: &HostCall,
    execute: &dyn Fn(HttpRequest) -> Result<HttpResponse>,
) -> Result<Value> {
    let mut receiver = receiver_object(call)?;
    match call.name.as_str() {
        "<init>" => {
            let value = call
                .args
                .first()
                .map(string_value)
                .transpose()?
                .unwrap_or_default();
            receiver
                .fields
                .insert("value".to_string(), Value::String(value));
            Ok(Value::Object(receiver))
        }
        "toString" => Ok(Value::String(
            field_string(&receiver, "value").unwrap_or_default(),
        )),
        "openConnection" => {
            let url = field_string(&receiver, "value").unwrap_or_default();
            Ok(object(
                "java.net.URLConnection",
                [("url".to_string(), Value::String(url))],
            ))
        }
        "getInputStream" | "openStream" => {
            let url = field_string(&receiver, "value")
                .or_else(|| field_string(&receiver, "url"))
                .ok_or_else(|| anyhow::anyhow!("URL receiver has no URL"))?;
            let response = execute(HttpRequest::new("GET", url))?;
            if response.status < 200 || response.status >= 300 {
                bail!("HTTP {} while opening URL", response.status);
            }
            Ok(object(
                "java.io.ByteArrayInputStream",
                [
                    ("bytes".to_string(), Value::Bytes(response.body)),
                    ("position".to_string(), Value::Int(0)),
                ],
            ))
        }
        _ => bail!("unsupported URL method {}", call.name),
    }
}

fn invoke_input_stream(call: &HostCall) -> Result<Value> {
    let mut receiver = receiver_object(call)?;
    let bytes = field_bytes(&receiver, "bytes").unwrap_or_default();
    let position = receiver
        .fields
        .get("position")
        .and_then(Value::as_i32)
        .unwrap_or(0) as usize;
    match call.name.as_str() {
        "read" => {
            let value = bytes.get(position).copied().map(i32::from).unwrap_or(-1);
            receiver
                .fields
                .insert("position".to_string(), Value::Int((position + 1) as i32));
            Ok(Value::Int(value))
        }
        "readAllBytes" | "readBytes" => {
            receiver
                .fields
                .insert("position".to_string(), Value::Int(bytes.len() as i32));
            Ok(Value::Bytes(
                bytes.get(position..).unwrap_or_default().to_vec(),
            ))
        }
        "close" => Ok(Value::Null),
        "available" => Ok(Value::Int(bytes.len().saturating_sub(position) as i32)),
        _ => bail!("unsupported input stream method {}", call.name),
    }
}

fn invoke_okhttp_body(call: &HostCall) -> Result<Value> {
    let class = call.normalized_class();
    if class == "okhttp3.MediaType" {
        return match call.name.as_str() {
            "parse" | "get" => Ok(object(
                "okhttp3.MediaType",
                [(
                    "value".to_string(),
                    call.args.first().cloned().unwrap_or(Value::Null),
                )],
            )),
            "toString" => Ok(call.receiver.clone().unwrap_or(Value::Null)),
            _ => bail!("unsupported MediaType method {}", call.name),
        };
    }
    match call.name.as_str() {
        "create" => {
            let value = call
                .args
                .iter()
                .rev()
                .find(|value| matches!(value, Value::String(_) | Value::Bytes(_)))
                .cloned()
                .unwrap_or(Value::Bytes(Vec::new()));
            let bytes = match value {
                Value::String(value) => value.into_bytes(),
                Value::Bytes(value) => value,
                _ => Vec::new(),
            };
            Ok(object(
                "okhttp3.RequestBody",
                [("body".to_string(), Value::Bytes(bytes))],
            ))
        }
        "contentType" => Ok(call.receiver.clone().unwrap_or(Value::Null)),
        "contentLength" => Ok(Value::Long(
            call.receiver
                .as_ref()
                .and_then(Value::as_object)
                .and_then(|object| field_bytes(object, "body"))
                .map(|body| body.len() as i64)
                .unwrap_or(0),
        )),
        _ => bail!("unsupported RequestBody method {}", call.name),
    }
}

fn invoke_okhttp_request(call: &HostCall) -> Result<Value> {
    let class = call.normalized_class();
    let mut receiver = receiver_object(call)?;
    if class == "okhttp3.HttpUrl" {
        return match call.name.as_str() {
            "toString" => Ok(Value::String(
                field_string(&receiver, "value").unwrap_or_default(),
            )),
            "newBuilder" => {
                let url = field_string(&receiver, "value").unwrap_or_default();
                Ok(object(
                    "okhttp3.Request$Builder",
                    [("url".to_string(), Value::String(url))],
                ))
            }
            _ => bail!("unsupported HttpUrl method {}", call.name),
        };
    }
    if class == "okhttp3.Request" && call.name != "<init>" {
        return match call.name.as_str() {
            "url" => Ok(object(
                "okhttp3.HttpUrl",
                [(
                    "value".to_string(),
                    Value::String(field_string(&receiver, "url").unwrap_or_default()),
                )],
            )),
            "method" => Ok(Value::String(
                field_string(&receiver, "method").unwrap_or_else(|| "GET".to_string()),
            )),
            "body" => Ok(receiver.fields.get("body").cloned().unwrap_or(Value::Null)),
            "headers" => Ok(Value::Map(field_map(&receiver, "headers"))),
            "header" => Ok(Value::String(
                field_map(&receiver, "headers")
                    .get(
                        &call
                            .args
                            .first()
                            .map(string_value)
                            .transpose()?
                            .unwrap_or_default(),
                    )
                    .map(string_value)
                    .transpose()?
                    .unwrap_or_default(),
            )),
            "toString" => Ok(Value::String(
                field_string(&receiver, "url").unwrap_or_default(),
            )),
            _ => bail!("unsupported Request method {}", call.name),
        };
    }
    match call.name.as_str() {
        "<init>" => Ok(Value::Object(receiver)),
        "url" => {
            let value = call
                .args
                .first()
                .map(string_value)
                .transpose()?
                .unwrap_or_default();
            receiver
                .fields
                .insert("url".to_string(), Value::String(value));
            Ok(Value::Object(receiver))
        }
        "method" => {
            let method = call
                .args
                .first()
                .map(string_value)
                .transpose()?
                .unwrap_or_else(|| "GET".to_string());
            receiver
                .fields
                .insert("method".to_string(), Value::String(method));
            if let Some(body) = call.args.get(1) {
                receiver.fields.insert("body".to_string(), body.clone());
            }
            Ok(Value::Object(receiver))
        }
        "get" | "delete" | "head" => {
            receiver.fields.insert(
                "method".to_string(),
                Value::String(call.name.to_uppercase()),
            );
            Ok(Value::Object(receiver))
        }
        "post" | "put" | "patch" => {
            receiver.fields.insert(
                "method".to_string(),
                Value::String(call.name.to_uppercase()),
            );
            if let Some(body) = call.args.first() {
                receiver.fields.insert("body".to_string(), body.clone());
            }
            Ok(Value::Object(receiver))
        }
        "header" | "addHeader" => {
            let name = call
                .args
                .first()
                .map(string_value)
                .transpose()?
                .unwrap_or_default()
                .to_ascii_lowercase();
            let value = call
                .args
                .get(1)
                .map(string_value)
                .transpose()?
                .unwrap_or_default();
            let mut headers = field_map(&receiver, "headers");
            if call.name == "header" {
                headers.insert(name, Value::String(value));
            } else {
                let combined = headers
                    .get(&name)
                    .map(string_value)
                    .transpose()?
                    .map(|old| format!("{}, {}", old, value))
                    .unwrap_or(value);
                headers.insert(name, Value::String(combined));
            }
            receiver
                .fields
                .insert("headers".to_string(), Value::Map(headers));
            Ok(Value::Object(receiver))
        }
        "build" => {
            receiver.class_name = descriptor_class("okhttp3.Request");
            receiver
                .fields
                .entry("method".to_string())
                .or_insert_with(|| Value::String("GET".to_string()));
            receiver
                .fields
                .entry("headers".to_string())
                .or_insert_with(|| Value::Map(BTreeMap::new()));
            Ok(Value::Object(receiver))
        }
        _ => bail!("unsupported Request.Builder method {}", call.name),
    }
}

fn invoke_okhttp_call(
    call: &HostCall,
    execute: &dyn Fn(HttpRequest) -> Result<HttpResponse>,
) -> Result<Value> {
    let class = call.normalized_class();
    let receiver = receiver_object(call)?;
    if class == "okhttp3.OkHttpClient" {
        return match call.name.as_str() {
            "<init>" => Ok(Value::Object(receiver)),
            "newCall" => {
                let request = call.args.first().cloned().unwrap_or(Value::Null);
                Ok(object("okhttp3.Call", [("request".to_string(), request)]))
            }
            _ => bail!("unsupported OkHttpClient method {}", call.name),
        };
    }
    match call.name.as_str() {
        "request" => Ok(receiver
            .fields
            .get("request")
            .cloned()
            .unwrap_or(Value::Null)),
        "execute" => {
            let request = receiver
                .fields
                .get("request")
                .ok_or_else(|| anyhow::anyhow!("call has no request"))?;
            let http_request = request_from_value(request)?;
            let response = execute(http_request)?;
            let status = response.status;
            let response_object = object(
                "okhttp3.Response",
                [
                    ("status".to_string(), Value::Int(i32::from(status))),
                    (
                        "message".to_string(),
                        Value::String(status_text(status).to_string()),
                    ),
                    (
                        "headers".to_string(),
                        Value::Map(
                            response
                                .headers
                                .into_iter()
                                .map(|(key, value)| (key, Value::String(value)))
                                .collect(),
                        ),
                    ),
                    ("body_bytes".to_string(), Value::Bytes(response.body)),
                    ("url".to_string(), Value::String(response.url)),
                    ("request".to_string(), request.clone()),
                ],
            );
            Ok(response_object)
        }
        "enqueue" => bail!("asynchronous Call.enqueue is not supported by the bounded runtime"),
        "cancel" => Ok(Value::Null),
        _ => bail!("unsupported Call method {}", call.name),
    }
}

fn invoke_okhttp_response(call: &HostCall) -> Result<Value> {
    let class = call.normalized_class();
    let receiver = receiver_object(call)?;
    if class == "okhttp3.ResponseBody" {
        let bytes = field_bytes(&receiver, "body")
            .or_else(|| field_bytes(&receiver, "body_bytes"))
            .unwrap_or_default();
        return match call.name.as_str() {
            "string" => Ok(Value::String(String::from_utf8_lossy(&bytes).to_string())),
            "bytes" | "byteArray" => Ok(Value::Bytes(bytes)),
            "contentLength" => Ok(Value::Long(bytes.len() as i64)),
            "charStream" | "byteStream" => Ok(object(
                "java.io.ByteArrayInputStream",
                [
                    ("bytes".to_string(), Value::Bytes(bytes)),
                    ("position".to_string(), Value::Int(0)),
                ],
            )),
            "close" => Ok(Value::Null),
            _ => bail!("unsupported ResponseBody method {}", call.name),
        };
    }
    match call.name.as_str() {
        "body" => Ok(object(
            "okhttp3.ResponseBody",
            [(
                "body".to_string(),
                receiver
                    .fields
                    .get("body_bytes")
                    .cloned()
                    .unwrap_or(Value::Bytes(Vec::new())),
            )],
        )),
        "isSuccessful" => Ok(bool_value(
            receiver
                .fields
                .get("status")
                .and_then(Value::as_i32)
                .unwrap_or(0)
                >= 200
                && receiver
                    .fields
                    .get("status")
                    .and_then(Value::as_i32)
                    .unwrap_or(0)
                    < 300,
        )),
        "code" => Ok(receiver
            .fields
            .get("status")
            .cloned()
            .unwrap_or(Value::Int(0))),
        "message" => Ok(receiver
            .fields
            .get("message")
            .cloned()
            .unwrap_or(Value::String(String::new()))),
        "headers" => Ok(receiver
            .fields
            .get("headers")
            .cloned()
            .unwrap_or(Value::Map(BTreeMap::new()))),
        "header" => {
            let name = call
                .args
                .first()
                .map(string_value)
                .transpose()?
                .unwrap_or_default()
                .to_ascii_lowercase();
            Ok(field_map(&receiver, "headers")
                .get(&name)
                .cloned()
                .unwrap_or(Value::Null))
        }
        "request" => Ok(receiver
            .fields
            .get("request")
            .cloned()
            .unwrap_or(Value::Null)),
        "url" => Ok(object(
            "okhttp3.HttpUrl",
            [(
                "value".to_string(),
                receiver.fields.get("url").cloned().unwrap_or(Value::Null),
            )],
        )),
        "close" => Ok(Value::Null),
        _ => bail!("unsupported Response method {}", call.name),
    }
}

fn invoke_okio(call: &HostCall) -> Result<Value> {
    let class = call.normalized_class();
    if class == "okio.Okio" && call.name == "buffer" {
        let source = call.args.first().cloned().unwrap_or(Value::Null);
        let bytes = source
            .as_object()
            .and_then(|object| field_bytes(object, "body").or_else(|| field_bytes(object, "bytes")))
            .unwrap_or_default();
        return Ok(object(
            "okio.BufferedSource",
            [
                ("bytes".to_string(), Value::Bytes(bytes)),
                ("position".to_string(), Value::Int(0)),
            ],
        ));
    }
    let mut receiver = receiver_object(call)?;
    let bytes = field_bytes(&receiver, "bytes").unwrap_or_default();
    let position = receiver
        .fields
        .get("position")
        .and_then(Value::as_i32)
        .unwrap_or(0) as usize;
    match call.name.as_str() {
        "readUtf8" => {
            receiver
                .fields
                .insert("position".to_string(), Value::Int(bytes.len() as i32));
            Ok(Value::String(
                String::from_utf8_lossy(bytes.get(position..).unwrap_or_default()).to_string(),
            ))
        }
        "readByteArray" => {
            receiver
                .fields
                .insert("position".to_string(), Value::Int(bytes.len() as i32));
            Ok(Value::Bytes(
                bytes.get(position..).unwrap_or_default().to_vec(),
            ))
        }
        "readByte" => {
            let value = bytes.get(position).copied().map(i32::from).unwrap_or(-1);
            receiver
                .fields
                .insert("position".to_string(), Value::Int((position + 1) as i32));
            Ok(Value::Int(value))
        }
        "close" => Ok(Value::Null),
        _ => bail!("unsupported okio method {}", call.name),
    }
}

fn invoke_direct_http(
    call: &HostCall,
    execute: &dyn Fn(HttpRequest) -> Result<HttpResponse>,
) -> Result<Value> {
    if call.name != "request" && call.name != "get" && call.name != "post" {
        bail!("unsupported wzread.host.Http method {}", call.name);
    }
    let method = if call.name == "request" {
        call.args
            .first()
            .map(string_value)
            .transpose()?
            .unwrap_or_else(|| "GET".to_string())
    } else {
        call.name.to_uppercase()
    };
    let url_index = usize::from(call.name == "request");
    let url = call
        .args
        .get(url_index)
        .map(string_value)
        .transpose()?
        .unwrap_or_default();
    let mut request = HttpRequest::new(method, url);
    if let Some(Value::Map(headers)) = call.args.get(url_index + 1) {
        for (name, value) in headers {
            request.headers.insert(name.clone(), string_value(value)?);
        }
    }
    if let Some(body) = call.args.get(url_index + 2) {
        request.body = Some(match body {
            Value::Bytes(bytes) => bytes.clone(),
            Value::String(value) => value.as_bytes().to_vec(),
            _ => body.display_string().into_bytes(),
        });
    }
    let response = execute(request)?;
    Ok(object(
        "wzread.host.HttpResponse",
        [
            ("status".to_string(), Value::Int(i32::from(response.status))),
            (
                "headers".to_string(),
                Value::Map(
                    response
                        .headers
                        .into_iter()
                        .map(|(key, value)| (key, Value::String(value)))
                        .collect(),
                ),
            ),
            ("body".to_string(), Value::Bytes(response.body)),
            ("url".to_string(), Value::String(response.url)),
        ],
    ))
}

fn request_from_value(value: &Value) -> Result<HttpRequest> {
    let object = value
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("call request is not an object"))?;
    let url = field_string(object, "url").ok_or_else(|| anyhow::anyhow!("request has no URL"))?;
    let method = field_string(object, "method").unwrap_or_else(|| "GET".to_string());
    let mut request = HttpRequest::new(method, url);
    for (name, value) in field_map(object, "headers") {
        request.headers.insert(name, string_value(&value)?);
    }
    if let Some(body) = object.fields.get("body") {
        request.body = Some(match body {
            Value::Bytes(bytes) => bytes.clone(),
            Value::String(value) => value.as_bytes().to_vec(),
            Value::Object(body) => field_bytes(body, "body").unwrap_or_default(),
            Value::Null => Vec::new(),
            _ => body.display_string().into_bytes(),
        });
    }
    Ok(request)
}

fn invoke_tachiyomi(call: &HostCall) -> Result<Value> {
    let class = call.normalized_class();
    let receiver = receiver_object(call)?;
    match call.name.as_str() {
        "<init>" => Ok(Value::Object(receiver)),
        "toString" => Ok(Value::String(Value::Object(receiver).display_string())),
        "getId" => Ok(receiver
            .fields
            .get("id")
            .cloned()
            .unwrap_or(Value::String(String::new()))),
        "getName" => Ok(receiver
            .fields
            .get("name")
            .cloned()
            .unwrap_or(Value::String(String::new()))),
        "getBaseUrl" => Ok(receiver
            .fields
            .get("baseUrl")
            .cloned()
            .unwrap_or(Value::String(String::new()))),
        "getClient" => Ok(object(
            "okhttp3.OkHttpClient",
            [("mock".to_string(), Value::Int(1))],
        )),
        "getIcon" => Ok(receiver
            .fields
            .get("icon")
            .cloned()
            .unwrap_or(Value::Null)),
        _ => {
            if call.name.starts_with("get") || call.name.starts_with("is") {
                Ok(Value::Null)
            } else {
                bail!("unsupported Tachiyomi method {}.{}", class, call.name)
            }
        }
    }
}

fn status_text(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "",
    }
}
