pub fn show_startup_error(app: &tauri::App, message: &str) {
    tracing::error!("Startup failed: {}", message);
    eprintln!("WZRead startup failed: {}", message);

    let detail = serde_json::to_string(message)
        .unwrap_or_else(|_| "\"Unknown startup error\"".to_string());

    let builder = tauri::WebviewWindowBuilder::new(
        app,
        "main",
        tauri::WebviewUrl::App("startup-error.html".into()),
    )
    .title("WZRead startup error")
    .inner_size(800.0, 600.0)
    .initialization_script(&format!(
        "window.__WZREAD_STARTUP_ERROR__ = {};",
        detail
    ))
    .initialization_script(
        "window.addEventListener('DOMContentLoaded', function () { if (window.renderStartupError) { window.renderStartupError(); } });",
    );

    match builder.build() {
        Ok(window) => {
            let _ = window.eval("if (window.renderStartupError) { window.renderStartupError(); }");
        }
        Err(err) => {
            tracing::error!("Failed to show startup error page: {}", err);
        }
    }
}
