use std::sync::Arc;

use futures::future::BoxFuture;
use serde::Deserialize;
use serde_json::{json, Value};

use wzread_core::accounts::AccountContext;
use wzread_core::db::{DbConn, DbPool};
use wzread_core::extension::bus::ExtensionBus;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Access {
    Public,
    Account,
    Host,
}

pub struct AccessError {
    pub code: &'static str,
    pub message: &'static str,
}

const LOGIN_REQUIRED: AccessError = AccessError {
    code: "login_required",
    message: "Sign in to a profile first",
};

const HOST_ONLY: AccessError = AccessError {
    code: "forbidden",
    message: "This action is only allowed on the host",
};

pub struct Ctx {
    pub conn_id: Option<u64>,
    pub is_host: bool,
    pub device_id: Option<i64>,
    pub session: Option<String>,
    pub account: Option<AccountContext>,
    pub bus: Arc<ExtensionBus>,
}

impl Ctx {
    pub fn pool(&self) -> Result<&DbPool, String> {
        self.account
            .as_ref()
            .map(|account| &account.pool)
            .ok_or_else(|| LOGIN_REQUIRED.message.to_string())
    }

    pub fn account_id(&self) -> i64 {
        self.account.as_ref().map(|account| account.account_id).unwrap_or(0)
    }
}

pub type Handler = for<'a> fn(&'a Ctx, Value) -> BoxFuture<'a, Result<Value, String>>;

pub struct Entry {
    pub name: &'static str,
    pub access: Access,
    pub reply: &'static str,
    pub call: Handler,
}

macro_rules! entry_call {
    ($name:literal, fn $handler:path : $input:ty) => {{
        fn wrap(ctx: &Ctx, payload: Value) -> BoxFuture<'_, Result<Value, String>> {
            Box::pin(async move {
                let input: $input = serde_json::from_value(payload)
                    .map_err(|e| format!("invalid input: {}", e))?;
                $handler(ctx, input).await
            })
        }
        wrap as Handler
    }};
    ($name:literal, fn $handler:path) => {{
        fn wrap(ctx: &Ctx, payload: Value) -> BoxFuture<'_, Result<Value, String>> {
            Box::pin($handler(ctx, payload))
        }
        wrap as Handler
    }};
    ($name:literal, op0 $domain:path) => {{
        fn wrap(ctx: &Ctx, payload: Value) -> BoxFuture<'_, Result<Value, String>> {
            Box::pin(async move {
                let pool = ctx.pool()?;
                $domain($name, &payload, pool).await
            })
        }
        wrap as Handler
    }};
    ($name:literal, op $domain:path) => {{
        fn wrap(ctx: &Ctx, payload: Value) -> BoxFuture<'_, Result<Value, String>> {
            Box::pin(async move {
                let pool = ctx.pool()?;
                $domain($name, &payload, pool, &ctx.bus).await
            })
        }
        wrap as Handler
    }};
}

macro_rules! router {
    ( $( $name:literal => $access:ident , $reply:literal , ($($body:tt)+) ),* $(,)? ) => {
        pub fn lookup(name: &str) -> Option<&'static Entry> {
            match name {
                $( $name => Some(&Entry {
                    name: $name,
                    access: Access::$access,
                    reply: $reply,
                    call: entry_call!($name, $($body)+),
                }), )*
                _ => None,
            }
        }
    };
}

pub fn check_access(is_host: bool, has_account: bool, access: Access) -> Result<(), AccessError> {
    match access {
        Access::Public => Ok(()),
        Access::Account if has_account => Ok(()),
        Access::Account => Err(LOGIN_REQUIRED),
        Access::Host if is_host => Ok(()),
        Access::Host => Err(HOST_ONLY),
    }
}

pub async fn call(ctx: &Ctx, name: &str, payload: Value) -> Result<Value, String> {
    let Some(entry) = lookup(name) else {
        return Err(format!(
            "Command '{}' is not available over the web socket transport",
            name
        ));
    };
    check_access(ctx.is_host, ctx.account.is_some(), entry.access)
        .map_err(|denied| denied.message.to_string())?;
    (entry.call)(ctx, payload).await
}

router! {
    "platform" => Public, "platform", (fn h_platform),
    "get_setting" => Public, "get_setting", (fn h_get_setting),
    "set_setting" => Host, "ok", (fn h_set_setting),
    "translate_text" => Account, "translate_text", (fn h_translate_text : TranslateTextInput),
    "get_app_state" => Public, "get_app_state", (fn h_get_app_state),
    "finish_onboarding" => Host, "finish_onboarding", (fn h_finish_onboarding),
    "save_initial_settings" => Host, "save_initial_settings", (fn h_save_initial_settings : SaveInitialSettingsInput),
    "get_storage_dir" => Public, "get_storage_dir", (fn h_get_storage_dir),
    "get_default_storage_dir" => Public, "get_default_storage_dir", (fn h_get_default_storage_dir),
    "set_storage_dir" => Host, "ok", (fn h_set_storage_dir : PathInput),
    "scan_library" => Account, "scan_library", (fn h_scan_library : ScanLibraryInput),
    "get_auto_update_enabled" => Account, "get_auto_update_enabled", (fn h_get_auto_update_enabled),
    "set_auto_update_enabled_cmd" => Host, "ok", (fn h_set_auto_update_enabled : AutoUpdateInput),
    "suwayomi_status_ipc" => Public, "suwayomi_status_ipc", (fn h_suwayomi_status_ipc),
    "theme_safe_mode" => Public, "theme_safe_mode", (fn h_theme_safe_mode),
    "list_custom_themes" => Public, "list_custom_themes", (fn h_list_custom_themes : ListThemesInput),
    "activate_theme_pack" => Host, "activate_theme_pack", (fn h_activate_theme_pack : ActivateThemeInput),
    "deactivate_theme_pack" => Public, "deactivate_theme_pack", (fn h_deactivate_theme_pack),
    "import_theme_pack" => Host, "import_theme_pack", (fn h_import_theme_pack : ImportThemeInput),
    "get_log_dir" => Public, "get_log_dir", (fn h_get_log_dir),
    "list_log_files" => Public, "list_log_files", (fn h_list_log_files : ListLogFilesInput),
    "wipe_database_command" => Host, "wipe_database_command", (fn h_wipe_database_command),
    "sync_status" => Account, "sync_status", (fn h_sync_status),
    "sync_start_host" => Host, "ok", (fn h_sync_start_host : SyncStartHostInput),
    "sync_stop_host" => Host, "ok", (fn h_sync_stop_host),
    "sync_connect" => Host, "ok", (fn h_sync_connect : SyncConnectInput),
    "web_status" => Public, "web_status", (fn h_web_status),
    "web_set_access" => Host, "web_status", (fn h_web_set_access),
    "web_start_pairing" => Host, "web_start_pairing", (fn h_web_start_pairing),
    "web_list_devices" => Host, "web_list_devices", (fn h_web_list_devices),
    "web_revoke_device" => Host, "web_revoke_device", (fn h_web_revoke_device : WebRevokeDeviceInput),
    "media_server_status" => Account, "media_server_status", (fn h_media_server_status),
    "media_server_save" => Account, "media_server_save", (fn h_media_server_save : MediaServerSaveInput),
    "media_server_install" => Account, "media_server_install", (fn h_media_server_install),
    "jellyfin_test" => Account, "jellyfin_test", (fn h_jellyfin_test : JellyfinTestInput),
    "mangabaka_feed" => Public, "mangabaka_feed", (fn h_mangabaka_feed : MangabakaFeedInput),
    "mangabaka_search" => Public, "mangabaka_search", (fn h_mangabaka_search : MangabakaSearchInput),
    "accounts_list" => Public, "accounts_list", (fn h_accounts_list),
    "accounts_local" => Public, "accounts_local", (fn h_accounts_local),
    "accounts_create" => Host, "accounts_create", (fn h_accounts_create : CreateAccountInput),
    "accounts_unlock" => Public, "accounts_unlock", (fn h_accounts_unlock : UnlockInput),
    "accounts_lock" => Public, "accounts_lock", (fn h_accounts_lock : SessionInput),
    "accounts_logout" => Public, "accounts_logout", (fn h_accounts_logout : LogoutInput),
    "accounts_set_profile" => Public, "accounts_set_profile", (fn h_accounts_set_profile : PasswordSessionInput),
    "accounts_get_profile" => Public, "accounts_get_profile", (fn h_accounts_get_profile : PasswordSessionInput),
    "accounts_delete" => Public, "accounts_delete", (fn h_accounts_delete : PasswordSessionInput),
    "accounts_session_valid" => Public, "accounts_session_valid", (fn h_accounts_session_valid : SessionInput),
    "install_paperback_source" => Account, "install_paperback_source", (fn h_install_paperback_source : PaperbackInput),
    "cloudflare_store_cookies" => Account, "ok", (fn h_cloudflare_store_cookies : CloudflareCookiesInput),
    "cloudflare_get_cookies" => Account, "ok", (fn h_cloudflare_get_cookies : CloudflareDomainInput),
    "legacy_data_status" => Host, "legacy_data_status", (fn h_legacy_data_status),
    "legacy_data_import" => Host, "legacy_data_import", (fn h_legacy_data_import : SessionInput),
    "suwayomi.status.get" => Public, "suwayomi.status", (fn h_suwayomi_status),
    "search.start" => Account, "search.started", (fn h_search_start : SearchStartInput),
    "search.cancel" => Public, "ok", (fn h_search_cancel),
    "media.play" => Account, "media.session", (fn h_media_play : MediaPlayInput),
    "extension.download" => Account, "ok", (fn h_extension_download),
    "extension.download.status" => Account, "download.status", (fn h_extension_download_status : DownloadStatusInput),
    "extension.browse" => Account, "browse.result", (fn h_extension_browse : BrowseInput),
    "chapter.download" => Account, "chapter.download.result", (fn h_chapter_download),
    "chapter.downloads" => Account, "chapter.downloads", (fn h_chapter_downloads),
    "reading_history" => Account, "reading_history.result", (fn h_reading_history),
    "events" => Account, "events", (fn h_events),
    "invoke" => Public, "ok", (fn h_invoke),
    "updates.latest" => Account, "updates.latest", (fn h_updates_latest),
    "tracked.comics" => Account, "tracked.comics", (fn h_tracked_comics),
    "sync.status" => Account, "sync.status", (fn h_sync_status),
    "sync.start_host" => Host, "ok", (fn h_sync_start_host : SyncStartHostInput),
    "sync.stop_host" => Host, "ok", (fn h_sync_stop_host),
    "sync.connect" => Host, "ok", (fn h_sync_connect : SyncConnectInput),
    "settings.get" => Account, "settings.value", (fn h_settings_get),
    "settings.set" => Account, "ok", (fn h_settings_set),
    "subscribe" => Public, "events", (fn h_subscribe),
    "delete_unregistered_extensions" => Host, "events", (fn h_purge_extensions),
    "get_active_source" => Account, "events", (op wzread_core::commands::events::sources_event::dispatch),
    "save_source" => Host, "events", (op wzread_core::commands::events::sources_event::dispatch),
    "set_active_source" => Host, "events", (op wzread_core::commands::events::sources_event::dispatch),
    "delete_source" => Host, "events", (op wzread_core::commands::events::sources_event::dispatch),
    "get_source_extensions" => Account, "events", (op wzread_core::commands::events::sources_event::dispatch),
    "get_active_extensions" => Account, "events", (op wzread_core::commands::events::sources_event::dispatch),
    "get_extension_by_id" => Account, "events", (op wzread_core::commands::events::sources_event::dispatch),
    "set_active_extension" => Account, "events", (op wzread_core::commands::events::sources_event::dispatch),
    "uninstall_extension" => Host, "events", (op wzread_core::commands::events::sources_event::dispatch),
    "get_pagination_extensions" => Account, "events", (op wzread_core::commands::events::extension_event::dispatch),
    "get_episode_streams" => Account, "events", (op wzread_core::commands::events::extension_event::dispatch),
    "get_novel_chapter" => Account, "events", (op wzread_core::commands::events::extension_event::dispatch),
    "get_chapter_data" => Account, "events", (op wzread_core::commands::events::extension_event::dispatch),
    "download_extension" => Host, "events", (op wzread_core::commands::events::extension_event::dispatch),
    "get_all_comics" => Account, "events", (op wzread_core::commands::events::comics_event::dispatch),
    "get_library_comics" => Account, "events", (op wzread_core::commands::events::comics_event::dispatch),
    "save_comic" => Account, "events", (op wzread_core::commands::events::comics_event::dispatch),
    "get_comic_details" => Account, "events", (op wzread_core::commands::events::comics_event::dispatch),
    "delete_comic" => Account, "events", (op wzread_core::commands::events::comics_event::dispatch),
    "save_tag" => Account, "events", (op wzread_core::commands::events::comics_event::dispatch),
    "delete_tag" => Account, "events", (op wzread_core::commands::events::comics_event::dispatch),
    "reorder_tags" => Account, "events", (op wzread_core::commands::events::comics_event::dispatch),
    "get_cached_chapter_images" => Account, "events", (op wzread_core::commands::events::chapters_event::dispatch),
    "get_page_bytes" => Account, "events", (op wzread_core::commands::events::extension_event::dispatch),
    "delete_chapter_download" => Account, "events", (op wzread_core::commands::events::chapters_event::dispatch),
    "get_reading_history" => Account, "events", (op wzread_core::commands::events::history_event::dispatch),
    "get_reading_history_ext" => Account, "events", (op wzread_core::commands::events::history_event::dispatch),
    "get_last_read_ext" => Account, "events", (op wzread_core::commands::events::history_event::dispatch),
    "get_chapter_history_ext" => Account, "events", (op wzread_core::commands::events::history_event::dispatch),
    "delete_chapter_history_ext" => Account, "events", (op wzread_core::commands::events::history_event::dispatch),
    "save_reading_history_event" => Account, "events", (op wzread_core::commands::events::history_event::dispatch),
    "get_reading_history_event" => Account, "events", (op wzread_core::commands::events::history_event::dispatch),
    "delete_all_reading_history" => Account, "events", (op wzread_core::commands::events::history_event::dispatch),
    "get_statistics" => Account, "events", (op wzread_core::commands::events::history_event::dispatch),
    "get_settings" => Account, "events", (op wzread_core::commands::events::settings_event::dispatch),
    "save_settings" => Account, "events", (op wzread_core::commands::events::settings_event::dispatch),
    "get_user_agent" => Account, "events", (op wzread_core::commands::events::settings_event::dispatch),
    "save_user_agent" => Account, "events", (op wzread_core::commands::events::settings_event::dispatch),
    "get_trackers" => Account, "events", (op wzread_core::commands::events::settings_event::dispatch),
    "set_tracker" => Host, "events", (op wzread_core::commands::events::settings_event::dispatch),
    "verify_tracker" => Account, "events", (op wzread_core::commands::events::settings_event::dispatch),
    "sync_tracked_comic" => Account, "events", (op wzread_core::commands::events::settings_event::dispatch),
    "mangaupdates_search" => Account, "events", (op wzread_core::commands::events::settings_event::dispatch),
    "mangaupdates_login" => Account, "events", (op wzread_core::commands::events::settings_event::dispatch),
    "set_tts_settings" => Account, "events", (op wzread_core::commands::events::settings_event::dispatch),
    "get_backup_data" => Account, "events", (op0 wzread_core::commands::events::backup_event::dispatch),
    "restore_backup" => Account, "events", (op0 wzread_core::commands::events::backup_event::dispatch),
    "import_backup_manga" => Account, "events", (op0 wzread_core::commands::events::backup_event::dispatch),
    "get_unassigned_comics" => Account, "events", (op0 wzread_core::commands::events::backup_event::dispatch),
    "auto_migrate" => Account, "events", (op0 wzread_core::commands::events::backup_event::dispatch),
    "migrate_mangabaka_library" => Account, "events", (op0 wzread_core::commands::events::backup_event::dispatch),
    "import_bookmarks" => Account, "events", (op0 wzread_core::commands::events::backup_event::dispatch),
    "delete_unmigrated_comic" => Account, "events", (op0 wzread_core::commands::events::backup_event::dispatch),
    "assign_unmigrated_comic" => Account, "events", (op0 wzread_core::commands::events::backup_event::dispatch),
    "import_tachibk" => Account, "events", (op0 wzread_core::commands::events::backup_event::dispatch),
}

fn default_page() -> i64 {
    1
}

#[derive(Deserialize)]
struct SyncStartHostInput {
    #[serde(default)]
    port: Option<u16>,
}

#[derive(Deserialize)]
struct SyncConnectInput {
    #[serde(default)]
    peer_address: String,
    #[serde(default)]
    code: String,
}

#[derive(Deserialize)]
struct SearchStartInput {
    #[serde(default)]
    extension_id: Option<String>,
    #[serde(default)]
    query_type: Option<String>,
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    kind: Option<String>,
}

#[derive(Deserialize)]
struct MediaPlayInput {
    #[serde(default)]
    extension_id: String,
    #[serde(default)]
    id: String,
    #[serde(default)]
    chapter: String,
}

#[derive(Deserialize)]
struct DownloadStatusInput {
    #[serde(default)]
    worker_id: String,
}

#[derive(Deserialize)]
struct BrowseInput {
    #[serde(default)]
    extension_id: String,
    #[serde(default, alias = "queryType")]
    query_type: String,
    #[serde(default)]
    query: String,
    #[serde(default = "default_page")]
    page: i64,
}

#[derive(Deserialize)]
struct TranslateTextInput {
    #[serde(default)]
    text: String,
    #[serde(default)]
    from: String,
    #[serde(default)]
    to: String,
    #[serde(default, alias = "apiUrl")]
    api_url: String,
    #[serde(default, alias = "apiKey")]
    api_key: String,
    #[serde(default)]
    model: String,
}

#[derive(Deserialize)]
struct SaveInitialSettingsInput {
    #[serde(default)]
    language: String,
    #[serde(default)]
    storage_dir: String,
}

#[derive(Deserialize)]
struct PathInput {
    #[serde(default)]
    path: String,
}

#[derive(Deserialize)]
struct ScanLibraryInput {
    #[serde(default)]
    storage_dir: String,
}

#[derive(Deserialize)]
struct AutoUpdateInput {
    #[serde(default)]
    enabled: bool,
}

#[derive(Deserialize)]
struct ListThemesInput {
    #[serde(default)]
    dir: String,
}

#[derive(Deserialize)]
struct ActivateThemeInput {
    #[serde(default)]
    dir: String,
    #[serde(default)]
    folder: String,
}

#[derive(Deserialize)]
struct ImportThemeInput {
    #[serde(default)]
    dir: String,
    #[serde(default)]
    folder: String,
    #[serde(default)]
    data: String,
}

#[derive(Deserialize)]
struct ListLogFilesInput {
    #[serde(default)]
    directory: Option<String>,
}

#[derive(Deserialize)]
struct WebRevokeDeviceInput {
    #[serde(default)]
    id: i64,
}

#[derive(Deserialize)]
struct MediaServerSaveInput {
    #[serde(default = "default_provider")]
    provider: String,
    #[serde(default)]
    jellyfin_url: String,
    #[serde(default)]
    jellyfin_api_key: String,
}

fn default_provider() -> String {
    "none".to_string()
}

#[derive(Deserialize)]
struct JellyfinTestInput {
    #[serde(default)]
    url: String,
    #[serde(default)]
    api_key: String,
}

#[derive(Deserialize)]
struct MangabakaFeedInput {
    #[serde(default = "default_kind")]
    kind: String,
    #[serde(default = "default_section")]
    section: String,
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    limit: Option<i64>,
}

#[derive(Deserialize)]
struct MangabakaSearchInput {
    #[serde(default)]
    query: String,
    #[serde(default = "default_kind")]
    kind: String,
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    limit: Option<i64>,
}

fn default_kind() -> String {
    "comic".to_string()
}

fn default_section() -> String {
    "latest".to_string()
}

#[derive(Deserialize)]
struct CreateAccountInput {
    #[serde(default)]
    name: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    avatar: String,
}

#[derive(Deserialize)]
struct UnlockInput {
    #[serde(default)]
    id: i64,
    #[serde(default)]
    password: String,
}

#[derive(Deserialize)]
struct SessionInput {
    #[serde(default)]
    session: String,
}

#[derive(Deserialize)]
struct LogoutInput {
    #[serde(default)]
    session: Option<String>,
}

#[derive(Deserialize)]
struct PasswordSessionInput {
    #[serde(default)]
    session: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    profile: String,
}

#[derive(Deserialize)]
struct PaperbackInput {
    #[serde(default, alias = "registryUrl")]
    registry_url: String,
    #[serde(default, alias = "sourceId")]
    source_id: String,
    #[serde(default)]
    confirm: Option<bool>,
}

#[derive(Deserialize)]
struct CloudflareCookiesInput {
    #[serde(default)]
    extension_id: String,
    #[serde(default)]
    domain: String,
    #[serde(default)]
    cookies: Vec<String>,
}

#[derive(Deserialize)]
struct CloudflareDomainInput {
    #[serde(default)]
    extension_id: String,
    #[serde(default)]
    domain: String,
}

async fn h_platform(_ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    Ok(json!(wzread_core::commands::system::storage::platform().await?))
}

async fn h_get_setting(ctx: &Ctx, payload: Value) -> Result<Value, String> {
    crate::ws::read_setting(ctx.account.as_ref().map(|a| &a.pool), &payload, ctx.is_host).await
}

async fn h_set_setting(ctx: &Ctx, payload: Value) -> Result<Value, String> {
    crate::ws::write_setting(ctx.account.as_ref().map(|a| &a.pool), &payload, ctx.is_host).await?;
    Ok(json!({ "success": true }))
}

async fn h_translate_text(ctx: &Ctx, input: TranslateTextInput) -> Result<Value, String> {
    wzread_core::commands::system::translate::translate_text(
        ctx.pool()?,
        &input.text,
        &input.from,
        &input.to,
        &input.api_url,
        &input.api_key,
        &input.model,
    )
    .await
}

async fn h_get_app_state(ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    wzread_core::commands::settings::get_app_state(ctx.session.clone()).await
}

async fn h_finish_onboarding(ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    wzread_core::commands::settings::finish_onboarding(ctx.session.clone()).await
}

async fn h_save_initial_settings(ctx: &Ctx, input: SaveInitialSettingsInput) -> Result<Value, String> {
    wzread_core::commands::settings::save_initial_settings(
        ctx.session.clone(),
        input.language,
        input.storage_dir,
    )
    .await
}

async fn h_get_storage_dir(_ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    Ok(json!(wzread_core::commands::system::storage::get_storage_dir().await?))
}

async fn h_get_default_storage_dir(_ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    Ok(json!(
        wzread_core::commands::system::storage::get_default_storage_dir().await?
    ))
}

async fn h_set_storage_dir(_ctx: &Ctx, input: PathInput) -> Result<Value, String> {
    Ok(json!(wzread_core::commands::system::storage::set_storage_dir(input.path).await?))
}

async fn h_scan_library(ctx: &Ctx, input: ScanLibraryInput) -> Result<Value, String> {
    wzread_core::commands::library::library_scan::scan_library(ctx.session.clone(), input.storage_dir)
        .await
}

async fn h_get_auto_update_enabled(_ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    Ok(json!(
        wzread_core::commands::extensions::extension_update::get_auto_update_enabled().await
    ))
}

async fn h_set_auto_update_enabled(_ctx: &Ctx, input: AutoUpdateInput) -> Result<Value, String> {
    wzread_core::commands::extensions::extension_update::set_auto_update_enabled_cmd(input.enabled).await;
    Ok(Value::Null)
}

async fn h_suwayomi_status_ipc(_ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    wzread_core::commands::settings::suwayomi_status_ipc().await
}

async fn h_theme_safe_mode(_ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    Ok(json!(wzread_core::theme::theme_safe_mode().await?))
}

async fn h_list_custom_themes(_ctx: &Ctx, input: ListThemesInput) -> Result<Value, String> {
    wzread_core::theme::list_custom_themes(input.dir).await
}

async fn h_activate_theme_pack(_ctx: &Ctx, input: ActivateThemeInput) -> Result<Value, String> {
    wzread_core::theme::activate_theme_pack(input.dir, input.folder).await
}

async fn h_deactivate_theme_pack(_ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    wzread_core::theme::deactivate_theme_pack().await
}

async fn h_import_theme_pack(_ctx: &Ctx, input: ImportThemeInput) -> Result<Value, String> {
    wzread_core::theme::import_theme_pack(&input.dir, &input.folder, &input.data)
}

async fn h_get_log_dir(_ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    Ok(json!(wzread_core::commands::system::database::get_log_dir().await?))
}

async fn h_list_log_files(_ctx: &Ctx, input: ListLogFilesInput) -> Result<Value, String> {
    let directory = input.directory.unwrap_or_else(|| {
        wzread_core::paths::log_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default()
    });
    Ok(json!(
        wzread_core::commands::system::database::list_log_files(directory).await?
    ))
}

async fn h_wipe_database_command(_ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    Ok(json!(
        wzread_core::commands::system::database::wipe_database_command().await?
    ))
}

async fn h_sync_status(ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    wzread_core::commands::system::sync::sync_status(ctx.session.clone()).await
}

async fn h_sync_start_host(ctx: &Ctx, input: SyncStartHostInput) -> Result<Value, String> {
    wzread_core::commands::system::sync::sync_start_host(ctx.session.clone(), input.port).await
}

async fn h_sync_stop_host(_ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    wzread_core::commands::system::sync::sync_stop_host().await
}

async fn h_sync_connect(ctx: &Ctx, input: SyncConnectInput) -> Result<Value, String> {
    wzread_core::commands::system::sync::sync_connect(ctx.session.clone(), input.peer_address, input.code)
        .await
}

async fn h_web_status(_ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    web_status_value().await
}

async fn h_web_set_access(_ctx: &Ctx, payload: Value) -> Result<Value, String> {
    web_set_access_value(&payload).await
}

async fn h_web_start_pairing(_ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    crate::web::create_pairing()
}

async fn h_web_list_devices(_ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    crate::web::list_devices()
}

async fn h_web_revoke_device(_ctx: &Ctx, input: WebRevokeDeviceInput) -> Result<Value, String> {
    crate::web::revoke_device(input.id)?;
    Ok(json!({ "success": true }))
}

async fn h_media_server_status(ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    wzread_core::commands::extensions::media_server::media_server_status(ctx.pool()?).await
}

async fn h_media_server_save(ctx: &Ctx, input: MediaServerSaveInput) -> Result<Value, String> {
    wzread_core::commands::extensions::media_server::media_server_save(
        ctx.pool()?,
        &input.provider,
        &input.jellyfin_url,
        &input.jellyfin_api_key,
    )
}

async fn h_media_server_install(ctx: &Ctx, payload: Value) -> Result<Value, String> {
    let pool = ctx.pool()?.clone();
    let extension_id = payload
        .get("extension_id")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let installed = tokio::task::spawn_blocking(move || {
        wzread_core::commands::extensions::media_server::install_builtin(&pool, &extension_id)
    })
    .await
    .map_err(|e| e.to_string())??;
    wzread_core::extension::ExtensionHandler::invalidate().await;
    Ok(installed)
}

async fn h_jellyfin_test(ctx: &Ctx, input: JellyfinTestInput) -> Result<Value, String> {
    wzread_core::commands::extensions::media_server::jellyfin_test(ctx.pool()?, &input.url, &input.api_key).await
}

async fn h_mangabaka_feed(_ctx: &Ctx, input: MangabakaFeedInput) -> Result<Value, String> {
    wzread_core::sync::tracker::api::mangabaka_feed(&input.kind, &input.section, input.page, input.limit).await
}

async fn h_mangabaka_search(_ctx: &Ctx, input: MangabakaSearchInput) -> Result<Value, String> {
    wzread_core::sync::tracker::api::mangabaka_search(&input.query, &input.kind, input.page, input.limit).await
}

async fn h_accounts_list(_ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    Ok(wzread_core::commands::accounts::accounts_list()?)
}

async fn h_accounts_local(_ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    actix_web::rt::task::spawn_blocking(wzread_core::accounts::local_session)
        .await
        .map_err(|e| e.to_string())?
}

async fn h_accounts_create(ctx: &Ctx, input: CreateAccountInput) -> Result<Value, String> {
    Ok(wzread_core::commands::accounts::accounts_create(
        &input.name,
        &input.password,
        &input.avatar,
        ctx.device_id,
    )?)
}

async fn h_accounts_unlock(ctx: &Ctx, input: UnlockInput) -> Result<Value, String> {
    Ok(wzread_core::commands::accounts::accounts_unlock(
        input.id,
        &input.password,
        ctx.device_id,
    )?)
}

async fn h_accounts_lock(_ctx: &Ctx, input: SessionInput) -> Result<Value, String> {
    Ok(wzread_core::commands::accounts::accounts_lock(&input.session)?)
}

async fn h_accounts_logout(_ctx: &Ctx, input: LogoutInput) -> Result<Value, String> {
    Ok(wzread_core::commands::accounts::accounts_logout(input.session.as_deref())?)
}

async fn h_accounts_set_profile(_ctx: &Ctx, input: PasswordSessionInput) -> Result<Value, String> {
    Ok(wzread_core::commands::accounts::accounts_set_profile(
        &input.session,
        &input.password,
        &input.profile,
    )?)
}

async fn h_accounts_get_profile(_ctx: &Ctx, input: PasswordSessionInput) -> Result<Value, String> {
    Ok(wzread_core::commands::accounts::accounts_get_profile(
        &input.session,
        &input.password,
    )?)
}

async fn h_accounts_delete(_ctx: &Ctx, input: PasswordSessionInput) -> Result<Value, String> {
    Ok(wzread_core::commands::accounts::accounts_delete(
        &input.session,
        &input.password,
    )?)
}

async fn h_accounts_session_valid(_ctx: &Ctx, input: SessionInput) -> Result<Value, String> {
    Ok(json!(
        wzread_core::accounts::session_account_id(&input.session).is_some()
    ))
}

async fn h_install_paperback_source(ctx: &Ctx, input: PaperbackInput) -> Result<Value, String> {
    wzread_core::commands::extension::install_paperback_source_command(
        ctx.session.clone(),
        input.registry_url,
        input.source_id,
        input.confirm,
    )
    .await
}

async fn h_legacy_data_status(_ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    Ok(wzread_core::commands::accounts::legacy_data_status()?)
}

async fn h_legacy_data_import(_ctx: &Ctx, input: SessionInput) -> Result<Value, String> {
    Ok(wzread_core::commands::accounts::legacy_data_import(&input.session)?)
}

async fn h_cloudflare_store_cookies(_ctx: &Ctx, input: CloudflareCookiesInput) -> Result<Value, String> {
    wzsource::http_proxy::cloudflare_store_cookies(input.extension_id, input.domain, input.cookies)?;
    Ok(Value::Null)
}

async fn h_cloudflare_get_cookies(_ctx: &Ctx, input: CloudflareDomainInput) -> Result<Value, String> {
    let cookies = wzsource::http_proxy::cloudflare_get_cookies(input.extension_id, input.domain)?;
    Ok(json!(cookies))
}

async fn h_suwayomi_status(_ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    Ok(wzread_core::suwayomi::status().await)
}

async fn h_search_start(ctx: &Ctx, input: SearchStartInput) -> Result<Value, String> {
    let conn_id = ctx.conn_id.ok_or("No connection context")?;
    let account = AccountContext {
        account_id: ctx.account_id(),
        pool: ctx.pool()?.clone(),
    };
    let search_id = crate::search::run(
        &ctx.bus,
        &account,
        conn_id,
        input.extension_id.as_deref().unwrap_or("all"),
        input.query_type.as_deref().unwrap_or("search"),
        input.query,
        input.page,
        input.kind,
    )
    .await;
    Ok(json!({ "search_id": search_id }))
}

async fn h_search_cancel(ctx: &Ctx, payload: Value) -> Result<Value, String> {
    let conn_id = ctx.conn_id.ok_or("No connection context")?;
    let search_id = payload
        .get("search_id")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    crate::search::cancel(&search_id, conn_id);
    Ok(json!({ "cancelled": true }))
}

async fn h_media_play(ctx: &Ctx, input: MediaPlayInput) -> Result<Value, String> {
    let account_id = ctx.account_id();
    let pool = ctx.pool()?.clone();
    let bus = ctx.bus.clone();
    let device = ctx.device_id;
    let handler = wzread_core::extension::ExtensionHandler::new(String::new(), pool, bus);
    let streams = handler
        .get_episode_streams(&input.extension_id, &input.id, &input.chapter)
        .await
        .map_err(|e| e.to_string())?;
    Ok(crate::media::create_session(account_id, device, &streams.streams))
}

async fn h_extension_download(ctx: &Ctx, payload: Value) -> Result<Value, String> {
    let pool = ctx.pool()?.clone();
    let bus = ctx.bus.clone();
    let extension_id = payload
        .get("extension_id")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let source_id = payload
        .get("source_id")
        .map(|v| match v {
            Value::Number(n) => n.to_string(),
            Value::String(s) => s.clone(),
            _ => v.to_string(),
        })
        .filter(|s| !s.is_empty() && s != "null");
    let source_name = payload
        .get("source_name")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    wzread_core::commands::extension::download_extension_with(
        &pool,
        &bus,
        extension_id,
        source_id,
        source_name,
    )
    .await
}

async fn h_extension_download_status(ctx: &Ctx, input: DownloadStatusInput) -> Result<Value, String> {
    let handler = wzread_core::extension::ExtensionHandler::new(
        String::new(),
        ctx.pool()?.clone(),
        ctx.bus.clone(),
    );
    if let Some(worker) = handler.get_worker_status(&input.worker_id).await {
        Ok(json!({
            "success": true,
            "worker_id": worker.id,
            "extension_id": worker.extension_id,
            "status": worker.status,
            "message": worker.message,
            "completed": worker.completed,
            "error": worker.error,
        }))
    } else {
        Ok(json!({
            "success": false,
            "error": "Worker not found",
        }))
    }
}

async fn h_extension_browse(ctx: &Ctx, input: BrowseInput) -> Result<Value, String> {
    let pool = ctx.pool()?;
    wzread_core::commands::events::extension_event::browse_with(
        pool,
        &ctx.bus,
        input.extension_id,
        input.query_type,
        input.query,
        input.page,
    )
    .await
}

async fn h_chapter_download(ctx: &Ctx, payload: Value) -> Result<Value, String> {
    let inner = payload.get("input").cloned().unwrap_or(payload);
    let input: wzread_core::models::DownloadChapterInput =
        serde_json::from_value(inner).map_err(|message| format!("Invalid chapter input: {}", message))?;
    let pool = ctx.pool()?;
    wzread_core::commands::chapter::download_chapter_with(pool, &ctx.bus, input).await
}

async fn h_chapter_downloads(ctx: &Ctx, payload: Value) -> Result<Value, String> {
    let comic_title = payload
        .get("comic_title")
        .and_then(|v| v.as_str())
        .or_else(|| payload.get("title").and_then(|v| v.as_str()))
        .unwrap_or_default()
        .to_string();
    Ok(wzread_core::commands::events::chapters_event::chapter_downloads_value(
        ctx.pool()?,
        &comic_title,
    ))
}

async fn h_reading_history(ctx: &Ctx, payload: Value) -> Result<Value, String> {
    if let Some(operation) = payload.get("operation").and_then(|v| v.as_str()) {
        let inner = payload.get("payload").cloned().unwrap_or(Value::Null);
        wzread_core::commands::events::history_event::dispatch(operation, &inner, ctx.pool()?, &ctx.bus).await
    } else {
        wzread_core::commands::events::history_event::reading_history_with(ctx.pool()?, &payload)
    }
}

async fn h_events(ctx: &Ctx, payload: Value) -> Result<Value, String> {
    if let Some(ops) = payload.get("operations").and_then(|v| v.as_array()) {
        let mut results = Vec::new();
        for op in ops {
            let op_name = op.get("operation").and_then(|v| v.as_str()).unwrap_or("");
            let op_payload = op.get("payload").cloned().unwrap_or(Value::Null);
            match call(ctx, op_name, op_payload).await {
                Ok(result) => results.push(json!({ "operation": op_name, "result": result })),
                Err(error) => results.push(json!({ "operation": op_name, "error": error })),
            }
        }
        Ok(Value::Array(results))
    } else {
        let operation = payload
            .get("operation")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let op_payload = payload.get("payload").cloned().unwrap_or(Value::Null);
        call(ctx, operation, op_payload).await
    }
}

async fn h_invoke(ctx: &Ctx, payload: Value) -> Result<Value, String> {
    let command = payload
        .get("command")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let args = payload.get("args").cloned().unwrap_or(Value::Null);
    call(ctx, &command, args).await
}

async fn h_updates_latest(ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    wzread_core::commands::events::comics_event::latest_updates_value(ctx.pool()?).await
}

async fn h_tracked_comics(ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    let conn = DbConn::get(ctx.pool()?).map_err(|e| e.to_string())?;
    Ok(wzread_core::commands::events::settings_event::tracked_comics_value(&conn)?)
}

async fn h_settings_get(ctx: &Ctx, payload: Value) -> Result<Value, String> {
    crate::ws::read_setting(Some(ctx.pool()?), &payload, ctx.is_host).await
}

async fn h_settings_set(ctx: &Ctx, payload: Value) -> Result<Value, String> {
    crate::ws::write_setting(Some(ctx.pool()?), &payload, ctx.is_host).await?;
    Ok(json!({ "success": true }))
}

async fn h_subscribe(_ctx: &Ctx, payload: Value) -> Result<Value, String> {
    wzread_core::commands::events::subscribe(&payload).await
}

async fn h_purge_extensions(ctx: &Ctx, _payload: Value) -> Result<Value, String> {
    let removed = wzread_core::commands::events::extension_event::purge_extension_cache(ctx.pool()?).await?;
    Ok(json!({ "removed": removed }))
}

pub async fn web_status_value() -> Result<Value, String> {
    if cfg!(target_os = "android") {
        return Ok(json!({
            "enabled": false,
            "supported": false,
            "port": Value::Null,
            "running_port": Value::Null,
            "effective_port": Value::Null,
            "ip": Value::Null,
            "url": Value::Null,
        }));
    }
    let enabled = wzread_core::accounts::system::get_host_setting_bool("web_access_enabled");
    let configured_port = wzread_core::accounts::system::get_host_setting_u16("web_port")
        .unwrap_or(crate::web::DEFAULT_WEB_PORT);
    let running_port = crate::web::running_port();
    let ip = crate::auth::primary_lan_ip()
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let effective_port = running_port.unwrap_or(configured_port);
    Ok(json!({
        "enabled": enabled,
        "configured_port": configured_port,
        "running_port": running_port,
        "url": format!("http://{}:{}/", ip, effective_port),
        "ip": ip,
    }))
}

async fn web_set_access_value(args: &Value) -> Result<Value, String> {
    let enabled = args
        .get("enabled")
        .and_then(|v| match v {
            Value::Bool(b) => Some(*b),
            Value::String(s) => Some(s == "true"),
            _ => None,
        })
        .ok_or_else(|| "Missing enabled flag".to_string())?;
    let port = args
        .get("port")
        .and_then(|v| match v {
            Value::Number(n) => n.as_u64().map(|n| n as u16),
            Value::String(s) => s.trim().parse::<u16>().ok(),
            _ => None,
        })
        .unwrap_or(crate::web::DEFAULT_WEB_PORT);

    wzread_core::accounts::system::set_host_setting("web_access_enabled", &json!(enabled))?;
    wzread_core::accounts::system::set_host_setting("web_port", &json!(port))?;
    if enabled {
        wzread_core::accounts::system::set_host_setting("allow_unchecked_extension_sites", &json!(false))?;
        wzread_core::commands::settings::apply_extension_site_policy();
    }

    crate::web::apply(enabled, port)?;
    web_status_value().await
}

pub async fn call_session(
    session: Option<String>,
    bus: Arc<ExtensionBus>,
    operation: Option<String>,
    payload: Option<Value>,
    operations: Option<Vec<Value>>,
) -> Result<Value, String> {
    let account = session
        .as_deref()
        .filter(|token| !token.is_empty())
        .and_then(wzread_core::accounts::context_for_session);
    let account_id = account.as_ref().map(|account| account.account_id).unwrap_or(0);
    let ctx = Ctx {
        conn_id: None,
        is_host: true,
        device_id: None,
        session: session.clone(),
        account,
        bus,
    };
    wzread_core::context::CURRENT_ACCOUNT
        .scope(account_id, async move {
            if let Some(ops) = operations {
                let mut results = Vec::new();
                for op in &ops {
                    let op_name = op.get("operation").and_then(|v| v.as_str()).unwrap_or("");
                    let op_payload = op.get("payload").cloned().unwrap_or(Value::Null);
                    match call(&ctx, op_name, op_payload).await {
                        Ok(result) => results.push(json!({ "operation": op_name, "result": result })),
                        Err(error) => results.push(json!({ "operation": op_name, "error": error })),
                    }
                }
                return Ok(Value::Array(results));
            }
            let payload = payload.unwrap_or(Value::Null);
            let operation = operation.unwrap_or_default();
            call(&ctx, &operation, payload).await
        })
        .await
}
