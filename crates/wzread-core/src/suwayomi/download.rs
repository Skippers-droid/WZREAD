use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub const SUWAYOMI_VERSION: &str = "2.4.2366";

const SUWAYOMI_JAR_URL: &str =
    "https://github.com/Suwayomi/Suwayomi-Server/releases/download/v2.4.2366/Suwayomi-Server-v2.4.2366.jar";
const SUWAYOMI_JAR_SHA256: &str =
    "af9feb20af9d7ebe9e30769e6c6ebc7fc7ab1c447388d42e0280b1da5fe07bfd";

const JRE_BASE_URL: &str =
    "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2";

#[derive(Clone, Copy)]
enum Archive {
    Zip,
    TarGz,
}

struct JreAsset {
    file: &'static str,
    sha256: &'static str,
    archive: Archive,
}

fn jre_asset() -> Option<JreAsset> {
    let asset = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x64") => JreAsset {
            file: "OpenJDK21U-jre_x64_windows_hotspot_21.0.13.1_2.zip",
            sha256: "e15ee1e54a5a3b38027a09cedfa87bc3348d7dd3ce50866dd3d9671d7fffc6c1",
            archive: Archive::Zip,
        },
        ("linux", "x64") => JreAsset {
            file: "OpenJDK21U-jre_x64_linux_hotspot_21.0.13.1_2.tar.gz",
            sha256: "18f44fab9065217f3ba61d0eef8a7b5f3c3713aa7293001b0d4ac10ede3850f0",
            archive: Archive::TarGz,
        },
        ("linux", "aarch64") => JreAsset {
            file: "OpenJDK21U-jre_aarch64_linux_hotspot_21.0.13.1_2.tar.gz",
            sha256: "52bc58323d9266538a6361a3cf8365fc1186dd9510d7f33f623681c4aabb7e72",
            archive: Archive::TarGz,
        },
        ("macos", "x64") => JreAsset {
            file: "OpenJDK21U-jre_x64_mac_hotspot_21.0.13.1_2.tar.gz",
            sha256: "10cee6ba4cd83fd4613a3f0bb3ef9dddd68c68d5f3ccfcc7e456707c9e1eafe0",
            archive: Archive::TarGz,
        },
        ("macos", "aarch64") => JreAsset {
            file: "OpenJDK21U-jre_aarch64_mac_hotspot_21.0.13.1_2.tar.gz",
            sha256: "848feb1906c7de79de4f8391636042193fbd46eff86e26299506c4656f62c260",
            archive: Archive::TarGz,
        },
        _ => return None,
    };
    Some(asset)
}

pub struct Runtime {
    pub java: PathBuf,
    pub jar: PathBuf,
    pub root: PathBuf,
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(20))
        .build()
        .context("failed to build download client")
}

async fn download_verified(
    url: &str,
    dest: &Path,
    expected: &str,
    label: &str,
    progress: &dyn Fn(&str),
) -> Result<()> {
    if dest.exists() {
        match sha256_file(dest) {
            Ok(actual) if actual.eq_ignore_ascii_case(expected) => {
                return Ok(());
            }
            Ok(_) => {
                let _ = std::fs::remove_file(dest);
            }
            Err(_) => {
                let _ = std::fs::remove_file(dest);
            }
        }
    }

    progress(&format!("Downloading {}...", label));
    let client = http_client()?;
    let mut resp = client
        .get(url)
        .send()
        .await
        .with_context(|| format!("failed to download {}", label))?;
    if !resp.status().is_success() {
        bail!("{} download failed: HTTP {}", label, resp.status());
    }

    let tmp = dest.with_extension("part");
    let mut file = std::fs::File::create(&tmp)?;
    let mut hasher = Sha256::new();
    let mut total: u64 = 0;
    let mut last_report = std::time::Instant::now();
    while let Some(chunk) = resp.chunk().await? {
        file.write_all(&chunk)?;
        hasher.update(&chunk);
        total += chunk.len() as u64;
        if last_report.elapsed().as_secs() >= 2 {
            progress(&format!(
                "Downloading {}... {:.1} MB",
                label,
                total as f64 / (1024.0 * 1024.0)
            ));
            last_report = std::time::Instant::now();
        }
    }
    drop(file);

    let actual = format!("{:x}", hasher.finalize());
    if !actual.eq_ignore_ascii_case(expected) {
        let _ = std::fs::remove_file(&tmp);
        bail!(
            "SHA-256 mismatch for {}: expected {}, got {}",
            label,
            expected,
            actual
        );
    }

    if dest.exists() {
        let _ = std::fs::remove_file(dest);
    }
    std::fs::rename(&tmp, dest).with_context(|| format!("failed to move {} into place", label))?;
    Ok(())
}

fn extract_zip(archive: &Path, dest: &Path) -> Result<()> {
    let file = std::fs::File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let path = match entry.enclosed_name() {
            Some(p) => p.to_path_buf(),
            None => continue,
        };
        let out = dest.join(path);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out_file = std::fs::File::create(&out)?;
        std::io::copy(&mut entry, &mut out_file)?;
    }
    Ok(())
}

fn extract_tar_gz(archive: &Path, dest: &Path) -> Result<()> {
    let status = std::process::Command::new("tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(dest)
        .status()
        .context("failed to run `tar` — required to unpack the bundled JRE")?;
    if !status.success() {
        bail!("tar exited with {}", status);
    }
    Ok(())
}

fn find_java(dir: &Path) -> Option<PathBuf> {
    let exe = if cfg!(windows) { "java.exe" } else { "java" };
    let mut stack = vec![dir.to_path_buf()];
    let mut depth = 0;
    while let Some(current) = stack.pop() {
        if depth > 6 {
            continue;
        }
        depth += 1;
        let candidate = current.join("bin").join(exe);
        if candidate.is_file() {
            return Some(candidate);
        }
        if let Ok(entries) = std::fs::read_dir(&current) {
            for entry in entries.flatten() {
                if entry.path().is_dir() {
                    stack.push(entry.path());
                }
            }
        }
    }
    None
}

fn system_java() -> Option<PathBuf> {
    let output = std::process::Command::new("java")
        .arg("-version")
        .output()
        .ok()?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let first = text.lines().next()?;
    let quoted = first.split('"').nth(1)?;
    let major = quoted
        .split('.')
        .next()
        .and_then(|v| v.parse::<u32>().ok())?;
    if major >= 21 {
        which_java()
    } else {
        None
    }
}

fn which_java() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "java.exe" } else { "java" };
    if let Ok(paths) = std::env::var("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join(exe);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub async fn ensure_runtime(root: &Path, progress: &dyn Fn(&str)) -> Result<Runtime> {
    std::fs::create_dir_all(root)?;

    let jar = root.join(format!("Suwayomi-Server-v{}.jar", SUWAYOMI_VERSION));
    download_verified(
        SUWAYOMI_JAR_URL,
        &jar,
        SUWAYOMI_JAR_SHA256,
        &format!("Suwayomi Server v{}", SUWAYOMI_VERSION),
        progress,
    )
    .await?;

    let jre_dir = root.join("jre");
    let mut java = find_java(&jre_dir);

    if java.is_none() {
        if let Some(asset) = jre_asset() {
            let archive_name = asset.file;
            let archive_path = root.join(archive_name);
            progress("Downloading Java 21 runtime...");
            download_verified(
                &format!("{}/{}", JRE_BASE_URL, archive_name),
                &archive_path,
                asset.sha256,
                "Java 21 runtime",
                progress,
            )
            .await?;

            progress("Unpacking Java 21 runtime...");
            let extract_root = root.join("jre-extract");
            std::fs::create_dir_all(&extract_root)?;
            let result = match asset.archive {
                Archive::Zip => extract_zip(&archive_path, &extract_root),
                Archive::TarGz => extract_tar_gz(&archive_path, &extract_root),
            };
            if let Err(e) = result {
                bail!("failed to unpack Java runtime: {:#}", e);
            }
            if jre_dir.exists() {
                let _ = std::fs::remove_dir_all(&jre_dir);
            }
            if std::fs::rename(&extract_root, &jre_dir).is_err() {
                copy_dir_all(&extract_root, &jre_dir)?;
                let _ = std::fs::remove_dir_all(&extract_root);
            }
            let _ = std::fs::remove_file(&archive_path);

            java = find_java(&jre_dir);
        }
    }

    let java = match java {
        Some(j) => j,
        None => system_java()
            .context("no Java 21+ runtime available — install one or allow the bundled download")?,
    };

    progress("Ready");
    Ok(Runtime {
        java,
        jar,
        root: root.to_path_buf(),
    })
}

fn copy_dir_all(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_all(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}
