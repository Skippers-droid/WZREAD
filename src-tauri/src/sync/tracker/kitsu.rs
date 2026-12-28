use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const KITSU_BASE_URL: &str = "https://kitsu.app/api/edge";
pub const KITSU_AUTH_URL: &str = "https://kitsu.app/api/oauth/token";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KitsuManga {
    pub id: Option<String>,
    pub canonical_title: Option<String>,
    pub subtype: Option<String>,
    pub status: Option<String>,
    pub chapter_count: Option<i64>,
    pub synopsis: Option<String>,
    pub poster_image: Option<Value>,
}

fn api_error_message(body: &serde_json::Value, fallback: &str) -> String {
    body.pointer("/errors/0/detail")
        .or_else(|| body.pointer("/errors/0/title"))
        .or_else(|| body.get("error"))
        .or_else(|| body.get("error_description"))
        .and_then(|v| v.as_str())
        .unwrap_or(fallback)
        .to_string()
}

async fn send_json(req: reqwest::RequestBuilder) -> Result<(u16, serde_json::Value), String> {
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Kitsu request failed: {}", e))?;
    let status = resp.status().as_u16();
    let text = resp
        .text()
        .await
        .map_err(|e| format!("Kitsu request failed: {}", e))?;
    let json: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
    Ok((status, json))
}

fn jsonapi_headers(req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    req.header("Accept", "application/vnd.api+json")
        .header("Content-Type", "application/vnd.api+json")
}

pub async fn login(username: &str, password: &str) -> Result<String, String> {
    let client = reqwest::Client::new();
    let body = serde_json::json!({
        "grant_type": "password",
        "username": username,
        "password": password,
    });

    let (status, body) = send_json(
        client
            .post(KITSU_AUTH_URL)
            .header("User-Agent", "WZRead/1.0.0")
            .json(&body),
    )
    .await?;

    if status == 200 {
        let token = body
            .get("access_token")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if token.is_empty() {
            Err("No access token returned".to_string())
        } else {
            Ok(token)
        }
    } else {
        Err(api_error_message(&body, "Kitsu login failed"))
    }
}

pub async fn current_user_id(token: &str) -> Result<String, String> {
    let client = reqwest::Client::new();
    let (status, body) = send_json(
        jsonapi_headers(
            client
                .get(format!("{}/users", KITSU_BASE_URL))
                .header("User-Agent", "WZRead/1.0.0")
                .header("Authorization", format!("Bearer {}", token))
                .query(&[("filter[self]", "true")]),
        ),
    )
    .await?;

    if status != 200 {
        return Err(api_error_message(&body, "Failed to load Kitsu profile"));
    }

    body.pointer("/data/0/id")
        .and_then(|v| {
            v.as_str()
                .map(|s| s.to_string())
                .or_else(|| v.as_i64().map(|n| n.to_string()))
        })
        .ok_or_else(|| "Kitsu profile has no user id".to_string())
}

pub async fn search_manga(query: &str, limit: i64) -> Result<Vec<KitsuManga>, String> {
    let client = reqwest::Client::new();
    let (status, body) = send_json(
        jsonapi_headers(
            client
                .get(format!("{}/manga", KITSU_BASE_URL))
                .header("User-Agent", "WZRead/1.0.0")
                .query(&[("filter[text]", query), ("page[limit]", &limit.to_string())]),
        ),
    )
    .await?;

    if status != 200 {
        return Err(api_error_message(&body, "Kitsu manga search failed"));
    }

    let data = body
        .get("data")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    Ok(data
        .iter()
        .map(|node| {
            let attrs = node.get("attributes").cloned().unwrap_or(Value::Null);
            KitsuManga {
                id: node
                    .get("id")
                    .and_then(|v| v.as_str().map(|s| s.to_string())),
                canonical_title: attrs
                    .get("canonicalTitle")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                subtype: attrs
                    .get("subtype")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                status: attrs
                    .get("status")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                chapter_count: attrs.get("chapterCount").and_then(|v| v.as_i64()),
                synopsis: attrs
                    .get("synopsis")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                poster_image: attrs.get("posterImage").cloned(),
            }
        })
        .collect())
}

pub async fn upsert_library_entry(
    token: &str,
    user_id: &str,
    manga_id: &str,
    status: &str,
    progress: Option<i64>,
) -> Result<Value, String> {
    let client = reqwest::Client::new();
    let auth = format!("Bearer {}", token);

    let (find_status, existing) = send_json(
        jsonapi_headers(
            client
                .get(format!("{}/library-entries", KITSU_BASE_URL))
                .header("User-Agent", "WZRead/1.0.0")
                .header("Authorization", &auth)
                .query(&[
                    ("filter[userId]", user_id),
                    ("filter[manga_id]", manga_id),
                    ("filter[kind]", "manga"),
                    ("page[limit]", "1"),
                ]),
        ),
    )
    .await?;

    if find_status != 200 {
        return Err(api_error_message(
            &existing,
            "Failed to look up Kitsu library entry",
        ));
    }

    let entry_id = existing
        .pointer("/data/0/id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let mut attributes = serde_json::json!({ "status": status });
    if let Some(p) = progress {
        attributes["progress"] = serde_json::json!(p);
    }

    if let Some(entry_id) = entry_id {
        let payload = serde_json::json!({
            "data": {
                "id": entry_id,
                "type": "libraryEntries",
                "attributes": attributes,
            }
        });
        let (update_status, body) = send_json(
            jsonapi_headers(
                client
                    .patch(format!("{}/library-entries/{}", KITSU_BASE_URL, entry_id))
                    .header("User-Agent", "WZRead/1.0.0")
                    .header("Authorization", &auth)
                    .json(&payload),
            ),
        )
        .await?;
        if update_status == 200 || update_status == 201 {
            Ok(body)
        } else {
            Err(api_error_message(
                &body,
                "Failed to update Kitsu library entry",
            ))
        }
    } else {
        let payload = serde_json::json!({
            "data": {
                "type": "libraryEntries",
                "attributes": attributes,
                "relationships": {
                    "user": { "data": { "type": "users", "id": user_id } },
                    "manga": { "data": { "type": "manga", "id": manga_id } },
                },
            }
        });
        let (create_status, body) = send_json(
            jsonapi_headers(
                client
                    .post(format!("{}/library-entries", KITSU_BASE_URL))
                    .header("User-Agent", "WZRead/1.0.0")
                    .header("Authorization", &auth)
                    .json(&payload),
            ),
        )
        .await?;
        if create_status == 200 || create_status == 201 {
            Ok(body)
        } else {
            Err(api_error_message(
                &body,
                "Failed to create Kitsu library entry",
            ))
        }
    }
}
