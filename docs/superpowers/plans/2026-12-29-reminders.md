# Scheduled Reminders Feature Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add per-day scheduled reminders below the diary editor, an independent always-on-top reminder alert popup with Dismiss and quick/custom Snooze actions, and a 5-corner/center position setting in Settings.

**Architecture:** Add `ReminderPopupPosition` in `config.rs`, 5-anchor work-area positioning + sound helper in `platform/`, `src/reminder/mod.rs` for atomic JSON persistence and strict future-time validation, `src/ui/reminder_popup.rs` for the alert card, and integrate into `day_detail_popup.rs`, `settings.rs`, and `CalendarApp` with a 1-second background ticker.

**Tech Stack:** Rust 2024, `cpui 0.4.3`, `chrono 0.4`, `serde_json 1`, `windows-sys 0.59`

**Spec:** `docs/superpowers/specs/2026-12-29-reminders-design.md`

## Global Constraints

- Do **NOT** auto-commit, auto-push, or publish a release until explicitly instructed by the user.
- Every clickable interactive control must wrap its response with `theme::pointer(ui, resp)`.
- `cargo test` and `cargo clippy --all-targets -- -D warnings` must pass with 0 warnings/errors.

## Review Focus

1. **Strict past-date & past-time rejection**: Past dates (`date < today`) reject additions and hide the add form; today rejects any `HH:MM <= now` (even the current minute if already elapsed!).
2. **Snooze persistence & custom duration validation**: Snoozed reminders persist `snoozed_until_unix` to disk so restarting the app honors the snooze; invalid/zero/overflow custom durations are rejected cleanly with inline feedback.
3. **Alert window independence**: Clicking outside the calendar (or dismissing the calendar) must NEVER auto-hide an active reminder alert; dismissing or snoozing an alert must NOT unintentionally close the main calendar or steal focus away to an external app.
4. **No duplicate sound spam & clean queue transitions**: A due reminder plays its notification sound once per trigger cycle (not every 1s tick), and dismissing/snoozing immediately advances to the next due reminder or hides the window.
5. **Settings live position preview**: Clicking any of the 5 position buttons updates config immediately and moves an open preview/alert window to the new anchor cleanly within the work area.

---

### Task 1: `ReminderPopupPosition` config (`src/config.rs`) & 5-position geometry (`src/platform/mod.rs`)
- [ ] RED/GREEN tests for default `BottomRight`, legacy JSON compatibility, roundtrip serialization, and all 5 anchor positions clamped inside work area.

### Task 2: Reminder store & validation (`src/reminder/mod.rs`)
- [ ] RED/GREEN tests for past-date rejection, past-time-today rejection, multiple reminders per day sorted by time, atomic persistence, due detection, dismiss, and quick/custom snooze.

### Task 3: Reminders section inside Day Detail popup (`src/ui/day_detail_popup.rs`)
- [ ] RED/GREEN offscreen render tests for past date (read-only notice) and today/future date (add form + multiple reminders list).

### Task 4: Reminder Alert popup (`src/ui/reminder_popup.rs`) & Settings 5-position UI (`src/ui/settings.rs`)
- [ ] RED/GREEN offscreen render tests for reminder alert (queue indicator, quick snooze presets, custom snooze input) and Settings position selector.

### Task 5: Wire background ticker, alert window lifecycle, live preview, snapshots, review, and Release build (`src/ui/mod.rs`)
- [ ] RED/GREEN state tests for adding/deleting/snoozing/dismissing reminders, preview mode, and queue progression; visual snapshot check; fresh code review + TDD fix pass; `cargo build --release`.
