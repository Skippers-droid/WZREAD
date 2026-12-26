use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MANGAUPDATES_BASE_URL: &str = "https://api.mangaupdates.com/v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MangaUpdatesConfig {
    pub username: Option<String>,
    pub session_token: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MangaUpdatesSeriesResult {
    pub result: Option<Vec<MangaUpdatesSeries>>,
    pub total: Option<i64>,
    pub perpage: Option<i64>,
    pub has_more: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MangaUpdatesSeries {
    pub id: Option<i64>,
    pub title: Option<String>,
    pub alt_title: Option<String>,
    pub author: Option<String>,
    pub artist: Option<String>,
    pub artist_credit: Option<String>,
    pub description: Option<String>,
    pub status: Option<String>,
    pub publisher: Option<String>,
    pub demographic: Option<String>,
    pub language: Option<String>,
    pub content_rating: Option<String>,
    pub year: Option<i64>,
    pub community_rating: Option<f64>,
    pub bayesian_rating: Option<f64>,
    pub follows: Option<i64>,
    pub views: Option<i64>,
    pub covers: Option<Value>,
    pub last_update: Option<String>,
    pub links: Option<Value>,
    pub thread_id: Option<i64>,
    pub slug: Option<String>,
    pub nsfw: Option<bool>,
    pub official_english: Option<bool>,
    pub completed: Option<bool>,
}

fn api_error_message(body: &serde_json::Value, fallback: &str) -> String {
    body.get("message")
        .and_then(|v| v.as_str())
        .unwrap_or(fallback)
        .to_string()
}

async fn send_json(req: reqwest::RequestBuilder) -> Result<(u16, serde_json::Value), String> {
    let resp = req
        .send()
        .await
        .map_err(|e| format!("MangaUpdates request failed: {}", e))?;
    let status = resp.status().as_u16();
    let text = resp
        .text()
        .await
        .map_err(|e| format!("MangaUpdates request failed: {}", e))?;
    let json: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
    Ok((status, json))
}

pub async fn search_series(
    query: &str,
    limit: Option<i64>,
) -> Result<MangaUpdatesSeriesResult, String> {
    let client = reqwest::Client::new();
    let body = serde_json::json!({
        "search": query,
        "perpage": limit.unwrap_or(10),
        "page": 1
    });

    let (status, body) = send_json(
        client
            .post(format!("{}/series/search", MANGAUPDATES_BASE_URL))
            .header("User-Agent", "WZRead/1.0.0")
            .json(&body),
    )
    .await?;

    if status == 200 {
        Ok(serde_json::from_value(body).map_err(|e| e.to_string())?)
    } else {
        Err(api_error_message(
            &body,
            "MangaUpdates series search failed",
        ))
    }
}

pub async fn get_series(series_id: i64) -> Result<MangaUpdatesSeries, String> {
    let client = reqwest::Client::new();
    let (status, body) = send_json(
        client
            .get(format!("{}/series/{}", MANGAUPDATES_BASE_URL, series_id))
            .header("User-Agent", "WZRead/1.0.0"),
    )
    .await?;

    if status == 200 {
        let data = body
            .get("data")
            .and_then(|d| d.as_array())
            .and_then(|a| a.first());
        match data {
            Some(v) => Ok(serde_json::from_value(v.clone()).map_err(|e| e.to_string())?),
            None => Err("Series not found".to_string()),
        }
    } else {
        Err(api_error_message(
            &body,
            "Failed to load MangaUpdates series",
        ))
    }
}

pub async fn login(username: &str, password: &str) -> Result<String, String> {
    let client = reqwest::Client::new();
    let body = serde_json::json!({
        "username": username,
        "password": password,
    });

    let (status, body) = send_json(
        client
            .put(format!("{}/account/login", MANGAUPDATES_BASE_URL))
            .header("User-Agent", "WZRead/1.0.0")
            .json(&body),
    )
    .await?;

    if status == 200 {
        let session = body
            .get("session")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if session.is_empty() {
            Err("No session token returned".to_string())
        } else {
            Ok(session)
        }
    } else {
        Err(api_error_message(&body, "MangaUpdates login failed"))
    }
}

pub async fn update_user_series(
    session_token: &str,
    series_id: i64,
    status: &str,
    volumes_read: Option<i64>,
    chapters_read: Option<i64>,
    score: Option<f64>,
) -> Result<Value, String> {
    let client = reqwest::Client::new();
    let mut body = serde_json::json!({
        "manga_id": series_id,
        "status": status,
    });
    if let Some(v) = volumes_read {
        body["volumes_read"] = serde_json::json!(v);
    }
    if let Some(v) = chapters_read {
        body["chapters_read"] = serde_json::json!(v);
    }
    if let Some(v) = score {
        body["score"] = serde_json::json!(v);
    }

    let (status, body) = send_json(
        client
            .post(format!("{}/user/series", MANGAUPDATES_BASE_URL))
            .header("User-Agent", "WZRead/1.0.0")
            .header("Authorization", format!("Bearer {}", session_token))
            .json(&body),
    )
    .await?;

    if status == 200 || status == 201 {
        Ok(body)
    } else {
        Err(api_error_message(
            &body,
            "Failed to update MangaUpdates reading list",
        ))
    }
}
