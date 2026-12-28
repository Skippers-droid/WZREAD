use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
pub struct ClientFrame {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub payload: serde_json::Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerFrame {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload: Option<serde_json::Value>,
}

impl ServerFrame {
    pub fn push(kind: &str, payload: serde_json::Value) -> String {
        serde_json::to_string(&Self {
            id: None,
            kind: kind.to_string(),
            payload: Some(payload),
        })
        .unwrap_or_default()
    }

    pub fn reply(
        id: Option<String>,
        kind: &str,
        payload: Option<serde_json::Value>,
    ) -> String {
        serde_json::to_string(&Self {
            id,
            kind: kind.to_string(),
            payload,
        })
        .unwrap_or_default()
    }

    pub fn error(id: Option<String>, code: &str, message: &str) -> String {
        serde_json::to_string(&Self {
            id,
            kind: "error".to_string(),
            payload: Some(serde_json::json!({
                "code": code,
                "message": message,
            })),
        })
        .unwrap_or_default()
    }
}
