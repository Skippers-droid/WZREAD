use std::sync::{OnceLock, RwLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompatLayer {
    Auto,
    Java,
    Apk,
}

static LAYER: OnceLock<RwLock<CompatLayer>> = OnceLock::new();

fn layer() -> &'static RwLock<CompatLayer> {
    LAYER.get_or_init(|| RwLock::new(CompatLayer::Auto))
}

pub fn compat_layer() -> CompatLayer {
    layer().read().map(|value| *value).unwrap_or(CompatLayer::Auto)
}

pub fn set_compat_layer(value: CompatLayer) {
    if let Ok(mut current) = layer().write() {
        *current = value;
    }
}

pub fn parse_compat_layer(value: &str) -> Option<CompatLayer> {
    match value.trim().to_ascii_lowercase().as_str() {
        "auto" => Some(CompatLayer::Auto),
        "java" | "jar" => Some(CompatLayer::Java),
        "apk" | "dex" => Some(CompatLayer::Apk),
        _ => None,
    }
}
