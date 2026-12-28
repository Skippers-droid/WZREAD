use wzread_extension::loader::parse_manifest_body;

#[test]
fn parses_wzread_manifest() {
    let body = r#"{"extensions":[{"id":"abc","name":"Test","version":"1.0","scriptPath":"abc/index.cjs","site":"example.com"}]}"#;
    let manifest = parse_manifest_body(body).expect("parse wzread");
    assert_eq!(manifest.extensions.len(), 1);
    assert_eq!(manifest.extensions[0].id.as_deref(), Some("abc"));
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
fn rejects_suwayomi_store_index_body() {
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
            "versionName": "1.6.1"
          }
        ]
      }
    }"#;
    assert!(
        parse_manifest_body(body).is_err(),
        "store indexes belong to the Suwayomi sidecar, not the local manifest loader"
    );
}
