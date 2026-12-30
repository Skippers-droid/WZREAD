pub mod client;
pub mod config;
pub mod download;
pub mod image_server;
pub mod process;

use anyhow::{Context, Result};
use client::{SuwayomiClient, SuwayomiSource};
use once_cell::sync::Lazy;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::process::Child;
use tokio::sync::RwLock;

const SOURCE_CACHE_TTL: Duration = Duration::from_secs(60);
const STARTUP_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, serde::Serialize)]
pub struct ManagerState {
    pub phase: String,
    pub detail: String,
    pub error: String,
    pub port: u16,
    pub image_port: u16,
    pub version: String,
    pub java: String,
}

impl Default for ManagerState {
    fn default() -> Self {
        Self {
            phase: "idle".to_string(),
            detail: String::new(),
            error: String::new(),
            port: 0,
            image_port: 0,
            version: download::SUWAYOMI_VERSION.to_string(),
            java: String::new(),
        }
    }
}

static STATE: OnceLock<RwLock<ManagerState>> = OnceLock::new();
static CHILD: OnceLock<Mutex<Option<(Child, Option<u32>)>>> = OnceLock::new();
static STARTED: AtomicBool = AtomicBool::new(false);
static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);
static RUNTIME_ENABLED: AtomicBool = AtomicBool::new(true);
static SOURCE_CACHE: Lazy<RwLock<Option<(Instant, Vec<SuwayomiSource>)>>> =
    Lazy::new(|| RwLock::new(None));

fn state() -> &'static RwLock<ManagerState> {
    STATE.get_or_init(|| RwLock::new(ManagerState::default()))
}

fn child_slot() -> &'static Mutex<Option<(Child, Option<u32>)>> {
    CHILD.get_or_init(|| Mutex::new(None))
}

pub fn set_runtime_enabled(enabled: bool) {
    RUNTIME_ENABLED.store(enabled, Ordering::SeqCst);
}

pub fn is_runtime_enabled() -> bool {
    RUNTIME_ENABLED.load(Ordering::SeqCst)
}

async fn set_state(patch: impl FnOnce(&mut ManagerState)) {
    let mut guard = state().write().await;
    patch(&mut guard);
}

pub fn start() {
    if !RUNTIME_ENABLED.load(Ordering::SeqCst) {
        return;
    }
    if STARTED.load(Ordering::SeqCst) && !SHUTTING_DOWN.load(Ordering::SeqCst) {
        return;
    }
    if !STARTED.swap(true, Ordering::SeqCst) {
        SHUTTING_DOWN.store(false, Ordering::SeqCst);
        spawn_supervisor();
    }
}

fn spawn_supervisor() {
    std::thread::spawn(|| {
        let rt = match tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("suwayomi-supervisor")
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                tracing::error!("failed to create suwayomi tokio runtime: {:#}", e);
                set_state_blocking(|s| {
                    s.phase = "error".to_string();
                    s.error = format!("failed to create runtime: {:#}", e);
                    s.detail = "Sidecar failed to start".to_string();
                });
                return;
            }
        };
        rt.block_on(async {
            if let Err(e) = run_supervisor().await {
                tracing::error!("suwayomi supervisor failed: {:#}", e);
                set_state(|s| {
                    s.phase = "error".to_string();
                    s.error = format!("{:#}", e);
                    s.detail = "Sidecar failed to start".to_string();
                })
                .await;
            }
        });
    });
}

fn set_state_blocking(patch: impl FnOnce(&mut ManagerState)) {
    if let Ok(mut guard) = state().try_write() {
        patch(&mut guard);
    }
}

pub fn shutdown() {
    if !STARTED.load(Ordering::SeqCst) {
        return;
    }
    SHUTTING_DOWN.store(true, Ordering::SeqCst);
    STARTED.store(false, Ordering::SeqCst);

    let (mut child, pid) = if let Ok(mut guard) = child_slot().lock() {
        match guard.take() {
            Some((child, pid)) => (child, pid),
            None => return,
        }
    } else {
        return
    };

    let _ = child.start_kill();

    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {}
            Err(_) => break,
        }
        std::thread::sleep(Duration::from_millis(200));
    }

    if let Some(pid) = pid {
        let _ = pid;
        if child.try_wait().map(|v| v.is_none()).unwrap_or(true) {
            #[cfg(target_os = "windows")]
            {
                let _ = std::process::Command::new("taskkill")
                    .args(["/F", "/T", "/PID", &pid.to_string()])
                    .status();
            }
        }
    }
}

pub async fn client() -> Option<SuwayomiClient> {
    let guard = state().read().await;
    if guard.phase != "running" || guard.port == 0 {
        return None;
    }
    let root = config::suwayomi_dir().ok()?;
    let creds = config::load_or_create_credentials(&root).ok()?;
    Some(SuwayomiClient::new(
        format!("http://127.0.0.1:{}", guard.port),
        config::basic_auth_header(&creds),
    ))
}

pub async fn image_base() -> Option<String> {
    let guard = state().read().await;
    if guard.image_port == 0 {
        return None;
    }
    Some(format!("http://127.0.0.1:{}", guard.image_port))
}

pub async fn is_running() -> bool {
    state().read().await.phase == "running"
}

pub async fn installed_sources() -> Result<Vec<SuwayomiSource>> {
    {
        let cache = SOURCE_CACHE.read().await;
        if let Some((at, sources)) = cache.as_ref() {
            if at.elapsed() < SOURCE_CACHE_TTL {
                return Ok(sources.clone());
            }
        }
    }

    let c = client().await.context("Start Suwayomi in Settings")?;
    let sources = c.installed_sources().await?;
    let mut cache = SOURCE_CACHE.write().await;
    *cache = Some((Instant::now(), sources.clone()));
    Ok(sources)
}

pub fn invalidate_source_cache() {
    if let Ok(mut cache) = SOURCE_CACHE.try_write() {
        *cache = None;
    }
}

pub async fn status() -> Value {
    let guard = state().read().await;
    json!({
        "running": guard.phase == "running",
        "phase": guard.phase,
        "detail": guard.detail,
        "error": guard.error,
        "port": guard.port,
        "image_base": format!(
            "http://127.0.0.1:{}",
            if guard.image_port == 0 { config::IMAGE_PROXY_PORT } else { guard.image_port }
        ),
        "version": guard.version,
        "java": guard.java,
    })
}

async fn run_supervisor() -> Result<()> {
    let root = config::suwayomi_dir()?;
    let creds = config::load_or_create_credentials(&root)?;

    let image_port = image_server::start(&config::IMAGE_PROXY_PORTS)
        .await
        .context("no loopback port available for the image proxy")?;
    set_state(|s| {
        s.image_port = image_port;
        s.phase = "preparing".to_string();
        s.detail = "Preparing sidecar runtime…".to_string();
    })
    .await;

    let runtime = {
        let root_clone = root.clone();
        tokio::task::spawn_blocking(move || {
            let handle = tokio::runtime::Handle::current();
            handle.block_on(download::ensure_runtime(&root_clone, &|msg| {
                let msg = msg.to_string();
                tokio::spawn(async move {
                    set_state(|s| {
                        s.phase = "preparing".to_string();
                        s.detail = msg;
                    })
                    .await;
                });
            }))
        })
        .await
        .context("runtime preparation task panicked")??
    };

    set_state(|s| {
        s.java = runtime.java.display().to_string();
        s.version = download::SUWAYOMI_VERSION.to_string();
        s.detail = String::new();
    })
    .await;

    let mut attempts: u32 = 0;
    loop {
        if SHUTTING_DOWN.load(Ordering::SeqCst) {
            break;
        }

        set_state(|s| {
            s.phase = "starting".to_string();
            s.detail = "Starting sidecar…".to_string();
            s.error.clear();
        })
        .await;

        match launch_once(&root, &creds, &runtime).await {
            Ok(uptime) => {
                if SHUTTING_DOWN.load(Ordering::SeqCst) {
                    break;
                }
                if uptime > Duration::from_secs(60) {
                    attempts = 0;
                }
                attempts += 1;
                if attempts > 5 {
                    set_state(|s| {
                        s.phase = "error".to_string();
                        s.error = "sidecar exited repeatedly".to_string();
                        s.detail = "Sidecar keeps crashing — see logs".to_string();
                    })
                    .await;
                    break;
                }
                let delay = Duration::from_secs(u64::from(attempts).pow(2).min(30));
                tracing::warn!(
                    "suwayomi exited after {:?}; restarting in {:?} (attempt {})",
                    uptime,
                    delay,
                    attempts
                );
                tokio::time::sleep(delay).await;
            }
            Err(e) => {
                attempts += 1;
                if attempts > 3 {
                    return Err(e);
                }
                let delay = Duration::from_secs(u64::from(attempts).pow(2) * 2);
                tracing::warn!("suwayomi launch failed: {:#}; retrying in {:?}", e, delay);
                tokio::time::sleep(delay).await;
            }
        }
    }

    set_state(|s| {
        s.phase = "stopped".to_string();
        s.detail.clear();
        s.port = 0;
    })
    .await;
    Ok(())
}

async fn recover_stale_database(root: &PathBuf) -> Result<()> {
    let db_path = root.join("database.mv.db");

    if !db_path.exists() {
        return Ok(());
    }

    let root_arg = format!("-Dsuwayomi.tachidesk.config.server.rootDir={}", root.display());

    #[cfg(windows)]
    {
        let kill_cmd = format!(
            "Get-Process | Where-Object {{ $_.CommandLine -like '*{}*' }} | ForEach-Object {{ Stop-Process -Id $_.Id -Force }}",
            root_arg
        );
        let check_cmd = format!(
            "Get-Process | Where-Object {{ $_.CommandLine -like '*{}*' }} | Select-Object -ExpandProperty Id",
            root_arg
        );
        let _ = std::process::Command::new("powershell")
            .args(["-Command", kill_cmd.as_str()])
            .output();
        for attempt in 0..10 {
            if !db_path.exists() {
                return Ok(());
            }
            let output = std::process::Command::new("powershell")
                .args(["-Command", check_cmd.as_str()])
                .output();
            if let Ok(output) = output {
                let text = String::from_utf8_lossy(&output.stdout);
                if text.trim().is_empty() {
                    return Ok(());
                }
            }
            if attempt < 9 {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
        return Err(anyhow::anyhow!(
            "Suwayomi database is locked by another process: {}",
            db_path.display()
        ));
    }

    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("pkill").args(["-f", &root_arg]).status();
        for attempt in 0..10 {
            if !db_path.exists() {
                return Ok(());
            }
            let output = std::process::Command::new("pgrep").args(["-f", &root_arg]).output();
            if let Ok(output) = output {
                let text = String::from_utf8_lossy(&output.stdout);
                if text.trim().is_empty() {
                    return Ok(());
                }
            }
            if attempt < 9 {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
        return Err(anyhow::anyhow!(
            "Suwayomi database is locked by another process: {}",
            db_path.display()
        ));
    }
}

async fn launch_once(
    root: &PathBuf,
    creds: &config::Credentials,
    runtime: &download::Runtime,
) -> Result<Duration> {
    recover_stale_database(root).await?;

    let port = free_port().await?;
    config::write_server_conf(root, port, creds)?;
    image_server::set_upstream(port, &config::basic_auth_header(creds));

    let log_path = root.join("logs").join("server.log");
    let (child, pid) = process::spawn_server(&runtime.java, &runtime.jar, root, port, &log_path)?;

    *child_slot()
        .lock()
        .map_err(|_| anyhow::anyhow!("child lock poisoned"))? = Some((child, pid));

    if SHUTTING_DOWN.load(Ordering::SeqCst) {
        kill_child();
        return Ok(Duration::ZERO);
    }

    set_state(|s| {
        s.port = port;
        s.phase = "starting".to_string();
        s.detail = "Waiting for the sidecar API…".to_string();
    })
    .await;

    let auth = config::basic_auth_header(creds);

    let mut healthy_at: Option<Instant> = None;
    let deadline = Instant::now() + STARTUP_TIMEOUT;
    while healthy_at.is_none() {
        if SHUTTING_DOWN.load(Ordering::SeqCst) {
            kill_child();
            return Ok(Duration::ZERO);
        }

        if process::health_ok(port, &auth).await {
            healthy_at = Some(Instant::now());
            break;
        }

        if exited_early() {
            let tail = tail_of(&log_path, 4000);
            kill_child();
            anyhow::bail!("sidecar exited during startup: {}", tail);
        }

        if Instant::now() > deadline {
            let tail = tail_of(&log_path, 4000);
            kill_child();
            anyhow::bail!("sidecar did not become healthy in time: {}", tail);
        }

        tokio::time::sleep(Duration::from_secs(2)).await;
    }

    let healthy_since = healthy_at.unwrap_or_else(Instant::now);
    set_state(|s| {
        s.phase = "running".to_string();
        s.detail = String::new();
        s.error.clear();
    })
    .await;
    tracing::info!("suwayomi sidecar healthy on 127.0.0.1:{}", port);

    loop {
        if SHUTTING_DOWN.load(Ordering::SeqCst) {
            kill_child();
            return Ok(healthy_since.elapsed());
        }
        if exited_early() {
            return Ok(healthy_since.elapsed());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

fn kill_child() {
    if let Ok(mut guard) = child_slot().lock() {
        if let Some((mut child, _pid)) = guard.take() {
            let _ = child.start_kill();
        }
    }
}

fn exited_early() -> bool {
    let Ok(mut guard) = child_slot().lock() else {
        return true;
    };
    match guard.as_mut() {
        None => true,
        Some((child, _pid)) => match child.try_wait() {
            Ok(Some(_)) => {
                *guard = None;
                true
            }
            Ok(None) => false,
            Err(_) => {
                *guard = None;
                true
            }
        },
    }
}

async fn free_port() -> Result<u16> {
    for _ in 0..32 {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        drop(listener);
        if !config::IMAGE_PROXY_PORTS.contains(&port) {
            return Ok(port);
        }
    }
    anyhow::bail!("could not allocate a free loopback port")
}

fn tail_of(path: &std::path::Path, max: usize) -> String {
    let Ok(content) = std::fs::read_to_string(path) else {
        return "no log output".to_string();
    };
    let trimmed = content.trim();
    if trimmed.len() <= max {
        return trimmed.to_string();
    }
    format!("…{}", &trimmed[trimmed.len() - max..])
}

pub async fn ensure_started() -> bool {
    if !RUNTIME_ENABLED.load(Ordering::SeqCst) {
        return false;
    }
    if is_running().await {
        return true;
    }
    start();
    let deadline = Instant::now() + Duration::from_secs(90);
    while Instant::now() < deadline {
        if is_running().await {
            tracing::info!("Suwayomi started on demand");
            return true;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    tracing::warn!("Suwayomi did not become ready after on-demand start");
    false
}

pub async fn client_ready() -> Option<SuwayomiClient> {
    if let Some(client) = client().await {
        return Some(client);
    }
    if ensure_started().await {
        client().await
    } else {
        None
    }
}
