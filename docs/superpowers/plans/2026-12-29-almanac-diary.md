# Almanac & Diary Side Popup Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add an offline Chinese almanac + simple diary side popup triggered by clicking a date in the calendar, with red-dot indicators on dates that have diary entries.

**Architecture:** Add `src/calendar/almanac.rs` (powered by `tyme4rs`) and `HolidayStore::next_upcoming_holiday` for offline almanac & countdown data, `src/diary/mod.rs` for atomic JSON persistence of daily notes, `src/ui/day_detail_popup.rs` for the dual-shadow floating side card, and integrate mutually exclusive side-popup management + auto-save into `CalendarApp` and `grid.rs`.

**Tech Stack:** Rust 2024, `cpui 0.4.3`, `tyme4rs 1.5.3`, `chrono 0.4`, `serde_json 1`

**Spec:** `docs/superpowers/specs/2026-12-29-almanac-diary-design.md`

## Global Constraints

- Do **NOT** auto-commit, auto-push, or publish a release until explicitly instructed by the user.
- Every clickable interactive control must wrap its response with `theme::pointer(ui, resp)` so hover shows `CursorIcon::Pointer`.
- `cargo test` and `cargo clippy --all-targets -- -D warnings` must pass with 0 warnings/errors.

## Review Focus

1. **Exact almanac parity on 2026-12-28**: Verify `丙午年（马年）十一月二十` / `庚子月 丙子日` / `冲马（庚午）煞南` / `造畜稠、教牛马` / `财神正西 · 福神西北 · 喜神西南` / `距离 2027年元旦 还有4天`.
2. **Diary flush on date switch & popup hide**: Switching dates, pressing `Esc`, or hiding the popup must never lose edits or cross-contaminate one date's draft into another date.
3. **Whitespace-only diary cleanup**: Typing spaces/newlines or clicking "清空" must remove the entry so the red dot disappears cleanly.
4. **Click-outside protection & side-popup mutual exclusion**: Opening the day-detail popup closes the weather popup (and vice versa), clicking inside the day-detail popup or typing in its multiline text box never triggers `HideOutside`, and Escape closes the side popup without dropping unsaved diary text.
5. **Visual layout without clipping**: Long `忌` lists + countdown + 4-row multiline diary must fit cleanly inside the scrollable side popup without overlapping or clipping.

---

### Task 1: Offline Almanac engine (`src/calendar/almanac.rs`) + next holiday countdown (`src/holiday/mod.rs`)

- [ ] **Step 1 (RED):** Add tests verifying `almanac_for_date(2026-12-28)` matches reference screenshot fields and `HolidayStore::next_upcoming_holiday(2026-12-28)` returns `Some(("2027年元旦", 4))`.
- [ ] **Step 2 (GREEN):** Implement `src/calendar/almanac.rs` and `HolidayStore::next_upcoming_holiday` and confirm tests pass.

### Task 2: Diary persistence store (`src/diary/mod.rs`) + red dot marker (`src/ui/grid.rs`)

- [ ] **Step 1 (RED):** Add unit tests for `DiaryStore` (missing file, corrupt fallback, set/trim/delete, atomic save/reload roundtrip) and grid offscreen render with diary dots.
- [ ] **Step 2 (GREEN):** Implement `src/diary/mod.rs`, expose in `src/lib.rs`, and render red-dot indicator in `src/ui/grid.rs`.

### Task 3: Day Detail side popup UI (`src/ui/day_detail_popup.rs`)

- [ ] **Step 1 (RED):** Add offscreen rendering test in `src/ui/day_detail_popup.rs` with full almanac + countdown + diary draft.
- [ ] **Step 2 (GREEN):** Implement `render_day_detail_popup` in `src/ui/day_detail_popup.rs` and constants in `src/ui/theme.rs`.

### Task 4: Wire Day Detail popup, mutual exclusion, and auto-save into `CalendarApp` (`src/ui/mod.rs`, `src/platform/mod.rs`)

- [ ] **Step 1 (RED):** Add state tests in `src/ui/mod.rs` verifying date click toggles/switches day detail, flushes draft across date changes without cross-contamination, and excludes weather popup.
- [ ] **Step 2 (GREEN):** Wire window lifecycle, positioning (`compute_weather_popup_position` reused as side-popup anchor), debounced + immediate flush auto-save, Escape handling, and snapshot export (`day_detail_popup.bmp`, `calendar_with_diary_dot.bmp`).
- [ ] **Step 3:** Run full `cargo test`, `cargo clippy --all-targets -- -D warnings`, visually inspect snapshots, run fresh code review subagent, fix any Critical/Important findings with TDD, and build local `cargo build --release`.
