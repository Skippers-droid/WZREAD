use std::path::PathBuf;

use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};

use crate::db::{DbConn, DbPool};

pub struct BuiltinSource {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub version: &'static str,
    pub sites: &'static [&'static str],
    pub script: &'static str,
}

pub const BUILTINS: &[BuiltinSource] = &[
    BuiltinSource {
        id: "animeheaven",
        name: "AnimeHeaven",
        description: "AnimeHeaven anime streaming source",
        version: "1.0.0",
        sites: &["animeheaven.me"],
        script: include_str!("builtin/animeheaven.cjs"),
    },
    BuiltinSource {
        id: "allanime",
        name: "AllAnime",
        description: "AllAnime anime source",
        version: "1.0.0",
        sites: &["allanime.day", "allmanga.to", "allanimenews.com"],
        script: include_str!("builtin/allanime.cjs"),
    },
];

pub fn find(id: &str) -> Option<&'static BuiltinSource> {
    BUILTINS.iter().find(|b| b.id == id)
}

pub fn builtin_id_from_link(link: &str) -> Option<&'static str> {
    link.strip_prefix("builtin:")
        .and_then(|id| find(id).map(|b| b.id))
}

pub fn install_link(id: &str) -> String {
    format!("builtin:{}", id)
}

fn script_path(b: &BuiltinSource) -> PathBuf {
    crate::paths::extensions_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(b.id)
        .join("index.cjs")
}

pub fn ensure_script_installed(b: &BuiltinSource) -> Result<PathBuf, String> {
    let path = script_path(b);
    let needs_write = match std::fs::read(&path) {
        Ok(current) => String::from_utf8_lossy(&current).to_string() != b.script,
        Err(_) => true,
    };
    if needs_write {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create extension folder: {}", e))?;
        }
        std::fs::write(&path, b.script)
            .map_err(|e| format!("Failed to write extension script: {}", e))?;
    }
    Ok(path)
}

fn find_source_id(conn: &DbConn, name: &str, link: &str) -> Result<i64, String> {
    let existing: Option<i64> = conn
        .conn()
        .query_row(
            "SELECT id FROM source WHERE source_link = ?1",
            [link],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if let Some(id) = existing {
        return Ok(id);
    }
    conn.conn()
        .execute(
            "INSERT INTO source (source_name, source_link, source_cover, is_active) VALUES (?1, ?2, NULL, 0)",
            params![name, link],
        )
        .map_err(|e| e.to_string())?;
    Ok(conn.conn().last_insert_rowid())
}

fn find_extension_row(conn: &DbConn, source_id: i64, ext_id: &str) -> Result<Option<i64>, String> {
    Ok(conn
        .conn()
        .query_row(
            "SELECT id FROM loaded_extension WHERE source_id = ?1 AND extension_id = ?2",
            params![source_id, ext_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())
        .ok())
}

pub fn install(pool: &DbPool, b: &BuiltinSource) -> Result<Value, String> {
    ensure_script_installed(b)?;
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
    let link = install_link(b.id);
    let source_id = find_source_id(&conn, b.name, &link)?;
    let existing = find_extension_row(&conn, source_id, b.id)?;
    match existing {
        Some(_) => {
            conn.conn()
                .execute(
                    "UPDATE loaded_extension
                     SET extension_name = ?1, extension_description = ?2, version = ?3, download_status = 'completed'
                     WHERE source_id = ?4 AND extension_id = ?5",
                    params![b.name, b.description, b.version, source_id, b.id],
                )
                .map_err(|e| e.to_string())?;
        }
        None => {
            conn.conn()
                .execute(
                    "INSERT INTO loaded_extension
                        (source_id, extension_name, extension_description, extension_id, is_active, version, download_status)
                     VALUES (?1, ?2, ?3, ?4, 0, ?5, 'completed')",
                    params![source_id, b.name, b.description, b.id, b.version],
                )
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(json!({
        "installed": true,
        "source_id": source_id,
        "extension_id": b.id,
    }))
}

fn remove_legacy_anikoto(conn: &DbConn) -> Result<(), String> {
    conn.conn()
        .execute(
            "DELETE FROM loaded_extension
             WHERE extension_id IN (?1, ?2)
                OR source_id IN (SELECT id FROM source WHERE source_link = ?3)",
            params!["anikoto", "builtin:anikoto", "builtin:anikoto"],
        )
        .map_err(|e| e.to_string())?;
    conn.conn()
        .execute(
            "DELETE FROM source WHERE source_link = ?1",
            params!["builtin:anikoto"],
        )
        .map_err(|e| e.to_string())?;
    conn.conn()
        .execute(
            "DELETE FROM settings WHERE key = ?1 AND value = ?2",
            params!["media_server_provider", "\"anikoto\""],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn ensure_installed(pool: &DbPool) -> Result<(), String> {
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
    remove_legacy_anikoto(&conn)?;
    for builtin in BUILTINS {
        ensure_script_installed(builtin)?;
    }
    Ok(())
}

pub fn activate(pool: &DbPool, builtin: &BuiltinSource) -> Result<Value, String> {
    let installed = install(pool, builtin)?;
    let source_id = installed
        .get("source_id")
        .and_then(|value| value.as_i64())
        .unwrap_or(0);
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
    if source_id > 0 {
        conn.conn()
            .execute(
                "UPDATE source SET is_active = CASE WHEN id = ?1 THEN 1 ELSE 0 END",
                params![source_id],
            )
            .map_err(|e| e.to_string())?;
    }
    conn.conn()
        .execute(
            "UPDATE loaded_extension SET is_active = CASE WHEN extension_id = ?1 THEN 1 ELSE 0 END WHERE source_id = ?2",
            params![builtin.id, source_id],
        )
        .map_err(|e| e.to_string())?;
    Ok(installed)
}

pub fn installed_map(pool: &DbPool) -> Value {
    let mut map = serde_json::Map::new();
    let conn = match DbConn::get(pool) {
        Ok(conn) => conn,
        Err(_) => {
            for b in BUILTINS {
                map.insert(b.id.to_string(), json!(false));
            }
            return Value::Object(map);
        }
    };
    for b in BUILTINS {
        let installed: i64 = conn
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM loaded_extension WHERE extension_id = ?1 AND download_status = 'completed'",
                [b.id],
                |row| row.get(0),
            )
            .unwrap_or(0);
        map.insert(b.id.to_string(), json!(installed > 0));
    }
    Value::Object(map)
}