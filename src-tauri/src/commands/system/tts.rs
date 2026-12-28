use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{Map, Value};
use tauri::{AppHandle, State};

use crate::db::{DbConn, DbPool};
use crate::http_client;
use crate::services::store;
use crate::services::SettingsService;

pub(crate) const FRONTEND_READING_SETTING_KEYS: &[&str] = &[
    "fontSize",
    "lineHeight",
    "paragraphSpacing",
    "preset",
    "readingRuler",
    "spacing",
];

const RESERVED_TTS_REQUEST_KEYS: &[&str] = &["input", "model"];

pub(crate) fn is_frontend_reading_setting_key(key: &str) -> bool {
    FRONTEND_READING_SETTING_KEYS.contains(&key)
}

pub(crate) fn sanitize_tts_custom_fields(custom: Map<String, Value>) -> Map<String, Value> {
    custom
        .into_iter()
        .filter(|(k, _)| {
            !is_frontend_reading_setting_key(k) && !RESERVED_TTS_REQUEST_KEYS.contains(&k.as_str())
        })
        .collect()
}

#[tauri::command(rename_all = "snake_case")]
pub async fn speech(
    app: AppHandle,
    pool: State<'_, DbPool>,
    text: String,
) -> Result<tauri::ipc::Response, String> {
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;

    let api_url = SettingsService::get_setting::<String>(&conn, "tts_api_url")
        .map_err(|e| e.to_string())?
        .unwrap_or_default()
        .trim()
        .to_string();
    if api_url.is_empty() {
        return Err("TTS API URL not configured".to_string());
    }

    let model_raw = SettingsService::get_setting::<String>(&conn, "tts_model")
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let model = if model_raw.trim().is_empty() {
        "tts-1".to_string()
    } else {
        model_raw
    };

    let custom_str = SettingsService::get_setting::<String>(&conn, "tts_custom_fields")
        .map_err(|e| e.to_string())?
        .unwrap_or_default();

    let api_key = store::get_sensitive_string(&app, "tts_api_key");

    let mut body = Map::new();
    body.insert("model".to_string(), Value::String(model));
    body.insert("input".to_string(), Value::String(text));
    body.insert("voice".to_string(), Value::String("alloy".to_string()));
    body.insert(
        "response_format".to_string(),
        Value::String("mp3".to_string()),
    );
    if let Ok(Value::Object(custom)) = serde_json::from_str::<Value>(&custom_str) {
        for (k, v) in sanitize_tts_custom_fields(custom) {
            body.insert(k, v);
        }
    }

    let client = http_client::get_client(pool.inner());
    let mut req = client.post(&api_url).json(&Value::Object(body));
    if !api_key.is_empty() {
        req = req.bearer_auth(&api_key);
    }
    let res = req.send().await.map_err(|e| e.to_string())?;

    if !res.status().is_success() {
        let status = res.status();
        let detail = res.text().await.unwrap_or_default();
        let truncated: String = detail.chars().take(300).collect();
        return Err(format!("TTS API error: {} {}", status, truncated));
    }

    let content_type = res
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    let bytes = if content_type.contains("application/json") {
        let data: Value = res.json().await.map_err(|e| e.to_string())?;
        let raw = data
            .get("audio_url")
            .or_else(|| data.get("url"))
            .or_else(|| data.get("audio"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| "TTS API response missing audio URL".to_string())?;
        match decode_audio_ref(raw, &api_url, pool.inner()).await? {
            Some(bytes) => bytes,
            None => decode_base64_audio(raw)?,
        }
    } else {
        let bytes = res.bytes().await.map_err(|e| e.to_string())?;
        bytes.to_vec()
    };

    Ok(tauri::ipc::Response::new(bytes))
}

async fn decode_audio_ref(
    raw: &str,
    api_url: &str,
    pool: &DbPool,
) -> Result<Option<Vec<u8>>, String> {
    if raw.starts_with("data:") {
        return Ok(None);
    }
    let url = if raw.starts_with('/') {
        reqwest::Url::parse(api_url)
            .map_err(|e| e.to_string())?
            .join(raw)
            .map_err(|e| e.to_string())?
            .to_string()
    } else if raw.starts_with("http://") || raw.starts_with("https://") {
        raw.to_string()
    } else {
        return Ok(None);
    };
    let res = http_client::get(&url, &pool)
        .await
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("Failed to download TTS audio: {}", res.status()));
    }
    let bytes = res.bytes().await.map_err(|e| e.to_string())?;
    Ok(Some(bytes.to_vec()))
}

fn decode_base64_audio(raw: &str) -> Result<Vec<u8>, String> {
    let stripped = match raw.split_once(',') {
        Some((_, rest)) if raw.starts_with("data:") => rest,
        _ => raw,
    };
    STANDARD.decode(stripped).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn strips_frontend_reading_settings_from_custom_fields() {
        let custom = json!({
            "fontSize": "xlarge",
            "lineHeight": 2.1,
            "paragraphSpacing": 1.6,
            "preset": "custom",
            "readingRuler": true,
            "voice": "alloy",
        })
        .as_object()
        .unwrap()
        .clone();
        let sanitized = sanitize_tts_custom_fields(custom);
        assert_eq!(
            sanitized,
            json!({ "voice": "alloy" }).as_object().unwrap().clone()
        );
    }

    #[test]
    fn strips_reserved_speech_fields_from_custom_fields() {
        let custom = json!({ "input": "other text", "model": "other", "speed": 1.1 })
            .as_object()
            .unwrap()
            .clone();
        let sanitized = sanitize_tts_custom_fields(custom);
        assert_eq!(
            sanitized,
            json!({ "speed": 1.1 }).as_object().unwrap().clone()
        );
    }
}
