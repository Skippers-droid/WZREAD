use serde_json::{json, Value};

use crate::accounts;
use crate::db::{DbConn, DbPool};
use crate::services::SettingsService;

fn endpoint(url: &str) -> String {
    let base = url.trim().trim_end_matches('/');
    if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{}/chat/completions", base)
    }
}

pub async fn translate_text(
    pool: &DbPool,
    text: &str,
    from: &str,
    to: &str,
    api_url: &str,
    api_key: &str,
    model: &str,
) -> Result<Value, String> {
    let source = text.trim();
    if source.is_empty() {
        return Ok(json!({ "translated": "" }));
    }
    let mut url = api_url.trim().to_string();
    let mut model_name = model.trim().to_string();
    let mut key = api_key.trim().to_string();
    if url.is_empty() || model_name.is_empty() || key.is_empty() {
        let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
        let novel = SettingsService::get_setting::<Value>(&conn, "novel_reading_setting")
            .ok()
            .flatten()
            .unwrap_or(Value::Null);
        if url.is_empty() {
            url = novel
                .get("translateApiUrl")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .trim()
                .to_string();
        }
        if url.is_empty() {
            let comic = SettingsService::get_setting::<Value>(&conn, "comic_reading_setting")
                .ok()
                .flatten()
                .unwrap_or(Value::Null);
            url = comic
                .get("translateApiUrl")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .trim()
                .to_string();
        }
        if model_name.is_empty() {
            model_name = novel
                .get("translateModel")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .trim()
                .to_string();
        }
        if model_name.is_empty() {
            let comic = SettingsService::get_setting::<Value>(&conn, "comic_reading_setting")
                .ok()
                .flatten()
                .unwrap_or(Value::Null);
            model_name = comic
                .get("translateModel")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .trim()
                .to_string();
        }
        if key.is_empty() {
            key = accounts::sensitive_get(pool, "comic_translate_api_key").unwrap_or_default();
        }
        if key.is_empty() {
            key = accounts::sensitive_get(pool, "novel_translate_api_key").unwrap_or_default();
        }
    }
    if url.is_empty() {
        return Err("No translation API URL configured".to_string());
    }
    if model_name.is_empty() {
        return Err("No translation model configured".to_string());
    }

    let target = if to.trim().is_empty() { "English" } else { to.trim() };
    let instruction = if from.trim().is_empty() {
        format!(
            "Translate the following paragraph to {}. Reply ONLY with the translated paragraph.",
            target
        )
    } else {
        format!(
            "Translate the following paragraph from {} to {}. Reply ONLY with the translated paragraph.",
            from.trim(),
            target
        )
    };
    let body = json!({
        "model": model_name,
        "temperature": 0.1,
        "max_tokens": 2048,
        "messages": [
            { "role": "user", "content": format!("{}\n\n{}", instruction, source) }
        ],
    });

    let client = crate::http_client::get_client(pool);
    let mut request = client.post(endpoint(&url)).json(&body);
    if !key.is_empty() {
        request = request.bearer_auth(&key);
    }
    let response = request
        .send()
        .await
        .map_err(|e| format!("Translation request failed: {}", e))?;
    let status = response.status();
    let raw: Value = response.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        let message = raw
            .pointer("/error/message")
            .and_then(|v| v.as_str())
            .unwrap_or("Translation API error");
        return Err(format!("Translation API {}: {}", status.as_u16(), message));
    }
    let translated = raw
        .pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .trim()
        .to_string();
    if translated.is_empty() {
        return Err("Empty translation".to_string());
    }
    Ok(json!({ "translated": translated }))
}
