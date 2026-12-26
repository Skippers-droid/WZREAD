use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct UserSettings {
    pub user_agent: String,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}
