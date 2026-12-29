use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const MANIFEST_MAX_BYTES: u64 = 64 * 1024;
const STYLE_MAX_BYTES: u64 = 256 * 1024;
const FRAME_FILE_MAX_BYTES: u64 = 2 * 1024 * 1024;
const SERVE_FILE_MAX_BYTES: u64 = 8 * 1024 * 1024;

const ALLOWED_PERMISSIONS: [&str; 3] = ["library.read", "navigation.open", "storage"];
const ALLOWED_SLOTS: [&str; 6] = [
    "app.background",
    "app.overlay",
    "sidebar.bottom",
    "library.header",
    "comic.details.bottom",
    "tab",
];
const LEVELS: [&str; 3] = ["basic", "custom", "high"];

const FRAME_CSP: &str = "default-src theme: http://theme.localhost; script-src theme: http://theme.localhost; style-src theme: http://theme.localhost 'unsafe-inline'; img-src theme: http://theme.localhost data:; media-src theme: http://theme.localhost; font-src theme: http://theme.localhost; connect-src 'none'; frame-src 'none'; form-action 'none'; base-uri 'none'; object-src 'none';";

static ACTIVE_PACK: OnceLock<Mutex<Option<(String, PathBuf)>>> = OnceLock::new();

fn active_pack() -> &'static Mutex<Option<(String, PathBuf)>> {
    ACTIVE_PACK.get_or_init(|| Mutex::new(None))
}

fn prettify_folder(folder: &str) -> String {
    folder
        .replace(['-', '_'], " ")
        .split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_safe_rel_path(path: &str) -> bool {
    if path.is_empty() || path.len() > 240 {
        return false;
    }
    if path.starts_with('/') || path.starts_with('\\') || path.contains('\\') {
        return false;
    }
    if path.contains(':') {
        return false;
    }
    let p = Path::new(path);
    for component in p.components() {
        match component {
            Component::Normal(part) => {
                let s = part.to_string_lossy();
                if s.starts_with('.') {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

fn pack_contains_file(pack_root: &Path, rel: &str) -> bool {
    if !is_safe_rel_path(rel) {
        return false;
    }
    let root = match fs::canonicalize(pack_root) {
        Ok(r) => r,
        Err(_) => return false,
    };
    let candidate = match fs::canonicalize(root.join(rel)) {
        Ok(c) => c,
        Err(_) => return false,
    };
    candidate.starts_with(&root) && candidate.is_file()
}

fn parse_pack_fields(obj: &mut Map<String, Value>) -> bool {
    let level = obj
        .get("level")
        .and_then(Value::as_str)
        .unwrap_or("basic")
        .trim()
        .to_ascii_lowercase();
    if !LEVELS.contains(&level.as_str()) {
        return false;
    }
    obj.insert("level".to_string(), Value::String(level));

    let api_version = obj
        .get("apiVersion")
        .or_else(|| obj.get("api_version"))
        .and_then(Value::as_u64)
        .unwrap_or(1);
    if api_version == 0 || api_version > 1 {
        return false;
    }
    obj.remove("api_version");
    obj.insert("apiVersion".to_string(), json!(api_version));

    if let Some(style) = obj.get("style") {
        let valid = style
            .as_str()
            .map(is_safe_rel_path)
            .unwrap_or(false);
        if !valid {
            return false;
        }
    }

    if let Some(permissions) = obj.get("permissions") {
        let Some(list) = permissions.as_array() else {
            return false;
        };
        let mut cleaned: Vec<Value> = Vec::new();
        for item in list {
            let Some(name) = item.as_str() else {
                return false;
            };
            if !ALLOWED_PERMISSIONS.contains(&name) {
                return false;
            }
            if !cleaned.iter().any(|v| v.as_str() == Some(name)) {
                cleaned.push(Value::String(name.to_string()));
            }
        }
        obj.insert("permissions".to_string(), Value::Array(cleaned));
    }

    if let Some(frames) = obj.get("frames") {
        let Some(list) = frames.as_array() else {
            return false;
        };
        let mut cleaned: Vec<Value> = Vec::new();
        for item in list {
            let (Some(slot), Some(entry)) = (
                item.get("slot").and_then(Value::as_str),
                item.get("entry").and_then(Value::as_str),
            ) else {
                return false;
            };
            if !ALLOWED_SLOTS.contains(&slot) || !is_safe_rel_path(entry) {
                return false;
            }
            cleaned.push(json!({ "slot": slot, "entry": entry }));
        }
        obj.insert("frames".to_string(), Value::Array(cleaned));
    }

    true
}

fn validate_pack_files(obj: &Map<String, Value>, pack_root: &Path) -> bool {
    if let Some(style) = obj.get("style").and_then(Value::as_str) {
        if !pack_contains_file(pack_root, style) {
            return false;
        }
    }
    if let Some(frames) = obj.get("frames").and_then(Value::as_array) {
        for frame in frames {
            let Some(entry) = frame.get("entry").and_then(Value::as_str) else {
                return false;
            };
            if !pack_contains_file(pack_root, entry) {
                return false;
            }
            let size = fs::canonicalize(pack_root.join(entry))
                .ok()
                .and_then(|p| fs::metadata(p).ok())
                .map(|m| m.len())
                .unwrap_or(u64::MAX);
            if size > FRAME_FILE_MAX_BYTES {
                return false;
            }
        }
    }
    if let Some(style) = obj.get("style").and_then(Value::as_str) {
        let size = fs::canonicalize(pack_root.join(style))
            .ok()
            .and_then(|p| fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(u64::MAX);
        if size > STYLE_MAX_BYTES {
            return false;
        }
    }
    true
}

fn normalize_theme(value: Value, fallback_folder: &str, pack_root: Option<&Path>) -> Option<Value> {
    let mut obj: Map<String, Value> = match value {
        Value::Object(map) => map,
        _ => return None,
    };

    let has_theme_fields = [
        "colors",
        "shadows",
        "typography",
        "components",
        "dark_mode",
        "darkMode",
    ]
    .iter()
    .any(|key| obj.contains_key(*key));
    let has_pack_fields = [
        "level",
        "apiVersion",
        "api_version",
        "frames",
        "style",
        "permissions",
    ]
    .iter()
    .any(|key| obj.contains_key(*key));
    if !has_theme_fields && !has_pack_fields {
        return None;
    }

    for key in ["colors", "shadows", "typography", "components"] {
        if let Some(v) = obj.get(key) {
            if !v.is_object() {
                return None;
            }
        }
    }

    if !parse_pack_fields(&mut obj) {
        return None;
    }

    if let Some(root) = pack_root {
        if !validate_pack_files(&obj, root) {
            return None;
        }
    } else {
        let level = obj.get("level").and_then(Value::as_str).unwrap_or("basic");
        let has_pack_extras = obj.contains_key("frames")
            || obj.contains_key("style")
            || obj.contains_key("permissions");
        if level != "basic" && has_pack_extras {
            return None;
        }
        obj.insert("level".to_string(), Value::String("basic".to_string()));
    }

    let folder = obj
        .get("folder")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| fallback_folder.trim().to_string());
    if folder.is_empty() {
        return None;
    }

    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| prettify_folder(&folder));

    let dark_mode = obj
        .get("dark_mode")
        .and_then(Value::as_bool)
        .or_else(|| obj.get("darkMode").and_then(Value::as_bool))
        .unwrap_or(false);

    obj.remove("darkMode");
    obj.insert("name".to_string(), Value::String(name));
    obj.insert("folder".to_string(), Value::String(folder));
    obj.insert("dark_mode".to_string(), Value::Bool(dark_mode));

    Some(Value::Object(obj))
}

fn parse_theme_file(path: &Path, fallback_folder: &str, pack_root: Option<&Path>) -> Option<Value> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MANIFEST_MAX_BYTES {
        return None;
    }
    let content = fs::read_to_string(path).ok()?;
    let value: Value = serde_json::from_str(&content).ok()?;
    normalize_theme(value, fallback_folder, pack_root)
}

fn is_json_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("json"))
        .unwrap_or(false)
}

fn collect_json_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && is_json_file(path))
        .collect();
    files.sort();
    files
}

fn collect_themes(root: &Path) -> Vec<Value> {
    let mut by_folder: std::collections::BTreeMap<String, Value> =
        std::collections::BTreeMap::new();

    let mut entries: Vec<PathBuf> = fs::read_dir(root)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .collect();
    entries.sort();

    for path in entries {
        if path.is_file() {
            if !is_json_file(&path) {
                continue;
            }
            let fallback = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            if let Some(theme) = parse_theme_file(&path, &fallback, None) {
                if let Some(folder) = theme.get("folder").and_then(Value::as_str) {
                    by_folder.insert(folder.to_string(), theme);
                }
            }
        } else if path.is_dir() {
            let dir_name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            let preferred = [
                path.join("theme.json"),
                path.join(format!("{}.json", dir_name)),
            ];
            let mut parsed = None;
            for candidate in &preferred {
                if candidate.is_file() {
                    parsed = parse_theme_file(candidate, &dir_name, Some(&path));
                    if parsed.is_some() {
                        break;
                    }
                }
            }
            if parsed.is_none() {
                for candidate in collect_json_files(&path) {
                    parsed = parse_theme_file(&candidate, &dir_name, Some(&path));
                    if parsed.is_some() {
                        break;
                    }
                }
            }
            if let Some(theme) = parsed {
                if let Some(folder) = theme.get("folder").and_then(Value::as_str) {
                    by_folder.insert(folder.to_string(), theme);
                }
            }
        }
    }

    by_folder.into_values().collect()
}

pub fn is_safe_mode() -> bool {
    std::env::args().any(|arg| arg == "--safe-mode")
        || std::env::var("WZREAD_SAFE_MODE")
            .map(|v| v == "1" || v == "true")
            .unwrap_or(false)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn theme_safe_mode() -> Result<bool, String> {
    Ok(is_safe_mode())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn pick_theme_folder() -> Result<Option<String>, String> {
    #[cfg(not(target_os = "android"))]
    {
        use rfd::FileDialog;
        let folder = FileDialog::new()
            .set_title("Choose custom theme folder")
            .pick_folder();
        return Ok(folder.map(|p| p.to_string_lossy().to_string()));
    }
    #[cfg(target_os = "android")]
    {
        tracing::warn!("pick_theme_folder not supported on Android");
        return Ok(None);
    }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_custom_themes(dir: String) -> Result<Value, String> {
    if is_safe_mode() {
        return Ok(json!({ "directory": "", "themes": [], "safe_mode": true }));
    }
    let trimmed = dir.trim();
    if trimmed.is_empty() {
        return Ok(json!({ "directory": "", "themes": [] }));
    }

    let root = Path::new(trimmed);
    if !root.exists() {
        return Err(format!("Theme folder does not exist: {}", trimmed));
    }
    if !root.is_dir() {
        return Err(format!("Theme path is not a folder: {}", trimmed));
    }

    let themes = collect_themes(root);
    Ok(json!({
        "directory": trimmed,
        "themes": themes,
    }))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn activate_theme_pack(dir: String, folder: String) -> Result<Value, String> {
    if is_safe_mode() {
        return Err("Safe mode: theme packs are disabled".to_string());
    }
    if folder.trim().is_empty()
        || folder.contains('/')
        || folder.contains('\\')
        || folder.contains("..")
    {
        return Err("Invalid theme folder name".to_string());
    }

    let root = Path::new(dir.trim());
    let candidate = root.join(&folder);
    let pack_root = if candidate.is_dir() {
        candidate
    } else {
        return Err(format!(
            "Theme pack folder not found: {}",
            candidate.display()
        ));
    };
    let canonical = fs::canonicalize(&pack_root).map_err(|e| e.to_string())?;
    if !canonical.starts_with(fs::canonicalize(root).map_err(|e| e.to_string())?) {
        return Err("Theme pack escapes its root folder".to_string());
    }

    *active_pack().lock().unwrap() = Some((folder, canonical));
    Ok(json!({ "active": true }))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn deactivate_theme_pack() -> Result<Value, String> {
    *active_pack().lock().unwrap() = None;
    Ok(json!({ "active": false }))
}

fn content_type_for(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hi, lo) {
                out.push(((hi << 4) | lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn pack_response(
    status: u16,
    body: Vec<u8>,
    content_type: &'static str,
) -> tauri::http::Response<Vec<u8>> {
    tauri::http::Response::builder()
        .status(status)
        .header("Content-Type", content_type)
        .header("Content-Security-Policy", FRAME_CSP)
        .header("Access-Control-Allow-Origin", "*")
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(body)
        .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()))
}

fn inject_frame_csp_meta(html: &str) -> String {
    let meta = format!(
        "<meta http-equiv=\"Content-Security-Policy\" content=\"{}\">",
        FRAME_CSP
    );
    let lower = html.to_ascii_lowercase();
    if let Some(idx) = lower.find("<head") {
        if let Some(close) = html[idx..].find('>') {
            let insert_at = idx + close + 1;
            let mut out = String::with_capacity(html.len() + meta.len());
            out.push_str(&html[..insert_at]);
            out.push_str(&meta);
            out.push_str(&html[insert_at..]);
            return out;
        }
    }
    format!("{}{}", meta, html)
}

pub fn serve_theme_pack(request: &tauri::http::Request<Vec<u8>>) -> tauri::http::Response<Vec<u8>> {
    if is_safe_mode() {
        return pack_response(403, b"theme packs disabled".to_vec(), "text/plain");
    }
    if request.method() != tauri::http::Method::GET {
        return pack_response(405, b"method not allowed".to_vec(), "text/plain");
    }

    let raw_path = percent_decode(request.uri().path());
    let trimmed = raw_path.trim_start_matches('/');
    let mut segments = trimmed.splitn(2, '/');
    let folder = segments.next().unwrap_or_default();
    let rest = segments.next().unwrap_or_default();

    let (active_folder, pack_root) = {
        let guard = active_pack().lock().unwrap();
        match guard.clone() {
            Some(pack) => pack,
            None => return pack_response(404, b"no active theme pack".to_vec(), "text/plain"),
        }
    };

    if folder != active_folder || rest.is_empty() || !is_safe_rel_path(rest) {
        return pack_response(404, b"not found".to_vec(), "text/plain");
    }

    let root = match fs::canonicalize(&pack_root) {
        Ok(r) => r,
        Err(_) => return pack_response(404, b"not found".to_vec(), "text/plain"),
    };
    let candidate = match fs::canonicalize(root.join(rest)) {
        Ok(c) => c,
        Err(_) => return pack_response(404, b"not found".to_vec(), "text/plain"),
    };
    if !candidate.starts_with(&root) || !candidate.is_file() {
        return pack_response(403, b"forbidden".to_vec(), "text/plain");
    }
    let meta = match fs::metadata(&candidate) {
        Ok(m) => m,
        Err(_) => return pack_response(404, b"not found".to_vec(), "text/plain"),
    };
    if meta.len() > SERVE_FILE_MAX_BYTES {
        return pack_response(413, b"file too large".to_vec(), "text/plain");
    }

    let content_type = content_type_for(&candidate);
    let body = match fs::read(&candidate) {
        Ok(b) => b,
        Err(_) => return pack_response(500, b"read failed".to_vec(), "text/plain"),
    };

    if content_type.starts_with("text/html") {
        let html = String::from_utf8_lossy(&body).to_string();
        let injected = inject_frame_csp_meta(&html);
        return pack_response(200, injected.into_bytes(), content_type);
    }

    pack_response(200, body, content_type)
}