use serde_json::Value;
use std::sync::OnceLock;

pub trait EventSink: Send + Sync {
    fn emit(&self, event: &str, payload: &Value);
}

static SINK: OnceLock<Box<dyn EventSink>> = OnceLock::new();

pub fn set_event_sink(sink: Box<dyn EventSink>) {
    let _ = SINK.set(sink);
}

pub fn emit<T: serde::Serialize>(event: &str, payload: &T) {
    let Some(sink) = SINK.get() else {
        return;
    };
    if let Ok(value) = serde_json::to_value(payload) {
        sink.emit(event, &value);
    }
}