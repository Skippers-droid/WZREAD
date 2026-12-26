use serde_json::Value;
use wzread_lib::extension::provider;
use wzread_lib::suwayomi;

async fn wait_until_running(timeout_secs: u64) -> Value {
    let mut last = Value::Null;
    for _ in 0..timeout_secs / 2 {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        last = suwayomi::status().await;
        if last
            .get("running")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            return last;
        }
        if last.get("phase").and_then(|v| v.as_str()) == Some("error") {
            panic!("sidecar reported error: {}", last);
        }
    }
    panic!("sidecar did not reach running state; last status: {}", last);
}

#[tokio::test(flavor = "multi_thread")]
async fn sidecar_full_chain() {
    suwayomi::start();
    let status = wait_until_running(300).await;
    println!("sidecar status: {}", status);

    let image_base = suwayomi::image_base().await.expect("image proxy base");
    let client = suwayomi::client().await.expect("sidecar client");

    let proxy_url = format!("{}/api/v1/category?status=0&offset=0&limit=1", image_base);
    let resp = reqwest::get(&proxy_url).await.expect("proxy request");
    assert!(
        resp.status().is_success(),
        "image proxy should inject auth, got {}",
        resp.status()
    );

    let denied = reqwest::get(format!("{}/graphql", image_base))
        .await
        .expect("proxy request");
    assert_eq!(denied.status().as_u16(), 404, "only /api/v1/** may proxy");

    let mut sources = client.installed_sources().await.expect("installed sources");
    if sources.is_empty() {
        println!(
            "no sources installed — install a Keiyoushi extension from Settings first, then re-run"
        );
        return;
    }
    assert!(
        !sources.is_empty(),
        "expected at least one installed source"
    );

    let source = sources
        .iter()
        .find(|s| s.lang == "en")
        .cloned()
        .unwrap_or_else(|| sources[0].clone());
    println!(
        "using source {} ({}, {})",
        source.id, source.display_name, source.lang
    );

    let (mangas, _has_next) = client
        .fetch_source_manga(&source.id, "POPULAR", 1, None)
        .await
        .expect("popular");
    assert!(!mangas.is_empty(), "popular list should not be empty");
    let first = &mangas[0];
    let manga_id = first["id"].as_i64().expect("manga id");
    println!("first manga: {} ({})", first["title"], manga_id);

    let ext_id = format!("mihon:{}", source.id);
    let info = provider::manga_info(&ext_id, &manga_id.to_string())
        .await
        .expect("manga_info");
    assert!(
        !info["title"].as_str().unwrap_or_default().is_empty(),
        "title missing: {}",
        info
    );
    let chapters = info["chapters"].as_array().expect("chapters array");
    assert!(!chapters.is_empty(), "chapters should not be empty");
    let number = chapters[0]["number"].as_f64().expect("chapter number");
    println!(
        "chapter[0] number={} title={}",
        number, chapters[0]["title"]
    );

    let result = provider::chapter_images(
        &ext_id,
        &manga_id.to_string(),
        &format!("{}", number),
        1,
        9999,
    )
    .await
    .expect("chapter_images");
    assert!(!result.images.is_empty(), "expected page images");
    println!(
        "chapter pages: {} (total {})",
        result.images.len(),
        result.total
    );

    let page_url = result.images[0].clone();
    assert!(
        page_url.starts_with(&image_base),
        "page url should go through the image proxy: {}",
        page_url
    );
    let page_resp = reqwest::get(&page_url).await.expect("page fetch");
    assert!(page_resp.status().is_success(), "page fetch failed");
    let bytes = page_resp.bytes().await.expect("page bytes");
    assert!(bytes.len() > 1000, "page body looks empty");
    let is_image = bytes.len() > 3
        && ((bytes[0] == 0xFF && bytes[1] == 0xD8)
            || (bytes[0] == 0x89 && bytes[1] == 0x50)
            || (bytes[0] == 0x52 && bytes[1] == 0x49));
    assert!(
        is_image,
        "page is not an image: {:?}",
        &bytes[..8.min(bytes.len())]
    );

    suwayomi::shutdown();
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let after = suwayomi::status().await;
    println!("after shutdown: {}", after);
}
