use std::sync::{Arc, OnceLock};

use zeroize::Zeroizing;

tokio::task_local! {
    pub static CURRENT_ACCOUNT: i64;
}

pub fn current_account() -> Option<i64> {
    CURRENT_ACCOUNT.try_with(|account| *account).ok()
}

type SensitiveKeyProvider = Box<dyn Fn(i64) -> Option<Zeroizing<[u8; 32]>> + Send + Sync>;
type SessionRevokedHook = Box<dyn Fn(&str) + Send + Sync>;
type AccountUnusedHook = Box<dyn Fn(Option<i64>) + Send + Sync>;

static SENSITIVE_KEY_PROVIDER: OnceLock<SensitiveKeyProvider> = OnceLock::new();
static SESSION_REVOKED_HOOK: OnceLock<SessionRevokedHook> = OnceLock::new();
static ACCOUNT_UNUSED_HOOK: OnceLock<AccountUnusedHook> = OnceLock::new();

pub fn set_sensitive_key_provider(provider: SensitiveKeyProvider) {
    let _ = SENSITIVE_KEY_PROVIDER.set(provider);
}

pub fn sensitive_key(account_id: i64) -> Option<Zeroizing<[u8; 32]>> {
    SENSITIVE_KEY_PROVIDER.get().and_then(|provider| provider(account_id))
}

pub fn sensitive_key_current() -> Option<Zeroizing<[u8; 32]>> {
    current_account().and_then(sensitive_key)
}

pub fn set_session_revoked_hook(hook: SessionRevokedHook) {
    let _ = SESSION_REVOKED_HOOK.set(hook);
}

pub fn revoke_session_hook(token: &str) {
    if let Some(hook) = SESSION_REVOKED_HOOK.get() {
        hook(token);
    }
}

pub fn set_account_unused_hook(hook: AccountUnusedHook) {
    let _ = ACCOUNT_UNUSED_HOOK.set(hook);
}

pub fn account_unused_hook(account_id: Option<i64>) {
    if let Some(hook) = ACCOUNT_UNUSED_HOOK.get() {
        hook(account_id);
    }
}

type AppEventForwarder = Box<dyn Fn(serde_json::Value) + Send + Sync>;
type AssetResolver = Box<dyn Fn(&str) -> Option<(String, Vec<u8>)> + Send + Sync>;

static APP_EVENT_FORWARDER: OnceLock<AppEventForwarder> = OnceLock::new();
static ASSET_RESOLVER: OnceLock<AssetResolver> = OnceLock::new();

pub fn set_app_event_forwarder(forwarder: AppEventForwarder) {
    let _ = APP_EVENT_FORWARDER.set(forwarder);
}

pub fn push_app_event(payload: serde_json::Value) {
    if let Some(forwarder) = APP_EVENT_FORWARDER.get() {
        forwarder(payload);
    }
}

pub fn set_asset_resolver(resolver: AssetResolver) {
    let _ = ASSET_RESOLVER.set(resolver);
}

pub fn resolve_asset(path: &str) -> Option<(String, Vec<u8>)> {
    ASSET_RESOLVER.get().and_then(|resolver| resolver(path))
}

pub type ExtensionTransport = Arc<dyn Fn(&str) -> bool + Send + Sync>;
type ExtensionResponseHandler = Box<dyn Fn(String, serde_json::Value) + Send + Sync>;

static EXTENSION_TRANSPORT: OnceLock<ExtensionTransport> = OnceLock::new();
static EXTENSION_RESPONSE_HANDLER: OnceLock<ExtensionResponseHandler> = OnceLock::new();

pub fn set_extension_transport(transport: ExtensionTransport) {
    let _ = EXTENSION_TRANSPORT.set(transport);
}

pub fn extension_transport() -> Option<&'static ExtensionTransport> {
    EXTENSION_TRANSPORT.get()
}

pub fn set_extension_response_handler(handler: ExtensionResponseHandler) {
    let _ = EXTENSION_RESPONSE_HANDLER.set(handler);
}

pub fn dispatch_extension_response(id: String, payload: serde_json::Value) {
    if let Some(handler) = EXTENSION_RESPONSE_HANDLER.get() {
        handler(id, payload);
    }
}

type DownloadSaver = Box<dyn Fn(&str, &str) -> Option<String> + Send + Sync>;

static DOWNLOAD_SAVER: OnceLock<DownloadSaver> = OnceLock::new();

pub fn set_download_saver(saver: DownloadSaver) {
    let _ = DOWNLOAD_SAVER.set(saver);
}

pub fn save_to_downloads(filename: &str, text: &str) -> Option<String> {
    DOWNLOAD_SAVER.get().and_then(|saver| saver(filename, text))
}

type ServerInfoProvider = Box<dyn Fn() -> Option<(String, String)> + Send + Sync>;

static SERVER_INFO_PROVIDER: OnceLock<ServerInfoProvider> = OnceLock::new();

pub fn set_server_info_provider(provider: ServerInfoProvider) {
    let _ = SERVER_INFO_PROVIDER.set(provider);
}

pub fn server_info() -> Option<(String, String)> {
    SERVER_INFO_PROVIDER.get().and_then(|provider| provider())
}

pub fn spawn<F>(future: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(future);
        return;
    }
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    let runtime = match RUNTIME.get() {
        Some(runtime) => runtime,
        None => {
            let built = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .thread_name("wzread-core")
                .build();
            match built {
                Ok(runtime) => {
                    let _ = RUNTIME.set(runtime);
                    match RUNTIME.get() {
                        Some(runtime) => runtime,
                        None => {
                            tracing::error!("Core task runtime is unavailable");
                            return;
                        }
                    }
                }
                Err(error) => {
                    tracing::error!("Failed to start core task runtime: {}", error);
                    return;
                }
            }
        }
    };
    runtime.spawn(future);
}
