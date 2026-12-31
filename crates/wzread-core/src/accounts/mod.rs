pub mod crypto;
pub mod sessions;
pub mod system;

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine;
use once_cell::sync::Lazy;
use rusqlite::OptionalExtension;
use serde_json::{json, Value};
use zeroize::Zeroizing;

use crate::db::DbConn;

pub use sessions::AccountContext;

pub const MIN_PASSWORD_LEN: usize = 10;
const MAX_AVATAR_BYTES: usize = 5 * 1024 * 1024;
const UNLOCK_MAX_FAILURES: u32 = 5;
const UNLOCK_LOCKOUT: Duration = Duration::from_secs(600);
const CREATE_MAX: u32 = 5;
const CREATE_WINDOW: Duration = Duration::from_secs(60);

static UNLOCK_FAILURES: Lazy<Mutex<HashMap<(String, i64), (u32, Instant)>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));
static CREATE_BUCKETS: Lazy<Mutex<HashMap<String, (u32, Instant)>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));

fn device_key(device_id: Option<i64>) -> String {
    match device_id {
        Some(id) => format!("device:{}", id),
        None => "host".to_string(),
    }
}

struct AccountRow {
    id: i64,
    name: String,
    avatar: String,
    salt: String,
    verifier: String,
    encrypted_profile: String,
    kdf: String,
}

pub fn init() -> anyhow::Result<()> {
    system::init()?;
    let status = system::legacy_status();
    if status.get("pending").and_then(|value| value.as_bool()) == Some(true) {
        tracing::warn!(
            "Legacy root data.db detected and not imported yet; the host must choose a profile"
        );
    }
    Ok(())
}

pub fn system_pool() -> Result<crate::db::DbPool, String> {
    system::pool()
}

fn read_account(conn: &DbConn, id: i64) -> Result<AccountRow, String> {
    conn.conn()
        .query_row(
            "SELECT id, name, avatar, salt, verifier, encrypted_profile, kdf
             FROM accounts WHERE id = ?1",
            [id],
            |row| {
                Ok(AccountRow {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    avatar: row.get(2)?,
                    salt: row.get(3)?,
                    verifier: row.get(4)?,
                    encrypted_profile: row.get(5)?,
                    kdf: row.get(6)?,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Profile not found".to_string())
}

fn record_unlock_failure(key: &(String, i64)) {
    let mut failures = UNLOCK_FAILURES.lock().unwrap();
    let entry = failures.entry(key.clone()).or_insert((0, Instant::now()));
    if entry.1.elapsed() >= UNLOCK_LOCKOUT {
        *entry = (1, Instant::now());
    } else {
        entry.0 = entry.0.saturating_add(1);
        if entry.0 >= UNLOCK_MAX_FAILURES {
            entry.1 = Instant::now();
        }
    }
}

fn clear_unlock_failures(key: &(String, i64)) {
    UNLOCK_FAILURES.lock().unwrap().remove(key);
}

fn unlock_blocked(key: &(String, i64)) -> bool {
    let failures = UNLOCK_FAILURES.lock().unwrap();
    match failures.get(key) {
        Some((count, since)) => *count >= UNLOCK_MAX_FAILURES && since.elapsed() < UNLOCK_LOCKOUT,
        None => false,
    }
}

fn check_create_rate_limit(key: &str) -> Result<(), String> {
    let mut buckets = CREATE_BUCKETS.lock().unwrap();
    let bucket = buckets.entry(key.to_string()).or_insert((0, Instant::now()));
    if bucket.1.elapsed() >= CREATE_WINDOW {
        *bucket = (0, Instant::now());
    }
    if bucket.0 >= CREATE_MAX {
        return Err("Too many profiles created recently. Try again later.".to_string());
    }
    bucket.0 += 1;
    Ok(())
}

fn sniff_image_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 8 && bytes[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return Some("png");
    }
    if bytes.len() >= 3 && bytes[..3] == [0xFF, 0xD8, 0xFF] {
        return Some("jpg");
    }
    if bytes.len() >= 6 && (&bytes[..6] == b"GIF87a" || &bytes[..6] == b"GIF89a") {
        return Some("gif");
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("webp");
    }
    None
}

fn hex(salt: &[u8]) -> String {
    crypto::hex_encode(salt)
}

fn require_min_password(password: &str) -> Result<(), String> {
    if password.chars().count() < MIN_PASSWORD_LEN {
        return Err(format!(
            "Password must be at least {} characters",
            MIN_PASSWORD_LEN
        ));
    }
    Ok(())
}

pub fn accounts_list() -> Result<Value, String> {
    let pool = system::pool()?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let mut stmt = conn
        .conn()
        .prepare("SELECT id, name, avatar, created_at FROM accounts ORDER BY id ASC")
        .map_err(|e| e.to_string())?;
    let accounts: Vec<Value> = stmt
        .query_map([], |row| {
            Ok(json!({
                "id": row.get::<_, i64>(0)?,
                "name": row.get::<_, String>(1)?,
                "avatar": row.get::<_, String>(2)?,
                "created_at": row.get::<_, String>(3)?,
            }))
        })
        .map_err(|e| e.to_string())?
        .filter_map(|row| row.ok())
        .collect();
    Ok(Value::Array(accounts))
}

pub fn accounts_create(
    name: &str,
    password: &str,
    avatar: &str,
    device_id: Option<i64>,
) -> Result<Value, String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 40 {
        return Err("Profile name must be 1-40 characters".to_string());
    }
    require_min_password(password)?;
    check_create_rate_limit(&device_key(device_id))?;

    let salt = crypto::random_salt();
    let key = Zeroizing::new(
        crypto::derive_password_key(crypto::KDF_ARGON2, password, &salt)
            .ok_or_else(|| "Failed to derive key".to_string())?,
    );
    let verifier = crypto::verifier(&key).ok_or_else(|| "Failed to derive verifier".to_string())?;
    let initial_profile = json!({ "name": name, "avatar": avatar }).to_string();
    let encrypted = crypto::encrypt_bytes(&key, initial_profile.as_bytes())
        .ok_or_else(|| "Failed to encrypt profile".to_string())?;

    let pool = system::pool()?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    conn.conn()
        .execute(
            "INSERT INTO accounts (name, avatar, salt, verifier, encrypted_profile, created_at, kdf)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            rusqlite::params![
                name,
                avatar,
                hex(&salt),
                hex(&verifier),
                encrypted,
                chrono::Utc::now().to_rfc3339(),
                crypto::KDF_ARGON2,
            ],
        )
        .map_err(|e| e.to_string())?;
    let id = conn.conn().last_insert_rowid();
    drop(conn);

    let account_pool = sessions::account_pool(id)?;
    sessions::remember_sensitive_key(id, &key);
    let session = sessions::create_session(id, device_id, account_pool);
    Ok(json!({
        "id": id,
        "name": name,
        "avatar": avatar,
        "session": session,
    }))
}

pub fn accounts_unlock(id: i64, password: &str, device_id: Option<i64>) -> Result<Value, String> {
    let failure_key = (device_key(device_id), id);
    if unlock_blocked(&failure_key) {
        return Err("Too many attempts. Try again later.".to_string());
    }
    let pool = system::pool()?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let row = read_account(&conn, id)?;

    let salt = crypto::hex_decode(&row.salt).ok_or_else(|| "Corrupt salt".to_string())?;
    let password_key = Zeroizing::new(
        crypto::derive_password_key(&row.kdf, password, &salt)
            .ok_or_else(|| "Failed to derive key".to_string())?,
    );
    if !crypto::verify_key(&password_key, &row.verifier) {
        record_unlock_failure(&failure_key);
        return Err("Wrong password".to_string());
    }
    clear_unlock_failures(&failure_key);

    let upgrading = row.kdf != crypto::KDF_ARGON2;
    let mut new_profile = row.encrypted_profile.clone();
    let mut active_key = password_key.clone();

    if upgrading {
        let new_salt_bytes = crypto::random_salt();
        let upgraded_key = Zeroizing::new(
            crypto::derive_password_key(crypto::KDF_ARGON2, password, &new_salt_bytes)
                .ok_or_else(|| "Failed to derive key".to_string())?,
        );
        let upgraded_verifier =
            crypto::verifier(&upgraded_key).ok_or_else(|| "Failed to derive verifier".to_string())?;
        if !row.encrypted_profile.is_empty() {
            let plain = crypto::decrypt_legacy_blob(&password_key, &row.encrypted_profile)
                .ok_or_else(|| "Could not decrypt profile data".to_string())?;
            new_profile = crypto::encrypt_bytes(&upgraded_key, &plain)
                .ok_or_else(|| "Failed to encrypt profile".to_string())?;
        }
        active_key = upgraded_key;

        conn.conn()
            .execute(
                "UPDATE accounts SET kdf = ?1, salt = ?2, verifier = ?3, encrypted_profile = ?4 WHERE id = ?5",
                rusqlite::params![
                    crypto::KDF_ARGON2,
                    hex(&new_salt_bytes),
                    hex(&upgraded_verifier),
                    new_profile,
                    id
                ],
            )
            .map_err(|e| e.to_string())?;
    }
    drop(conn);

    let account_pool = sessions::account_pool(id)?;
    sessions::remember_sensitive_key(id, &active_key);
    let session = sessions::create_session(id, device_id, account_pool);
    Ok(json!({
        "id": id,
        "name": row.name,
        "avatar": row.avatar,
        "session": session,
    }))
}

pub fn accounts_set_avatar(session: &str, data_base64: &str) -> Result<Value, String> {
    let raw = data_base64.trim();
    let payload = raw.split_once(',').map(|(_, data)| data).unwrap_or(raw);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload.trim())
        .map_err(|_| "Image upload is not valid base64".to_string())?;
    accounts_set_avatar_bytes(session, &bytes)
}

pub fn accounts_set_avatar_bytes(session: &str, bytes: &[u8]) -> Result<Value, String> {
    let account_id = sessions::session_account_id(session).ok_or_else(|| "Not signed in".to_string())?;
    if bytes.is_empty() {
        return Err("Image upload is empty".to_string());
    }
    if bytes.len() > MAX_AVATAR_BYTES {
        return Err("Image is larger than 5 MB".to_string());
    }
    let ext = sniff_image_ext(bytes)
        .ok_or_else(|| "Unsupported image. Use PNG, JPG, WEBP or GIF".to_string())?;
    let dir = crate::paths::app_data_dir().ok_or("Storage directory unavailable")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let pool = system::pool()?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let exists: i64 = conn
        .conn()
        .query_row("SELECT COUNT(*) FROM accounts WHERE id = ?1", [account_id], |row| {
            row.get(0)
        })
        .map_err(|e| e.to_string())?;
    if exists == 0 {
        return Err("Profile not found".to_string());
    }
    let preferred = format!("profile.{}", ext);
    let in_use: i64 = conn
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM accounts WHERE id != ?1 AND avatar = ?2",
            rusqlite::params![account_id, preferred],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let filename = if in_use > 0 {
        format!("profile-{}.{}", account_id, ext)
    } else {
        preferred
    };
    std::fs::write(dir.join(&filename), bytes).map_err(|e| e.to_string())?;
    conn.conn()
        .execute(
            "UPDATE accounts SET avatar = ?1 WHERE id = ?2",
            rusqlite::params![filename, account_id],
        )
        .map_err(|e| e.to_string())?;
    Ok(json!({ "avatar": filename }))
}

pub fn accounts_lock(session: &str) -> Result<Value, String> {
    sessions::remove_session(session);
    Ok(json!({ "success": true }))
}

pub fn accounts_logout(session: Option<&str>) -> Result<Value, String> {
    match session {
        Some(token) if !token.is_empty() => {
            sessions::remove_session(token);
        }
        _ => {
            sessions::close_all_sessions();
        }
    }
    Ok(json!({ "success": true }))
}

pub fn sensitive_set(pool: &crate::db::DbPool, key: &str, value: &str) -> Result<(), String> {
    let account_id = pool.account_id();
    let Some(enc_key) = sessions::sensitive_key(account_id) else {
        return Err("Profile is locked".to_string());
    };
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
    conn.conn()
        .execute_batch("CREATE TABLE IF NOT EXISTS sensitive_store (key TEXT PRIMARY KEY, value TEXT NOT NULL)")
        .map_err(|e| e.to_string())?;
    if value.is_empty() {
        conn.conn()
            .execute("DELETE FROM sensitive_store WHERE key = ?1", [key])
            .map_err(|e| e.to_string())?;
        return Ok(());
    }
    let ciphertext = crypto::encrypt_bytes(&enc_key, value.as_bytes())
        .ok_or_else(|| "Failed to encrypt sensitive value".to_string())?;
    conn.conn()
        .execute(
            "INSERT INTO sensitive_store (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![key, ciphertext],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn sensitive_get(pool: &crate::db::DbPool, key: &str) -> Result<String, String> {
    let account_id = pool.account_id();
    let conn = DbConn::get(pool).map_err(|e| e.to_string())?;
    conn.conn()
        .execute_batch("CREATE TABLE IF NOT EXISTS sensitive_store (key TEXT PRIMARY KEY, value TEXT NOT NULL)")
        .map_err(|e| e.to_string())?;
    let stored: Option<String> = conn
        .conn()
        .query_row(
            "SELECT value FROM sensitive_store WHERE key = ?1",
            [key],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some(stored) = stored else {
        return Ok(String::new());
    };
    let Some(enc_key) = sessions::sensitive_key(account_id) else {
        return Err("Profile is locked".to_string());
    };
    let bytes = crypto::decrypt_bytes(&enc_key, &stored)
        .ok_or_else(|| "Failed to decrypt sensitive value".to_string())?;
    Ok(String::from_utf8_lossy(&bytes).to_string())
}

pub fn sensitive_key_current() -> Option<Zeroizing<[u8; 32]>> {
    crate::context::current_account().and_then(sessions::sensitive_key)
}

pub fn local_session() -> Result<Value, String> {
    if !cfg!(target_os = "android") {
        return Err("Local profile is only available on Android".to_string());
    }
    let id = system::ensure_local_account()?;
    let key = system::local_sensitive_key().ok_or_else(|| "Local key unavailable".to_string())?;
    let pool = sessions::account_pool(id)?;
    sessions::remember_sensitive_key(id, &key);
    let session = sessions::session_for_account(id)
        .unwrap_or_else(|| sessions::create_session(id, None, pool));
    let system_pool = system::pool()?;
    let conn = DbConn::get(&system_pool).map_err(|e| e.to_string())?;
    let (name, avatar): (String, String) = conn
        .conn()
        .query_row(
            "SELECT name, avatar FROM accounts WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap_or_else(|_| ("Local".to_string(), String::new()));
    Ok(json!({
        "id": id,
        "name": name,
        "avatar": avatar,
        "session": session,
    }))
}

pub fn session_account_id(session: &str) -> Option<i64> {
    sessions::session_account_id(session)
}

pub fn context_for_session(session: &str) -> Option<AccountContext> {
    sessions::context_for_session(session)
}

pub fn pool_for_session(session: Option<&str>) -> Result<crate::db::DbPool, String> {
    let token = session
        .filter(|token| !token.is_empty())
        .ok_or_else(|| "Sign in to a profile first".to_string())?;
    context_for_session(token)
        .map(|ctx| ctx.pool)
        .ok_or_else(|| "Profile session is invalid or expired".to_string())
}

fn decrypt_profile(row: &AccountRow, key: &[u8; 32]) -> Option<Vec<u8>> {
    if row.encrypted_profile.is_empty() {
        return None;
    }
    if row.kdf == crypto::KDF_ARGON2 {
        crypto::decrypt_bytes(key, &row.encrypted_profile)
    } else {
        crypto::decrypt_legacy_blob(key, &row.encrypted_profile)
    }
}

fn verify_password_for(id: i64, password: &str) -> Result<(AccountRow, Zeroizing<[u8; 32]>), String> {
    let pool = system::pool()?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    let row = read_account(&conn, id)?;
    let salt = crypto::hex_decode(&row.salt).ok_or_else(|| "Corrupt salt".to_string())?;
    let key = Zeroizing::new(
        crypto::derive_password_key(&row.kdf, password, &salt)
            .ok_or_else(|| "Failed to derive key".to_string())?,
    );
    if !crypto::verify_key(&key, &row.verifier) {
        return Err("Wrong password".to_string());
    }
    Ok((row, key))
}

pub fn accounts_set_profile(session: &str, password: &str, profile: &str) -> Result<Value, String> {
    let id = sessions::session_account_id(session).ok_or_else(|| "Not signed in".to_string())?;
    let (row, key) = verify_password_for(id, password)?;
    let encrypted = crypto::encrypt_bytes(&key, profile.as_bytes())
        .ok_or_else(|| "Failed to encrypt profile".to_string())?;
    let pool = system::pool()?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    conn.conn()
        .execute(
            "UPDATE accounts SET encrypted_profile = ?1 WHERE id = ?2",
            rusqlite::params![encrypted, id],
        )
        .map_err(|e| e.to_string())?;
    let _ = row;
    Ok(json!({ "success": true }))
}

pub fn accounts_get_profile(session: &str, password: &str) -> Result<Value, String> {
    let id = sessions::session_account_id(session).ok_or_else(|| "Not signed in".to_string())?;
    let (row, key) = verify_password_for(id, password)?;
    match decrypt_profile(&row, &key) {
        Some(plain) => Ok(Value::String(String::from_utf8_lossy(&plain).to_string())),
        None => Ok(Value::Null),
    }
}

pub fn accounts_delete(session: &str, password: &str) -> Result<Value, String> {
    let id = sessions::session_account_id(session).ok_or_else(|| "Not signed in".to_string())?;
    let (row, _key) = verify_password_for(id, password)?;
    let pool = system::pool()?;
    let conn = DbConn::get(&pool).map_err(|e| e.to_string())?;
    conn.conn()
        .execute("DELETE FROM accounts WHERE id = ?1", [row.id])
        .map_err(|e| e.to_string())?;
    drop(conn);
    sessions::close_account_sessions(id);
    Ok(json!({ "success": true }))
}