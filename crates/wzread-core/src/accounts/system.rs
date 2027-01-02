use std::path::Path;
use std::sync::OnceLock;

use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::Value;

use crate::db::DbConn;
use crate::db::DbPool;


pub const HOST_SETTING_KEYS: &[&str] = &[
    "web_access_enabled",
    "web_port",
    "allow_unchecked_extension_sites",
    "sync_port",
    "sync_enabled",
    "max_frame_bytes_mb",
];

static SYSTEM_POOL: OnceLock<DbPool> = OnceLock::new();

pub fn is_host_setting(key: &str) -> bool {
    HOST_SETTING_KEYS.contains(&key)
}

pub fn init() -> anyhow::Result<()> {
    if SYSTEM_POOL.get().is_some() {
        return Ok(());
    }
    let db_path = crate::db::pool::system_db_path()?;
    let pool = crate::db::pool::init_system_pool(&db_path)?;
    ensure_schema(&pool)?;
    let root_path = crate::db::pool::get_db_path()?;
    migrate_accounts_from_root(&pool, &root_path)?;
    let _ = SYSTEM_POOL.set(pool);
    #[cfg(target_os = "android")]
    {
        if let Err(err) = ensure_local_account() {
            tracing::warn!("Failed to prepare local profile: {}", err);
        }
    }
    Ok(())
}

pub fn ensure_local_account() -> Result<i64, String> {
    let pool = pool()?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    if let Some(id) = read_meta(conn.conn(), "local_account_id").and_then(|s| s.parse::<i64>().ok()) {
        let exists: i64 = conn
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM accounts WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .unwrap_or(0);
        if exists > 0 {
            return Ok(id);
        }
    }
    conn.conn()
        .execute(
            "INSERT INTO accounts (name, avatar, salt, verifier, encrypted_profile, created_at, kdf)
             VALUES ('Local', '', '', '', '', ?1, 'local')",
            [chrono::Utc::now().to_rfc3339()],
        )
        .map_err(|e| e.to_string())?;
    let id = conn.conn().last_insert_rowid();
    write_meta(conn.conn(), "local_account_id", &id.to_string()).map_err(|e| e.to_string())?;
    let key = super::crypto::hex_encode(&super::crypto::random_key());
    write_meta(conn.conn(), "local_sensitive_key", &key).map_err(|e| e.to_string())?;
    Ok(id)
}

pub fn local_sensitive_key() -> Option<[u8; 32]> {
    let pool = pool().ok()?;
    let conn = DbConn::get(&pool).ok()?;
    let text = read_meta(conn.conn(), "local_sensitive_key")?;
    let bytes = super::crypto::hex_decode(&text)?;
    if bytes.len() != 32 {
        return None;
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&bytes);
    Some(key)
}

pub fn pool() -> Result<DbPool, String> {
    SYSTEM_POOL
        .get()
        .cloned()
        .ok_or_else(|| "Accounts store is unavailable".to_string())
}

pub fn ensure_schema(pool: &DbPool) -> anyhow::Result<()> {
    let conn = DbConn::get(pool)?;
    conn.conn().execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS accounts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            avatar TEXT NOT NULL DEFAULT '',
            salt TEXT NOT NULL,
            verifier TEXT NOT NULL,
            encrypted_profile TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL,
            kdf TEXT NOT NULL DEFAULT 'pbkdf2-sha256',
            db_key_wrapped TEXT NOT NULL DEFAULT '',
            recovery_key_wrapped TEXT NOT NULL DEFAULT ''
        );

        CREATE TABLE IF NOT EXISTS web_devices (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            token_hash TEXT NOT NULL UNIQUE,
            created_at TEXT NOT NULL,
            revoked INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS settings (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            key TEXT UNIQUE NOT NULL,
            value TEXT NOT NULL,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );

        CREATE TABLE IF NOT EXISTS system_meta (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS compat_packages (
            id TEXT PRIMARY KEY,
            path TEXT NOT NULL,
            installed_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );
        "#,
    )?;

    for (column, definition) in [
        ("kdf", "TEXT NOT NULL DEFAULT 'pbkdf2-sha256'"),
        ("db_key_wrapped", "TEXT NOT NULL DEFAULT ''"),
        ("recovery_key_wrapped", "TEXT NOT NULL DEFAULT ''"),
    ] {
        let exists: i64 = conn.conn().query_row(
            "SELECT COUNT(*) FROM pragma_table_info('accounts') WHERE name = ?1",
            [column],
            |row| row.get(0),
        )?;
        if exists == 0 {
            conn.conn().execute(
                &format!("ALTER TABLE accounts ADD COLUMN {} {}", column, definition),
                [],
            )?;
        }
    }

    Ok(())
}

fn read_meta(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row(
        "SELECT value FROM system_meta WHERE key = ?1",
        [key],
        |row| row.get(0),
    )
    .optional()
    .ok()
    .flatten()
}

fn write_meta(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO system_meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        rusqlite::params![key, value],
    )?;
    Ok(())
}

fn migrate_accounts_from_root(pool: &DbPool, root_path: &Path) -> anyhow::Result<()> {
    let conn = DbConn::get(pool)?;
    if read_meta(conn.conn(), "accounts_migrated_from_root").as_deref() == Some("1") {
        return Ok(());
    }
    if !root_path.exists() {
        write_meta(conn.conn(), "accounts_migrated_from_root", "1")?;
        return Ok(());
    }

    let root = Connection::open_with_flags(root_path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let has_accounts = table_exists(&root, "accounts");
    let has_devices = table_exists(&root, "web_devices");
    let has_settings = table_exists(&root, "settings");
    drop(root);

    if !has_accounts && !has_devices && !has_settings {
        write_meta(conn.conn(), "accounts_migrated_from_root", "1")?;
        return Ok(());
    }

    conn.conn()
        .execute("ATTACH DATABASE ?1 AS legacy", [root_path.to_string_lossy().as_ref()])?;
    let result = (|| -> anyhow::Result<()> {
        conn.conn().execute_batch("BEGIN IMMEDIATE")?;
        if has_accounts {
            conn.conn().execute_batch(
                "INSERT OR IGNORE INTO accounts
                    (id, name, avatar, salt, verifier, encrypted_profile, created_at)
                 SELECT id, name, avatar, salt, verifier, encrypted_profile, created_at
                 FROM legacy.accounts",
            )?;
        }
        if has_devices {
            conn.conn().execute_batch(
                "INSERT OR IGNORE INTO web_devices (id, name, token_hash, created_at, revoked)
                 SELECT id, name, token_hash, created_at, revoked FROM legacy.web_devices",
            )?;
        }
        if has_settings {
            for key in HOST_SETTING_KEYS {
                conn.conn().execute(
                    "INSERT OR IGNORE INTO settings (key, value)
                     SELECT key, value FROM legacy.settings WHERE key = ?1",
                    [key],
                )?;
            }
        }
        write_meta(conn.conn(), "accounts_migrated_from_root", "1")?;
        conn.conn().execute_batch("COMMIT")?;
        Ok(())
    })();
    if result.is_err() {
        let _ = conn.conn().execute_batch("ROLLBACK");
    }
    let _ = conn.conn().execute("DETACH DATABASE legacy", []);
    result
}

fn table_exists(conn: &Connection, table: &str) -> bool {
    conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |row| row.get::<_, i64>(0),
    )
    .map(|count| count > 0)
    .unwrap_or(false)
}

pub fn get_host_setting(key: &str) -> Result<Option<Value>, String> {
    if !is_host_setting(key) {
        return Err("Not a host setting".to_string());
    }
    let pool = pool()?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let raw: Option<String> = conn
        .conn()
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .optional()
        .map_err(|e| e.to_string())?;
    Ok(raw.map(|text| {
        serde_json::from_str::<Value>(&text).unwrap_or(Value::String(text))
    }))
}

pub fn set_host_setting(key: &str, value: &Value) -> Result<(), String> {
    if !is_host_setting(key) {
        return Err("Not a host setting".to_string());
    }
    let pool = pool()?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let encoded = serde_json::to_string(value).map_err(|e| e.to_string())?;
    conn.conn()
        .execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = CURRENT_TIMESTAMP",
            rusqlite::params![key, encoded],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn get_host_setting_string(key: &str) -> Option<String> {
    get_host_setting(key).ok().flatten().and_then(|value| match value {
        Value::String(text) => Some(text),
        Value::Null => None,
        other => Some(other.to_string()),
    })
}

pub fn get_host_setting_bool(key: &str) -> bool {
    get_host_setting(key)
        .ok()
        .flatten()
        .map(|value| match value {
            Value::Bool(b) => b,
            Value::String(s) => s == "true",
            Value::Number(n) => n.as_i64().unwrap_or(0) != 0,
            _ => false,
        })
        .unwrap_or(false)
}

pub fn get_host_setting_u16(key: &str) -> Option<u16> {
    get_host_setting(key).ok().flatten().and_then(|value| match value {
        Value::Number(n) => n.as_u64().map(|n| n as u16),
        Value::String(s) => s.trim().parse::<u16>().ok(),
        _ => None,
    })
}

pub const LEGACY_IMPORTED_META_KEY: &str = "legacy_root_imported_to";
pub const LEGACY_IMPORTED_AT_META_KEY: &str = "legacy_root_imported_at";

pub fn legacy_imported_to() -> Option<i64> {
    let pool = pool().ok()?;
    let conn = DbConn::get(&pool).ok()?;
    read_meta(conn.conn(), LEGACY_IMPORTED_META_KEY).and_then(|text| text.parse::<i64>().ok())
}

pub fn mark_legacy_imported(account_id: i64) -> Result<(), String> {
    let pool = pool()?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    write_meta(conn.conn(), LEGACY_IMPORTED_META_KEY, &account_id.to_string())
        .map_err(|e| e.to_string())?;
    write_meta(
        conn.conn(),
        LEGACY_IMPORTED_AT_META_KEY,
        &chrono::Utc::now().to_rfc3339(),
    )
    .map_err(|e| e.to_string())
}

pub fn legacy_root_path() -> Result<std::path::PathBuf, String> {
    crate::db::pool::get_db_path().map_err(|e| e.to_string())
}

pub fn legacy_root_has_data(path: &Path) -> bool {
    let Ok(conn) = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return false;
    };
    let mut total = 0i64;
    for table in [
        "comics",
        "source",
        "reading_history_ext",
        "library_chapters",
        "tags",
    ] {
        if !table_exists(&conn, table) {
            continue;
        }
        if let Ok(count) = conn.query_row(&format!("SELECT COUNT(*) FROM {}", table), [], |row| {
            row.get::<_, i64>(0)
        }) {
            total += count;
        }
    }
    if table_exists(&conn, "settings") {
        for key in ["app_initialized", "storage_dir"] {
            let found: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM settings WHERE key = ?1",
                    [key],
                    |row| row.get(0),
                )
                .unwrap_or(0);
            total += found;
        }
    }
    total > 0
}

pub fn legacy_root_counts(path: &Path) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    let Ok(conn) = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return Value::Object(map);
    };
    for table in [
        "comics",
        "source",
        "loaded_extension",
        "reading_history_ext",
        "reading_history",
        "library_chapters",
        "tags",
        "trackers",
        "tracked_manga",
        "settings",
    ] {
        if !table_exists(&conn, table) {
            continue;
        }
        let count: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {}", table), [], |row| {
                row.get(0)
            })
            .unwrap_or(0);
        map.insert(table.to_string(), Value::Number(count.into()));
    }
    Value::Object(map)
}

fn account_table_counts(conn: &Connection) -> Vec<(&'static str, i64)> {
    [
        "comics",
        "reading_history_ext",
        "reading_history",
        "tracked_manga",
        "library_chapters",
        "trackers",
        "tags",
    ]
    .into_iter()
    .filter_map(|table| {
        let count = conn
            .query_row(&format!("SELECT COUNT(*) FROM {}", table), [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap_or(0);
        Some((table, count))
    })
    .collect()
}

fn source_counts(conn: &Connection) -> Vec<(&'static str, i64)> {
    [
        "comics",
        "reading_history_ext",
        "reading_history",
        "tracked_manga",
        "library_chapters",
        "trackers",
        "tags",
    ]
    .into_iter()
    .filter_map(|table| {
        let count = conn
            .query_row(&format!("SELECT COUNT(*) FROM {}", table), [], |row| {
                row.get::<_, i64>(0)
            })
            .ok()?;
        Some((table, count))
    })
    .collect()
}

pub fn account_has_data(pool: &DbPool) -> bool {
    let Ok(conn) = DbConn::get(pool) else {
        return true;
    };
    let counts = account_table_counts(conn.conn());
    if counts.iter().any(|(_, count)| *count > 0) {
        return true;
    }
    let other_settings: i64 = conn
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM settings WHERE key NOT IN ('user_agent')",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0);
    other_settings > 0
}

pub fn import_legacy_root_into(pool: &DbPool) -> Result<serde_json::Value, String> {
    let root_path = legacy_root_path()?;
    if !root_path.exists() {
        return Err("No legacy data.db found".to_string());
    }
    if legacy_imported_to().is_some() {
        return Err("Legacy data has already been imported".to_string());
    }
    if account_has_data(pool) {
        return Err("Target profile already has data".to_string());
    }

    let source = Connection::open_with_flags(&root_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("Failed to open legacy data.db: {}", e))?;
    let before = source_counts(&source);

    {
        let mut conn = DbConn::get(pool).map_err(|e| e.to_string())?;
        let backup = rusqlite::backup::Backup::new(&source, conn.conn_mut())
            .map_err(|e| format!("Backup start failed: {}", e))?;
        backup
            .run_to_completion(64, std::time::Duration::from_millis(10), None)
            .map_err(|e| format!("Backup failed: {}", e))?;
    }
    drop(source);

    {
        let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
        crate::db::migrations::run_migrations(conn.conn())
            .map_err(|e| format!("Migration failed: {}", e))?;
    }

    let dest_conn = DbConn::get(pool).map_err(|e| e.to_string())?;
    let after = account_table_counts(dest_conn.conn());
    drop(dest_conn);

    let mut mismatched = Vec::new();
    for (table, source_count) in &before {
        let dest_count = after
            .iter()
            .find(|(name, _)| name == table)
            .map(|(_, count)| *count)
            .unwrap_or(0);
        if dest_count != *source_count {
            mismatched.push(format!(
                "{}: expected {} rows, got {}",
                table, source_count, dest_count
            ));
        }
    }
    if !mismatched.is_empty() {
        return Err(format!(
            "Row count verification failed: {}",
            mismatched.join("; ")
        ));
    }

    mark_legacy_imported(pool.account_id())?;

    Ok(serde_json::json!({
        "imported": true,
        "rows": after.iter().map(|(table, count)| (*table, *count)).collect::<std::collections::BTreeMap<_, _>>(),
    }))
}

pub fn legacy_status() -> Value {
    let imported = legacy_imported_to();
    let root_path = legacy_root_path().ok();
    let exists = root_path.as_ref().map(|path| path.exists()).unwrap_or(false);
    let pending = exists && imported.is_none() && legacy_root_has_data(root_path.as_ref().unwrap());
    serde_json::json!({
        "path": root_path.as_ref().map(|p| p.to_string_lossy().to_string()),
        "exists": exists,
        "pending": pending,
        "imported_to": imported,
        "counts": root_path.as_ref().map(|p| legacy_root_counts(p)).unwrap_or(Value::Null),
    })
}