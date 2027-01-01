# WZRead compatibility runtime

## Status

The bounded compatibility engine is in `wzsource::compat`. `wzsource::runtime::compat::CompatRuntime` registers packages and exposes search, listing, details, chapter, novel, and stream operations through the shared runtime registry. The server crate is nested at `crates/wzread-core/server`.

The Suwayomi/Tachiyomi sidecar and its bridge have been removed. There is no JVM fallback. The runtime executes a bounded subset of Dalvik bytecode from DEX/APK packages and ordinary Java bytecode from JAR/class packages without starting a JVM process.

It is not a drop-in replacement for every Tachiyomi, Mihon, Kotlin, or Android extension. AchyManga smoke tests reach an unimplemented `HttpSource.<init>` host API, and AnimeOnsen does not expose the expected `createSources()` entry point. IReader repository metadata and APK installation are supported, but IReader sources use Kotlin coroutines and return an explicit unsupported-runtime error instead of being reported as working. No adult-site or torrent extensions were executed.

## Source map

| Area | Source | Main entry points |
|---|---|---|
| Core export | `crates/wzsource/src/lib.rs` | `wzsource::compat` |
| Package loading | `crates/wzsource/src/compat/package.rs` | `Package::load`, `Package::from_bytes`, `Package::parsed_java_classes` |
| DEX reader | `crates/wzsource/src/compat/dex.rs` | `DexFile::parse`, `parse_class_data`, `parse_code_item` |
| Dalvik VM | `crates/wzsource/src/compat/vm.rs` | `DexEngine::execute`, `Vm::execute_method`, invoke decoding |
| Java class reader | `crates/wzsource/src/compat/java/mod.rs` | `JavaClass::parse`, `JavaClass::method_ref`, `JavaClass::constant` |
| Java VM | `crates/wzsource/src/compat/java/vm.rs` | `JavaEngine`, `JavaVm::execute_named` |
| Shared values and host calls | `crates/wzsource/src/compat/value.rs`, `crates/wzsource/src/compat/host.rs` | `Value`, `Object`, `Host::invoke`, `HttpTransport` |
| WZRead HTTP adapter | `crates/wzsource/src/compat/wzread_host.rs` | `wzread_host`, `WzreadHttpTransport` |
| App result adapters | `crates/wzsource/src/compat/app.rs` | `page_result`, `book_info`, `chapter`, `chapter_images`, `novel_chapter`, `episode_streams` |
| Repository indexes | `crates/wzsource/src/compat/index.rs` | `parse_extension_index`, `resolve_extension_index`, `fetch_extension_index_async` |
| High-level runtime | `crates/wzsource/src/runtime/compat.rs` | `CompatRuntime::register_path`, `register_package`, `unload_idle` |
| Unified facade | `crates/wzsource/src/compat/engine.rs` | `CompatEngine::load`, `CompatEngine::from_bytes`, `CompatEngine::execute` |
| Server | `crates/wzread-core/server` | `wzread-server` |

## Execution flow

1. `Package` detects raw DEX, APK/ZIP, or JAR input and reads executable entries in memory.
2. The primary DEX is used when present; otherwise Java class files are parsed and cached on the package.
3. `CompatRuntime` discovers `createSources` and operation methods, constructs bounded arguments, and invokes them with fresh VM state.
4. Parsed classes are retained only by the registered package. Idle packages can be unloaded, and execution registers, stacks, and static fields are dropped after each call.
5. Unsupported framework calls go through the `Host` trait. `ReqwestHost` implements common Java collection, string, and HTTP-backed objects.
6. `WzreadHttpTransport` delegates requests to WZRead's `extension_fetch` path. Its blocking HTTP client is lazy, so an injected transport does not initialize a blocking client on an async UI thread. HTTP execution should still run on a blocking worker when using the default transport.
7. App adapters normalize VM values into the existing page, book, chapter, image, novel, and stream models.

## Repository support

`parse_extension_index` and `resolve_extension_index` accept Keiyoushi, anime/APK, root-array, and common wrapped indexes. Descriptors retain separate APK, JAR, DEX, and AIX URLs. Bare APK filenames resolve under `apk/`.

AMQX `sources/index.min.json` entries are routed through the Aidoku runtime. Their `.aix` archives are parsed, their WASM is compiled, and the required ABI exports are checked during installation. Relative AMQX artifact URLs resolve against the index URL.

IReader `repov2/index.min.json` entries are parsed with package, APK, language, description, NSFW, source directory, and assets directory metadata. APKs can be downloaded and registered, but coroutine-based source execution remains unsupported.

## Limits and tests

Package, DEX, class, archive, response, instruction, call-depth, array, and JSON limits are bounded. Mobile defaults are 250,000 instructions, 32 calls, and 262,144 array elements per execution. HTTP response bodies are capped at 8 MiB by default.

Run the focused checks from the repository root:

```bash
cargo test -p wzsource
cargo check -p wzread-core
cargo check -p wzread-server
```

The suite covers generated DEX/APK and Java/JAR fixtures, malformed input, repository schemas, host calls, transport routing, app normalization, entry-point discovery, idle unloading, and loopback-only HTTP. The downloaded AMQX and IReader artifacts were also checked without calling their source sites: AMQX WASM/ABI validation passed, and the IReader AllNovel APK parsed successfully. These checks do not prove that every extension executes.

In the sandbox, use the OpenSSL library workaround and CA bundle described by the environment before running Cargo.
