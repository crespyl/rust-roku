# rust-roku Modernization Plan

**Goal:** Update the [crespyl/rust-roku](https://github.com/crespyl/rust-roku) Roku remote client to modern Rust with a fully async core, while keeping the Qt/QML UI for a native Linux/KDE feel.

**Baseline:** Rust edition 2018; `reqwest 0.9` (sync), `ssdp 0.7` (abandoned, blocking), `roxmltree 0.7`, `qmetaobject 0.1`, `rand 0.7`, `url 2.1`. ~600 lines of Rust across `main.rs`, `roku.rs`, `discovery.rs`, `ui.rs`.

**Decision record:**
- ✅ Keep Qt/QML via `qmetaobject` (native KDE feel is a requirement — Slint was evaluated and rejected).
- ✅ Replace the abandoned `ssdp` crate with a hand-rolled async M-SEARCH implementation.
- ✅ Introduce `tokio` as the async runtime; bridge to the Qt event loop via a runtime thread + `queued_callback`.
- ✅ `reqwest` without TLS (Roku ECP is plain HTTP on port 8060).
- ✅ Preserve the Qt Designer workflow: the lib target stays a loadable `cdylib` (see below).

---

## Target architecture

```
┌───────────────────────────────────────────────────────┐
│ main.rs — builds Qt engine + tokio runtime, wires UI  │
├───────────────────────────────────────────────────────┤
│ ui/mod.rs — RokuRemote QObject (QML glue only)        │
│   submits work to runtime, receives results via       │
│   queued_callback; owns no network code               │
├───────────────────────────────────────────────────────┤
│ roku/ — async, Qt-free, testable core library         │
│   client.rs     async Roku client (one reqwest::Client)│
│   discovery.rs  async SSDP M-SEARCH (tokio UdpSocket) │
│   apps.rs       roxmltree parsing → RokuApp           │
│   device.rs     DeviceInfo typed struct + parser      │
│   keys.rs       RokuKey enum                          │
│   error.rs      thiserror RokuError                   │
└───────────────────────────────────────────────────────┘
```

**Crate layout & the Qt Designer dylib:** `src/lib.rs` is the reusable library and `src/main.rs` a thin binary — but the lib/bin dichotomy itself *stays*, because the dylib target is what lets Qt Designer load the custom QML types while editing the UI. What gets fixed is that both targets currently point at `src/main.rs`, so the "library" is really the binary compiled as a shared object. The rebuilt `[lib]` uses `crate-type = ["cdylib", "rlib"]`:

- **`cdylib`** — the modern spelling of the old `dylib`: the shared object Qt Designer / Qt Creator preview loads. It keeps exporting the same UI type-registration entry point (`init_ui` / `qml_register_type::<RokuRemote>`), so the Designer workflow keeps working unchanged.
- **`rlib`** — lets the `[[bin]]` and unit tests link the crate directly, with no `dlopen`, which is what makes the Phase 1 parser tests and the Qt-free core possible.

One nuance to preserve through the reorg: the Designer-facing cdylib must keep linking `qmetaobject` and exporting the **UI type registration**; the Qt-free async `roku` core is what the rlib/tests consume. (If stricter separation is ever wanted, a cargo workspace with a tiny `designer` crate depending on the main lib is the alternative — overkill for one crate.)

---

## Phase 0 — Hygiene & toolchain (no behavior change)

**Purpose:** De-risk everything that follows by modernizing mechanical things first.

### Tasks

- [ ] **Bump edition to 2021** (`edition = "2021"` in Cargo.toml). Fix any warnings; `cargo fix` handles most.
- [ ] **Split lib/bin targets (preserving the Qt Designer workflow):**
  - Create `src/lib.rs` exposing `pub mod roku; pub mod discovery;` (the `ui` module moves in during Phase 3).
  - Keep `[lib]` but point it at `src/lib.rs` with `crate-type = ["cdylib", "rlib"]`: `cdylib` is the dylib Qt Designer loads for custom QML types — keep the same exported registration entry point (`init_ui`) so Designer keeps working unchanged; `rlib` lets the bin and tests link directly.
  - `src/main.rs` becomes a thin binary that calls into the lib (`use rust_roku::...`) instead of containing everything.
- [ ] **Bump `url` 2.1 → 2.5** — trivial, no API changes used here.
- [ ] **Bump `rand` 0.7 → 0.9:**
  - `gen_range(0, 255)` → `gen_range(0..255)` (API change in 0.8).
  - (Interim only — Phase 3 removes the randomness entirely.)
- [ ] **Bump `roxmltree` 0.7 → 0.20+:**
  - `Document::parse` unchanged; verify `node.text()` / `attribute()` usage compiles.
  - This is a *pure version bump with the same sync API* — the parsing logic moves to `roku/apps.rs` in Phase 1.
- [ ] **Add CI** (GitHub Actions): `cargo check`, `cargo clippy -- -D warnings`, `cargo test`, `cargo fmt --check`. Linux runner with Qt dev packages installed (see Phase 3 for exact packages; Phase 0 CI can gate on the lib target only until UI builds are wired up).
- [ ] **`cargo fmt` + `rustfmt.toml`** committed.
- [ ] **README**: document build requirements (Qt 6 dev packages, CMake if needed), the Qt Designer preview workflow, and current limitations.

### New Cargo.toml (Phase 0)

```toml
[package]
name = "rust-roku"
version = "0.2.0"
edition = "2021"

[lib]
name = "rust_roku"
path = "src/lib.rs"
crate-type = ["cdylib", "rlib"]   # cdylib = Qt Designer preview dylib; rlib = bin/tests

[[bin]]
name = "rust-roku"
path = "src/main.rs"

[dependencies]
url = "2.5"
reqwest = "0.9"        # replaced in Phase 1
ssdp = "0.7"           # replaced in Phase 2
qmetaobject = "0.1"    # replaced in Phase 3
rand = "0.9"
roxmltree = "0.20"
```

### Acceptance criteria
- `cargo check/clippy/test` clean on stable Rust.
- Binary behavior identical to before; **Qt Designer can still load the built cdylib and preview the QML with custom types**.
- CI green on PRs.

---

## Phase 1 — Async core (`roku` crate rework)

**Purpose:** Make the network layer genuinely async, error-correct, and testable. UI temporarily bridges via `block_on` on a worker thread so this phase ships independently.

### New dependencies

```toml
tokio = { version = "1", features = ["rt-multi-thread", "macros", "time", "net"] }
reqwest = { version = "0.12", default-features = false }   # no TLS: ECP is plain HTTP
thiserror = "2"
serde = { version = "1", features = ["derive"] }           # optional: DeviceInfo derives
```

`default-features = false` on reqwest drops native-tls/rustls and most of the binary weight.

### 1.1 Error type — `roku/error.rs`

```rust
#[derive(Debug, thiserror::Error)]
pub enum RokuError {
    #[error("discovery failed: {0}")]
    Discovery(#[source] std::io::Error),

    #[error("device at {host} unreachable: {0}")]
    Unreachable { host: String, #[source] source: reqwest::Error },

    #[error("malformed device info XML: {0}")]
    BadDeviceInfo(#[from] roxmltree::Error),

    #[error("no devices found")]
    NoDevices,
}

pub type Result<T> = std::result::Result<T, RokuError>;
```

Rule for the whole phase: **no `unwrap`/`expect`/`panic!` in library code.** Panics in `main.rs` for programmer errors (e.g. CStr construction) are fine.

### 1.2 Client — `roku/client.rs`

Current problems fixed:
- `Roku::new` makes blocking HTTP calls and panics on failure → `async fn new` returning `Result`.
- `keypress`/`launch_app` spawn a **fresh `reqwest::Client` per call** and discard the result → one client for the client's lifetime, real `Result` returned, fire-and-forget done explicitly by callers via `tokio::spawn`.

```rust
pub struct Roku {
    http: reqwest::Client,      // built once in new(), cloned cheaply (Arc inside)
    base: Url,                  // http://{host}:8060
    app_list: Vec<RokuApp>,
    device_info: DeviceInfo,
}

impl Roku {
    /// One shared client; connects lazily per request via the pool.
    fn client() -> reqwest::Client {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .expect("reqwest client is infallible without TLS")
    }

    pub async fn new(host: &str) -> Result<Roku> {
        let http = Self::client();
        let base = Url::parse(&format!("http://{host}:8060/"))?;
        let (device_info, app_list) = tokio::try_join!(
            Roku::fetch_device_info(&http, &base),
            Roku::fetch_app_list(&http, &base),
        )?;
        Ok(Roku { http, base, app_list, device_info })
    }

    async fn fetch_device_info(http: &reqwest::Client, base: &Url) -> Result<DeviceInfo> { /* GET query/device-info → parse */ }
    async fn fetch_app_list(http: &reqwest::Client, base: &Url) -> Result<Vec<RokuApp>> { /* GET query/apps → parse */ }

    /// Fire a keypress and await Roku's acknowledgement.
    pub async fn keypress(&self, key: RokuKey) -> Result<()> {
        self.post_path(&format!("keypress/{}", key.as_str())).await
    }

    pub async fn launch_app(&self, app_id: u32) -> Result<()> {
        self.post_path(&format!("launch/{}", app_id)).await
    }

    async fn post_path(&self, path: &str) -> Result<()> {
        let url = self.base.join(path).map_err(|e| /* wrap */)?;
        let resp = self.http.post(url).send().await
            .map_err(|e| RokuError::Unreachable { /* ... */ })?;
        if resp.status().is_success() { Ok(()) } else { Err(/* status error */) }
    }

    pub fn device_info(&self) -> &DeviceInfo { &self.device_info }
    pub fn apps(&self) -> &[RokuApp] { &self.app_list }

    /// Explicit fire-and-forget helper for callers that don't care about acks.
    pub fn keypress_detached(self: &std::sync::Arc<Self>, key: RokuKey) {
        let me = std::sync::Arc::clone(self);
        tokio::spawn(async move { let _ = me.keypress(key).await; });
    }
}
```

### 1.3 Typed data — `roku/device.rs`

Replace `HashMap<String, String>` with:

```rust
#[derive(Debug, Clone, Default)]
pub struct DeviceInfo {
    pub friendly_name: String,
    pub model_name: String,
    pub model_number: String,
    pub serial_number: String,
    pub software_version: String,
    pub vendor_name: String,
    // unknown/extra tags dropped or kept in a catch-all if desired
}
```

Parsing moves here (`parse_device_info(xml) -> Result<DeviceInfo>`), unit-tested with fixture XML (see 1.6). Same for `roku/apps.rs` (`parse_app_list(xml) -> Result<Vec<RokuApp>>`, `RokuApp.id: u32`).

### 1.4 Keys — `roku/keys.rs`

Keep the enum, add:
- `AsRef<str>` / `as_str()` instead of the custom `to_str()`.
- `impl FromStr` for `RokuKey` — needed in Phase 3 for the unified QML keypress method.
- Optional: `serde` + `strum` if device list/config ever needs serialization.

### 1.5 Temporary UI bridge

Until Phase 3, `ui.rs` keeps its `thread::spawn` structure but the worker body becomes:

```rust
thread::spawn(move || {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let found = rt.block_on(discovery::find_roku_urls());   // sync wrapper for now
    let roku = rt.block_on(async {
        let url = found.first()?;
        Roku::new(url.host_str().unwrap()).await.ok()
    });
    search_done(roku);
});
```

(The sync `discovery::find_roku_urls()` wrapper is removed in Phase 2.)

### 1.6 Tests

- Fixture XML files under `tests/fixtures/` (`device-info.xml`, `apps.xml` — captured from a real Roku, redact serial).
- Unit tests for both parsers: happy path, empty app list, missing attributes, malformed XML.
- `RokuError` Display tests.
- No integration tests against a real device (CI has no Roku); optional `#[ignore]`d test gated on an env var for local use.

### Acceptance criteria
- `roku` module compiles with zero tokio-free blocking calls; `cargo test` covers parsers.
- `keypress` returns real success/failure; no per-call client construction (verify with a single `reqwest::Client` in the struct).
- App still launches and responds to the remote (manual smoke test).

---

## Phase 2 — Discovery rewrite (drop the `ssdp` crate)

**Purpose:** Remove the abandoned blocking `ssdp` dependency; make discovery async, cancelable, non-panicking, and multi-device.

### 2.1 Rationale

The `ssdp` crate's last release is ~2019, it blocks for its full timeout, and it panics on malformed headers (current `discovery.rs` `.expect()`s inside the map). A Roku M-SEARCH is a tiny, well-documented protocol — hand-rolling removes a dead dependency and gives us a real `async fn` with proper timeouts and structured results.

### 2.2 Protocol sketch

Request (broadcast to `239.255.255.250:1900`):

```
M-SEARCH * HTTP/1.1
HOST: 239.255.255.250:1900
MAN: "ssdp:discover"
MX: 3
ST: roku:ecp

```

Responses are unicast SSDP `HTTP/1.1 200 OK` messages; we only need the `LOCATION:` header (e.g. `http://192.168.1.42:8060/`).

### 2.3 Implementation — `roku/discovery.rs`

```rust
pub struct DiscoveredDevice {
    pub location: Url,        // http://host:8060/
    pub host: String,
}

pub async fn discover(timeout: Duration) -> Result<Vec<DiscoveredDevice>> {
    let socket = tokio::net::UdpSocket::bind("0.0.0.0:0").await?;
    socket.join_multicast_v4(Ipv4Addr::new(239, 255, 255, 250), Ipv4Addr::UNSPECIFIED).ok();
    socket.send_to(MSEARCH_REQUEST, "239.255.255.250:1900").await?;

    let mut devices = Vec::new();
    let deadline = tokio::time::Instant::now() + timeout;   // e.g. 5s
    let mut buf = [0u8; 2048];

    loop {
        let recv = socket.recv(&mut buf);
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => break,
            r = recv => {
                let Ok(n) = r else { continue };
                if let Some(loc) = parse_location(&buf[..n]) {
                    if let Ok(url) = Url::parse(&loc) {
                        if !devices.iter().any(|d: &DiscoveredDevice| d.location == url) {
                            devices.push(DiscoveredDevice::from_url(url));
                        }
                    }
                }
            }
        }
    }
    if devices.is_empty() { Err(RokuError::NoDevices) } else { Ok(devices) }
}

fn parse_location(msg: &[u8]) -> Option<String> { /* case-insensitive header scan */ }
```

Design notes:
- **Send the M-SEARCH 2–3× spaced over the timeout window** (SSDP resiliency best practice; simple loop with `tokio::time::sleep`).
- `parse_location` is a pure function → unit tests with captured SSDP reply bytes; no device needed in CI.
- Return `Vec<DiscoveredDevice>` (deduplicated by LOCATION), never panic, `RokuError::NoDevices` on empty.
- Bind to `0.0.0.0:0` so multi-homed machines work; `join_multicast_v4` errors are non-fatal (some VPN interfaces).
- Optionally honor `SO_REUSEADDR` via `socket2` if KDE Connect/other SSDP users conflict — only if a real conflict shows up.

### 2.4 UI: device picker (removes the "first device only" limitation)

- `discover()` result feeds a new QML `ComboBox`/`ListView` of devices showing `friendly_name` (fetched per device with a bounded-concurrency `FuturesUnordered`/`buffer_unordered(4)` fan-out, with the model name as fallback before info arrives).
- `RokuRemote` gains a `selected_device` property; selecting one triggers `Roku::new(...)` for it.

### 2.5 Tasks

- [ ] Delete `ssdp` from Cargo.toml; delete old `discovery.rs`.
- [ ] Implement `discover()` + `parse_location()` + tests.
- [ ] Remove the sync wrapper introduced in Phase 1.5.
- [ ] QML device picker; multi-device connect flow.
- [ ] README: update discovery description.

### Acceptance criteria
- No `ssdp` dependency; `cargo tree | grep ssdp` empty.
- Discovery returns all Roku devices on the LAN within the timeout; malformed responses are ignored, not fatal.
- Unit tests for `parse_location` (normal, weird casing, missing header, truncated datagram).
- Manual test with ≥2 Rokus (or a fake responder script in `tests/`): both appear in the picker.

---

## Phase 3 — Qt/QML modernization (`qmetaobject` 0.2, Qt 6)

**Purpose:** Modern Qt binding, collapse boilerplate, fix UI-level bugs, formalize the tokio↔Qt bridge.

### 3.1 Dependencies

```toml
qmetaobject = "0.2"          # Qt 6; replaces 0.1
# Evaluate qt-oxide (community fork of qmetaobject-rs) if 0.2 hits maintenance issues;
# cxx-qt only if we ever integrate into a C++ codebase (we don't).
```

System requirements: Qt 6 dev packages (`qt6-base-dev`, `libqt6qml6`, etc. on Debian/Ubuntu; `qt6-qtbase-devel`, `qt6-qtdeclarative-devel` on Fedora). Document in README + CI.

### 3.2 Formalize the async bridge — `ui/bridge.rs`

The current per-method `thread::spawn` + `queued_callback` + `QPointer` pattern gets extracted into one reusable helper:

```rust
/// Owns the shared tokio runtime for the whole app.
pub struct Runtime { rt: tokio::runtime::Runtime }

impl Runtime {
    pub fn spawn<F>(&self, f: F) where F: Future<Output=()> + Send + 'static;
}

/// Wraps "run async work, deliver result to Qt main thread".
pub fn run_async<Q: QObject>(qptr: QPointer<Q>, fut: impl Future<Output=T> + Send + 'static,
                             on_done: impl Fn(T, Pin<&Q>) + Send + 'static);
```

- **One** multi-thread tokio runtime for the app (built in `main`, held in an `Arc`), not one per operation.
- All network work happens as `rt.spawn(...)`; every UI mutation flows back through `queued_callback`, preserving the thread-safety the original code already had — just no longer duplicated 15×.
- **Designer compatibility:** `init_ui()` (the cdylib entry point from Phase 0) keeps registering `RokuRemote` exactly as before, so Qt Designer's QML preview continues to see the custom type while the runtime it lives in is now the tokio-backed one.

### 3.3 Collapse the keypress boilerplate

Replace the ~12 nearly identical `qt_method!` wrappers with **one** method driven by a key map:

```rust
keypress: qt_method!(fn (&self, key: QString)),
// ...
fn keypress(&self, key: QString) {
    let Ok(k) = RokuKey::from_str(&key.to_string()) else { return };
    run_async(qptr, async move { /* client.keypress(k) */ }, ...);
}
```

QML keeps named buttons; each calls `root.keypress("Home")` (or we keep thin `qt_method`s that just delegate — a QML-side `RemoteButton { key: "Home" }` component is even cleaner and touches only QML).

### 3.4 UI fixes bundled in

- **Deterministic colors:** `colorCode` computed once per app from a hash of the app id (`fn color_for_app(id: u32) -> String`), removing `rand` from the UI entirely. Delete the `rand` dependency if nothing else uses it.
- **Status/error surfacing:** failed keypresses and `RokuError`s update the `status` property instead of being swallowed or `.expect()`ed away.
- **qmetaobject 0.2 macro migration:** attribute-macro `QObject` derivation replaces the old trait-based setup; review `QAbstractListModel` role APIs (still fine, but signatures/macro names moved).
- **QML resources:** pick one and commit to it:
  - *Recommended:* keep file loading but resolve relative to the executable (`std::env::current_exe()` → `ui/` dir installed alongside the binary via CMake/install rules), or
  - revive `qrc!` + Qt resource compiler in the build (needs `qt6-rcc`/CMake wiring; more portable install but more build machinery).
- **`cargo-qt`-free build:** stick with plain `cargo build` + file-path QML loading if that's the choice, so KDE packaging (`cargo install`, or a simple PKGBUILD/deb) stays trivial.

### 3.5 Tasks

- [ ] Bump `qmetaobject` → 0.2; migrate `ui/mod.rs` to attribute macros; fix Qt 6 API deltas.
- [ ] Build Qt 6 in CI (apt install), run the app headless via `QT_QPA_PLATFORM=offscreen` for a smoke test.
- [ ] Extract `ui/bridge.rs`; migrate `find_roku` and all keypress methods onto it.
- [ ] Single keypress method + QML-side key names; delete duplicate methods.
- [ ] Deterministic colors; drop `rand`.
- [ ] Status property shows real errors.
- [ ] Device picker from Phase 2 wired into 0.2 property system.
- [ ] QML resource packaging decided + implemented; install rules documented.
- [ ] Verify Qt Designer preview still loads the cdylib with the migrated `RokuRemote` type.
- [ ] README rewrite: screenshots (UI may shift slightly with Qt 6), build instructions for Debian/Ubuntu/Fedora/Arch, Designer workflow.

### Acceptance criteria
- Builds against Qt 6 with plain cargo; runs on KDE Plasma (Wayland and X11).
- All remote functions work from QML; errors visible in status bar; no `expect`/`unwrap` panics on any network path.
- `rand` gone; colors stable across model repaints.
- No thread-per-operation: exactly one tokio runtime + Qt main thread.
- Qt Designer can still preview the QML with the custom `RokuRemote` type.

---

## Risks & mitigations

| Risk | Mitigation |
|---|---|
| `qmetaobject` 0.2 maintenance status / Qt 6 API drift on some distros | Spike the migration early in Phase 3; fallback to `qt-oxide` fork (same API lineage, actively maintained) — swap is mechanical |
| reqwest 0.12 major-version churn | Pin `default-features = false`; API surface we use (Client/get/post/send/text) is tiny |
| Multicast SSDP quirks (VPNs, Wi-Fi AP isolation, multi-NIC) | Non-fatal `join_multicast_v4`, repeated M-SEARCH sends, `0.0.0.0` bind; document limitations |
| Qt6-only packaging friction on older distros | Documented per-distro package lists in README; qmetaobject 0.1 fallback documented but not supported |
| Fire-and-forget keypresses losing errors | Phase 1 returns `Result`s everywhere; UI chooses detached vs. awaited explicitly per call site |
| Designer workflow breaks during lib reorg / qmetaobject migration | cdylib entry point (`init_ui`) preserved from Phase 0 onward; explicit verification step in Phase 3 |

## Out of scope (explicitly)

- Slint / non-Qt UI rewrite (rejected — KDE-native requirement).
- Roku ECP over raw TCP (port 8060 keypress protocol) — nice latency win, separate future PR.
- App-launch deep integration (currently-running app, keyboard text input) — listed in the original README as limitations; optional follow-up after Phase 3.
- Publishing to crates.io.

## Effort estimate

| Phase | Estimate |
|---|---|
| 0 — Hygiene | ~0.5 day |
| 1 — Async core | 1–2 days |
| 2 — Discovery | ~1 day |
| 3 — Qt/QML modernization | 2–3 days |

Each phase is independently shippable and leaves the app working; land them as separate PRs in order.
