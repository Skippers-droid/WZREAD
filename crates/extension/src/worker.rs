use once_cell::sync::OnceCell;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::sync::Mutex;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DownloadWorker {
    pub id: String,
    pub extension_id: String,
    pub status: String,
    pub message: String,
    pub started_at: String,
    pub completed: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkerStatusUpdate {
    pub worker_id: String,
    pub extension_id: String,
    pub status: String,
    pub message: String,
    pub completed: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DownloadStartedEvent {
    pub worker_id: String,
    pub extension_id: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DownloadWarningEvent {
    pub worker_id: String,
    pub extension_id: String,
    pub warning: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DownloadCompletedEvent {
    pub worker_id: String,
    pub extension_id: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DownloadFailedEvent {
    pub worker_id: String,
    pub extension_id: String,
    pub error: String,
}

impl DownloadWorker {
    pub fn new(extension_id: &str) -> Self {
        Self {
            id: format!(
                "{}-{}",
                chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default(),
                std::process::id()
            ),
            extension_id: extension_id.to_string(),
            status: "starting".to_string(),
            message: "Starting download...".to_string(),
            started_at: chrono::Utc::now().to_rfc3339(),
            completed: false,
            error: None,
        }
    }
}

static APP_HANDLE: OnceCell<AppHandle> = OnceCell::new();

pub fn set_app_handle(app: AppHandle) {
    let _ = APP_HANDLE.set(app);
}

pub fn get_app_handle() -> Option<&'static AppHandle> {
    APP_HANDLE.get()
}

#[derive(Clone)]
pub struct WorkerManager {
    workers: Arc<Mutex<HashMap<String, DownloadWorker>>>,
}

impl WorkerManager {
    pub fn new() -> Self {
        Self {
            workers: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn create_worker(&self, extension_id: &str) -> String {
        let worker = DownloadWorker::new(extension_id);
        let worker_id = worker.id.clone();
        let mut workers = self.workers.lock().await;
        workers.insert(worker_id.clone(), worker);
        drop(workers);
        self.emit_started(&worker_id).await;
        worker_id
    }

    pub async fn emit_warning(&self, worker_id: &str, warning: String) {
        self.emit_warning_event(worker_id, warning).await;
    }

    pub async fn update_worker(&self, worker_id: &str, status: &str, message: &str) {
        let mut workers = self.workers.lock().await;
        if let Some(worker) = workers.get_mut(worker_id) {
            worker.status = status.to_string();
            worker.message = message.to_string();
            drop(workers);
        }
    }

    pub async fn complete_worker(&self, worker_id: &str, error: Option<String>) {
        let mut workers = self.workers.lock().await;
        if let Some(worker) = workers.get_mut(worker_id) {
            worker.completed = true;
            worker.error = error.clone();
            if error.is_none() {
                worker.status = "completed".to_string();
                worker.message = "Download complete!".to_string();
                drop(workers);
                self.emit_completed(worker_id).await;
            } else {
                let error_msg = error.clone().unwrap_or("Unknown error".to_string());
                worker.status = "failed".to_string();
                worker.message = format!("Error: {}", error_msg);
                drop(workers);
                self.emit_failed(worker_id, error_msg).await;
            }
        }
    }

    pub async fn get_worker(&self, worker_id: &str) -> Option<DownloadWorker> {
        let workers = self.workers.lock().await;
        workers.get(worker_id).cloned()
    }

async fn emit_warning_event(&self, worker_id: &str, warning: String) {
        if let Some(app) = get_app_handle() {
            if let Some(worker) = self.get_worker(worker_id).await {
                let event = DownloadWarningEvent {
                    worker_id: worker.id.clone(),
                    extension_id: worker.extension_id.clone(),
                    warning: warning.clone(),
                };
                let _ = app.emit("download-warning", event);
            }
        }
    }

    async fn emit_started(&self, worker_id: &str) {
        if let Some(app) = get_app_handle() {
            if let Some(worker) = self.get_worker(worker_id).await {
                let event = DownloadStartedEvent {
                    worker_id: worker.id.clone(),
                    extension_id: worker.extension_id.clone(),
                    message: worker.message.clone(),
                };
                let _ = app.emit("download-started", event);

                let update = WorkerStatusUpdate {
                    worker_id: worker.id,
                    extension_id: worker.extension_id,
                    status: worker.status,
                    message: worker.message,
                    completed: worker.completed,
                    error: worker.error,
                };
                let _ = app.emit("extension-download-status", update);
            }
        }
    }

    async fn emit_completed(&self, worker_id: &str) {
        if let Some(app) = get_app_handle() {
            if let Some(worker) = self.get_worker(worker_id).await {
                let event = DownloadCompletedEvent {
                    worker_id: worker.id.clone(),
                    extension_id: worker.extension_id.clone(),
                    message: worker.message.clone(),
                };
                let _ = app.emit("download-completed", event);

                let update = WorkerStatusUpdate {
                    worker_id: worker.id,
                    extension_id: worker.extension_id,
                    status: worker.status,
                    message: worker.message,
                    completed: worker.completed,
                    error: worker.error,
                };
                let _ = app.emit("extension-download-status", update);
            }
        }
    }

    async fn emit_failed(&self, worker_id: &str, error: String) {
        if let Some(app) = get_app_handle() {
            if let Some(worker) = self.get_worker(worker_id).await {
                let event = DownloadFailedEvent {
                    worker_id: worker.id.clone(),
                    extension_id: worker.extension_id.clone(),
                    error: error.clone(),
                };
                let _ = app.emit("download-failed", event);

                let update = WorkerStatusUpdate {
                    worker_id: worker.id,
                    extension_id: worker.extension_id,
                    status: "failed".to_string(),
                    message: error.clone(),
                    completed: true,
                    error: Some(error),
                };
                let _ = app.emit("extension-download-status", update);
            }
        }
    }

    pub async fn cleanup_completed_workers(&self) {
        let mut workers = self.workers.lock().await;
        let now = chrono::Utc::now();
        workers.retain(|_, w| {
            if w.completed {
                if let Ok(started) = chrono::DateTime::parse_from_rfc3339(&w.started_at) {
                    let duration = now.signed_duration_since(started);
                    if duration.num_seconds() > 300 {
                        return false;
                    }
                }
            }
            true
        });
    }
}
