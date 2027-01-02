# JVM Extension Bridge

Runs Tachiyomi extension JARs on a **real embedded JVM** (via the Rust `jni`
crate, see `src/compat/jvm.rs`) instead of WZREAD's custom DEX/Java VMs.
This eliminates the need to emulate Kotlin coroutines and serialization —
the JVM provides them natively.

## Architecture

```
Rust (wzsource::compat::jvm)
  │ JNI
  ▼
Embedded JVM (Temurin/OpenJDK, optionally jlink'd minimal runtime)
  ├── Bridge.java                – drives suspend functions via a blocking
  │                               Continuation, returns JSON strings
  ├── api.jar                    – Tachiyomi 1.6 API classes, compiled from
  │                               keiyoushi/extensions-source `stub` module
  │                               with runtime patches (see patch_stubs.py)
  ├── android-classes/           – functional android.* stubs (Context,
  │                               SharedPreferences, SystemClock, Log, ...)
  ├── <extension>.jar            – the extension itself (JAR artifact)
  └── dependency jars            – Kotlin stdlib, coroutines, serialization,
                                   okhttp (+brotli/zstd), okio, zstd-kmp,
                                   jsoup, injekt
```

On **Android**, no JVM is needed: ART runs the extension APK's DEX natively
through a custom `ClassLoader` (the same mechanism Tachiyomi/mihon use).

## Dependencies (Maven Central)

| Artifact | Version |
|---|---|
| org.jetbrains.kotlin:kotlin-stdlib | 2.5.0 |
| org.jetbrains.kotlinx:kotlinx-coroutines-core-jvm | 1.10.1 |
| org.jetbrains.kotlinx:kotlinx-serialization-core-jvm | 1.8.0 |
| org.jetbrains.kotlinx:kotlinx-serialization-json-jvm | 1.8.0 |
| org.jetbrains.kotlinx:kotlinx-serialization-json-okio-jvm | 1.8.0 |
| com.squareup.okhttp3:okhttp-jvm | 5.4.0 |
| com.squareup.okhttp3:okhttp-brotli | 5.4.0 |
| com.squareup.okhttp3:okhttp-zstd | 5.4.0 |
| com.squareup.okio:okio-jvm | 3.19.0 |
| com.squareup.zstd:zstd-kmp-okio-jvm | 0.4.0 |
| com.squareup.zstd:zstd-kmp-jvm | 0.4.0 |
| org.jsoup:jsoup | 1.24.1 |
| org.jetbrains:annotations | 24.1.0 |
| uy.kohesive.injekt:injekt-core | 2.0.0-ALPHA-03 |
| uy.kohesive.injekt:injekt-api | 2.0.0-ALPHA-03 |
| com.google.android:android (compile-time stubs) | 4.1.1.4 |

Notes:
- okhttp 5.x is Kotlin Multiplatform: use the `-jvm` artifacts
  (`okhttp-jvm`, not `okhttp`).
- The extension JAR itself comes from the keiyoushi extensions repository
  (`jarUrl` in its index.json).

## Building the API jar

1. Download the [keiyoushi/extensions-source](https://github.com/keiyoushi/extensions-source)
   `stub` module sources.
2. `patch_stubs.py` — replaces `throw Exception("Stub!")` bodies with working
   implementations (NetworkHelper with a real OkHttpClient including the
   required `UncaughtExceptionInterceptor`/`UserAgentInterceptor`/
   `CloudflareInterceptor`, lazy `headers` delegate field, `create()` model
   factories, legacy getters, ...). Also adds the interceptor classes from
   `extras/`.
3. `build_api.py` — compiles the androidx/java stubs with `javac` and the
   Kotlin stubs with `kotlinc` (Kotlin 2.5+, needed for `kotlin.time.Instant`),
   then packages `api.jar`.
4. Compile `Bridge.java` and `android-src/` with `javac`.

## Small runtime (jlink)

```bash
jlink --add-modules java.base,java.logging,jdk.crypto.ec \
      --strip-debug --no-header-files --no-man-pages \
      --output minimal-jre
```

- `java.logging` — required by okhttp's TaskRunner.
- `jdk.crypto.ec` — required for the TLS handshake (EC crypto provider).

Point `JAVA_HOME` at `minimal-jre` when starting the embedded JVM. This keeps
the runtime at ~45 MB instead of a full JDK (~300 MB).

## Rust integration

`wzsource::compat::jvm` keeps **one shared JVM per process** (`OnceLock`,
started lazily on first use). Each extension JAR is loaded through its own
`URLClassLoader` and instances are cached, so repeated browsing is fast.
Calls are routed through `CompatRuntime`'s `SourceRuntime` impl: when the
JVM is ready and a registered compat package is a `.jar`, `search` / `popular`
/ `latest` / `filtered` / `manga_info` / `chapter_images` go to the bridge;
otherwise they fall back to the custom VM.

- `init_shared(class_path)` — start from an explicit class path.
- `init_shared_from_dir(dir)` — start from a bridge directory laid out as:

  ```text
  <dir>/api.jar          Tachiyomi API classes
  <dir>/bridge/          compiled Bridge classes
  <dir>/android/         compiled functional android.* stubs
  <dir>/deps/*.jar       dependency jars (kotlin, okhttp, ...)
  ```

  The app uses `<app_data>/jvm-bridge` (override with the
  `WZREAD_JVM_BRIDGE_DIR` env var); startup calls
  `repositories::init_shared_jvm_bridge()` and warns-and-continues on
  failure.
- When the shared JVM is ready, extension installs prefer the JAR artifact
  (`jarUrl` in the index) over APK/DEX in Auto layer mode.

Operational notes:

- **Temp directory**: apps launched from low-reputation locations (e.g.
  `Downloads`) can be blocked by Windows from writing to the system temp
  dir, which breaks native library extraction (zstd-kmp). The host picks a
  writable `java.io.tmpdir` automatically (`WZREAD_JVM_TMPDIR` env var, a
  `jvm-tmp` folder next to the executable, then a `wzread-jvm` folder in the
  system temp dir).
- **Call serialization**: each extension instance serializes its own calls
  (Tachiyomi extensions are not re-entrant — e.g. `getMangaUpdate must not
  be called concurrently for same manga`); different extensions still run
  concurrently.
- **Obfuscated lambdas**: some extensions compile suspend lambdas with an
  `invoke(Object)` bridge instead of `invoke(Continuation)`; `Bridge`
  falls back to the `Object` overload.
- Requires a JDK/JRE on the host (`JAVA_HOME`, or discoverable by the `jni`
  crate). For a small footprint, build a jlink'd runtime (below) and point
  `JAVA_HOME` at it.

## Tests

```bash
cargo test -p wzsource --lib compat::jvm::tests -- --nocapture
```

The tests start the embedded JVM and fetch real data through the routing
layer (popular → book info with chapters → chapter images) for both
Asura Scans and Aqua Manga. `WZREAD_TEST_JAVA_HOME` / `WZREAD_TEST_POC`
override the JDK and POC paths; `shared_jvm_from_app_bridge_dir` verifies
the app's `<app_data>/jvm-bridge` layout (run it in isolation).

## Android

On Android, load the extension APK with a `ClassLoader` that delegates
`eu.kanade.tachiyomi.*` and framework classes to the host app (the same split
Tachiyomi/mihon use). No embedded JVM is required there — ART is the runtime.
