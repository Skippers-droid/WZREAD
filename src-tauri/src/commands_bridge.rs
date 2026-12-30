use std::sync::Arc;
use serde_json::Value;

use crate::extension::ExtensionBus;
use wzread_core::commands::system::storage::StorageFolderResult;

#[tauri::command(rename_all = "snake_case")]
pub async fn export_logs_to_downloads() -> Result<String, String> {
    wzread_core::commands::system::database::export_logs_to_downloads().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_log_dir() -> Result<String, String> {
    wzread_core::commands::system::database::get_log_dir().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_log_files(directory: String) -> Result<Vec<String>, String> {
    wzread_core::commands::system::database::list_log_files(directory).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn save_text_to_downloads(filename: String, text: String) -> Result<String, String> {
    wzread_core::commands::system::database::save_text_to_downloads(filename, text).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn wipe_database_command() -> Result<String, String> {
    wzread_core::commands::system::database::wipe_database_command().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn events(session: Option<String>, _state_bus: tauri::State<'_, Arc<ExtensionBus>>, operation: Option<String>, payload: Option<Value>, operations: Option<Vec<Value>>) -> Result<Value, String> {
    wzread_core::commands::events::events(session, _state_bus.inner().clone(), operation, payload, operations).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_episode_streams(session: Option<String>, _state_bus: tauri::State<'_, Arc<ExtensionBus>>, extension_id: String, id: String, chapter: String) -> Result<Value, String> {
    wzread_core::commands::extensions::extension::get_episode_streams(session, _state_bus.inner().clone(), extension_id, id, chapter).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_novel_chapter(session: Option<String>, _state_bus: tauri::State<'_, Arc<ExtensionBus>>, extension_id: String, id: String, chapter: String) -> Result<Value, String> {
    wzread_core::commands::extensions::extension::get_novel_chapter(session, _state_bus.inner().clone(), extension_id, id, chapter).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn finish_onboarding(session: Option<String>) -> Result<Value, String> {
    wzread_core::commands::settings::finish_onboarding(session).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_app_state(session: Option<String>) -> Result<Value, String> {
    wzread_core::commands::settings::get_app_state(session).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_setting(session: Option<String>, key: String) -> Result<Value, String> {
    wzread_core::commands::settings::get_setting(session, key).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn save_initial_settings(session: Option<String>, language: String, storage_dir: String) -> Result<Value, String> {
    wzread_core::commands::settings::save_initial_settings(session, language, storage_dir).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn server_info() -> Result<Value, String> {
    wzread_core::commands::settings::server_info().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_setting(session: Option<String>, key: String, value: String) -> Result<Value, String> {
    wzread_core::commands::settings::set_setting(session, key, value).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn suwayomi_status_ipc() -> Result<Value, String> {
    wzread_core::commands::settings::suwayomi_status_ipc().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_default_storage_dir() -> Result<String, String> {
    wzread_core::commands::system::storage::get_default_storage_dir().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_storage_dir() -> Result<String, String> {
    wzread_core::commands::system::storage::get_storage_dir().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn pick_storage_folder() -> Result<Option<StorageFolderResult>, String> {
    wzread_core::commands::system::storage::pick_storage_folder().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn platform() -> Result<String, String> {
    wzread_core::commands::system::storage::platform().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn read_text_file(path: String) -> Result<String, String> {
    wzread_core::commands::system::storage::read_text_file(path).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_storage_dir(path: String) -> Result<String, String> {
    wzread_core::commands::system::storage::set_storage_dir(path).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn scan_library(session: Option<String>, storage_dir: String) -> Result<Value, String> {
    wzread_core::commands::library::library_scan::scan_library(session, storage_dir).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_auto_update_enabled() -> bool {
    wzread_core::commands::extensions::extension_update::get_auto_update_enabled().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_auto_update_enabled_cmd(enabled: bool) -> () {
    wzread_core::commands::extensions::extension_update::set_auto_update_enabled_cmd(enabled).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sync_connect(session: Option<String>, peer_address: String, code: String) -> Result<Value, String> {
    wzread_core::commands::system::sync::sync_connect(session, peer_address, code).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sync_start_host(session: Option<String>, port: Option<u16>) -> Result<Value, String> {
    wzread_core::commands::system::sync::sync_start_host(session, port).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sync_status(session: Option<String>) -> Result<Value, String> {
    wzread_core::commands::system::sync::sync_status(session).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sync_stop_host() -> Result<Value, String> {
    wzread_core::commands::system::sync::sync_stop_host().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn speech(
    _app: tauri::AppHandle,
    session: Option<String>,
    text: String,
) -> Result<tauri::ipc::Response, String> {
    let bytes = wzread_core::commands::system::tts::speech(session, text).await?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn translate_text(
    session: Option<String>,
    text: String,
    from: Option<String>,
    to: Option<String>,
    api_url: Option<String>,
    api_key: Option<String>,
    model: Option<String>,
) -> Result<Value, String> {
    let pool = crate::accounts::pool_for_session(session.as_deref())?;
    wzread_core::commands::system::translate::translate_text(
        &pool,
        &text,
        from.as_deref().unwrap_or_default(),
        to.as_deref().unwrap_or_default(),
        api_url.as_deref().unwrap_or_default(),
        api_key.as_deref().unwrap_or_default(),
        model.as_deref().unwrap_or_default(),
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn theme_safe_mode() -> Result<bool, String> {
    wzread_core::theme::theme_safe_mode().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn pick_theme_folder() -> Result<Option<String>, String> {
    wzread_core::theme::pick_theme_folder().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_custom_themes(dir: String) -> Result<Value, String> {
    wzread_core::theme::list_custom_themes(dir).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn activate_theme_pack(dir: String, folder: String) -> Result<Value, String> {
    wzread_core::theme::activate_theme_pack(dir, folder).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn deactivate_theme_pack() -> Result<Value, String> {
    wzread_core::theme::deactivate_theme_pack().await
}

