use crate::hlc;
use crate::{ChangeOp, ChangeRecord, DeletionTombstone};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RecordKey {
    pub table: String,
    pub record_id: String,
}

pub struct SyncState {
    changes: HashMap<RecordKey, (u64, String, ChangeOp, Option<serde_json::Value>)>,
    deletions: HashMap<RecordKey, (u64, String)>,
    device_id: String,
}

impl SyncState {
    pub fn new(device_id: String) -> Self {
        Self {
            changes: HashMap::new(),
            deletions: HashMap::new(),
            device_id,
        }
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn apply_local(
        &mut self,
        table: &str,
        record_id: &str,
        op: ChangeOp,
        payload: Option<serde_json::Value>,
    ) -> ChangeRecord {
        let key = RecordKey {
            table: table.to_string(),
            record_id: record_id.to_string(),
        };
        let changed_at = hlc::next_changed_at();
        let record = ChangeRecord {
            table: table.to_string(),
            record_id: record_id.to_string(),
            op,
            payload: payload.clone(),
            changed_at,
            changed_by: self.device_id.clone(),
        };
        self.changes.insert(
            key.clone(),
            (changed_at, self.device_id.clone(), op, payload),
        );
        record
    }

    pub fn delete_local(&mut self, table: &str, record_id: &str) -> DeletionTombstone {
        let key = RecordKey {
            table: table.to_string(),
            record_id: record_id.to_string(),
        };
        let changed_at = hlc::next_changed_at();
        let tombstone = DeletionTombstone {
            table: table.to_string(),
            record_id: record_id.to_string(),
            changed_at,
            changed_by: self.device_id.clone(),
        };
        self.deletions
            .insert(key.clone(), (changed_at, self.device_id.clone()));
        self.changes.remove(&key);
        tombstone
    }

    pub fn merge_remote(&mut self, change: ChangeRecord) -> bool {
        let key = RecordKey {
            table: change.table.clone(),
            record_id: change.record_id.clone(),
        };

        match change.op {
            ChangeOp::Delete => {
                let _tombstone = DeletionTombstone {
                    table: change.table.clone(),
                    record_id: change.record_id.clone(),
                    changed_at: change.changed_at,
                    changed_by: change.changed_by.clone(),
                };
                let existing = self.deletions.get(&key);
                if existing.map_or(true, |(at, _)| hlc::is_newer(change.changed_at, *at)) {
                    self.deletions
                        .insert(key.clone(), (change.changed_at, change.changed_by.clone()));
                    self.changes.remove(&key);
                    return true;
                }
                return false;
            }
            _ => {
                if let Some((del_at, _)) = self.deletions.get(&key) {
                    if hlc::is_newer(*del_at, change.changed_at) {
                        return false;
                    }
                }
                let existing = self.changes.get(&key);
                if existing.map_or(true, |(at, _, _, _)| hlc::is_newer(change.changed_at, *at)) {
                    self.changes.insert(
                        key.clone(),
                        (
                            change.changed_at,
                            change.changed_by.clone(),
                            change.op,
                            change.payload,
                        ),
                    );
                    return true;
                }
                false
            }
        }
    }

    pub fn merge_deletion(&mut self, tombstone: DeletionTombstone) -> bool {
        let key = RecordKey {
            table: tombstone.table.clone(),
            record_id: tombstone.record_id.clone(),
        };
        let existing = self.deletions.get(&key);
        if existing.map_or(true, |(at, _)| hlc::is_newer(tombstone.changed_at, *at)) {
            self.deletions.insert(
                key.clone(),
                (tombstone.changed_at, tombstone.changed_by.clone()),
            );
            self.changes.remove(&key);
            true
        } else {
            false
        }
    }

    pub fn changes_since(&self, cursor: u64) -> Vec<ChangeRecord> {
        self.changes
            .iter()
            .filter(|(_, (at, _, _, _))| *at > cursor)
            .map(|(key, (at, by, op, payload))| ChangeRecord {
                table: key.table.clone(),
                record_id: key.record_id.clone(),
                op: *op,
                payload: payload.clone(),
                changed_at: *at,
                changed_by: by.clone(),
            })
            .collect()
    }

    pub fn deletions_since(&self, cursor: u64) -> Vec<DeletionTombstone> {
        self.deletions
            .iter()
            .filter(|(_, (at, _))| *at > cursor)
            .map(|(key, (at, by))| DeletionTombstone {
                table: key.table.clone(),
                record_id: key.record_id.clone(),
                changed_at: *at,
                changed_by: by.clone(),
            })
            .collect()
    }

    pub fn cursor(&self) -> u64 {
        self.changes
            .values()
            .map(|(at, _, _, _)| *at)
            .max()
            .or_else(|| self.deletions.values().map(|(at, _)| *at).max())
            .unwrap_or(0)
    }
}

pub fn merge_changes(
    local: &mut Vec<ChangeRecord>,
    remote: &[ChangeRecord],
) -> crate::merge::MergeResult {
    let mut applied = 0usize;
    let mut skipped = 0usize;
    let mut by_key: HashMap<(String, String), ChangeRecord> = HashMap::new();
    for c in local.iter() {
        by_key.insert((c.table.clone(), c.record_id.clone()), c.clone());
    }
    for r in remote {
        let key = (r.table.clone(), r.record_id.clone());
        let existing = by_key.get(&key);
        let newer = existing.map_or(true, |e| hlc::is_newer(r.changed_at, e.changed_at));
        if newer {
            by_key.insert(key, r.clone());
            applied += 1;
        } else {
            skipped += 1;
        }
    }
    local.clear();
    local.extend(by_key.into_values());
    MergeResult {
        applied,
        skipped,
        conflicts: 0,
    }
}

pub struct MergeResult {
    pub applied: usize,
    pub skipped: usize,
    pub conflicts: usize,
}
