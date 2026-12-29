use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::time::Duration;

#[derive(Debug, Clone, serde::Serialize)]
pub struct SuwayomiSource {
    pub id: String,
    pub name: String,
    pub display_name: String,
    pub lang: String,
    pub icon_url: Option<String>,
    pub home_url: Option<String>,
    pub pkg_name: Option<String>,
    pub extension_name: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct StoreExtensionSource {
    pub id: String,
    pub name: String,
    pub lang: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct StoreExtension {
    pub pkg_name: String,
    pub name: String,
    pub version_name: String,
    pub lang: String,
    pub icon_url: Option<String>,
    pub is_installed: bool,
    pub has_update: bool,
    pub is_obsolete: bool,
    pub sources: Vec<StoreExtensionSource>,
}

#[derive(Clone)]
pub struct SuwayomiClient {
    base: String,
    auth: String,
}

impl SuwayomiClient {
    pub fn new(base: String, auth_header: String) -> Self {
        Self {
            base: base.trim_end_matches('/').to_string(),
            auth: auth_header,
        }
    }

    fn http(&self) -> Result<reqwest::Client> {
        static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
        Ok(CLIENT
            .get_or_init(|| {
                reqwest::Client::builder()
                    .connect_timeout(Duration::from_secs(10))
                    .timeout(Duration::from_secs(180))
                    .build()
                    .unwrap_or_default()
            })
            .clone())
    }

    pub async fn graphql(&self, query: &str, variables: Value) -> Result<Value> {
        let body = json!({ "query": query, "variables": variables });
        let resp = self
            .http()?
            .post(format!("{}/api/graphql", self.base))
            .header(reqwest::header::AUTHORIZATION, &self.auth)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .json(&body)
            .send()
            .await
            .context("sidecar request failed")?;

        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            bail!("sidecar rejected credentials (HTTP 401)");
        }
        if !status.is_success() {
            bail!("sidecar HTTP {}: {}", status, truncate(&text, 300));
        }

        let parsed: Value = serde_json::from_str(&text).context("sidecar returned invalid JSON")?;
        if let Some(errors) = parsed.get("errors").and_then(|e| e.as_array()) {
            if !errors.is_empty() {
                let msg = errors
                    .iter()
                    .filter_map(|e| e.get("message").and_then(|m| m.as_str()))
                    .collect::<Vec<_>>()
                    .join("; ");
                bail!("sidecar GraphQL error: {}", msg);
            }
        }
        parsed
            .get("data")
            .cloned()
            .ok_or_else(|| anyhow!("sidecar response has no data"))
    }

    pub async fn trigger_global_update(&self) -> Result<Value> {
        let resp = self
            .http()?
            .post(format!("{}/api/v1/update/fetch", self.base))
            .header(reqwest::header::AUTHORIZATION, &self.auth)
            .send()
            .await
            .context("sidecar update request failed")?;

        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            bail!("sidecar HTTP {}: {}", status, truncate(&text, 300));
        }
        Ok(json!({ "queued": true }))
    }

    fn absolute_icon_url(base: &str, url: &str) -> Option<String> {
        if url.is_empty() {
            None
        } else if url.starts_with('/') {
            Some(format!("{}{}", base.trim_end_matches('/'), url))
        } else {
            Some(url.to_string())
        }
    }

    pub async fn installed_sources(&self) -> Result<Vec<SuwayomiSource>> {
        let image_base = super::image_base()
            .await
            .unwrap_or_else(|| format!("http://127.0.0.1:{}", super::config::IMAGE_PROXY_PORT));
        let data = self
            .graphql(
                "{
                  sources {
                    nodes {
                      id name displayName lang iconUrl homeUrl
                      extension { pkgName name versionName }
                    }
                  }
                }",
                json!({}),
            )
            .await?;

        let nodes = data
            .pointer("/sources/nodes")
            .and_then(|n| n.as_array())
            .cloned()
            .unwrap_or_default();

        Ok(nodes
            .iter()
            .filter_map(|node| {
                let id = node.get("id")?.as_str()?.to_string();
                if id == "0" {
                    return None;
                }
                let lang = node.get("lang").and_then(|v| v.as_str()).unwrap_or("");
                if lang == "localsourcelang" {
                    return None;
                }
                let ext = node.get("extension");
                Some(SuwayomiSource {
                    id,
                    name: node
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    display_name: node
                        .get("displayName")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    lang: lang.to_string(),
                    icon_url: node
                        .get("iconUrl")
                        .and_then(|v| v.as_str())
                        .and_then(|s| Self::absolute_icon_url(&image_base, s)),
                    home_url: node
                        .get("homeUrl")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                        .filter(|s| !s.is_empty()),
                    pkg_name: ext
                        .and_then(|e| e.get("pkgName"))
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                    extension_name: ext
                        .and_then(|e| e.get("name"))
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                    version: ext
                        .and_then(|e| e.get("versionName"))
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                })
            })
            .collect())
    }

    pub async fn fetch_source_manga(
        &self,
        source: &str,
        kind: &str,
        page: i64,
        query: Option<&str>,
    ) -> Result<(Vec<Value>, bool)> {
        let data = self
            .graphql(
                "mutation($source: LongString!, $type: FetchSourceMangaType!, $page: Int!, $query: String) {
                  fetchSourceManga(input: {source: $source, type: $type, page: $page, query: $query}) {
                    hasNextPage
                    mangas { id sourceId title thumbnailUrl description author artist genre status url }
                  }
                }",
                json!({
                    "source": source,
                    "type": kind,
                    "page": page,
                    "query": query,
                }),
            )
            .await?;

        let root = data
            .get("fetchSourceManga")
            .ok_or_else(|| anyhow!("no fetchSourceManga payload"))?;
        let mangas = root
            .get("mangas")
            .and_then(|m| m.as_array())
            .cloned()
            .unwrap_or_default();
        let has_next = root
            .get("hasNextPage")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        Ok((mangas, has_next))
    }

    pub async fn manga(&self, id: i64) -> Result<Option<Value>> {
        let data = self
            .graphql(
                "query($id: Int!) {
                  manga(id: $id) {
                    id sourceId title thumbnailUrl description author artist
                    genre status url realUrl inLibrary initialized
                  }
                }",
                json!({ "id": id }),
            )
            .await?;
        Ok(data.get("manga").cloned().filter(|m| !m.is_null()))
    }

    pub async fn fetch_manga_and_chapters(&self, id: i64) -> Result<Value> {
        let data = self
            .graphql(
                "mutation($id: Int!) {
                  fetchMangaAndChapters(input: {id: $id, fetchManga: true, fetchChapters: true}) {
                    manga { id initialized }
                    chapters {
                      id name chapterNumber sourceOrder uploadDate pageCount
                      isRead url realUrl scanlator
                    }
                  }
                }",
                json!({ "id": id }),
            )
            .await?;
        Ok(data)
    }

    pub async fn refresh_chapters(&self, id: i64) -> Result<Value> {
        let data = self
            .graphql(
                "mutation($id: Int!) {
                  fetchMangaAndChapters(input: {id: $id, fetchManga: false, fetchChapters: true}) {
                    manga { id initialized }
                    chapters {
                      id name chapterNumber sourceOrder uploadDate pageCount
                      isRead url realUrl scanlator
                    }
                  }
                }",
                json!({ "id": id }),
            )
            .await?;
        Ok(data)
    }

    pub async fn chapters(&self, manga_id: i64) -> Result<Vec<Value>> {
        let (mut nodes, mut cursor) = self.fetch_chapters_page(manga_id, None).await?;
        let mut used_fallback = false;

        if nodes.is_empty() {
            let data = self
                .graphql(
                    "mutation($id: Int!) {
                      fetchMangaAndChapters(input: {id: $id, fetchManga: true, fetchChapters: true}) {
                        manga { id initialized }
                        chapters {
                          id name chapterNumber sourceOrder uploadDate pageCount
                          isRead url realUrl scanlator
                        }
                      }
                    }",
                    json!({ "id": manga_id }),
                )
                .await?;
            if let Some(list) = data
                .pointer("/fetchMangaAndChapters/chapters")
                .and_then(|c| c.as_array())
            {
                nodes = list.clone();
                used_fallback = true;
            }
        }

        let mut guard = 0;
        while !used_fallback && cursor.is_some() && guard < 20 {
            guard += 1;
            let (page, next) = self.fetch_chapters_page(manga_id, cursor.take()).await?;
            if page.is_empty() {
                break;
            }
            cursor = next;
            nodes.extend(page);
        }

        nodes.sort_by_key(|c| {
            c.get("sourceOrder")
                .and_then(|v| v.as_i64())
                .unwrap_or(i64::MAX)
        });
        Ok(nodes)
    }

    async fn fetch_chapters_page(
        &self,
        manga_id: i64,
        after: Option<String>,
    ) -> Result<(Vec<Value>, Option<String>)> {
        let data = self
            .graphql(
                "query($mangaId: Int!, $first: Int, $after: Cursor) {
                  chapters(
                    condition: {mangaId: $mangaId}
                    order: [{by: SOURCE_ORDER, byType: ASC}]
                    first: $first
                    after: $after
                  ) {
                    totalCount
                    pageInfo { hasNextPage endCursor }
                    nodes {
                      id name chapterNumber sourceOrder uploadDate pageCount
                      isRead url realUrl scanlator
                    }
                  }
                }",
                json!({ "mangaId": manga_id, "first": 500, "after": after }),
            )
            .await?;

        let root = data
            .get("chapters")
            .ok_or_else(|| anyhow!("no chapters payload"))?;
        let nodes = root
            .get("nodes")
            .and_then(|n| n.as_array())
            .cloned()
            .unwrap_or_default();

        let cursor = root
            .pointer("/pageInfo/hasNextPage")
            .and_then(|v| v.as_bool())
            .and_then(|has| {
                if has {
                    root.pointer("/pageInfo/endCursor")
                        .and_then(|c| c.as_str())
                        .map(|s| s.to_string())
                } else {
                    None
                }
            });

        Ok((nodes, cursor))
    }

    pub async fn fetch_chapter_pages(&self, chapter_id: i64) -> Result<Vec<String>> {
        let data = self
            .graphql(
                "mutation($chapterId: Int!) {
                  fetchChapterPages(input: {chapterId: $chapterId}) {
                    pages
                    chapter { pageCount name }
                  }
                }",
                json!({ "chapterId": chapter_id }),
            )
            .await?;

        Ok(data
            .pointer("/fetchChapterPages/pages")
            .and_then(|p| p.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default())
    }

    pub async fn install_external(&self, bytes: Vec<u8>, filename: &str) -> Result<Value> {
        static COOKIE_CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
        let client = COOKIE_CLIENT.get_or_init(|| {
            reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(300))
                .cookie_store(true)
                .build()
                .unwrap_or_default()
        });

        let prime = client
            .get(format!("{}/api/graphql", self.base))
            .header(reqwest::header::AUTHORIZATION, &self.auth)
            .send()
            .await;
        let _ = prime;

        let operations = json!({
            "query": "mutation($file: Upload!) { installExternalExtension(input: {extensionFile: $file}) { extension { pkgName name versionName isInstalled } } }",
            "variables": { "file": null }
        });
        let map = json!({ "file": ["variables.file"] });

        let part = reqwest::multipart::Part::bytes(bytes)
            .file_name(filename.to_string())
            .mime_str("application/java-archive")?;
        let form = reqwest::multipart::Form::new()
            .text("operations", operations.to_string())
            .text("map", map.to_string())
            .part("file", part);

        let resp = client
            .post(format!("{}/api/graphql", self.base))
            .header(reqwest::header::AUTHORIZATION, &self.auth)
            .multipart(form)
            .send()
            .await
            .context("sidecar install request failed")?;

        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            bail!(
                "sidecar rejected the install request ({}): {}",
                status,
                truncate(&text, 300)
            );
        }
        if !status.is_success() {
            bail!("sidecar HTTP {}: {}", status, truncate(&text, 300));
        }

        let parsed: Value = serde_json::from_str(&text).context("sidecar returned invalid JSON")?;
        if let Some(errors) = parsed.get("errors").and_then(|e| e.as_array()) {
            if !errors.is_empty() {
                let msg = errors
                    .iter()
                    .filter_map(|e| e.get("message").and_then(|m| m.as_str()))
                    .collect::<Vec<_>>()
                    .join("; ");
                bail!("sidecar install failed: {}", msg);
            }
        }
        parsed
            .pointer("/data/installExternalExtension/extension")
            .cloned()
            .ok_or_else(|| anyhow!("sidecar install returned no extension"))
    }

    pub async fn installed_pkg_names(&self) -> Result<HashSet<String>> {
        Ok(self
            .installed_sources()
            .await?
            .into_iter()
            .filter_map(|s| s.pkg_name)
            .collect())
    }

    pub async fn uninstall(&self, pkg_name: &str) -> Result<Value> {
        self.graphql(
            "mutation($id: String!) {
              updateExtension(input: {id: $id, patch: {uninstall: true}}) {
                extension { pkgName isInstalled }
              }
            }",
            json!({ "id": pkg_name }),
        )
        .await
    }

    pub async fn add_store(&self, url: &str) -> Result<String> {
        let data = self
            .graphql(
                "mutation($url: String!) {
                  addExtensionStore(input: {indexUrl: $url}) {
                    extensionStore { indexUrl }
                  }
                }",
                json!({ "url": url }),
            )
            .await?;
        Ok(data
            .pointer("/addExtensionStore/extensionStore/indexUrl")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| url.to_string()))
    }

    pub async fn remove_store(&self, url: &str) -> Result<()> {
        self.graphql(
            "mutation($url: String!) {
              removeExtensionStore(input: {indexUrl: $url}) {
                extensionStore { indexUrl }
              }
            }",
            json!({ "url": url }),
        )
        .await?;
        Ok(())
    }

    pub async fn refresh_extensions(&self) -> Result<Vec<String>> {
        let data = self
            .graphql(
                "mutation { fetchExtensions(input: {}) { extensions { pkgName } } }",
                json!({}),
            )
            .await?;
        Ok(data
            .pointer("/fetchExtensions/extensions")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|e| {
                        e.get("pkgName")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    pub async fn list_extensions(&self, url: &str) -> Result<Vec<StoreExtension>> {
        let image_base = super::image_base()
            .await
            .unwrap_or_else(|| format!("http://127.0.0.1:{}", super::config::IMAGE_PROXY_PORT));
        let data = self
            .graphql(
                "query($url: String!) {
                  extensions(condition: {storeIndexUrl: $url}) {
                    nodes {
                      pkgName name versionName lang iconUrl isInstalled hasUpdate isObsolete storeIndexUrl
                      source { nodes { id name lang } }
                    }
                  }
                }",
                json!({ "url": url }),
            )
            .await?;

        let nodes = data
            .pointer("/extensions/nodes")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        Ok(nodes
            .iter()
            .filter_map(|node| {
                let pkg_name = node.get("pkgName")?.as_str()?.to_string();
                if pkg_name.is_empty() {
                    return None;
                }
                Some(StoreExtension {
                    pkg_name,
                    name: node
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    version_name: node
                        .get("versionName")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    lang: node
                        .get("lang")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    icon_url: node
                        .get("iconUrl")
                        .and_then(|v| v.as_str())
                        .and_then(|s| Self::absolute_icon_url(&image_base, s)),
                    is_installed: node
                        .get("isInstalled")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    has_update: node
                        .get("hasUpdate")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    is_obsolete: node
                        .get("isObsolete")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    sources: node
                        .pointer("/source/nodes")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|s| {
                                    Some(StoreExtensionSource {
                                        id: s.get("id")?.as_str()?.to_string(),
                                        name: s
                                            .get("name")
                                            .and_then(|v| v.as_str())
                                            .unwrap_or("")
                                            .to_string(),
                                        lang: s
                                            .get("lang")
                                            .and_then(|v| v.as_str())
                                            .unwrap_or("")
                                            .to_string(),
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                })
            })
            .collect())
    }

    pub async fn install(&self, pkg_name: &str, update: bool) -> Result<Value> {
        let patch = if update { "update: true" } else { "install: true" };
        let query = format!(
            "mutation($id: String!) {{
              updateExtension(input: {{id: $id, patch: {{{patch}}}}}) {{
                extension {{ pkgName isInstalled }}
              }}
            }}"
        );
        let data = self.graphql(&query, json!({ "id": pkg_name })).await?;
        data.pointer("/updateExtension/extension")
            .cloned()
            .ok_or_else(|| anyhow!("sidecar install returned no extension"))
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        format!("{}…", &s[..max])
    }
}
