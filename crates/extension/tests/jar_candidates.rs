use wzread_extension::helpers::candidate_scripts;
use wzread_extension::loader::parse_manifest_body;

#[test]
fn rejects_unrelated_json() {
    assert!(parse_manifest_body(r#"{"hello":"world"}"#).is_err());
}

#[test]
fn parses_wzread_manifest() {
    let body = r#"{"extensions":[{"id":"abc","name":"Test","version":"1.0","scriptPath":"abc/index.cjs","site":"example.com"}]}"#;
    let manifest = parse_manifest_body(body).expect("parse wzread");
    assert_eq!(manifest.extensions.len(), 1);
    assert_eq!(manifest.extensions[0].id.as_deref(), Some("abc"));
}

#[test]
fn jar_candidate_comes_before_cjs_fallbacks() {
    let candidates = candidate_scripts(
        "eu.kanade.tachiyomi.extension.en.asurascans",
        Some("comic/eu.kanade.tachiyomi.extension.en.asurascans/eu.kanade.tachiyomi.extension.en.asurascans.cjs"),
        Some("comic"),
        Some("https://example.com/asurascans-2.0.0.jar"),
    );
    let first = &candidates[0];
    assert_eq!(first.0, "https://example.com/asurascans-2.0.0.jar");
    assert_eq!(first.1, "asurascans-2.0.0.jar");

    let cjs_exists = candidates
        .iter()
        .any(|(remote, local, _)| remote.ends_with("index.cjs") && local == "index.cjs");
    assert!(cjs_exists, "js fallback should still be available");
}

#[test]
fn no_jar_means_no_jar_candidate() {
    let candidates = candidate_scripts("abc", Some("abc/index.cjs"), Some("comic"), None);
    assert!(
        candidates
            .iter()
            .all(|(remote, _, _)| !remote.ends_with(".jar"))
    );
}
