use rusqlite::Transaction;
use serde_json::Value;

use crate::{ChangeOp, ChangeRecord, DeletionTombstone, SyncState};

pub fn get_device_id(conn: &rusqlite::Connection) -> Result<String, String> {
    let id: String = conn
        .query_row("SELECT device_id FROM sync_meta LIMIT 1", [], |row| {
            row.get(0)
        })
        .map_err(|e| e.to_string())?;
    Ok(id)
}

pub fn get_device_name(conn: &rusqlite::Connection) -> Result<String, String> {
    let name: String = conn
        .query_row("SELECT device_name FROM sync_meta LIMIT 1", [], |row| {
            row.get(0)
        })
        .map_err(|e| e.to_string())?;
    Ok(name)
}

pub fn get_last_sync(conn: &rusqlite::Connection) -> Result<Option<String>, String> {
    let ts: Option<String> = conn
        .query_row("SELECT last_sync_at FROM sync_meta LIMIT 1", [], |row| {
            row.get(0)
        })
        .ok();
    Ok(ts)
}

pub fn get_last_sync_cursor(conn: &rusqlite::Connection) -> Result<u64, String> {
    let cur: Result<Option<i64>, rusqlite::Error> = conn.query_row(
        "SELECT MAX(changed_at) FROM (
            SELECT changed_at FROM comics UNION ALL
            SELECT changed_at FROM reading_history_ext UNION ALL
            SELECT changed_at FROM tracked_manga
        )",
        [],
        |row| row.get(0),
    );
    let cur = cur.ok().flatten();
    Ok(cur.unwrap_or(0) as u64)
}

pub fn load_sync_state(conn: &rusqlite::Connection, device_id: &str) -> Result<SyncState, String> {
    let mut state = SyncState::new(device_id.to_string());
    load_comics_changes(conn, &mut state)?;
    load_history_changes(conn, &mut state)?;
    load_tracked_changes(conn, &mut state)?;
    load_deletions(conn, &mut state)?;
    Ok(state)
}

fn load_comics_changes(conn: &rusqlite::Connection, state: &mut SyncState) -> Result<(), String> {
    let mut stmt = conn
        .prepare("SELECT ext_id, title, author, status, cover, changed_at, changed_by FROM comics")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, String>(6)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    for row in rows {
        let (ext_id, title, author, status, cover, _changed_at, _changed_by) =
            row.map_err(|e| e.to_string())?;
        let payload = serde_json::json!({
            "title": title, "author": author, "status": status, "cover": cover
        });
        state.apply_local("comics", &ext_id, ChangeOp::Update, Some(payload));
    }
    Ok(())
}

fn load_history_changes(conn: &rusqlite::Connection, state: &mut SyncState) -> Result<(), String> {
    let mut stmt = conn
        .prepare("SELECT ext_id, history, changed_at, changed_by FROM reading_history_ext")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    for row in rows {
        let (ext_id, history, _changed_at, _changed_by) = row.map_err(|e| e.to_string())?;
        let payload = serde_json::json!({ "history": history });
        state.apply_local(
            "reading_history_ext",
            &ext_id,
            ChangeOp::Update,
            Some(payload),
        );
    }
    Ok(())
}

fn load_tracked_changes(conn: &rusqlite::Connection, state: &mut SyncState) -> Result<(), String> {
    let mut stmt = conn
        .prepare("SELECT ext_id, title, tracker_name, changed_at, changed_by FROM tracked_manga")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, String>(4)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    for row in rows {
        let (ext_id, title, tracker_name, _changed_at, _changed_by) =
            row.map_err(|e| e.to_string())?;
        let payload = serde_json::json!({ "title": title, "tracker_name": tracker_name });
        state.apply_local("tracked_manga", &ext_id, ChangeOp::Update, Some(payload));
    }
    Ok(())
}

fn load_deletions(conn: &rusqlite::Connection, state: &mut SyncState) -> Result<(), String> {
    let mut stmt = conn
        .prepare("SELECT table_name, record_id, changed_at, changed_by FROM sync_deletions")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    for row in rows {
        let (table, record_id, changed_at, changed_by) = row.map_err(|e| e.to_string())?;
        state.merge_deletion(DeletionTombstone {
            table,
            record_id,
            changed_at: changed_at as u64,
            changed_by,
        });
    }
    Ok(())
}

pub fn apply_change(tx: &Transaction, change: &ChangeRecord) -> Result<bool, String> {
    let stored: Option<i64> = match change.table.as_str() {
        "comics" => tx
            .query_row(
                "SELECT changed_at FROM comics WHERE ext_id = ?",
                [&change.record_id],
                |row| row.get(0),
            )
            .ok(),
        "reading_history_ext" => tx
            .query_row(
                "SELECT changed_at FROM reading_history_ext WHERE ext_id = ?",
                [&change.record_id],
                |row| row.get(0),
            )
            .ok(),
        "tracked_manga" => tx
            .query_row(
                "SELECT changed_at FROM tracked_manga WHERE ext_id = ?",
                [&change.record_id],
                |row| row.get(0),
            )
            .ok(),
        _ => None,
    };

    if let Some(stored_at) = stored {
        if change.changed_at <= stored_at as u64 {
            return Ok(false);
        }
    }

    let payload = change.payload.as_ref().unwrap_or(&Value::Null);
    match change.table.as_str() {
        "comics" => {
            tx.execute("INSERT OR REPLACE INTO comics (ext_id, title, author, status, cover, changed_at, changed_by) VALUES (?1,?2,?3,?4,?5,?6,?7)", rusqlite::params![
                change.record_id,
                payload.get("title").and_then(|v| v.as_str()).unwrap_or(""),
                payload.get("author").and_then(|v| v.as_str()).unwrap_or(""),
                payload.get("status").and_then(|v| v.as_str()).unwrap_or(""),
                payload.get("cover").and_then(|v| v.as_str()).unwrap_or(""),
                change.changed_at as i64,
                &change.changed_by,
            ]).map_err(|e| e.to_string())?;
        }
        "reading_history_ext" => {
            tx.execute("INSERT OR REPLACE INTO reading_history_ext (ext_id, history, changed_at, changed_by) VALUES (?1,?2,?3,?4)", rusqlite::params![
                change.record_id,
                payload.get("history").and_then(|v| v.as_str()).unwrap_or(""),
                change.changed_at as i64,
                &change.changed_by,
            ]).map_err(|e| e.to_string())?;
        }
        "tracked_manga" => {
            tx.execute("INSERT OR REPLACE INTO tracked_manga (ext_id, title, tracker_name, changed_at, changed_by) VALUES (?1,?2,?3,?4,?5)", rusqlite::params![
                change.record_id,
                payload.get("title").and_then(|v| v.as_str()).unwrap_or(""),
                payload.get("tracker_name").and_then(|v| v.as_str()).unwrap_or(""),
                change.changed_at as i64,
                &change.changed_by,
            ]).map_err(|e| e.to_string())?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

pub fn apply_deletion(tx: &Transaction, tombstone: &DeletionTombstone) -> Result<bool, String> {
    let stored: Option<i64> = tx
        .query_row(
            "SELECT changed_at FROM sync_deletions WHERE table_name = ?1 AND record_id = ?2",
            rusqlite::params![tombstone.table, tombstone.record_id],
            |row| row.get(0),
        )
        .ok();

    if let Some(stored_at) = stored {
        if tombstone.changed_at <= stored_at as u64 {
            return Ok(false);
        }
    }

    tx.execute(
        "INSERT OR REPLACE INTO sync_deletions (table_name, record_id, changed_at, changed_by) VALUES (?1,?2,?3,?4)",
        rusqlite::params![tombstone.table, tombstone.record_id, tombstone.changed_at as i64, &tombstone.changed_by],
    ).map_err(|e| e.to_string())?;
    match tombstone.table.as_str() {
        "comics" => {
            let _ = tx.execute(
                "DELETE FROM comics WHERE ext_id = ?",
                [&tombstone.record_id],
            );
        }
        "reading_history_ext" => {
            let _ = tx.execute(
                "DELETE FROM reading_history_ext WHERE ext_id = ?",
                [&tombstone.record_id],
            );
        }
        "tracked_manga" => {
            let _ = tx.execute(
                "DELETE FROM tracked_manga WHERE ext_id = ?",
                [&tombstone.record_id],
            );
        }
        _ => {}
    }
    Ok(true)
}
