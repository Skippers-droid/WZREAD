//! Embedded-JVM extension host (shared JRE).
//!
//! Runs Tachiyomi extension JARs on ONE shared JVM embedded via JNI, started
//! lazily once and reused for every extension and call. Each extension JAR is
//! loaded through its own `URLClassLoader` (parented to the app loader) and
//! extension instances are cached, so restarts of the host are never needed
//! and repeated browsing is fast.
//!
//! The JVM provides the Kotlin stdlib, coroutines and serialization runtimes
//! natively — no custom VM emulation required. The Java-side `Bridge` class
//! (see `jvm-bridge/Bridge.java`) drives suspend functions through blocking
//! continuations and returns JSON strings in the shapes expected by
//! `compat::app` converters.
//!
//! Requires a JDK/JRE on the host (JAVA_HOME must point at it, or the JVM must
//! be discoverable by the `jni` crate). For a small footprint, build a jlink'd
//! runtime (see `jvm-bridge/README.md`) and point JAVA_HOME at it.
//!
//! On Android no JVM is needed: ART runs extension APKs natively through a
//! custom ClassLoader.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{anyhow, Context, Result};
use jni::objects::{JObject, JValue};
use jni::{InitArgsBuilder, JavaVM, JNIVersion};
use serde_json::Value as JsonValue;

use super::app;
use super::source::{BookInfo, PageResult, SourceError, SourceResult};
use crate::core::models::ChapterImagesResult;
use super::value::Value;

/// The one shared JVM for the whole process.
static SHARED_HOST: OnceLock<Arc<JvmExtensionHost>> = OnceLock::new();
/// Serializes first-time JVM startup (JNI allows only one VM per process).
static INIT_LOCK: Mutex<()> = Mutex::new(());

/// A running embedded JVM with access to the Java `Bridge` helper class.
pub struct JvmExtensionHost {
    vm: JavaVM,
    /// Guards extension loading (class loader creation + Injekt setup).
    load_lock: Mutex<()>,
    /// Loaded extension instances, cached by extension JAR path.
    extensions: Mutex<HashMap<PathBuf, Arc<JvmExtension>>>,
}

/// A loaded extension instance on the shared JVM.
pub struct JvmExtension {
    instance: jni::objects::GlobalRef,
    /// Serializes calls on this extension instance. Tachiyomi extensions are
    /// not re-entrant (e.g. `getMangaUpdate must not be called concurrently
    /// for same manga`), so calls within one extension are queued while
    /// different extensions still run concurrently.
    call_lock: Mutex<()>,
}

/// Initialize the shared JVM. Safe to call multiple times; only the first
/// successful call takes effect.
pub fn init_shared(class_path: &str) -> Result<()> {
    if SHARED_HOST.get().is_some() {
        return Ok(());
    }
    let _guard = INIT_LOCK.lock().map_err(|e| anyhow!(e.to_string()))?;
    // Re-check after taking the lock: another thread may have started the VM.
    if SHARED_HOST.get().is_some() {
        return Ok(());
    }
    let host = JvmExtensionHost::new(class_path)?;
    SHARED_HOST
        .set(Arc::new(host))
        .map_err(|_| anyhow!("shared JVM host was already initialized"))?;
    Ok(())
}

/// Initialize the shared JVM from a bridge directory laid out as:
///
/// ```text
/// <dir>/api.jar          Tachiyomi API classes
/// <dir>/bridge/          compiled Bridge classes
/// <dir>/android/         compiled functional android.* stubs
/// <dir>/deps/*.jar       dependency jars (kotlin, okhttp, ...)
/// ```
pub fn init_shared_from_dir(dir: &Path) -> Result<()> {
    let api = dir.join("api.jar");
    if !api.is_file() {
        return Err(anyhow!("jvm bridge api.jar not found at {}", api.display()));
    }
    let mut entries = vec![api];
    for sub in ["bridge", "android"] {
        let path = dir.join(sub);
        if path.is_dir() {
            entries.push(path);
        }
    }
    let deps = dir.join("deps");
    if deps.is_dir() {
        let mut jars: Vec<PathBuf> = std::fs::read_dir(&deps)?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("jar"))
                    .unwrap_or(false)
            })
            .collect();
        jars.sort();
        entries.extend(jars);
    }
    let class_path = join_class_path(&entries);
    init_shared(&class_path)
}

/// Whether the shared JVM bridge is initialized and ready to route calls.
pub fn is_ready() -> bool {
    SHARED_HOST.get().is_some()
}

fn join_class_path(entries: &[PathBuf]) -> String {
    let separator = if cfg!(windows) { ";" } else { ":" };
    entries
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join(separator)
}

/// Pick a writable directory to use as the JVM's `java.io.tmpdir`.
///
/// Candidates: `WZREAD_JVM_TMPDIR` env var, a `jvm-tmp` folder next to the
/// current executable, then a `wzread-jvm` folder in the system temp dir.
/// The first candidate that can be created and written to wins.
fn pick_temp_dir() -> PathBuf {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(dir) = std::env::var("WZREAD_JVM_TMPDIR") {
        if !dir.is_empty() {
            candidates.push(PathBuf::from(dir));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            candidates.push(parent.join("jvm-tmp"));
        }
    }
    candidates.push(std::env::temp_dir().join("wzread-jvm"));
    for dir in &candidates {
        if std::fs::create_dir_all(dir).is_err() {
            continue;
        }
        let probe = dir.join(".write_probe");
        if std::fs::write(&probe, b"ok").is_ok() {
            let _ = std::fs::remove_file(&probe);
            return dir.clone();
        }
    }
    std::env::temp_dir()
}

impl JvmExtensionHost {
    fn new(class_path: &str) -> Result<Self> {
        let option = format!("-Djava.class.path={class_path}");
        // Apps launched from Downloads (or other low-reputation locations)
        // can be blocked by Windows from writing to the system temp dir
        // (Controlled Folder Access). Pick a writable temp dir for the JVM
        // so native libraries (e.g. zstd) can be extracted.
        let tmp_dir = pick_temp_dir();
        let tmp_option = format!("-Djava.io.tmpdir={}", tmp_dir.display());
        let args = InitArgsBuilder::new()
            .version(JNIVersion::V8)
            .option(option.as_str())
            .option(tmp_option.as_str())
            .build()
            .context("failed to build JVM init args")?;
        let vm = JavaVM::new(args).context("failed to start embedded JVM")?;
        Ok(Self {
            vm,
            load_lock: Mutex::new(()),
            extensions: Mutex::new(HashMap::new()),
        })
    }

    /// Load (or return the cached instance of) an extension JAR through its
    /// own class loader. The entry class name comes from the JAR manifest.
    pub fn load_extension_jar(
        &self,
        jar_path: &Path,
        class_name: &str,
    ) -> Result<Arc<JvmExtension>> {
        {
            let cache = self.extensions.lock().map_err(|e| anyhow!(e.to_string()))?;
            if let Some(cached) = cache.get(jar_path) {
                return Ok(cached.clone());
            }
        }
        let _guard = self.load_lock.lock().map_err(|e| anyhow!(e.to_string()))?;
        // Re-check after taking the lock.
        {
            let cache = self.extensions.lock().map_err(|e| anyhow!(e.to_string()))?;
            if let Some(cached) = cache.get(jar_path) {
                return Ok(cached.clone());
            }
        }
        let mut env = self.vm.attach_current_thread()?;
        let bridge = env.find_class("Bridge")?;
        let jar = env.new_string(jar_path.to_string_lossy().to_string())?;
        let loader = env
            .call_static_method(
                &bridge,
                "createExtensionLoader",
                "(Ljava/lang/String;)Ljava/lang/ClassLoader;",
                &[JValue::Object(&JObject::from(jar))],
            )?
            .l()
            .context("Bridge.createExtensionLoader returned null")?;
        let name = env.new_string(class_name)?;
        let instance = env
            .call_static_method(
                &bridge,
                "loadExtension",
                "(Ljava/lang/ClassLoader;Ljava/lang/String;)Ljava/lang/Object;",
                &[
                    JValue::Object(&loader),
                    JValue::Object(&JObject::from(name)),
                ],
            )?
            .l()
            .with_context(|| format!("Bridge.loadExtension failed for {class_name}"))?;
        let global = env.new_global_ref(instance)?;
        let extension = Arc::new(JvmExtension {
            instance: global,
            call_lock: Mutex::new(()),
        });
        self.extensions
            .lock()
            .map_err(|e| anyhow!(e.to_string()))?
            .insert(jar_path.to_path_buf(), extension.clone());
        Ok(extension)
    }

    /// Call a Bridge JSON method on an extension and parse the result.
    /// Concurrent-safe: each call attaches its own thread's JNIEnv and the
    /// Bridge's shared state is thread-safe.
    fn call_json(
        &self,
        extension: &JvmExtension,
        name: &str,
        sig: &str,
        args: &[JValue],
    ) -> Result<JsonValue> {
        let mut env = self.vm.attach_current_thread()?;
        let bridge = env.find_class("Bridge")?;
        let mut all_args = Vec::with_capacity(args.len() + 1);
        all_args.push(JValue::Object(extension.instance.as_obj()));
        all_args.extend_from_slice(args);
        let result = env
            .call_static_method(bridge, name, sig, &all_args)?
            .l()
            .with_context(|| format!("Bridge.{name} returned null"))?;
        let json: String = env
            .get_string(&jni::objects::JString::from(result))?
            .into();
        serde_json::from_str(&json).with_context(|| format!("invalid JSON from Bridge.{name}"))
    }
}

impl JvmExtension {
    fn host(&self) -> Result<Arc<JvmExtensionHost>> {
        shared().ok_or_else(|| anyhow!("shared JVM host is not initialized"))
    }

    pub fn popular_json(&self, page: i64) -> Result<JsonValue> {
        let _guard = self.call_lock.lock().map_err(|e| anyhow!(e.to_string()))?;
        self.host()?.call_json(
            self,
            "popularJson",
            "(Ljava/lang/Object;I)Ljava/lang/String;",
            &[JValue::Int(page as i32)],
        )
    }

    pub fn latest_json(&self, page: i64) -> Result<JsonValue> {
        let _guard = self.call_lock.lock().map_err(|e| anyhow!(e.to_string()))?;
        self.host()?.call_json(
            self,
            "latestJson",
            "(Ljava/lang/Object;I)Ljava/lang/String;",
            &[JValue::Int(page as i32)],
        )
    }

    pub fn search_json(&self, page: i64, query: &str) -> Result<JsonValue> {
        let _guard = self.call_lock.lock().map_err(|e| anyhow!(e.to_string()))?;
        let host = self.host()?;
        let mut env = host.vm.attach_current_thread()?;
        let bridge = env.find_class("Bridge")?;
        let query = env.new_string(query)?;
        let result = env
            .call_static_method(
                bridge,
                "searchJson",
                "(Ljava/lang/Object;ILjava/lang/String;)Ljava/lang/String;",
                &[
                    JValue::Object(self.instance.as_obj()),
                    JValue::Int(page as i32),
                    JValue::Object(&JObject::from(query)),
                ],
            )?
            .l()
            .context("Bridge.searchJson returned null")?;
        let json: String = env
            .get_string(&jni::objects::JString::from(result))?
            .into();
        serde_json::from_str(&json).context("invalid JSON from Bridge.searchJson")
    }

    pub fn manga_info_json(&self, manga_url: &str) -> Result<JsonValue> {
        let _guard = self.call_lock.lock().map_err(|e| anyhow!(e.to_string()))?;
        let host = self.host()?;
        let mut env = host.vm.attach_current_thread()?;
        let bridge = env.find_class("Bridge")?;
        let url = env.new_string(manga_url)?;
        let result = env
            .call_static_method(
                bridge,
                "mangaInfoJson",
                "(Ljava/lang/Object;Ljava/lang/String;)Ljava/lang/String;",
                &[
                    JValue::Object(self.instance.as_obj()),
                    JValue::Object(&JObject::from(url)),
                ],
            )?
            .l()
            .context("Bridge.mangaInfoJson returned null")?;
        let json: String = env
            .get_string(&jni::objects::JString::from(result))?
            .into();
        serde_json::from_str(&json).context("invalid JSON from Bridge.mangaInfoJson")
    }

    pub fn pages_json(&self, chapter_url: &str) -> Result<JsonValue> {
        let _guard = self.call_lock.lock().map_err(|e| anyhow!(e.to_string()))?;
        let host = self.host()?;
        let mut env = host.vm.attach_current_thread()?;
        let bridge = env.find_class("Bridge")?;
        let url = env.new_string(chapter_url)?;
        let result = env
            .call_static_method(
                bridge,
                "pagesJson",
                "(Ljava/lang/Object;Ljava/lang/String;)Ljava/lang/String;",
                &[
                    JValue::Object(self.instance.as_obj()),
                    JValue::Object(&JObject::from(url)),
                ],
            )?
            .l()
            .context("Bridge.pagesJson returned null")?;
        let json: String = env
            .get_string(&jni::objects::JString::from(result))?
            .into();
        serde_json::from_str(&json).context("invalid JSON from Bridge.pagesJson")
    }
}

/// Read the extension entry class from the JAR's AndroidManifest.xml
/// (`tachiyomi.extension.class` meta-data).
pub fn entry_class_from_jar(jar_path: &Path) -> Result<String> {
    let bytes = std::fs::read(jar_path)
        .with_context(|| format!("failed to read extension jar {}", jar_path.display()))?;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .context("extension jar is not a readable ZIP archive")?;
    let mut manifest = archive
        .by_name("AndroidManifest.xml")
        .context("extension jar has no AndroidManifest.xml")?;
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut manifest, &mut xml)
        .context("failed to read AndroidManifest.xml")?;
    // Find the <meta-data> tag carrying tachiyomi.extension.class and read
    // its android:value attribute (attribute order is not guaranteed).
    for tag in xml.split('<').skip(1) {
        let tag = tag.split('>').next().unwrap_or_default();
        if !tag.contains("tachiyomi.extension.class") {
            continue;
        }
        if let Some(value) = extract_attr(tag, "android:value") {
            return Ok(value);
        }
        if let Some(value) = extract_attr(tag, "value") {
            return Ok(value);
        }
    }
    Err(anyhow!(
        "no tachiyomi.extension.class meta-data in {}",
        jar_path.display()
    ))
}

fn extract_attr(tag: &str, attr: &str) -> Option<String> {
    let needle = format!("{attr}=\"");
    let start = tag.find(&needle)? + needle.len();
    let end = tag[start..].find('"')? + start;
    Some(tag[start..end].to_string())
}

fn to_compat_value(json: JsonValue) -> Result<Value> {
    super::value::json_to_value(&json).context("failed to convert bridge JSON to compat value")
}

fn host() -> Result<Arc<JvmExtensionHost>> {
    shared().ok_or_else(|| anyhow!("shared JVM host is not initialized"))
}

/// The shared host, if initialized.
pub fn shared() -> Option<Arc<JvmExtensionHost>> {
    SHARED_HOST.get().cloned()
}

/// Join a spawn_blocking JVM task into a SourceResult.
async fn join<T>(handle: tokio::task::JoinHandle<Result<T>>) -> SourceResult<T> {
    match handle.await {
        Ok(Ok(result)) => Ok(result),
        Ok(Err(e)) => Err(SourceError::Other(e.to_string())),
        Err(e) => Err(SourceError::Other(format!("JVM bridge task failed: {e}"))),
    }
}

/// Route a paged listing (popular/latest/search) through the shared JVM.
pub async fn page_result(
    jar_path: PathBuf,
    class_name: String,
    kind: PageKind,
    page: i64,
    query: String,
) -> SourceResult<PageResult> {
    let host = host().map_err(|e| SourceError::Other(e.to_string()))?;
    let handle = tokio::task::spawn_blocking(move || -> Result<PageResult> {
        let extension = host.load_extension_jar(&jar_path, &class_name)?;
        let json = match kind {
            PageKind::Popular => extension.popular_json(page)?,
            PageKind::Latest => extension.latest_json(page)?,
            PageKind::Search => extension.search_json(page, &query)?,
        };
        let value = to_compat_value(json)?;
        app::page_result(&value, page)
    });
    join(handle).await
}

/// Route a manga details + chapters request through the shared JVM.
pub async fn book_info(
    jar_path: PathBuf,
    class_name: String,
    manga_url: String,
) -> SourceResult<BookInfo> {
    let host = host().map_err(|e| SourceError::Other(e.to_string()))?;
    let handle = tokio::task::spawn_blocking(move || -> Result<BookInfo> {
        let extension = host.load_extension_jar(&jar_path, &class_name)?;
        let json = extension.manga_info_json(&manga_url)?;
        let value = to_compat_value(json)?;
        app::book_info(&value)
    });
    join(handle).await
}

/// Route a chapter pages request through the shared JVM.
pub async fn chapter_images(
    jar_path: PathBuf,
    class_name: String,
    chapter_url: String,
    page: i64,
    per_page: i64,
) -> SourceResult<ChapterImagesResult> {
    let host = host().map_err(|e| SourceError::Other(e.to_string()))?;
    let handle = tokio::task::spawn_blocking(move || -> Result<ChapterImagesResult> {
        let extension = host.load_extension_jar(&jar_path, &class_name)?;
        let json = extension.pages_json(&chapter_url)?;
        let value = to_compat_value(json)?;
        app::chapter_images(&value, page, per_page)
    });
    join(handle).await
}

/// Which paged listing to run on the JVM bridge.
#[derive(Clone, Copy)]
pub enum PageKind {
    Popular,
    Latest,
    Search,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn poc_class_path() -> String {
        let poc = std::env::var("WZREAD_TEST_POC")
            .unwrap_or_else(|_| "C:\\Users\\whitz\\AppData\\Local\\Temp\\jvm-poc".to_string());
        let w = |p: &str| format!("{poc}/{p}").replace('/', "\\");
        let jars = [
            "bridge/android-classes",
            "libs/api.jar",
            "libs/android.jar",
            "libs/kotlin-stdlib-2.5.0.jar",
            "libs/kotlinx-coroutines-core-jvm-1.10.1.jar",
            "libs/kotlinx-serialization-core-jvm-1.8.0.jar",
            "libs/kotlinx-serialization-json-jvm-1.8.0.jar",
            "libs/kotlinx-serialization-json-okio-jvm-1.8.0.jar",
            "libs/okhttp-jvm-5.4.0.jar",
            "libs/okhttp-brotli-5.4.0.jar",
            "libs/okhttp-zstd-5.4.0.jar",
            "libs/okio-jvm-3.19.0.jar",
            "libs/zstd-kmp-okio-jvm-0.4.0.jar",
            "libs/zstd-kmp-jvm-0.4.0.jar",
            "libs/jsoup-1.24.1.jar",
            "libs/annotations-24.1.0.jar",
            "libs/injekt-core-2.0.0-ALPHA-03.jar",
            "libs/injekt-api-2.0.0-ALPHA-03.jar",
            "bridge/classes",
        ];
        jars.iter().map(|j| w(j)).collect::<Vec<_>>().join(";")
    }

    /// End-to-end test: the shared JVM loads the Asurascans extension JAR
    /// through its own class loader and fetches real data, converted through
    /// the same converters the custom VM uses.
    #[tokio::test]
    async fn shared_jvm_routes_extension_calls() {
        let java_home = std::env::var("WZREAD_TEST_JAVA_HOME").unwrap_or_else(|_| {
            "C:\\Program Files\\Eclipse Adoptium\\jdk-21.0.13.10002-hotspot".to_string()
        });
        std::env::set_var("JAVA_HOME", java_home);
        init_shared(&poc_class_path()).expect("shared JVM should start");
        assert!(is_ready());

        let poc = std::env::var("WZREAD_TEST_POC")
            .unwrap_or_else(|_| "C:\\Users\\whitz\\AppData\\Local\\Temp\\jvm-poc".to_string());
        let jar = PathBuf::from(format!("{poc}/libs/asurascans.jar"));
        let class_name = entry_class_from_jar(&jar).expect("entry class should be readable");
        assert_eq!(class_name, "keiyoushi.source.Generated");

        let page = page_result(jar.clone(), class_name.clone(), PageKind::Popular, 1, String::new())
            .await
            .expect("popular should succeed");
        assert!(!page.data.is_empty(), "expected popular items");
        assert!(page.data[0].title.len() > 0, "items should have titles");

        let info = book_info(jar.clone(), class_name.clone(), "/series/overgeared".to_string())
            .await
            .expect("manga info should succeed");
        assert!(!info.chapters.is_empty(), "expected chapters");

        let chapter_url = info.chapters[0].url.clone();
        let images = chapter_images(jar, class_name, chapter_url, 1, 0)
            .await
            .expect("chapter images should succeed");
        assert!(!images.images.is_empty(), "expected page images");
        println!(
            "popular={} chapters={} images={}",
            page.data.len(),
            info.chapters.len(),
            images.images.len()
        );
    }

    /// End-to-end: route extension calls through the `CompatRuntime`
    /// `SourceRuntime` trait hooks (the same path the app uses), proving
    /// the shared-JVM wiring engages for registered JAR packages.
    #[tokio::test]
    async fn shared_jvm_routes_through_compat_runtime() {
        use crate::compat::compat::CompatRuntime;
        use crate::compat::source::{SourceId, SourceRuntime};

        let java_home = std::env::var("WZREAD_TEST_JAVA_HOME").unwrap_or_else(|_| {
            r"C:\Program Files\Eclipse Adoptium\jdk-21.0.13.10002-hotspot".to_string()
        });
        std::env::set_var("JAVA_HOME", java_home);
        init_shared(&poc_class_path()).expect("shared JVM should start");

        let poc = std::env::var("WZREAD_TEST_POC")
            .unwrap_or_else(|_| r"C:\Users\whitz\AppData\Local\Temp\jvm-poc".to_string());
        let jar = PathBuf::from(format!("{poc}/libs/asurascans.jar"));

        let runtime = CompatRuntime::new();
        runtime
            .register_path("eu.kanade.tachiyomi.extension.en.asurascans", &jar)
            .expect("jar package should register");
        let src = SourceId("eu.kanade.tachiyomi.extension.en.asurascans".to_string());

        let page = runtime
            .popular(&src, 1)
            .await
            .expect("popular through CompatRuntime should succeed");
        assert!(!page.data.is_empty(), "expected popular items");

        let info = runtime
            .manga_info(&src, "/series/overgeared")
            .await
            .expect("manga info through CompatRuntime should succeed");
        assert!(!info.chapters.is_empty(), "expected chapters");

        let images = runtime
            .chapter_images(&src, "/series/overgeared", &info.chapters[0].url, 1, 0)
            .await
            .expect("chapter images through CompatRuntime should succeed");
        assert!(!images.images.is_empty(), "expected page images");
        println!(
            "via CompatRuntime: popular={} chapters={} images={}",
            page.data.len(),
            info.chapters.len(),
            images.images.len()
        );
    }

    /// Verify the app's bridge directory layout (`<app_data>/jvm-bridge`)
    /// can start the shared JVM and serve extension calls. Skipped when the
    /// directory is absent. Run in isolation so it performs a real init:
    /// `cargo test shared_jvm_from_app_bridge_dir`
    #[tokio::test]
    async fn shared_jvm_from_app_bridge_dir() {
        let dir = PathBuf::from(r"C:\Users\whitz\Downloads\data\jvm-bridge");
        if !dir.join("api.jar").is_file() {
            eprintln!("skipping: app bridge dir not present");
            return;
        }
        let java_home = std::env::var("WZREAD_TEST_JAVA_HOME").unwrap_or_else(|_| {
            r"C:\Program Files\Eclipse Adoptium\jdk-21.0.13.10002-hotspot".to_string()
        });
        std::env::set_var("JAVA_HOME", java_home);
        init_shared_from_dir(&dir).expect("app bridge dir should start the shared JVM");
        assert!(is_ready());

        let poc = std::env::var("WZREAD_TEST_POC")
            .unwrap_or_else(|_| r"C:\Users\whitz\AppData\Local\Temp\jvm-poc".to_string());
        let jar = PathBuf::from(format!("{poc}/libs/asurascans.jar"));
        let class_name = entry_class_from_jar(&jar).expect("entry class should be readable");
        let page = page_result(jar, class_name, PageKind::Popular, 1, String::new())
            .await
            .expect("popular via app bridge dir should succeed");
        assert!(!page.data.is_empty(), "expected popular items");
        println!("app bridge dir: popular={}", page.data.len());
    }

    /// Same pipeline as `shared_jvm_routes_extension_calls` but for the
    /// Aqua Manga extension (the second extension installed by the user).
    #[tokio::test]
    async fn shared_jvm_routes_aquamanga() {
        let java_home = std::env::var("WZREAD_TEST_JAVA_HOME").unwrap_or_else(|_| {
            r"C:\Program Files\Eclipse Adoptium\jdk-21.0.13.10002-hotspot".to_string()
        });
        std::env::set_var("JAVA_HOME", java_home);
        init_shared(&poc_class_path()).expect("shared JVM should start");

        let poc = std::env::var("WZREAD_TEST_POC")
            .unwrap_or_else(|_| r"C:\Users\whitz\AppData\Local\Temp\jvm-poc".to_string());
        let jar = PathBuf::from(format!("{poc}/libs/aquamanga.jar"));
        if !jar.is_file() {
            eprintln!("skipping: aquamanga.jar not present in POC libs");
            return;
        }
        let class_name = entry_class_from_jar(&jar).expect("entry class should be readable");

        let page = page_result(jar.clone(), class_name.clone(), PageKind::Popular, 1, String::new())
            .await
            .expect("aquamanga popular should succeed");
        assert!(!page.data.is_empty(), "expected popular items");

        let first_url = page.data[0].id.clone();
        let info = book_info(jar.clone(), class_name.clone(), first_url)
            .await
            .expect("aquamanga manga info should succeed");
        assert!(!info.chapters.is_empty(), "expected chapters");

        let images = chapter_images(jar, class_name, info.chapters[0].url.clone(), 1, 0)
            .await
            .expect("aquamanga chapter images should succeed");
        assert!(!images.images.is_empty(), "expected page images");
        println!(
            "aquamanga: popular={} chapters={} images={}",
            page.data.len(),
            info.chapters.len(),
            images.images.len()
        );
    }

    /// Benchmark: time each stage of the shared-JVM pipeline (JVM startup,
    /// extension load, and each operation). Ignored by default; run with:
    /// `cargo test -p wzsource --lib bench_shared_jvm -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn bench_shared_jvm() {
        use std::time::Instant;

        let java_home = std::env::var("WZREAD_TEST_JAVA_HOME").unwrap_or_else(|_| {
            r"C:\Program Files\Eclipse Adoptium\jdk-21.0.13.10002-hotspot".to_string()
        });
        std::env::set_var("JAVA_HOME", java_home);

        let t0 = Instant::now();
        init_shared(&poc_class_path()).expect("shared JVM should start");
        println!("JVM startup (first init): {:?}", t0.elapsed());

        let poc = std::env::var("WZREAD_TEST_POC")
            .unwrap_or_else(|_| r"C:\Users\whitz\AppData\Local\Temp\jvm-poc".to_string());
        let jar = PathBuf::from(format!("{poc}/libs/asurascans.jar"));
        let class_name = entry_class_from_jar(&jar).expect("entry class");

        let t = Instant::now();
        let page = page_result(jar.clone(), class_name.clone(), PageKind::Popular, 1, String::new())
            .await
            .expect("popular");
        println!(
            "popular p1 (incl. extension load + Injekt setup): {:?} ({} items)",
            t.elapsed(),
            page.data.len()
        );

        let t = Instant::now();
        let _ = page_result(jar.clone(), class_name.clone(), PageKind::Popular, 2, String::new())
            .await
            .expect("popular");
        println!("popular p2 (cached instance): {:?}", t.elapsed());

        let t = Instant::now();
        let _ = page_result(jar.clone(), class_name.clone(), PageKind::Popular, 1, String::new())
            .await
            .expect("popular");
        println!("popular p1 repeat (cached instance): {:?}", t.elapsed());

        let t = Instant::now();
        let info = book_info(jar.clone(), class_name.clone(), "/series/overgeared".to_string())
            .await
            .expect("book info");
        println!("manga info (354 chapters): {:?}", t.elapsed());

        let t = Instant::now();
        let _ = chapter_images(jar, class_name, info.chapters[0].url.clone(), 1, 0)
            .await
            .expect("chapter images");
        println!("chapter images: {:?}", t.elapsed());

        let t = Instant::now();
        let _ = page_result(
            PathBuf::from(format!("{poc}/libs/aquamanga.jar")),
            "keiyoushi.source.Generated".to_string(),
            PageKind::Popular,
            1,
            String::new(),
        )
        .await
        .expect("aquamanga popular");
        println!("aquamanga popular p1 (new extension load): {:?}", t.elapsed());
    }
}

