use serde_json::Value;

pub const SENSITIVE_KEYS: &[&str] = &[
    "tts_api_key",
    "mangabaka_api_key",
    "comic_translate_api_key",
    "novel_translate_api_key",
];

pub fn is_sensitive_key(key: &str) -> bool {
    SENSITIVE_KEYS.contains(&key)
}

pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Option<Value>;
    fn set(&self, key: &str, value: Value) -> Result<(), String>;
}
