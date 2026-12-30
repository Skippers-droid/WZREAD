pub mod accounts;
pub mod commands;
pub mod context;
pub mod db;
pub mod extension;
pub mod http_client;
pub mod models;
pub mod paths;
pub mod services;
pub mod suwayomi;
pub mod sync;
pub mod theme;

pub trait Host: Send + Sync {
    fn emit(&self, event: &str, payload: serde_json::Value);
}
