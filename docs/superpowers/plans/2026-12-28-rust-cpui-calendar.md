# Rust + CPUI Desktop Calendar Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build a lightweight Windows desktop calendar in Rust + `cpui 0.4.3` styled after the reference screenshots (real-time clock + lunar/date header + weather widget + Monday-first calendar grid with lunar/24-solar-terms/festivals/数九/三伏 and `休`/`班` statutory holiday badges), with online China statutory holiday sync and Windows taskbar clock click takeover.

**Architecture:** The app runs headless in the background via `cpui::run_in_background`, paired with a dedicated Win32 thread hosting a `WH_MOUSE_LL` taskbar-clock click hook, foreground/click-outside auto-hide detector, and native `Shell_NotifyIconW` system tray icon. Domain logic (config, `tyme4rs` lunar/solar-term calculations, `holiday-cn` JSON sync/cache, Open-Meteo weather/geocoding client, and popup geometry/click state machine) is cleanly separated from UI rendering and fully unit-tested; `cpui` widgets and custom vector weather canvas are verified with `cpui::Offscreen`.

**Tech Stack:** Rust (`rustc 1.98`, edition 2024), `cpui 0.4.3`, `tyme4rs 1.5.3`, `chrono 0.4`, `serde` + `serde_json`, `ureq 3`, `windows-sys 0.59`.

**Spec:** `docs/superpowers/specs/2026-12-28-rust-cpui-calendar-design.md`

## Global Constraints

- Target OS: Windows 10 (Build 19044+) and Windows 11; release binary uses `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` so no console flashes.
- UI framework MUST be `cpui 0.4.3` (pure CPU rendering, frameless transparent rounded card, `skip_taskbar(true)`, `always_on_top(true)`).
- UI scope: keep real-time clock + date/lunar header, weather icon + temperature widget, year-month picker + conditional `今天` + `<`/`>` + settings button, and Monday-first calendar grid; omit VIP banner, countdown chip, and bottom 5-tab navigation bar.
- System takeover: `WH_MOUSE_LL` left-click interception on taskbar clock only (never inject DLLs into `explorer.exe`); holding `Shift` while clicking passes through to Windows native clock; hook must cleanly unhook on exit.
- Offline resilience: lunar/solar-term/festival/数九/三伏 computed 100% locally via `tyme4rs`; 2026 & 2027 China statutory holiday JSON embedded at compile time as fallback; network sync runs off the UI thread and never wipes existing cache on error.

## Review Focus

1. **Network unreachable / corrupt or partial JSON during holiday or weather sync**: parser and HTTP fetch must return `Err` cleanly without panicking or erasing existing built-in/cached data (pinned in Task 2 & Task 4).
2. **Leap years, month-end day clamping, and year boundaries**: shifting months from Jan 31 → Feb 28/29, Dec → Jan (+1 year), and Jan → Dec (-1 year) must clamp `selected_day` cleanly without panicking (pinned in Task 3).
3. **High-DPI scaling and non-bottom taskbar edges**: popup rect calculation must anchor cleanly near the clock and clamp strictly within the monitor work area for 100%/150%/200% DPI and bottom/top/left/right taskbars (pinned in Task 5).
4. **Rapid/double taskbar clock clicks & click-outside race condition**: clicking the taskbar clock while the popup is visible must toggle it closed once (not hide on down and immediately re-open on up), and clicks inside the popup must never trigger outside-hide (pinned in Task 5).
5. **Corrupt or missing `config.json` / cache files on disk**: malformed JSON or missing directories must fall back to defaults and create parent dirs on save without failing startup (pinned in Task 1 & Task 4).

---

## File Structure

- `Cargo.toml` — crate manifest and dependencies
- `.gitignore` — ignore `/target`
- `assets/holidays_2026.json`, `assets/holidays_2027.json` — embedded official `holiday-cn` fallback datasets
- `src/lib.rs` — exports `config`, `calendar`, `holiday`, `weather`, `platform`, `ui`
- `src/main.rs` — Windows subsystem attribute, single-instance named mutex, bootstrap & `cpui::run_in_background`
- `src/config.rs` — `AppConfig`, `app_data_dir()`, resilient JSON load/save
- `src/holiday/mod.rs` — `DayBadge`, `HolidayEntry`, `HolidayStore`, embedded fallback, merge & cache persistence
- `src/holiday/sync.rs` — `holiday-cn` JSON parser & multi-mirror `ureq` sync client
- `src/calendar/lunar.rs` — `tyme4rs` wrapper for lunar text, 24 solar terms, festivals, 数九/三伏, header date line
- `src/calendar/mod.rs` — `DayCell`, `MonthGrid`, `SubtitleKind`, `build_month_grid`, `shift_month`
- `src/weather/mod.rs` — `WeatherKind`, `WeatherData`, `CityResult`, WMO code mapping, cache persistence
- `src/weather/client.rs` — Open-Meteo Forecast & Geocoding JSON parsers and `ureq` HTTP client
- `src/platform/mod.rs` — `PlatformEvent`, `PlatformCommand`, `RectPx`, `compute_popup_position`, `ClockClickTracker`
- `src/platform/win32_hook.rs` — `WH_MOUSE_LL` taskbar clock hook, foreground monitor, clock rect lookup
- `src/platform/win32_tray.rs` — `Shell_NotifyIconW` tray icon, procedural calendar `HICON`, native context menu
- `src/platform/autostart.rs` — `HKCU\...\Run` registry auto-start helper
- `src/ui/theme.rs` — color constants, `cpui::Theme` builder, font helpers
- `src/ui/header.rs` — `HH:MM:SS` clock, date/lunar subtitle, vector `Ui::canvas` weather icon & temperature
- `src/ui/toolbar.rs` — `YYYY年M月 ▾`, conditional `今天`, `<`/`>`, `⚙`, inline year-month quick picker
- `src/ui/grid.rs` — 7-column Monday-first calendar grid with `休`/`班` badges, colored subtitles, blue selection circle
- `src/ui/settings.rs` — inline settings view (holiday sync, city search, takeover switch, autostart switch)
- `src/ui/mod.rs` — `CalendarApp` (`cpui::App`), window lifecycle, background worker dispatch, `Offscreen` snapshot tests

---

### Task 1: Project Scaffold, Config & Resilient Local Storage

**Files:**
- Create: `Cargo.toml`
- Create: `.gitignore`
- Create: `src/lib.rs`
- Create: `src/main.rs`
- Create: `src/config.rs`

**Interfaces:**
- Produces:
  - `pub struct AppConfig { pub city_name: String, pub latitude: f64, pub longitude: f64, pub takeover_enabled: bool, pub autostart_enabled: bool, pub last_holiday_sync_unix: Option<i64> }` (`Serialize`, `Deserialize`, `Clone`, `Debug`, `PartialEq`, `Default` with `北京`, `39.9042`, `116.4074`, `takeover_enabled: true`, `autostart_enabled: false`, `last_holiday_sync_unix: None`)
  - `pub fn app_data_dir() -> PathBuf`
  - `pub fn load_config(path: &Path) -> AppConfig`
  - `pub fn save_config(path: &Path, config: &AppConfig) -> std::io::Result<()>`

- [ ] **Step 1: Create `Cargo.toml`, `.gitignore`, `src/lib.rs`, and stub `src/main.rs`**

Create `Cargo.toml` with package `rust-calendar` (edition `"2024"`), dependencies: `cpui = "0.4.3"`, `tyme4rs = "1.5.3"`, `chrono = { version = "0.4", features = ["serde"] }`, `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`, `ureq = { version = "3", features = ["json"] }`, and `[target.'cfg(windows)'.dependencies]` `windows-sys = { version = "0.59", features = ["Win32_Foundation", "Win32_Graphics_Gdi", "Win32_System_LibraryLoader", "Win32_System_Registry", "Win32_System_Threading", "Win32_UI_HiDpi", "Win32_UI_Input_KeyboardAndMouse", "Win32_UI_Shell", "Win32_UI_WindowsAndMessaging", "Win32_UI_Accessibility"] }`. Create `.gitignore` ignoring `/target`. Export `pub mod config;` in `src/lib.rs` and a minimal `fn main() {}` in `src/main.rs`.

- [ ] **Step 2: Write failing tests in `src/config.rs`**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_config_missing_file_returns_default() {
        let dir = std::env::temp_dir().join("rust_calendar_cfg_missing");
        let _ = std::fs::remove_dir_all(&dir);
        let cfg = load_config(&dir.join("config.json"));
        assert_eq!(cfg.city_name, "北京");
        assert!(cfg.takeover_enabled);
        assert!(!cfg.autostart_enabled);
    }

    #[test]
    fn load_config_corrupt_json_falls_back_to_default() {
        let dir = std::env::temp_dir().join("rust_calendar_cfg_corrupt");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("config.json");
        std::fs::write(&path, "{not valid json").unwrap();
        let cfg = load_config(&path);
        assert_eq!(cfg, AppConfig::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_and_reload_config_roundtrip() {
        let dir = std::env::temp_dir().join("rust_calendar_cfg_roundtrip");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("nested").join("config.json");
        let cfg = AppConfig {
            city_name: "上海".into(),
            latitude: 31.2304,
            longitude: 121.4737,
            takeover_enabled: false,
            autostart_enabled: true,
            last_holiday_sync_unix: Some(1_798_446_598),
        };
        save_config(&path, &cfg).unwrap();
        assert_eq!(load_config(&path), cfg);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
```

- [ ] **Step 3: Run tests to verify they fail before implementation**

Run: `cargo test config::tests`
Expected: FAIL (unimplemented/missing functions)

- [ ] **Step 4: Implement `src/config.rs`**

Implement `AppConfig` (with `#[serde(default)]` on struct so partial JSON upgrades cleanly), `app_data_dir()` using `%APPDATA%\rust-calendar` (falling back to `.`), `load_config(path: &Path) -> AppConfig`, and `save_config(path: &Path, config: &AppConfig) -> std::io::Result<()>` creating parent directories and writing pretty JSON.

- [ ] **Step 5: Run tests to verify pass**

Run: `cargo test config::tests`
Expected: PASS (3 passed)

- [ ] **Step 6: Commit**

```bash
git add Cargo.toml Cargo.lock .gitignore src/lib.rs src/main.rs src/config.rs
git commit -m "feat: scaffold crate and resilient config storage"
```

---

### Task 2: China Statutory Holiday Store & Online Sync

**Files:**
- Create: `assets/holidays_2026.json`
- Create: `assets/holidays_2027.json`
- Create: `src/holiday/mod.rs`
- Create: `src/holiday/sync.rs`
- Modify: `src/lib.rs` (export `pub mod holiday;`)

**Interfaces:**
- Produces:
  - `pub enum DayBadge { Rest, Work }` (`Copy`, `Clone`, `Debug`, `PartialEq`, `Eq`, `Serialize`, `Deserialize`)
  - `pub struct HolidayEntry { pub date: String, pub name: String, pub is_off_day: bool }`
  - `pub struct HolidayStore` with:
    - `pub fn from_embedded() -> Self`
    - `pub fn load_or_default(path: &Path) -> Self`
    - `pub fn save(&self, path: &Path) -> std::io::Result<()>`
    - `pub fn merge_year(&mut self, year: i32, entries: Vec<HolidayEntry>)`
    - `pub fn badge_for(&self, date: chrono::NaiveDate) -> Option<DayBadge>`
    - `pub fn holiday_name_for(&self, date: chrono::NaiveDate) -> Option<&str>`
    - `pub fn covered_years(&self) -> Vec<i32>`
    - `pub fn needs_auto_sync(last_sync_unix: Option<i64>, now_unix: i64) -> bool`
  - `pub fn parse_holiday_cn_json(raw: &str) -> Result<(i32, Vec<HolidayEntry>), String>`
  - `pub fn sync_years(years: &[i32]) -> Result<Vec<(i32, Vec<HolidayEntry>)>, String>`
  - `pub fn fetch_year_from_mirrors(year: i32, mirrors: &[&str]) -> Result<(i32, Vec<HolidayEntry>), String>`

- [ ] **Step 1: Download official 2026 & 2027 `holiday-cn` datasets into `assets/`**

Fetch `https://cdn.jsdelivr.net/gh/NateScarlet/holiday-cn@master/2026.json` → `assets/holidays_2026.json` and `2027.json` → `assets/holidays_2027.json`, verifying valid JSON with `"year": 2026` and `"year": 2027`.

- [ ] **Step 2: Write failing tests in `src/holiday/mod.rs` and `src/holiday/sync.rs`**

```rust
// In src/holiday/mod.rs
#[test]
fn embedded_store_covers_2026_and_2027_badges() {
    let store = HolidayStore::from_embedded();
    assert!(store.covered_years().contains(&2026));
    assert!(store.covered_years().contains(&2027));
    assert_eq!(store.badge_for(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()), Some(DayBadge::Rest));
    assert_eq!(store.badge_for(NaiveDate::from_ymd_opt(2027, 1, 31).unwrap()), Some(DayBadge::Work));
    assert_eq!(store.badge_for(NaiveDate::from_ymd_opt(2027, 2, 5).unwrap()), Some(DayBadge::Rest));
    assert_eq!(store.badge_for(NaiveDate::from_ymd_opt(2027, 2, 14).unwrap()), Some(DayBadge::Work));
}

#[test]
fn merge_year_preserves_other_years_and_persists() {
    let mut store = HolidayStore::from_embedded();
    store.merge_year(2028, vec![HolidayEntry {
        date: "2028-01-01".into(),
        name: "元旦".into(),
        is_off_day: true,
    }]);
    assert_eq!(store.badge_for(NaiveDate::from_ymd_opt(2028, 1, 1).unwrap()), Some(DayBadge::Rest));
    assert_eq!(store.badge_for(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()), Some(DayBadge::Rest));
}

// In src/holiday/sync.rs (pins Review Focus #1)
#[test]
fn parse_corrupt_or_partial_json_returns_err() {
    assert!(parse_holiday_cn_json("{bad").is_err());
    assert!(parse_holiday_cn_json(r#"{"year": 2027}"#).is_err());
    assert!(parse_holiday_cn_json(r#"{"year": 2027, "days": [{"date": "not-a-date", "name": "元旦", "isOffDay": true}]}"#).is_err());
}

#[test]
fn fetch_from_unreachable_mirrors_returns_err_without_panic() {
    let res = fetch_year_from_mirrors(2027, &["http://127.0.0.1:1/bad/{year}.json"]);
    assert!(res.is_err());
}
```

- [ ] **Step 3: Run tests to verify failure**

Run: `cargo test holiday`
Expected: FAIL

- [ ] **Step 4: Implement `src/holiday/mod.rs` and `src/holiday/sync.rs`**

Use `include_str!("../../assets/holidays_2026.json")` and `include_str!("../../assets/holidays_2027.json")` in `from_embedded()`. Store entries in `BTreeMap<i32, Vec<HolidayEntry>>` plus fast lookup `HashMap<NaiveDate, HolidayEntry>`. In `sync.rs`, validate `NaiveDate::parse_from_str(&d.date, "%Y-%m-%d")` on every entry before returning `Ok`; use `ureq::Agent` with 8s timeout across mirrors `["https://cdn.jsdelivr.net/gh/NateScarlet/holiday-cn@master/{year}.json", "https://fastly.jsdelivr.net/gh/NateScarlet/holiday-cn@master/{year}.json", "https://raw.githubusercontent.com/NateScarlet/holiday-cn/master/{year}.json"]`.

- [ ] **Step 5: Run tests to verify pass**

Run: `cargo test holiday`
Expected: PASS

- [ ] **Step 6: Commit**

```bash
git add assets/ src/holiday/ src/lib.rs
git commit -m "feat: add China statutory holiday store and holiday-cn mirror sync"
```

---

### Task 3: Lunar Calendar, Solar Terms, Festivals, 数九/三伏 & Month Grid Model

**Files:**
- Create: `src/calendar/lunar.rs`
- Create: `src/calendar/mod.rs`
- Modify: `src/lib.rs` (export `pub mod calendar;`)

**Interfaces:**
- Consumes: `crate::holiday::{DayBadge, HolidayStore}`
- Produces:
  - `pub enum SubtitleKind { Festival, SolarTerm, ShuJiuOrSanFu, Lunar }`
  - `pub struct DayCell { pub date: NaiveDate, pub day: u32, pub is_weekend: bool, pub is_today: bool, pub is_selected: bool, pub badge: Option<DayBadge>, pub subtitle: String, pub subtitle_kind: SubtitleKind }`
  - `pub struct MonthGrid { pub year: i32, pub month: u32, pub leading_blanks: usize, pub days: Vec<DayCell> }`
  - `pub fn format_header_date(date: NaiveDate) -> String` (e.g. `"12月28日 周一 · 冬月二十"`)
  - `pub fn build_month_grid(year: i32, month: u32, today: NaiveDate, selected: NaiveDate, holidays: &HolidayStore) -> MonthGrid`
  - `pub fn shift_month(year: i32, month: u32, selected_day: u32, delta_months: i32) -> (i32, u32, u32)`

- [ ] **Step 1: Write failing tests in `src/calendar/mod.rs`**

```rust
#[test]
fn header_date_matches_reference_screenshot() {
    let d = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
    assert_eq!(format_header_date(d), "12月28日 周一 · 冬月二十");
}

#[test]
fn dec_2026_grid_matches_screenshot_details() {
    let store = HolidayStore::from_embedded();
    let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
    let grid = build_month_grid(2026, 12, today, today, &store);
    assert_eq!(grid.leading_blanks, 1); // 2026-12-01 is Tuesday -> 1 blank for Monday
    assert_eq!(grid.days.len(), 31);
    assert_eq!(grid.days[6].subtitle, "大雪");
    assert_eq!(grid.days[6].subtitle_kind, SubtitleKind::SolarTerm);
    assert_eq!(grid.days[21].subtitle, "冬至");
    assert_eq!(grid.days[24].subtitle, "圣诞节");
    assert_eq!(grid.days[24].subtitle_kind, SubtitleKind::Festival);
    assert_eq!(grid.days[27].subtitle, "二十");
    assert!(grid.days[27].is_today && grid.days[27].is_selected);
    assert_eq!(grid.days[30].subtitle, "冬二九");
    assert_eq!(grid.days[30].subtitle_kind, SubtitleKind::ShuJiuOrSanFu);
}

#[test]
fn feb_2027_grid_has_spring_festival_and_badges() {
    let store = HolidayStore::from_embedded();
    let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
    let sel = NaiveDate::from_ymd_opt(2027, 2, 28).unwrap();
    let grid = build_month_grid(2027, 2, today, sel, &store);
    assert_eq!(grid.leading_blanks, 0); // 2027-02-01 is Monday
    assert_eq!(grid.days[3].subtitle, "立春");
    assert_eq!(grid.days[4].subtitle, "除夕");
    assert_eq!(grid.days[4].badge, Some(DayBadge::Rest));
    assert_eq!(grid.days[5].subtitle, "春节");
    assert_eq!(grid.days[13].subtitle, "情人节");
    assert_eq!(grid.days[13].badge, Some(DayBadge::Work));
    assert_eq!(grid.days[19].subtitle, "元宵节");
}

// Pins Review Focus #2
#[test]
fn shift_month_clamps_month_end_and_handles_leap_and_year_boundaries() {
    assert_eq!(shift_month(2027, 1, 31, 1), (2027, 2, 28));
    assert_eq!(shift_month(2028, 1, 31, 1), (2028, 2, 29));
    assert_eq!(shift_month(2026, 12, 28, 1), (2027, 1, 28));
    assert_eq!(shift_month(2027, 1, 15, -1), (2026, 12, 15));
}
```

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test calendar`
Expected: FAIL

- [ ] **Step 3: Implement `src/calendar/lunar.rs` and `src/calendar/mod.rs`**

Use `tyme4rs::tyme::solar::SolarDay` to compute lunar month/day (`冬月`, `腊月`, `正月`, `初二`..`三十`), 24 solar terms (`SolarTermDay` when `day_index == 0`), `LunarFestival`, `SolarFestival`, `NineDay` (`冬一九`..`冬九九` when `day_index == 0`), and `DogDay` (`初伏`/`中伏`/`末伏` when `day_index == 0`). Supplement common modern/folk dates shown in the screenshots if not returned by `tyme4rs` (e.g., `平安夜` 12-24, `圣诞节` 12-25, `情人节` 2-14, `北方小年` 腊月廿三, `南方小年` 腊月廿四, `腊八节` 腊月初八, `公祭日` 12-13, `艾滋病日` 12-01, `澳门回归` 12-20, `警察节` 1-10). Subtitle priority: `Festival` > `SolarTerm` > `ShuJiuOrSanFu` > `Lunar`. Note: for `tyme4rs` lunar month names, ensure month 11 displays `冬月` and month 12 displays `腊月` on 初一 and in header subtitle.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test calendar`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add src/calendar/ src/lib.rs
git commit -m "feat: implement lunar, solar terms, festivals, and month grid model"
```

---

### Task 4: Weather Model, Cache & Open-Meteo Client

**Files:**
- Create: `src/weather/mod.rs`
- Create: `src/weather/client.rs`
- Modify: `src/lib.rs` (export `pub mod weather;`)

**Interfaces:**
- Produces:
  - `pub enum WeatherKind { Clear, PartlyCloudy, Cloudy, Fog, Rain, Snow, Thunder }`
  - `pub struct WeatherData { pub city_name: String, pub temp_c: i32, pub kind: WeatherKind, pub condition_zh: String, pub updated_at_unix: i64 }`
  - `pub struct CityResult { pub name: String, pub admin1: String, pub country: String, pub latitude: f64, pub longitude: f64 }`
  - `pub fn wmo_to_weather(code: u32) -> (WeatherKind, &'static str)`
  - `pub fn load_weather_cache(path: &Path) -> Option<WeatherData>`
  - `pub fn save_weather_cache(path: &Path, data: &WeatherData) -> std::io::Result<()>`
  - `pub fn parse_forecast_json(raw: &str, city_name: &str, now_unix: i64) -> Result<WeatherData, String>`
  - `pub fn parse_geocoding_json(raw: &str) -> Result<Vec<CityResult>, String>`
  - `pub fn fetch_weather(lat: f64, lon: f64, city_name: &str) -> Result<WeatherData, String>`
  - `pub fn search_cities(query: &str) -> Result<Vec<CityResult>, String>`

- [ ] **Step 1: Write failing tests in `src/weather/mod.rs` and `src/weather/client.rs`**

```rust
#[test]
fn wmo_codes_map_to_expected_kinds() {
    assert_eq!(wmo_to_weather(0), (WeatherKind::Clear, "晴"));
    assert_eq!(wmo_to_weather(2), (WeatherKind::PartlyCloudy, "多云"));
    assert_eq!(wmo_to_weather(3), (WeatherKind::Cloudy, "阴"));
    assert_eq!(wmo_to_weather(45), (WeatherKind::Fog, "雾"));
    assert_eq!(wmo_to_weather(61), (WeatherKind::Rain, "小雨"));
    assert_eq!(wmo_to_weather(73), (WeatherKind::Snow, "中雪"));
    assert_eq!(wmo_to_weather(95), (WeatherKind::Thunder, "雷阵雨"));
}

#[test]
fn parse_forecast_and_geocoding_json() {
    let raw = r#"{"current":{"temperature_2m":2.4,"weather_code":0}}"#;
    let w = parse_forecast_json(raw, "北京", 1000).unwrap();
    assert_eq!(w.temp_c, 2);
    assert_eq!(w.kind, WeatherKind::Clear);
    assert_eq!(w.city_name, "北京");

    let geo = r#"{"results":[{"name":"上海","admin1":"上海市","country":"中国","latitude":31.22,"longitude":121.46}]}"#;
    let cities = parse_geocoding_json(geo).unwrap();
    assert_eq!(cities.len(), 1);
    assert_eq!(cities[0].name, "上海");
}

// Pins Review Focus #1 & #5
#[test]
fn corrupt_weather_json_and_cache_fail_gracefully() {
    assert!(parse_forecast_json("{bad", "北京", 0).is_err());
    assert!(parse_geocoding_json("{}").unwrap().is_empty());
    let path = std::env::temp_dir().join("rust_calendar_bad_weather.json");
    std::fs::write(&path, "not json").unwrap();
    assert!(load_weather_cache(&path).is_none());
    let _ = std::fs::remove_file(&path);
}
```

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test weather`
Expected: FAIL

- [ ] **Step 3: Implement `src/weather/mod.rs` and `src/weather/client.rs`**

Map all WMO weather codes `0..=99` cleanly into `WeatherKind` + Chinese condition text. Use `ureq` with 8s timeout to call `https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,weather_code&timezone=auto` and `https://geocoding-api.open-meteo.com/v1/search?name={encoded}&count=6&language=zh&format=json`.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test weather`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add src/weather/ src/lib.rs
git commit -m "feat: add Open-Meteo weather client, city search, and cache"
```

---

### Task 5: Windows Platform Layer (Popup Geometry, Clock Hook, Auto-Hide, Tray & Auto-Start)

**Files:**
- Create: `src/platform/mod.rs`
- Create: `src/platform/win32_hook.rs`
- Create: `src/platform/win32_tray.rs`
- Create: `src/platform/autostart.rs`
- Modify: `src/lib.rs` (export `pub mod platform;`)

**Interfaces:**
- Produces:
  - `pub struct RectPx { pub left: i32, pub top: i32, pub right: i32, pub bottom: i32 }` with `pub fn contains(&self, x: i32, y: i32) -> bool`
  - `pub enum PlatformEvent { TogglePopup { anchor: Option<RectPx> }, ShowPopup { anchor: Option<RectPx> }, HidePopup, SyncHolidays, RefreshWeather, ToggleTakeover, ToggleAutostart, Quit }`
  - `pub struct PlatformHandle` with:
    - `pub fn set_takeover_enabled(&self, enabled: bool)`
    - `pub fn set_autostart_checked(&self, enabled: bool)`
    - `pub fn set_popup_state(&self, visible: bool, rect: Option<RectPx>)`
    - `pub fn current_clock_anchor(&self) -> Option<(RectPx, RectPx, f64)>` (`clock_rect`, `work_area`, `dpi_scale`)
    - `pub fn shutdown(&self)`
  - `pub fn start_platform(takeover_enabled: bool, autostart_enabled: bool, sender: std::sync::mpsc::Sender<PlatformEvent>, waker: cpui::Waker) -> PlatformHandle`
  - `pub fn compute_popup_position(clock_rect: RectPx, work_area: RectPx, popup_w: i32, popup_h: i32, gap: i32) -> (i32, i32)`
  - `pub fn set_autostart(enabled: bool) -> Result<(), String>` and `pub fn is_autostart_enabled() -> bool`

- [ ] **Step 1: Write failing tests in `src/platform/mod.rs`**

```rust
// Pins Review Focus #3
#[test]
fn popup_position_anchors_above_bottom_taskbar_and_clamps_to_work_area() {
    let work = RectPx { left: 0, top: 0, right: 1920, bottom: 1040 };
    let clock = RectPx { left: 1840, top: 1040, right: 1920, bottom: 1080 };
    let (x, y) = compute_popup_position(clock, work, 384, 500, 12);
    assert_eq!(x, 1920 - 384 - 12);
    assert_eq!(y, 1040 - 500 - 12);
    assert!(x >= work.left && x + 384 <= work.right);
    assert!(y >= work.top && y + 500 <= work.bottom);
}

#[test]
fn popup_position_handles_top_taskbar_and_high_dpi_small_work_area() {
    let work = RectPx { left: 0, top: 60, right: 1280, bottom: 720 };
    let clock = RectPx { left: 1180, top: 0, right: 1280, bottom: 60 };
    let (x, y) = compute_popup_position(clock, work, 560, 700, 12);
    assert_eq!(x, 1280 - 560 - 12);
    assert_eq!(y, 60); // clamped inside work area when popup_h + gap exceeds height
}

// Pins Review Focus #4
#[test]
fn clock_click_tracker_toggles_cleanly_without_close_reopen_flicker() {
    let mut tracker = ClockClickTracker::default();
    let clock = RectPx { left: 1840, top: 1040, right: 1920, bottom: 1080 };
    let popup = RectPx { left: 1500, top: 500, right: 1900, bottom: 1020 };

    // Visible popup + click on clock: swallow down & up, emit single TogglePopup
    assert_eq!(tracker.on_left_down(1860, 1060, true, false, Some(clock), Some(popup)), HookDecision::SwallowOnly);
    assert_eq!(tracker.on_left_up(1860, 1060, true, false, Some(clock), Some(popup)), HookDecision::SwallowAndEmit(HookEmit::ToggleClock));

    // Click inside popup: never swallow, never hide
    assert_eq!(tracker.on_left_down(1600, 700, true, false, Some(clock), Some(popup)), HookDecision::PassThrough);

    // Click outside both popup and clock: pass through & emit HideOutside
    assert_eq!(tracker.on_left_down(200, 200, true, false, Some(clock), Some(popup)), HookDecision::PassAndEmit(HookEmit::HideOutside));

    // Shift + click on clock: pass through to native Windows calendar
    assert_eq!(tracker.on_left_down(1860, 1060, false, true, Some(clock), None), HookDecision::PassThrough);
}
```

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test platform`
Expected: FAIL

- [ ] **Step 3: Implement `src/platform/mod.rs`, `win32_hook.rs`, `win32_tray.rs`, and `autostart.rs`**

- In `mod.rs`: implement `RectPx`, `compute_popup_position`, `ClockClickTracker` (`HookDecision`, `HookEmit`), `PlatformEvent`, `PlatformHandle`, and `start_platform` spawning the Win32 message-loop thread.
- In `win32_hook.rs`: install `SetWindowsHookExW(WH_MOUSE_LL, ...)` and `SetWinEventHook(EVENT_SYSTEM_FOREGROUND, ...)` on the platform thread; resolve taskbar clock rect via `FindWindowW("Shell_TrayWnd")` → `FindWindowExW("TrayNotifyWnd")` → `FindWindowExW("TrayClockWClass")` (plus fallback for Win11 `ClockButton` / secondary taskbars); query work area & monitor DPI (`MonitorFromPoint` + `GetMonitorInfoW` + `GetDpiForMonitor`); cleanly call `UnhookWindowsHookEx` & `UnhookWinEvent` on thread exit.
- In `win32_tray.rs`: create hidden message window + `Shell_NotifyIconW` with a 32×32 ARGB procedural blue calendar icon (`CreateIconIndirect`), handle `WM_LBUTTONUP` (`TogglePopup`) and `WM_RBUTTONUP` (`CreatePopupMenu` / `TrackPopupMenu` with `MF_CHECKED` states for takeover & autostart).
- In `autostart.rs`: read/write/delete `REG_SZ` value `"RustCalendar"` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` pointing to `std::env::current_exe()`.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test platform`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add src/platform/ src/lib.rs
git commit -m "feat: add Win32 taskbar clock hook, tray icon, autostart, and popup geometry"
```

---

### Task 6: CPUI Theme, Vector Weather Canvas, Header & Toolbar Components

**Files:**
- Create: `src/ui/theme.rs`
- Create: `src/ui/header.rs`
- Create: `src/ui/toolbar.rs`
- Create: `src/ui/mod.rs` (initial shell + `Offscreen` test harness)
- Modify: `src/lib.rs` (export `pub mod ui;`)

**Interfaces:**
- Consumes: `crate::weather::{WeatherData, WeatherKind}`, `crate::calendar::format_header_date`
- Produces:
  - `pub mod theme` with palette constants (`BG_CARD`, `TEXT_PRIMARY`, `TEXT_MUTED`, `WEEKEND_RED`, `ACCENT_BLUE`, `FESTIVAL_BLUE`, `SHUJIU_TEAL`, `BADGE_REST_BG`, `BADGE_REST_FG`, `BADGE_WORK_BG`, `BADGE_WORK_FG`, `DIVIDER`, `CARD_WIDTH: f32 = 376.0`, `CARD_HEIGHT: f32 = 492.0`) and `pub fn build_theme() -> cpui::Theme`
  - `pub enum HeaderAction { None, RefreshWeather }`
  - `pub fn render_header(ui: &mut cpui::Ui<'_>, now: chrono::DateTime<chrono::Local>, weather: Option<&WeatherData>) -> HeaderAction`
  - `pub enum ToolbarAction { None, ToggleMonthPicker, GoToday, PrevMonth, NextMonth, ToggleSettings }`
  - `pub fn render_toolbar(ui: &mut cpui::Ui<'_>, view_year: i32, view_month: u32, is_current_month: bool, settings_open: bool, picker_open: bool) -> ToolbarAction`
  - `pub fn render_month_picker(ui: &mut cpui::Ui<'_>, view_year: i32, view_month: u32) -> Option<(i32, u32)>`

- [ ] **Step 1: Write failing `cpui::Offscreen` render tests in `src/ui/header.rs` and `src/ui/toolbar.rs`**

Test that `render_header` renders non-blank pixels across all 7 `WeatherKind` variants and displays `HH:MM:SS` + temperature, and that `render_toolbar` hides `"今天"` when `is_current_month == true` and shows `"今天"` when `is_current_month == false`.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test ui::header ui::toolbar`
Expected: FAIL

- [ ] **Step 3: Implement `src/ui/theme.rs`, `src/ui/header.rs`, `src/ui/toolbar.rs`**

- `theme.rs`: match screenshot visual polish — crisp white card, subtle border & shadow, Microsoft YaHei UI / Segoe UI fallback via `cpui` `FontSet` (`cjk_language`), tabular clock styling.
- `header.rs`: left column has 42px bold `HH:MM:SS` + 13px muted `MM月DD日 周X · 农历`; right column is a clickable weather button with a `Ui::canvas(48, 44)` vector renderer (radial golden sun + 8 rounded rays for `Clear`, sun+cloud for `PartlyCloudy`, layered clouds for `Cloudy`, blue raindrops for `Rain`, snowflakes for `Snow`, lightning bolt for `Thunder`, mist bars for `Fog`) and `X°C` (or `--°C` before first fetch) beneath it.
- `toolbar.rs`: left `YYYY年M月 ▾` button; right spacer + conditional `今天` button + `<` + `>` + `⚙` buttons; inline `render_month_picker` with `< YYYY年 >` and a 4×3 month grid (`1月`..`12月`).

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test ui::header ui::toolbar`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add src/ui/ src/lib.rs
git commit -m "feat: implement cpui theme, clock/weather header, and navigation toolbar"
```

---

### Task 7: CPUI Calendar Grid & Inline Settings Panel

**Files:**
- Create: `src/ui/grid.rs`
- Create: `src/ui/settings.rs`
- Modify: `src/ui/mod.rs`

**Interfaces:**
- Consumes: `crate::calendar::{MonthGrid, DayCell, SubtitleKind}`, `crate::holiday::DayBadge`, `crate::weather::CityResult`, `crate::ui::theme`
- Produces:
  - `pub fn render_calendar_grid(ui: &mut cpui::Ui<'_>, grid: &MonthGrid) -> Option<chrono::NaiveDate>`
  - `pub struct SettingsViewState<'a> { pub covered_years: &'a [i32], pub last_sync_label: &'a str, pub sync_status: &'a str, pub syncing_holidays: bool, pub city_name: &'a str, pub city_query: &'a mut String, pub city_results: &'a [CityResult], pub searching_city: bool, pub weather_status: &'a str, pub takeover_enabled: bool, pub autostart_enabled: bool }`
  - `pub enum SettingsAction { None, Back, SyncHolidays, SearchCity, SelectCity(usize), RefreshWeather, ToggleTakeover(bool), ToggleAutostart(bool) }`
  - `pub fn render_settings(ui: &mut cpui::Ui<'_>, state: SettingsViewState<'_>) -> SettingsAction`

- [ ] **Step 1: Write failing `cpui::Offscreen` tests in `src/ui/grid.rs` and `src/ui/settings.rs`**

Test rendering `MonthGrid` for Dec 2026 (5 rows), Jan 2027 (6 rows with `休`/`班`), and Feb 2027 (4/5 rows with春节/情人节) via `cpui::Offscreen` without panics, and verify clicking/rendering `render_settings` renders cleanly inside `376 × 492`.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test ui::grid ui::settings`
Expected: FAIL

- [ ] **Step 3: Implement `src/ui/grid.rs` and `src/ui/settings.rs`**

- `grid.rs`: `一 二 三 四 五 六 日` header row (`Style::grid_cols(7)`), followed by a 7-column grid with `leading_blanks` empty cells and one custom-painted/clickable cell per day (drawing the solid blue circle `#3385FF` for selected day, light blue ring for unselected today, hover tint, day number in `#1E2530`/`#E5484D`/`#FFFFFF`, top-right `休`/`班` pill badge, and colored subtitle in `FESTIVAL_BLUE`/`SHUJIU_TEAL`/`TEXT_MUTED`/`#FFFFFF`).
- `settings.rs`: clean vertical sections with `← 返回日历` top bar, Holiday Sync card (`已覆盖年份` + `上次同步` + `立即同步` button + status text), Weather City card (current city + search input + `搜索` button + result buttons + `刷新天气`), and System Integration card (`接管系统时钟点击` switch + `开机自动启动` switch + brief hint about disabling 优效日历 clock takeover when enabled).

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test ui::grid ui::settings`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add src/ui/grid.rs src/ui/settings.rs src/ui/mod.rs
git commit -m "feat: implement calendar grid and inline settings view in cpui"
```

---

### Task 8: App Wiring, Background Workers, Entry Point & Visual Verification

**Files:**
- Modify: `src/ui/mod.rs`
- Modify: `src/main.rs`

**Interfaces:**
- Consumes: `config`, `holiday`, `calendar`, `weather`, `platform`, `ui::{theme, header, toolbar, grid, settings}`
- Produces: Complete runnable `rust-calendar.exe` binary via `cpui::run_in_background`

- [ ] **Step 1: Implement `CalendarApp` in `src/ui/mod.rs` and wire `src/main.rs`**

- `CalendarApp` owns `AppConfig`, `HolidayStore`, `Option<WeatherData>`, `view_year`, `view_month`, `selected_date`, `view_mode` (`Calendar` / `MonthPicker` / `Settings`), `PlatformHandle`, `Receiver<PlatformEvent>`, `Receiver<WorkerEvent>`, and `popup_visible`.
- In `App::update(&mut self, app: &mut cpui::AppControl<'_>)`:
  - Lazily starts `start_platform` with `app.waker()` on first update, plus triggers background holiday auto-sync (if `needs_auto_sync`) and weather fetch + 30-minute refresh timer thread.
  - Processes `PlatformEvent`s: `TogglePopup` / `ShowPopup` computes popup physical position via `compute_popup_position`, converts to logical pixels using monitor DPI scale, opens or shows/focuses `Window::named("calendar_popup")` with `Options::new("Rust Calendar").size(CARD_WIDTH + 16, CARD_HEIGHT + 16).position(lx, ly).decorations(false).transparent(true).always_on_top(true).skip_taskbar(true).resizable(false).theme(theme::build_theme())`, updates `platform.set_popup_state(true, Some(phys_rect))`; `HidePopup` hides the window and sets `popup_visible = false`; `Quit` shuts down platform hook/tray and calls `app.quit()`.
  - Processes `WorkerEvent`s (`HolidaySynced`, `WeatherUpdated`, `CitiesFound`), updates caches and `config.json`.
- In `App::ui(&mut self, ui: &mut cpui::Ui<'_>)`:
  - Schedules `ui.request_repaint_after(Duration::from_millis(250))` while visible so `HH:MM:SS` ticks accurately every second (zero repaint when hidden).
  - Handles `ui.key_pressed(Key::Escape)` to hide popup.
  - Renders outer transparent margin (`8px`) + white rounded (`16px`) card with soft shadow, Header, Divider, Toolbar, and active view (`Grid` / `MonthPicker` / `Settings`).
- In `src/main.rs`:
  - Add `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`.
  - Enforce single instance via Windows `CreateMutexW(None, false, "Local\\RustCalendarSingleInstance")` (if `ERROR_ALREADY_EXISTS`, exit cleanly).
  - Support optional `--show` CLI flag (shows popup immediately on startup for quick manual testing; default opens popup once on launch or stays in tray when `--background` / autostart is passed).
  - Call `cpui::run_in_background(base_options, CalendarApp::new(show_on_start))`.

- [ ] **Step 2: Write an offscreen visual snapshot test in `src/ui/mod.rs`**

Add a test `render_full_card_offscreen_snapshots` that renders the complete calendar card (Header + Divider + Toolbar + Grid) for `2026-12-28`, `2027-01-28`, and `2027-02-28` into `cpui::Offscreen`, verifies non-empty layout & pixel output, and optionally exports PNGs when an env var is set for visual inspection.

- [ ] **Step 3: Run full test suite & release build**

Run: `cargo test && cargo build --release`
Expected: All tests PASS, release binary compiles with zero errors and builds `target/release/rust-calendar.exe`.

- [ ] **Step 4: Visually inspect rendered snapshots against the 3 reference screenshots**

Run the snapshot export test to render PNGs of our UI to the scratch directory and inspect them with `read_file` to verify alignment, typography, colors, `休`/`班` badges, weather icon, and overall fidelity to the reference screenshots. Fix any visual rough edges before committing.

- [ ] **Step 5: Commit**

```bash
git add src/ui/mod.rs src/main.rs
git commit -m "feat: wire CalendarApp, background sync workers, and Windows entry point"
```
