use wzread_extension::loader::parse_manifest_body;

#[test]
fn parses_keiyoushi_suwayomi_index() {
    let body = r#"{
      "signingKey": "9add655a78e96c4ec7a53ef89dccb557cb5d767489fac5e785d671a5a75d4da2",
      "extensionList": {
        "extensions": [
          {
            "name": "AchyManga",
            "packageName": "eu.kanade.tachiyomi.extension.all.achymanga",
            "resources": {
              "jarUrl": "https://example.com/achymanga.jar",
              "iconUrl": "https://example.com/achymanga.png"
            },
            "versionCode": "106001",
            "versionName": "1.6.1",
            "sources": [
              { "id": "1", "name": "AchyManga", "language": "en" }
            ]
          }
        ]
      }
    }"#;
    let manifest = parse_manifest_body(body).expect("parse index");
    assert_eq!(manifest.extensions.len(), 1);
    let first = &manifest.extensions[0];
    assert_eq!(
        first.id.as_deref(),
        Some("eu.kanade.tachiyomi.extension.all.achymanga")
    );
    assert_eq!(first.name, "AchyManga");
    assert_eq!(first.version, "1.6.1");
    assert_eq!(
        first.script_path.as_deref(),
        Some("https://example.com/achymanga.jar")
    );
    assert_eq!(
        first.cover.as_deref(),
        Some("https://example.com/achymanga.png")
    );
    assert!(first.sites.is_none(), "a source name is not a site");
    assert!(first.site.is_none());
}

#[test]
fn suwayomi_index_keeps_url_from_source_entry() {
    let body = r#"{
        "signingKey":"9add655a78e96c4ec7a53ef89dccb557cb5d767489fac5e785d671a5a75d4da2",
        "extensionList":{
          "extensions":[
            {
              "name":"AchyManga",
              "packageName":"eu.kanade.tachiyomi.extension.all.achymanga",
              "versionName":"1.6.1",
              "resources":{"jarUrl":"https://example.com/achymanga.jar"},
              "sources":[{"id":"1","name":"AchyManga","url":"https://achy.manga","language":"en"}]
            }
          ]
        }
    }"#;
    let manifest = parse_manifest_body(body).expect("parse index");
    assert_eq!(
        manifest.extensions[0].sites.as_deref(),
        Some(&["https://achy.manga".to_string()][..])
    );
}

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
