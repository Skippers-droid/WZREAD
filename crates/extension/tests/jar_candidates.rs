use wzread_extension::helpers::candidate_scripts;
use wzread_extension::loader::parse_manifest_body;

#[test]
fn rejects_unrelated_json() {
    assert!(parse_manifest_body(r#"{"hello":"world"}"#).is_err());
}

#[test]
fn rejects_index_without_signing_key() {
    let body =
        r#"{"extensionList":{"extensions":[{"name":"X","packageName":"x","versionName":"1"}]}}"#;
    assert!(parse_manifest_body(body).is_err());
}

#[test]
fn parses_wzread_manifest() {
    let body = r#"{"extensions":[{"id":"abc","name":"Test","version":"1.0","scriptPath":"abc/index.cjs","site":"example.com"}]}"#;
    let manifest = parse_manifest_body(body).expect("parse wzread");
    assert_eq!(manifest.extensions.len(), 1);
    assert_eq!(manifest.extensions[0].id.as_deref(), Some("abc"));
}

#[test]
fn parses_keiyoushi_index_with_jar() {
    let body = r#"{
        "signingKey":"9add655a78e96c4ec7a53ef89dccb557cb5d767489fac5e785d671a5a75d4da2",
        "extensionList":{"extensions":[
          {
            "name":"asurascans",
            "packageName":"eu.kanade.tachiyomi.extension.en.asurascans",
            "versionName":"2.0.0",
            "extensionLib":"1.6",
            "resources":{
              "jarUrl":"https://example.com/releases/asurascans-2.0.0.jar",
              "iconUrl":"https://example.com/icon.png"
            }
          }
        ]}
    }"#;
    let manifest = parse_manifest_body(body).expect("parse keiyoushi");
    let ext = &manifest.extensions[0];
    assert_eq!(
        ext.id.as_deref(),
        Some("eu.kanade.tachiyomi.extension.en.asurascans")
    );
    assert_eq!(ext.version, "2.0.0");
    assert_eq!(
        ext.jar_url.as_deref(),
        Some("https://example.com/releases/asurascans-2.0.0.jar")
    );
}

#[test]
fn suwayomi_index_keeps_real_site_and_drops_source_names() {
    let body = r#"{
        "signingKey":"9add655a78e96c4ec7a53ef89dccb557cb5d767489fac5e785d671a5a75d4da2",
        "extensionList":{"extensions":[
          {
            "name":"AchyManga",
            "packageName":"eu.kanade.tachiyomi.extension.all.achymanga",
            "versionName":"1.6.1",
            "site":"https://achy.manga",
            "resources":{
              "jarUrl":"https://example.com/achymanga.jar"
            },
            "sources":[{"id":"1","name":"AchyManga","language":"en"}]
          }
        ]}
    }"#;
    let manifest = parse_manifest_body(body).expect("parse index");
    let ext = &manifest.extensions[0];
    assert_eq!(
        ext.sites.as_deref(),
        Some(&["https://achy.manga".to_string()][..]),
        "source names must not be mistaken for sites"
    );
}

#[test]
fn suwayomi_index_without_site_is_not_given_one() {
    let body = r#"{
        "signingKey":"9add655a78e96c4ec7a53ef89dccb557cb5d767489fac5e785d671a5a75d4da2",
        "extensionList":{"extensions":[
          {
            "name":"AchyManga",
            "packageName":"eu.kanade.tachiyomi.extension.all.achymanga",
            "versionName":"1.6.1",
            "resources":{"jarUrl":"https://example.com/achymanga.jar"},
            "sources":[{"id":"1","name":"AchyManga","language":"en"}]
          }
        ]}
    }"#;
    let manifest = parse_manifest_body(body).expect("parse index");
    let ext = &manifest.extensions[0];
    assert!(ext.sites.is_none(), "no site may be invented");
    assert!(ext.site.is_none());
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