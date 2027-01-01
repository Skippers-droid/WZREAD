# WZRead compatibility runtime

## Status

`wzcompat` is a bounded, opt-in compatibility runtime prototype for WZRead. It executes a useful subset of Dalvik bytecode from DEX/APK packages and a useful subset of ordinary Java bytecode from JAR/class packages without starting a JVM or Suwayomi process.

It is not yet a drop-in replacement for every Tachiyomi, Mihon, Suwayomi, Kotlin, or Android extension. The existing Suwayomi bridge remains unchanged and is the fallback for packages that need unsupported APIs. No real third-party extension was executed by the tests; the fixtures are generated in memory.

## Source map

| Area | Source | Main entry points |
|---|---|---|
| Package loading | `crates/wzcompat/src/package.rs` | `Package::load`, `Package::from_bytes`, `Package::from_apk_bytes`, `Package::from_jar_bytes`, `Package::from_dex_bytes` |
| DEX reader | `crates/wzcompat/src/dex.rs` | `DexFile::parse`, `parse_class_data`, `parse_code_item`, `read_string_data` |
| Dalvik VM | `crates/wzcompat/src/vm.rs` | `DexEngine::execute`, `Vm::execute_method`, `Vm::execute_at`, `Vm::run_code`, `decode_invoke`, `decode_invoke_range` |
| Java class reader | `crates/wzcompat/src/java/mod.rs` | `JavaClass::parse`, `JavaClass::method_ref`, `JavaClass::field_ref`, `JavaClass::constant` |
| Java VM | `crates/wzcompat/src/java/vm.rs` | `JavaEngine::from_package`, `JavaEngine::from_class_bytes`, `JavaVm::execute_named`, `JavaVm::run_code` |
| Shared values and host calls | `crates/wzcompat/src/value.rs`, `crates/wzcompat/src/host.rs` | `Value`, `Object`, `Host::invoke`, `HostCall` |
| HTTP host | `crates/wzcompat/src/host.rs` | `ReqwestHost::invoke`, `ReqwestHost::execute`, `execute_http`, `validate_url` |
| Repository indexes | `crates/wzcompat/src/index.rs` | `parse_extension_index`, `fetch_extension_index` |
| Unified facade | `crates/wzcompat/src/engine.rs` | `CompatEngine::load`, `CompatEngine::from_bytes`, `CompatEngine::execute` |
| Workspace export | `crates/wzsource/src/lib.rs` | `wzsource::compat` |

## Execution flow

1. `Package` detects raw DEX, APK/ZIP, or JAR input. It reads DEX and class entries in memory and never extracts them to disk.
2. APKs and JARs may contain multiple entries. The current executor uses the primary DEX when one exists, otherwise it parses the Java class files.
3. `DexFile::parse` validates the DEX header and table ranges, decodes MUTF-8 strings, reads type/proto/field/method tables, class data, and code items.
4. `Vm` executes register-based Dalvik instructions. `DexEngine` resolves a class/name/descriptor and starts execution.
5. `JavaClass::parse` reads the Java constant pool, fields, methods, and `Code` attributes. `JavaVm` executes stack-based Java instructions.
6. Calls to unsupported framework classes are offered to the `Host` trait. `ReqwestHost` implements common Java collection/string objects and synchronous HTTP-backed OkHttp/okio-style objects.
7. `CompatEngine::execute` provides one API for either package kind. It does not start a process or open a listener.

### Minimal facade example

```rust
use std::path::Path;
use wzcompat::{CompatEngine, ReqwestHost, Value};

let host = ReqwestHost::new();
let engine = CompatEngine::load(Path::new("fixture.apk"), &host)?;
let result = engine.execute(
    "LTest;",
    "run",
    Some("()I"),
    None,
    Vec::<Value>::new(),
)?;
assert_eq!(result, Value::Int(4));
```

For a JAR, use the same method with a class internal name such as `Test` and a Java method descriptor such as `()I`.

## Dalvik subset

The reader supports DEX 035-style headers and rejects reverse-endian files. The VM currently implements:

- moves, move-result, move-exception, returns, constants, strings, classes, and monitors as no-ops;
- instance/static fields, arrays, array length, casts, and instanceof;
- goto and conditional branches, comparisons, and numeric conversions;
- integer, long, float, and double arithmetic, including 2addr and literal forms;
- invoke, invoke-super, invoke-direct, invoke-static, invoke-interface, and their range forms;
- receiver write-back for constructor and internal-method mutations.

The following are deliberately rejected rather than silently misexecuted: packed/sparse switch payloads, filled-new-array, fill-array-data, exception table dispatch, optimized opcodes, invoke-polymorphic/custom, and unsupported Android framework calls.

## Java subset

The Java VM implements constants, local/operand-stack operations, arrays, fields, object creation, casts, instanceof, branches, switches, arithmetic, conversions, returns, and the four ordinary invoke forms. It shares the same `Value` and `Host` types as the Dalvik VM.

It rejects `invokedynamic`, `jsr`/`ret`, `multianewarray`, and unsupported constant-pool uses. Kotlin compile output and modern Tachiyomi extensions commonly depend on these features or on Android classes, so they need additional host implementations or the existing JVM path.

## Host and HTTP behavior

Implemented host families include:

- `java.lang.String`, `StringBuilder`, numeric wrappers, `Math`, `Object`, and `Class`;
- `java.util` lists and maps;
- `java.net.URL`, URL connections, and byte-array input streams;
- `okhttp3` request builders, clients, calls, responses, bodies, and media types;
- `okio` buffering/read methods;
- `wzread.host.Http` for direct host-mediated requests.

`ReqwestHost` uses blocking `reqwest`. Call it from a blocking worker when embedding it in an async UI runtime. HTTP response bodies are capped at 32 MiB by default. URLs must use HTTP(S), cannot contain credentials, and private/loopback addresses are rejected by default. `with_private_network(true)` is intended only for explicitly trusted embeddings and loopback tests.

## Repository indexes

`parse_extension_index` accepts:

- Keiyoushi `extensionList.extensions` entries with `resources.jarUrl`, `resources.iconUrl`, and `@url:\`...\`` values;
- Suwayomi/anime `extensions` entries with `apk.url`, `apk.signature`, `pkgName`, `versionName`, and `sources`;
- root arrays and common `data`/`result` wrappers.

`fetch_extension_index` downloads with a byte cap and resolves relative artifact/icon URLs against the index URL. `ExtensionDescriptor` normalizes the artifact kind to APK, JAR, DEX, or unknown.

## Limits and tests

The package reader caps packages at 64 MiB, DEX entries at 32 MiB, class entries at 16 MiB, and archive entries at 128. VMs default to 1,000,000 instructions, 64 calls, and 1,000,000 array elements per execution. These limits can be replaced with `VmLimits`.

Run the focused checks from the repository root:

```bash
cargo test -p wzcompat
cargo clippy -p wzcompat --all-targets
```

In this sandbox, crates.io requires the provided CA bundle:

```bash
CARGO_HTTP_CAINFO="$SSL_CERT_FILE" cargo test -p wzcompat
CARGO_HTTP_CAINFO="$SSL_CERT_FILE" cargo clippy -p wzcompat --all-targets
```

The suite contains generated DEX/APK, Java/JAR, repository-index, malformed-input, host-call, facade, and loopback-only HTTP tests. The HTTP test binds only `127.0.0.1` and explicitly opts into private-network access.

A workspace-wide `cargo check --workspace` was also attempted. It stops in the pre-existing Tauri dependency chain because the sandbox lacks `pkg-config` and GLib (`glib-sys` build script). Checking only `wzsource`, `wzread-core`, and `wzread-server` likewise stops in the existing OpenSSL dependency chain because `pkg-config`/OpenSSL development files are unavailable. These are separate from `wzcompat`; the focused crate checks pass.

## Replication checklist for another agent

1. Add `crates/wzcompat` to the workspace and expose it as `wzsource::compat` without changing the existing Tachiyomi bridge.
2. Implement bounded package and DEX readers first. Port the generated DEX fixture and malformed-input test before adding instructions.
3. Implement the Dalvik decoder using the AOSP opcode formats. Keep instruction widths table-driven and test every new format against raw code units.
4. Add the shared `Value`/`Host` model, then the Java class reader and stack VM. Reuse host calls rather than creating a second HTTP stack.
5. Add `ReqwestHost`, repository index normalization, and the `CompatEngine` facade.
6. Run the focused tests and Clippy. Add a real, permission-approved extension corpus before enabling this runtime as a default replacement for Suwayomi.
