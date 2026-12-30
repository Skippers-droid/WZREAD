use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeOp {
    #[serde(rename = "insert")]
    Insert,
    #[serde(rename = "update")]
    Update,
    #[serde(rename = "delete")]
    Delete,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangeRecord {
    pub table: String,
    pub record_id: String,
    pub op: ChangeOp,
    pub payload: Option<Value>,
    pub changed_at: u64,
    pub changed_by: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeletionTombstone {
    pub table: String,
    pub record_id: String,
    pub changed_at: u64,
    pub changed_by: String,
}

pub fn upsert(
    table: &str,
    record_id: &str,
    changed_at: u64,
    changed_by: &str,
    payload: Value,
) -> ChangeRecord {
    ChangeRecord {
        table: table.to_string(),
        record_id: record_id.to_string(),
        op: ChangeOp::Update,
        payload: Some(payload),
        changed_at,
        changed_by: changed_by.to_string(),
    }
}

pub fn deletion(table: &str, record_id: &str, changed_at: u64, changed_by: &str) -> ChangeRecord {
    ChangeRecord {
        table: table.to_string(),
        record_id: record_id.to_string(),
        op: ChangeOp::Delete,
        payload: None,
        changed_at,
        changed_by: changed_by.to_string(),
    }
}

pub fn tombstone(
    table: &str,
    record_id: &str,
    changed_at: u64,
    changed_by: &str,
) -> DeletionTombstone {
    DeletionTombstone {
        table: table.to_string(),
        record_id: record_id.to_string(),
        changed_at,
        changed_by: changed_by.to_string(),
    }
}

pub fn change_id(table: &str, record_id: &str) -> String {
    format!("{}::{}", table, record_id)
}
