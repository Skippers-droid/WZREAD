use anyhow::Result;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub async fn download_file(url: &str, dest: &Path, expected_sha256: Option<&str>) -> Result<()> {
    let response = reqwest::get(url)
        .await
        .map_err(|e| anyhow::anyhow!("Failed to download {}: {}", url, e))?;

    if !response.status().is_success() {
        return Err(anyhow::anyhow!(
            "Failed to download {}: HTTP {}",
            url,
            response.status()
        ));
    }

    let bytes = response
        .bytes()
        .await
        .map_err(|e| anyhow::anyhow!("Failed to read response for {}: {}", url, e))?;

    if let Some(expected) = expected_sha256 {
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        let actual = format!("{:x}", hasher.finalize());
        if actual != expected {
            return Err(anyhow::anyhow!(
                "SHA-256 mismatch for {}: expected {}, got {}",
                url,
                expected,
                actual
            ));
        }
    }

    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| anyhow::anyhow!("Failed to create directory {:?}: {}", parent, e))?;
    }

    std::fs::write(dest, &bytes)
        .map_err(|e| anyhow::anyhow!("Failed to write {}: {}", dest.display(), e))?;

    Ok(())
}

pub fn extension_script_exists(ext_dir: &Path, extension_id: &str) -> bool {
    if ext_dir.join("index.cjs").is_file() {
        return true;
    }
    if ext_dir.join(format!("{}.cjs", extension_id)).is_file() {
        return true;
    }
    std::fs::read_dir(ext_dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .any(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| ext.eq_ignore_ascii_case("cjs"))
                    .unwrap_or(false)
        })
}

pub fn candidate_scripts(
    extension_id: &str,
    script_path: Option<&str>,
    category: Option<&str>,
    jar_url: Option<&str>,
) -> Vec<(String, String, Option<String>)> {
    let mut candidates: Vec<(String, String, Option<String>)> = Vec::new();
    let cat_prefix = category.map(|c| format!("{}/", c)).unwrap_or_default();

    let mut push = |remote: String, local_name: String| {
        if !candidates.iter().any(|(r, _, _)| r == &remote) {
            candidates.push((remote, local_name, None));
        }
    };

    let jar = jar_url
        .map(|j| j.trim().trim_start_matches("./").trim_start_matches('/'))
        .filter(|j| j.contains("://"));

    let script = script_path
        .map(|s| s.trim().trim_start_matches("./").trim_start_matches('/'));

    if let Some(jar) = jar {
        let local_name = jar.rsplit('/').next().unwrap_or(jar).to_string();
        push(jar.to_string(), local_name);
    } else if let Some(script) = script {
        if !script.is_empty()
            && !script.contains("..")
            && !script.contains('\\')
            && !script.starts_with('/')
        {
            let remote = if let Some(cat) = category {
                if script.starts_with(&format!("{}/", cat)) {
                    script.to_string()
                } else {
                    format!("{}{}", cat_prefix, script)
                }
            } else {
                script.to_string()
            };
            let local_name = remote.rsplit('/').next().unwrap_or(&remote).to_string();
            push(remote, local_name);
        }
    }

    for name in ["index.cjs".to_string(), format!("{}.cjs", extension_id)] {
        let remote = format!("{}{}", cat_prefix, format!("{}/{}", extension_id, name));
        push(remote, name);
    }

    candidates
}

pub fn remove_stale_extension_scripts(ext_dir: &Path, keep: &Path) {
    let Ok(entries) = std::fs::read_dir(ext_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path == keep {
            continue;
        }
        if path.is_file()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| ext.eq_ignore_ascii_case("cjs"))
                .unwrap_or(false)
        {
            let _ = std::fs::remove_file(path);
        }
    }
}

pub async fn ensure_extension_script(
    source_path: &str,
    extension_id: &str,
    extensions_dir: &Path,
    script_path: Option<&str>,
    force_refresh: bool,
    category: Option<&str>,
    sha256: Option<&str>,
    jar_url: Option<&str>,
) -> Result<PathBuf> {
    let ext_dir = extensions_dir.join(extension_id);
    std::fs::create_dir_all(&ext_dir)?;
    let canonical_ext_dir = ext_dir.canonicalize().map_err(|e| anyhow::anyhow!("Failed to canonicalize extension directory: {e}"))?;

    let candidates = candidate_scripts(extension_id, script_path, category, jar_url);
    if !force_refresh {
        let local_check: &[(String, String, Option<String>)] = if script_path.is_some() {
            &candidates[..1]
        } else {
            &candidates[..]
        };
        for (_remote, local_name, _hash) in local_check {
            if local_name == ".." || local_name.contains("..") || local_name.starts_with('/') || local_name.contains('\\') {
                continue;
            }
            let dest = ext_dir.join(local_name);
            if dest.parent().and_then(|p| p.canonicalize().ok()).as_deref()
                != Some(canonical_ext_dir.as_path())
            {
                continue;
            }
            if dest.is_file() {
                return Ok(dest);
            }
        }
    }

    let base_path = source_path
        .rsplit_once('/')
        .map(|(path, _)| path)
        .unwrap_or("");

    let mut last_err = None;
    for (remote, local_name, _hash) in &candidates {
        if local_name == ".." || local_name.contains("..") || local_name.starts_with('/') || local_name.contains('\\') {
            continue;
        }
        let dest = ext_dir.join(local_name);
        if dest.parent().and_then(|p| p.canonicalize().ok()).as_deref()
            != Some(canonical_ext_dir.as_path())
        {
            continue;
        }
        let url = if remote.contains('/') && !remote.starts_with(&format!("{}/", extension_id)) {
            format!("{}/{}", base_path.trim_end_matches('/'), remote)
        } else {
            format!("{}/{}", base_path.trim_end_matches('/'), remote)
        };
        match download_file(&url, &dest, sha256).await {
            Ok(()) => return Ok(dest),
            Err(e) => last_err = Some(e),
        }
    }

    Err(last_err.unwrap_or_else(|| {
        anyhow::anyhow!(
            "Could not locate or download script for extension {}",
            extension_id
        )
    }))
}
