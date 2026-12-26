use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Source {
    pub id: i64,
    pub source_name: String,
    pub source_link: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_cover: Option<String>,
    pub is_active: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SourceWithExtensions {
    pub id: i64,
    pub source_name: String,
    pub source_link: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_cover: Option<String>,
    pub is_active: bool,
    pub created_at: String,
    pub updated_at: String,
    pub loaded_extensions: Option<String>,
    pub loaded_extensions_active: Option<String>,
    pub loaded_extension_ids: Option<String>,
    pub download_statuses: Option<String>,
}
