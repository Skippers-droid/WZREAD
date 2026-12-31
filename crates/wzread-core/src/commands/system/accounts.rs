use serde_json::Value;

use crate::accounts;

pub fn accounts_list() -> Result<Value, String> {
    accounts::accounts_list()
}

pub fn accounts_create(
    name: &str,
    password: &str,
    avatar: &str,
    device_id: Option<i64>,
) -> Result<Value, String> {
    accounts::accounts_create(name, password, avatar, device_id)
}

pub fn accounts_unlock(id: i64, password: &str, device_id: Option<i64>) -> Result<Value, String> {
    accounts::accounts_unlock(id, password, device_id)
}

pub fn accounts_set_avatar(session: &str, data_base64: &str) -> Result<Value, String> {
    accounts::accounts_set_avatar(session, data_base64)
}

pub fn accounts_set_avatar_bytes(session: &str, bytes: &[u8]) -> Result<Value, String> {
    accounts::accounts_set_avatar_bytes(session, bytes)
}

pub fn accounts_lock(session: &str) -> Result<Value, String> {
    accounts::accounts_lock(session)
}

pub fn accounts_logout(session: Option<&str>) -> Result<Value, String> {
    accounts::accounts_logout(session)
}

pub fn accounts_set_profile(session: &str, password: &str, profile: &str) -> Result<Value, String> {
    accounts::accounts_set_profile(session, password, profile)
}

pub fn accounts_get_profile(session: &str, password: &str) -> Result<Value, String> {
    accounts::accounts_get_profile(session, password)
}

pub fn accounts_delete(session: &str, password: &str) -> Result<Value, String> {
    accounts::accounts_delete(session, password)
}

pub fn session_account_id(session: &str) -> Option<i64> {
    accounts::session_account_id(session)
}

pub fn legacy_data_status() -> Result<Value, String> {
    Ok(accounts::system::legacy_status())
}

pub fn legacy_data_import(session: &str) -> Result<Value, String> {
    let ctx = accounts::context_for_session(session)
        .ok_or_else(|| "Sign in to a profile first".to_string())?;
    accounts::system::import_legacy_root_into(&ctx.pool)
}