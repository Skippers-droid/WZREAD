pub mod builtin;
pub mod bus;
mod extension_ops;
mod handler;
mod manga_ops;
pub mod provider;

pub use wzsource::helpers;
pub use wzsource::http_proxy;
pub use wzsource::loader;
pub use wzsource::validation::{self, validate_manga_info_request};
pub use wzsource::worker::{self, DownloadWorker, WorkerManager};

pub use handler::ExtensionHandler;
pub use wzsource::bus::ExtensionBus;

struct WzSecureStore;

impl wzsource::runtime::paperback::SecureStoreBridge for WzSecureStore {
    fn get(&self, key: &str) -> Option<String> {
        let ctx = crate::accounts::sessions::active_contexts().into_iter().find(|ctx| {
            crate::context::current_account().map(|id| id == ctx.account_id).unwrap_or(true)
        })?;
        crate::accounts::sensitive_get(&ctx.pool, key).ok().filter(|v| !v.is_empty())
    }

    fn set(&self, key: &str, value: &str) {
        let ctx = crate::accounts::sessions::active_contexts().into_iter().find(|ctx| {
            crate::context::current_account().map(|id| id == ctx.account_id).unwrap_or(true)
        });
        if let Some(ctx) = ctx {
            let _ = crate::accounts::sensitive_set(&ctx.pool, key, value);
        }
    }
}

pub fn init_runtime_bridges() {
    wzsource::runtime::tachiyomi::set_suwayomi_bridge(std::sync::Arc::new(
        provider::SuwayomiRuntimeBridge,
    ));
    wzsource::runtime::paperback::set_secure_store(std::sync::Arc::new(WzSecureStore));
}