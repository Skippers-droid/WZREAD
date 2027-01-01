use std::path::PathBuf;

#[cfg(embed_assets)]
mod embedded {
    use rust_embed::RustEmbed;

    #[derive(RustEmbed)]
    #[folder = "../../../dist"]
    pub struct Dist;
}

pub fn resolve(path: &str) -> Option<(String, Vec<u8>)> {
    let clean = path.trim_start_matches('/');
    if clean.contains("..") || clean.contains('\\') {
        return None;
    }
    let candidate = if clean.is_empty() { "index.html" } else { clean };
    #[cfg(embed_assets)]
    {
        if let Some(file) = embedded::Dist::get(candidate) {
            return Some((mime_for(candidate), file.data.into_owned()));
        }
        if candidate != "index.html" {
            if let Some(file) = embedded::Dist::get("index.html") {
                return Some((mime_for("index.html"), file.data.into_owned()));
            }
        }
        return None;
    }
    #[cfg(not(embed_assets))]
    {
        let base = dist_dir()?;
        let base = std::fs::canonicalize(base).ok()?;
        let candidate_path = std::fs::canonicalize(base.join(candidate).parent()?.join(candidate)).ok();
        let target = match candidate_path {
            Some(path) if path.starts_with(&base) && path.is_file() => path,
            _ => base.join("index.html"),
        };
        let bytes = std::fs::read(&target).ok()?;
        let name = target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("index.html");
        return Some((mime_for(name), bytes));
    }
}

pub fn dist_dir() -> Option<PathBuf> {
    let mut candidates = vec![PathBuf::from("../dist"), PathBuf::from("dist")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            candidates.push(parent.join("dist"));
            candidates.push(parent.join("../dist"));
        }
    }
    candidates.into_iter().find(|candidate| candidate.is_dir())
}

pub fn mime_for(path: &str) -> String {
    if path.ends_with(".js") || path.ends_with(".mjs") {
        return "text/javascript; charset=utf-8".to_string();
    }
    if path.ends_with(".css") {
        return "text/css; charset=utf-8".to_string();
    }
    if path.ends_with(".html") {
        return "text/html; charset=utf-8".to_string();
    }
    if path.ends_with(".wasm") {
        return "application/wasm".to_string();
    }
    mime_guess::from_path(path)
        .first_or_octet_stream()
        .to_string()
}
