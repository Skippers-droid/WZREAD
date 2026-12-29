use serde_json::Value;
use tauri::AppHandle;
use tauri_plugin_store::StoreExt;

pub const SENSITIVE_KEYS: &[&str] = &[
    "tts_api_key",
    "mangabaka_api_key",
    "comic_translate_api_key",
    "novel_translate_api_key",
];

const STORE_PATH: &str = "wz_store.json";

pub fn is_sensitive_key(key: &str) -> bool {
    SENSITIVE_KEYS.contains(&key)
}

pub fn get_sensitive(app: &AppHandle, key: &str) -> Option<Value> {
    let store = app.store(STORE_PATH).ok()?;
    store.get(key)
}

pub fn get_sensitive_string(app: &AppHandle, key: &str) -> String {
    get_sensitive(app, key)
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default()
}

pub fn set_sensitive(app: &AppHandle, key: &str, value: Value) -> Result<(), String> {
    let store = app.store(STORE_PATH).map_err(|e| e.to_string())?;
    store.set(key, value);
    store.save().map_err(|e| e.to_string())
}
