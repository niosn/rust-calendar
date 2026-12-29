# Auto-Update Feature Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add GitHub Releases in-app update checking, SHA-256 verified downloading, safe self-replace & relaunch on Windows, and Settings/About UI with non-intrusive update indicator dots.

**Architecture:** Introduce a dedicated `src/updater/` module split into pure parsing/verification (`mod.rs`), blocking HTTP download/check workers (`client.rs`), and Windows self-replace/browser helpers (`apply.rs`). Integrate cleanly with `CalendarApp`'s existing background worker thread + `Waker` pattern, `AppConfig` persistence, and `cpui` Settings About tab.

**Tech Stack:** Rust 2024, `cpui 0.4.3`, `ureq 3`, `serde_json 1`, `sha2 0.10`, `windows-sys 0.59`

**Spec:** `docs/superpowers/specs/2026-12-28-auto-update-design.md`

## Global Constraints

- Do **NOT** auto-commit, auto-push, or publish a release until explicitly instructed by the user.
- Every clickable interactive control (buttons, switches) must wrap its response with `theme::pointer(ui, resp)` so hover shows `CursorIcon::Pointer`.
- All `.icon_only()` buttons in `cpui` must have `.tooltip(...)`; custom `ui.icon(...)` containers do not.
- `cargo test` and `cargo clippy --all-targets -- -D warnings` must pass with 0 warnings/errors.
- Replace/relaunch must never delete or corrupt the running executable if download, SHA-256 check, or directory write probe fails.

## Review Focus

1. **UTF-8 BOM & CRLF in `SHA256SUMS.txt`**: Our GitHub Actions workflow uses PowerShell `Set-Content -Encoding UTF8`, which may emit a UTF-8 BOM (`\u{FEFF}`) and `\r\n` line endings — `parse_sha256_for_asset` must strip BOM and whitespace and still match `rust-calendar.exe`.
2. **Untrusted / non-HTTPS asset URLs**: Malformed or spoofed release JSON pointing to `http://` or a non-GitHub domain must be rejected by `parse_github_release_json`.
3. **Corrupt or partial download**: A downloaded file that fails the PE `MZ` header check or SHA-256 digest check must abort and remove its `.part` file without launching replacement.
4. **Read-only install directory (e.g. `Program Files`)**: `can_write_to_exe_dir` must detect lack of write permission before exiting the app and return a clear Chinese guidance message pointing the user to the Releases page.
5. **Single-instance mutex & taskbar hook cleanup on update exit**: Before the updater script swaps and relaunches the binary, `CalendarApp` must call `platform.shutdown()` and `app.quit()` so the hook unregisters and the `Local\RustCalendarSingleInstanceMutex` releases cleanly, allowing the relaunched binary to start instead of waking the exiting process.

---

### Task 1: Add `sha2` dependency and `AppConfig` update fields

**Files:**
- Modify: `Cargo.toml`
- Modify: `src/config.rs`

**Interfaces:**
- Produces in `src/config.rs`:
  - `AppConfig.auto_check_updates: bool` (default `true`)
  - `AppConfig.last_update_check_unix: Option<i64>` (default `None`)

- [ ] **Step 1: Write failing config tests in `src/config.rs`**

Add assertions to `load_config_missing_file_returns_default` (`assert!(cfg.auto_check_updates); assert_eq!(cfg.last_update_check_unix, None);`) and add test `load_config_legacy_json_defaults_auto_check_updates_true` parsing a legacy JSON without the two new fields and asserting `auto_check_updates == true` and `last_update_check_unix == None`. Update `save_and_reload_config_roundtrip` to populate both fields.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test config::tests`
Expected: FAIL because `auto_check_updates` and `last_update_check_unix` do not exist on `AppConfig`.

- [ ] **Step 3: Add `sha2 = "0.10"` to `Cargo.toml` and update `AppConfig` in `src/config.rs`**

Add `sha2 = "0.10"` under `[dependencies]` in `Cargo.toml`. Add `pub auto_check_updates: bool` and `pub last_update_check_unix: Option<i64>` to `AppConfig` with `Default` values `true` and `None`.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test config::tests`
Expected: PASS (all config tests green).

---

### Task 2: Pure update model, semver comparison, GitHub Release JSON & SHA-256 verification

**Files:**
- Create: `src/updater/mod.rs`
- Modify: `src/lib.rs` (expose `pub mod updater;`)

**Interfaces:**
- Produces in `src/updater/mod.rs`:
  - `pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");`
  - `pub const RELEASES_PAGE_URL: &str = "https://github.com/niosn/rust-calendar/releases";`
  - `pub const LATEST_RELEASE_API_URL: &str = "https://api.github.com/repos/niosn/rust-calendar/releases/latest";`
  - `pub const AUTO_CHECK_INTERVAL_SECS: i64 = 24 * 3600;`
  - `#[derive(Debug, Clone, PartialEq, Eq)] pub struct ReleaseInfo { pub tag_name: String, pub version: String, pub html_url: String, pub body: String, pub exe_download_url: String, pub sha256_url: Option<String>, pub exe_size_bytes: Option<u64> }`
  - `pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)>`
  - `pub fn is_newer_version(current: &str, candidate: &str) -> bool`
  - `pub fn needs_auto_check(last_check_unix: Option<i64>, now_unix: i64, enabled: bool) -> bool`
  - `pub fn is_trusted_download_url(url: &str) -> bool`
  - `pub fn parse_github_release_json(raw: &str) -> Result<ReleaseInfo, String>`
  - `pub fn parse_sha256_for_asset(sums_text: &str, filename: &str) -> Option<String>`
  - `pub fn compute_file_sha256_hex(path: &Path) -> Result<String, String>`
  - `pub fn verify_downloaded_exe(path: &Path, expected_sha256: Option<&str>) -> Result<(), String>`

- [ ] **Step 1: Write failing unit tests in `src/updater/mod.rs` and wire `pub mod updater;` in `src/lib.rs`**

Include unit tests covering:
- `semver_comparison_handles_v_prefix_and_numeric_ordering` (`"0.3.0"` vs `"v0.10.0"`, `"v0.3.0"` vs `"0.3.0"`, `"0.3.1"` vs `"0.3.0"`)
- `needs_auto_check_respects_enabled_flag_and_24h_threshold`
- `parse_github_release_json_extracts_exe_and_sha256_assets`
- `parse_github_release_json_rejects_draft_prerelease_missing_exe_and_untrusted_urls`
- `parse_sha256_handles_utf8_bom_crlf_and_star_prefix`
- `verify_downloaded_exe_checks_mz_header_and_sha256_digest` (valid MZ + matching SHA-256 passes; non-MZ fails; wrong SHA-256 fails)

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test updater::tests`
Expected: FAIL (functions unimplemented).

- [ ] **Step 3: Implement `src/updater/mod.rs`**

Implement all exported types, constants, and functions cleanly, rejecting `http://` or non-GitHub hosts in `is_trusted_download_url` (allowing `github.com`, `api.github.com`, `objects.githubusercontent.com`, `release-assets.githubusercontent.com`, and subdomains `*.githubusercontent.com`), stripping UTF-8 BOM in `parse_sha256_for_asset`, and streaming file bytes into `sha2::Sha256` in `compute_file_sha256_hex`.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test updater::tests`
Expected: PASS.

---

### Task 3: HTTP release fetcher, streaming downloader with progress, and Windows self-replace script

**Files:**
- Create: `src/updater/client.rs`
- Create: `src/updater/apply.rs`
- Modify: `src/updater/mod.rs` (add `pub mod apply; pub mod client;`)

**Interfaces:**
- Consumes from `src/updater/mod.rs`: `ReleaseInfo`, `LATEST_RELEASE_API_URL`, `CURRENT_VERSION`, `parse_github_release_json`, `parse_sha256_for_asset`, `verify_downloaded_exe`, `is_trusted_download_url`.
- Produces in `src/updater/client.rs`:
  - `pub fn fetch_latest_release() -> Result<ReleaseInfo, String>`
  - `pub fn fetch_latest_release_from(url: &str) -> Result<ReleaseInfo, String>`
  - `pub fn download_release_exe<F>(info: &ReleaseInfo, staging_dir: &Path, on_progress: F) -> Result<PathBuf, String> where F: Fn(u64, Option<u64>)`
- Produces in `src/updater/apply.rs`:
  - `pub fn can_write_to_exe_dir(exe_path: &Path) -> bool`
  - `pub fn build_replace_powershell_script(pid: u32, current_exe: &Path, staged_exe: &Path) -> String`
  - `pub fn launch_replace_and_relaunch(staged_exe: &Path) -> Result<(), String>`
  - `pub fn open_releases_page(url: &str) -> Result<(), String>`

- [ ] **Step 1: Write failing unit tests in `src/updater/client.rs` and `src/updater/apply.rs`**

Tests to add:
- `client::tests::fetch_from_unreachable_url_returns_err_without_panic`
- `apply::tests::can_write_to_temp_dir_and_rejects_nonexistent_parent`
- `apply::tests::replace_script_escapes_single_quotes_and_preserves_rollback` (verifies PowerShell single-quote escaping `''`, `Wait-Process`/PID wait, `.bak` backup & restore rollback, `Start-Process` relaunch, and self-cleanup `Remove-Item`).
- `apply::tests::open_releases_page_rejects_non_https_url`

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test updater::`
Expected: FAIL.

- [ ] **Step 3: Implement `src/updater/client.rs` and `src/updater/apply.rs`**

Key implementation details:
- `client.rs`: `ureq::Agent` with 12s connect timeout for API check, streaming 64 KB buffer loop for download (`std::io::Read`), writing to `<staging_dir>/rust-calendar-update-<version>.exe.part`, verifying via `verify_downloaded_exe` (removing `.part` on error), and renaming to `.exe`. If `info.sha256_url` is `Some(url)`, fetch it first and require a valid hash for `rust-calendar.exe`.
- `apply.rs`: On Windows, spawn `powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -File <script>` using `CommandExt::creation_flags(0x0800_0000)` (`CREATE_NO_WINDOW`). `open_releases_page` validates `https://` prefix and launches the URL via `ShellExecuteW` (`open`) on Windows so no command prompt flashes.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test updater::`
Expected: PASS.

---

### Task 4: Wire auto-update state, Settings About UI, and top-right badge into `CalendarApp`

**Files:**
- Modify: `src/ui/settings.rs`
- Modify: `src/ui/mod.rs`

**Interfaces:**
- Consumes from `src/updater`: `CURRENT_VERSION`, `RELEASES_PAGE_URL`, `ReleaseInfo`, `is_newer_version`, `needs_auto_check`, `client::{fetch_latest_release, download_release_exe}`, `apply::{launch_replace_and_relaunch, open_releases_page}`.
- Produces in `src/ui/settings.rs`:
  - `pub enum UpdateUiStatus<'a>` (or fields on `SettingsViewState<'a>`): `current_version: &'a str`, `auto_check_updates: bool`, `update_checking: bool`, `update_downloading: bool`, `update_download_progress: Option<(u64, Option<u64>)>`, `update_available: Option<&'a ReleaseInfo>`, `update_status: &'a str`, `update_error: bool`
  - New `SettingsAction` variants: `ToggleAutoCheckUpdates(bool)`, `CheckForUpdates`, `StartUpdateDownload`, `OpenReleasesPage`

- [ ] **Step 1: Write failing UI and app state tests**

Add tests in `src/ui/settings.rs` and `src/ui/mod.rs`:
- `settings::tests::settings_about_tab_renders_update_available_and_downloading_states` (renders `SettingsTab::About` both with `update_available = Some(...)` and with `update_downloading = true` + progress offscreen and verifies pixels render cleanly without panic).
- `ui::tests::update_check_result_sets_available_only_when_newer_and_persists_timestamp` (verifies `apply_update_check_result` ignores equal/older versions as "已是最新版本" and stores newer `ReleaseInfo` when `candidate > CURRENT_VERSION`).

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test ui::`
Expected: FAIL.

- [ ] **Step 3: Implement UI updates in `src/ui/settings.rs` and worker wiring in `src/ui/mod.rs`**

Details:
- In `src/ui/settings.rs`:
  - Replace hardcoded `"v0.2.0"` with `format!("版本 v{} · Rust + CPUI 纯 CPU 渲染轻量桌面日历", state.current_version)`.
  - In the left sidebar, when `state.update_available.is_some()` and `tab == SettingsTab::About`, show a tiny `6px` `theme::ACCENT_BLUE` indicator dot next to `"关于软件"`.
  - Add a `"软件更新"` section in `SettingsTab::About`:
    - `render_switch_row(ui, "启动时自动检查更新（每 24 小时）", state.auto_check_updates, false)`
    - Status line (current version / latest version / download percentage & MB / error in `WEEKEND_RED`)
    - If `update_downloading`: visual progress bar (rounded track + `ACCENT_BLUE` fill) + byte/percent label
    - If `update_available` is `Some(rel)`: truncated release notes preview box (up to ~8 lines / 420 chars cleanly formatted) + `"立即更新"` primary button + `"前往发布页"` outline button
    - Else: `"检查更新"` primary button (`.loading(state.update_checking)`) + `"前往发布页"` outline button
    - Wrap every button and switch with `theme::pointer(ui, resp)`.
- In `src/ui/mod.rs`:
  - Add `WorkerEvent::UpdateChecked { manual: bool, result: Result<ReleaseInfo, String> }`, `WorkerEvent::UpdateDownloadProgress { downloaded: u64, total: Option<u64> }`, and `WorkerEvent::UpdateDownloaded(Result<PathBuf, String>)`.
  - On startup (`update` init): if `updater::needs_auto_check(self.config.last_update_check_unix, Utc::now().timestamp(), self.config.auto_check_updates)`, call `self.spawn_update_check(false)`.
  - When `self.available_update.is_some()`, paint a tiny `6.0 * scale` `theme::ACCENT_BLUE` dot (with `1.0 * scale` white border) at the top-right edge of the calendar's top-right settings gear container.
  - On `WorkerEvent::UpdateDownloaded(Ok(staged_path))`: invoke `launch_replace_and_relaunch(&staged_path)`; if `Ok(())`, set `self.pending_quit = true` (which runs `platform.shutdown()` and `app.quit()` cleanly); if `Err(err)`, show error in `self.update_status` and leave the app running so the user can click `"前往发布页"`.
  - Update `render_scaled_card_settings_and_7day_weather_snapshots` to also export an `about_update_available.bmp` snapshot so we can visually verify the new About update card and top-right blue badge dot!

- [ ] **Step 4: Run full test suite, Clippy, visual snapshot check, and local Release build**

Run:
1. `$env:CALENDAR_SNAPSHOT_DIR = "C:\Users\Niosn\.gemini\antigravity\brain\7a5f59c9-31ff-4001-9474-b234e08d5540\scratch\snapshots"; cargo test && cargo clippy --all-targets -- -D warnings`
2. Convert snapshots to PNG and visually inspect `about_update_available.png` and `calendar_scaled_135.png`.
3. Stop running `rust-calendar` (if any) and run `cargo build --release`.

Expected: All tests PASS, 0 Clippy warnings, clean visual layout with zero clipping, release binary builds cleanly.
