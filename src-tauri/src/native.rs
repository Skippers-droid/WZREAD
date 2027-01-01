use std::sync::Arc;

use serde_json::Value;
use tauri::Manager;

use crate::extension::ExtensionBus;
use wzread_core::commands::system::storage::StorageFolderResult;

#[tauri::command(rename_all = "snake_case")]
pub async fn events(
    session: Option<String>,
    _state_bus: tauri::State<'_, Arc<ExtensionBus>>,
    operation: Option<String>,
    payload: Option<Value>,
    operations: Option<Vec<Value>>,
) -> Result<Value, String> {
    wzread_core::server::router::call_session(
        session,
        _state_bus.inner().clone(),
        operation,
        payload,
        operations,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn server_info() -> Result<Value, String> {
    wzread_core::commands::settings::server_info().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn pick_storage_folder() -> Result<Option<StorageFolderResult>, String> {
    #[cfg(not(target_os = "android"))]
    {
        use rfd::FileDialog;
        let folder = FileDialog::new()
            .set_title("Choose storage folder")
            .pick_folder();
        return Ok(folder.map(|p| {
            wzread_core::commands::system::storage::storage_folder_from_path(
                p.to_string_lossy().to_string(),
            )
        }));
    }
    #[cfg(target_os = "android")]
    {
        tracing::warn!("pick_storage_folder not supported on Android");
        return Ok(None);
    }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn pick_theme_folder() -> Result<Option<String>, String> {
    #[cfg(not(target_os = "android"))]
    {
        use rfd::FileDialog;
        let folder = FileDialog::new()
            .set_title("Choose custom theme folder")
            .pick_folder();
        return Ok(folder.map(|p| {
            wzread_core::theme::theme_folder_from_path(p.to_string_lossy().to_string())
        }));
    }
    #[cfg(target_os = "android")]
    {
        tracing::warn!("pick_theme_folder not supported on Android");
        return Ok(None);
    }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn read_text_file(path: String) -> Result<String, String> {
    wzread_core::commands::system::storage::read_text_file(path).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn read_file_base64(path: String) -> Result<String, String> {
    wzread_core::commands::system::storage::read_file_base64(path).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn save_text_to_downloads(filename: String, text: String) -> Result<String, String> {
    wzread_core::commands::system::database::save_text_to_downloads(filename, text).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn export_logs_to_downloads() -> Result<String, String> {
    wzread_core::commands::system::database::export_logs_to_downloads().await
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

#[tauri::command]
pub async fn extension_fetch(
    id: String,
    extension_id: String,
    url: String,
    opts: Option<wzsource::http::proxy::FetchOpts>,
) -> Result<wzsource::http::proxy::FetchResult, wzsource::http::proxy::FetchError> {
    wzsource::http::proxy::extension_fetch(id, extension_id, url, opts)
}

#[tauri::command]
pub async fn cloudflare_open_challenge(url: String, app: tauri::AppHandle) -> Result<(), String> {
    let challenge_url = format!(
        "cloudflare-challenge.html?url={}",
        urlencoding::encode(&url)
    );
    let window = tauri::WebviewWindowBuilder::new(
        &app,
        "cloudflare-challenge",
        tauri::WebviewUrl::App(challenge_url.into()),
    )
    .title("Cloudflare Challenge")
    .inner_size(900.0, 700.0)
    .build()
    .map_err(|e| e.to_string())?;
    window.show().map_err(|e| e.to_string())?;
    window.set_focus().map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn cloudflare_close_challenge(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("cloudflare-challenge") {
        window.close().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn accounts_set_avatar(
    session: String,
    data_base64: String,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::commands::accounts::accounts_set_avatar(&session, &data_base64)
    })
    .await
    .map_err(|e| e.to_string())?
}
