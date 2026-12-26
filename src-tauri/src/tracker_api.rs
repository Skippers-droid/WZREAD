use anyhow::{anyhow, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

pub const MANGAKA_BASE_URL: &str = "https://api.mangabaka.org";
pub const MANGAUPDATES_BASE_URL: &str = "https://api.mangaupdates.com/v1";
pub const MANGAKA_MY_PATH: &str = "/my";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackerConfig {
    pub name: String,
    pub api_key: Option<String>,
    pub api_key_2: Option<String>,
    pub enabled: bool,
}

pub struct SettingsController {
    config_dir: PathBuf,
}

impl SettingsController {
    pub fn new(config_dir: PathBuf) -> Self {
        Self { config_dir }
    }

    fn section_path(&self, section: &str) -> PathBuf {
        self.config_dir.join(format!("{}.json", section))
    }

    pub fn load_section(&self, section: &str) -> Result<HashMap<String, serde_json::Value>> {
        let path = self.section_path(section);
        if !path.exists() {
            return Ok(HashMap::new());
        }
        let content = fs::read_to_string(&path).map_err(|e| anyhow!(e.to_string()))?;
        serde_json::from_str(&content).map_err(|e| anyhow!(e.to_string()))
    }

    pub fn save_section(
        &self,
        section: &str,
        data: &HashMap<String, serde_json::Value>,
    ) -> Result<()> {
        let path = self.section_path(section);
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let json = serde_json::to_string_pretty(data).map_err(|e| anyhow!(e.to_string()))?;
        fs::write(&path, json).map_err(|e| anyhow!(e.to_string()))
    }

    pub fn set_section_value(
        &self,
        section: &str,
        key: &str,
        value: serde_json::Value,
    ) -> Result<()> {
        let mut data = self.load_section(section)?;
        data.insert(key.to_string(), value);
        self.save_section(section, &data)
    }

    pub fn get_section_value(&self, section: &str, key: &str) -> Result<Option<serde_json::Value>> {
        let data = self.load_section(section)?;
        Ok(data.get(key).cloned())
    }
}

impl Default for SettingsController {
    fn default() -> Self {
        let config_dir = dirs::config_dir()
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
            .join("wzread");
        Self::new(config_dir)
    }
}

static TRACKER_HTTP_CLIENT: OnceLock<Client> = OnceLock::new();

fn tracker_client() -> Client {
    TRACKER_HTTP_CLIENT
        .get_or_init(|| {
            Client::builder()
                .user_agent(
                    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36",
                )
                .build()
                .unwrap_or_else(|_| Client::new())
        })
        .clone()
}

pub fn mangabaka_my_url(sub_path: &str) -> String {
    format!(
        "{}{}/{}",
        MANGAKA_BASE_URL,
        MANGAKA_MY_PATH.trim_start_matches('/'),
        sub_path.trim_start_matches('/')
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MangabakaSeriesInfo {
    pub series_id: i64,
    pub latest_chapter: Option<i64>,
    pub total_chapters: Option<i64>,
    pub status: Option<String>,
    pub year: Option<String>,
    pub last_updated_at: Option<String>,
    pub days_since_update: Option<i64>,
}

fn api_error_message(body: &serde_json::Value, fallback: &str) -> String {
    body.get("message")
        .and_then(|v| v.as_str())
        .unwrap_or(fallback)
        .to_string()
}

fn find_latest_chapter(value: &serde_json::Value) -> Option<i64> {
    match value {
        serde_json::Value::Object(map) => {
            if let Some(n) = map.get("latest_chapter").and_then(|v| v.as_i64()) {
                return Some(n);
            }
            for v in map.values() {
                if let Some(n) = find_latest_chapter(v) {
                    return Some(n);
                }
            }
            None
        }
        serde_json::Value::Array(items) => items.iter().find_map(find_latest_chapter),
        _ => None,
    }
}

async fn send_json(req: reqwest::RequestBuilder) -> Result<(u16, serde_json::Value), String> {
    let resp = req
        .send()
        .await
        .map_err(|e| format!("MangaBaka request failed: {}", e))?;
    let status = resp.status().as_u16();
    let text = resp
        .text()
        .await
        .map_err(|e| format!("MangaBaka request failed: {}", e))?;
    let json: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
    Ok((status, json))
}

pub async fn verify_mangabaka_key(api_key: &str) -> Result<serde_json::Value, String> {
    let client = tracker_client();
    let (status, body) = send_json(
        client
            .get(format!("{}/v2/my/profile", MANGAKA_BASE_URL))
            .header("x-api-key", api_key),
    )
    .await?;
    if status == 200 {
        Ok(body.get("data").cloned().unwrap_or(body))
    } else {
        Err(api_error_message(&body, "MangaBaka rejected the API key"))
    }
}

pub async fn match_mangabaka_series_id(title: &str) -> Result<Option<i64>, String> {
    let client = tracker_client();
    let (status, body) = send_json(
        client
            .get(format!("{}/v2/series/match", MANGAKA_BASE_URL))
            .query(&[("q", title)]),
    )
    .await?;
    if status != 200 {
        return Err(api_error_message(&body, "MangaBaka series match failed"));
    }
    Ok(body
        .get("data")
        .and_then(|d| d.as_array())
        .and_then(|a| a.first())
        .and_then(|s| s.get("id"))
        .and_then(|v| v.as_i64()))
}

pub async fn get_library_entry(
    api_key: &str,
    series_id: i64,
) -> Result<Option<serde_json::Value>, String> {
    let client = tracker_client();
    let (status, body) = send_json(
        client
            .get(format!("{}/v1/my/library/{}", MANGAKA_BASE_URL, series_id))
            .header("x-api-key", api_key),
    )
    .await?;
    match status {
        200 => Ok(Some(body.get("data").cloned().unwrap_or(body))),
        404 => Ok(None),
        _ => Err(api_error_message(
            &body,
            "Failed to read MangaBaka library entry",
        )),
    }
}

pub async fn upsert_library_entry(
    api_key: &str,
    series_id: i64,
    payload: &serde_json::Value,
) -> Result<serde_json::Value, String> {
    let client = tracker_client();
    let url = format!("{}/v1/my/library/{}", MANGAKA_BASE_URL, series_id);
    let exists = get_library_entry(api_key, series_id).await?.is_some();
    let builder = if exists {
        client.patch(&url)
    } else {
        client.post(&url)
    };
    let (status, body) = send_json(builder.header("x-api-key", api_key).json(payload)).await?;
    if status == 200 || status == 201 {
        Ok(body.get("data").cloned().unwrap_or(body))
    } else {
        Err(api_error_message(
            &body,
            "Failed to upload tracking data to MangaBaka",
        ))
    }
}

pub async fn get_mangabaka_series_info(series_id: i64) -> Result<MangabakaSeriesInfo, String> {
    let client = tracker_client();
    let (status, body) =
        send_json(client.get(format!("{}/v1/series/{}", MANGAKA_BASE_URL, series_id))).await?;
    if status != 200 {
        return Err(api_error_message(
            &body,
            "Failed to load MangaBaka series data",
        ));
    }
    let data = body.get("data").cloned().unwrap_or(body);
    let last_updated_at = data
        .get("last_updated_at")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let days_since_update = last_updated_at.as_ref().and_then(|s| {
        chrono::DateTime::parse_from_rfc3339(s).ok().map(|t| {
            chrono::Utc::now()
                .signed_duration_since(t.with_timezone(&chrono::Utc))
                .num_days()
        })
    });
    Ok(MangabakaSeriesInfo {
        series_id,
        latest_chapter: find_latest_chapter(&data),
        total_chapters: data.get("total_chapters").and_then(|v| v.as_i64()),
        status: data
            .get("status")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        year: data.get("year").and_then(|v| match v {
            serde_json::Value::String(s) => Some(s.clone()),
            serde_json::Value::Number(n) => Some(n.to_string()),
            _ => None,
        }),
        last_updated_at,
        days_since_update,
    })
}

pub async fn fetch_mangabaka_library(api_key: &str) -> Result<Vec<serde_json::Value>, String> {
    let client = tracker_client();
    let mut entries: Vec<serde_json::Value> = Vec::new();
    let mut page: u32 = 1;
    const LIMIT: u32 = 100;
    loop {
        let (status, body) = send_json(
            client
                .get(format!("{}/v2/my/library", MANGAKA_BASE_URL))
                .header("x-api-key", api_key)
                .query(&[
                    ("page", page.to_string()),
                    ("limit", LIMIT.to_string()),
                    ("schema", "full".to_string()),
                ]),
        )
        .await?;
        if status != 200 {
            return Err(api_error_message(
                &body,
                "Failed to fetch MangaBaka library",
            ));
        }
        let page_data = body
            .get("data")
            .and_then(|d| d.as_array())
            .cloned()
            .unwrap_or_default();
        entries.extend(page_data.iter().cloned());
        let no_more = body
            .get("pagination")
            .and_then(|p| p.get("next"))
            .map(|v| v.is_null())
            .unwrap_or(true);
        if page_data.is_empty() || no_more {
            break;
        }
        page += 1;
    }
    Ok(entries)
}
