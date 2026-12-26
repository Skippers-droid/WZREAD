use anyhow::{Context, Result};
use std::path::Path;
use tokio::process::{Child, Command};

#[cfg(windows)]
fn assign_to_kill_on_close_job(child: &Child) -> Result<()> {
    use std::sync::OnceLock;
    use windows_sys::Win32::System::JobObjects::*;

    static JOB: OnceLock<isize> = OnceLock::new();
    let job = *JOB.get_or_init(|| unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return 0;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            std::mem::size_of_val(&info) as u32,
        );
        if ok == 0 { 0 } else { job as isize }
    });
    let handle = child.raw_handle().context("sidecar already exited")?;
    if job == 0 || unsafe { AssignProcessToJobObject(job as _, handle as _) } == 0 {
        anyhow::bail!("could not assign sidecar to job object: {}", std::io::Error::last_os_error());
    }
    Ok(())
}

pub fn spawn_server(
    java: &Path,
    jar: &Path,
    root: &Path,
    _port: u16,
    log_path: &Path,
) -> Result<(Child, Option<u32>)> {
    if let Some(parent) = log_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)
        .context("failed to open sidecar log file")?;
    let stdout = file.try_clone()?;
    let stderr = file.try_clone()?;

    let mut cmd = Command::new(java);
    cmd.arg(format!(
        "-Dsuwayomi.tachidesk.config.server.rootDir={}",
        root.display()
    ))
    .arg("-jar")
    .arg(jar)
    .stdout(std::process::Stdio::from(stdout))
    .stderr(std::process::Stdio::from(stderr))
    .stdin(std::process::Stdio::null())
    .kill_on_drop(true);

    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);

    let child = cmd.spawn().context("failed to launch the sidecar JVM")?;

    #[cfg(windows)]
    if let Err(e) = assign_to_kill_on_close_job(&child) {
        tracing::warn!("could not assign sidecar to job object: {:#}", e);
    }

    let pid = child.id();
    Ok((child, pid))
}

pub async fn health_ok(port: u16, auth_header: &str) -> bool {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    let client = CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(3))
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .unwrap_or_default()
    });

    let url = format!(
        "http://127.0.0.1:{}/api/v1/category?status=0&offset=0&limit=1",
        port
    );
    match client
        .get(&url)
        .header(reqwest::header::AUTHORIZATION, auth_header)
        .send()
        .await
    {
        Ok(resp) => resp.status().is_success(),
        Err(_) => false,
    }
}
