use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct LoadedExtension {
    pub id: i64,
    pub source_id: i64,
    pub extension_name: String,
    pub extension_description: Option<String>,
    pub extension_id: Option<String>,
    pub is_active: bool,

    pub version: Option<String>,
    pub download_status: String,
    pub loaded_at: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Manifest {
    pub extensions: Vec<ManifestExtension>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct ManifestExtension {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(rename = "scriptPath")]
    #[serde(default)]
    pub script_path: Option<String>,
    #[serde(rename = "executable")]
    #[serde(default)]
    pub executable_path: Option<String>,
    #[serde(rename = "wasmPath")]
    #[serde(default)]
    pub wasm_path: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default, alias = "category")]
    pub kind: Option<String>,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub site: Option<String>,
    #[serde(default)]
    pub sites: Option<Vec<String>>,
    #[serde(default)]
    pub jar_url: Option<String>,
    #[serde(default, rename = "contentWarning")]
    pub content_warning: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ExtensionInfo {
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    #[serde(default = "default_extension_kind")]
    pub kind: String,
    #[serde(default)]
    pub site: Option<String>,
    #[serde(default)]
    pub sites: Option<Vec<String>>,
}

pub fn default_extension_kind() -> String {
    "comic".to_string()
}

pub fn normalize_extension_kind(kind: Option<&str>) -> String {
    match kind.map(|k| k.trim().to_lowercase()).as_deref() {
        Some("novel") => "novel".to_string(),
        Some("anime") => "anime".to_string(),
        _ => "comic".to_string(),
    }
}

pub fn default_stream_type() -> String {
    "sub".to_string()
}

pub fn manifest_kind(ext: &ManifestExtension) -> String {
    normalize_extension_kind(ext.kind.as_deref())
}

pub fn manifest_extension_type(ext: &ManifestExtension) -> String {
    if ext.jar_url.as_deref().map(|u| !u.trim().is_empty()).unwrap_or(false) {
        "suwayomi".to_string()
    } else {
        "wzextension".to_string()
    }
}

#[allow(dead_code)]
#[derive(Debug, Serialize, Deserialize)]
pub struct ExtensionSourceResult {
    pub success: bool,
    pub source_path: String,
    pub extensions: Vec<ExtensionListItem>,
    pub active_extension: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ExtensionListItem {
    pub name: String,
    pub id: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub cover: Option<String>,
    pub is_active: bool,
    pub is_loaded: bool,
    pub download_status: String,
    pub source_name: String,
    #[serde(default)]
    pub source_id: Option<i64>,
    #[serde(default = "default_extension_kind")]
    pub kind: String,
    #[serde(default = "default_extension_type")]
    pub extension_type: String,
}

pub fn default_extension_type() -> String {
    "wzextension".to_string()
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ChapterImagesResult {
    pub images: Vec<String>,
    pub total: i64,
    pub page: i64,
    pub per_page: i64,
    pub has_more: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct NovelChapterResult {
    pub slug: String,
    pub number: i64,
    pub title: String,
    pub text: String,
    pub paragraphs: Vec<String>,
    pub is_locked: bool,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct EpisodeStream {
    pub url: String,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_stream_type", rename = "type")]
    pub type_: String,
    #[serde(default)]
    pub headers: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub subtitles: Vec<SubtitleTrack>,
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub quality: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SubtitleTrack {
    pub url: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub language: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct EpisodeStreamsResult {
    pub streams: Vec<EpisodeStream>,
    pub total: i64,
}
