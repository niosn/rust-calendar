pub mod day_detail_popup;
pub mod grid;
pub mod header;
pub mod reminder_popup;
pub mod settings;
pub mod theme;
pub mod toolbar;
pub mod weather_popup;

use crate::calendar::almanac::almanac_for_date;
use crate::calendar::{build_month_grid, shift_month};
use crate::config::{
    AppConfig, ReminderPopupPosition, app_data_dir, clamp_calendar_scale, load_config, save_config,
};
use crate::diary::DiaryStore;
use crate::holiday::HolidayStore;
use crate::holiday::sync::{SyncReport, sync_years};
use crate::platform::autostart::{is_autostart_enabled, set_autostart};
use crate::platform::{
    PlatformEvent, PlatformHandle, PlatformInitOptions, RectPx, compute_popup_position,
    compute_reminder_popup_position, compute_weather_popup_position, play_reminder_sound,
    start_platform,
};
use crate::reminder::{ReminderItem, ReminderStore, can_add_for_date, default_time_for_date};
use crate::ui::day_detail_popup::{DayDetailAction, DayDetailViewState, render_day_detail_popup};
use crate::ui::header::{HeaderAction, render_header};
use crate::ui::reminder_popup::{
    CustomSnoozeUnit, ReminderPopupAction, ReminderPopupViewState, render_reminder_popup,
};
use crate::ui::settings::{SettingsAction, SettingsTab, SettingsViewState, render_settings_window};
use crate::ui::toolbar::{ToolbarAction, render_month_picker, render_toolbar};
use crate::ui::weather_popup::{
    WEATHER_SPIN_TURN_MS, WeatherPopupAction, refresh_spin_angle, render_weather_popup,
};
use crate::updater::apply::{launch_replace_and_relaunch, open_releases_page};
use crate::updater::client::{download_release_exe, fetch_latest_release};
use crate::updater::{
    CURRENT_VERSION, RELEASES_PAGE_URL, ReleaseInfo, is_newer_version, needs_auto_check,
};
use crate::weather::client::{fetch_weather, search_cities};
use crate::weather::{CityResult, WeatherData, load_weather_cache, save_weather_cache};
use chrono::{DateTime, Datelike, Local, NaiveDate, TimeZone, Utc};
use cpui::{App, AppControl, Bitmap, IconName, Key, Options, Style, Ui, Waker, Window};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

const POPUP_WINDOW_NAME: &str = "rust_calendar_popup";
const POPUP_WINDOW_TITLE: &str = "Rust 日历";
const SETTINGS_WINDOW_NAME: &str = "rust_calendar_settings";
const SETTINGS_WINDOW_TITLE: &str = "Rust 日历 - 软件设置";
const WEATHER_WINDOW_NAME: &str = "rust_calendar_weather";
const WEATHER_WINDOW_TITLE: &str = "Rust 日历 - 7日天气";
const DAY_DETAIL_WINDOW_NAME: &str = "rust_calendar_day_detail";
const DAY_DETAIL_WINDOW_TITLE: &str = "Rust 日历 - 黄历与日记";
const REMINDER_WINDOW_NAME: &str = "rust_calendar_reminder";
const REMINDER_WINDOW_TITLE: &str = "Rust 日历 - 日程提醒";
const WEATHER_REFRESH_SECS: u64 = 30 * 60;
const DIARY_SAVE_DEBOUNCE_MS: u64 = 400;

const APP_ICON_PNG: &[u8] = include_bytes!("../../assets/app_icon.png");

pub fn app_icon_bitmap() -> Option<Bitmap> {
    Bitmap::from_png(APP_ICON_PNG).ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CalendarBodyMode {
    Calendar,
    MonthPicker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowShowPlan {
    OpenNew,
    ShowAndMoveInPlace,
}

fn plan_window_show(window_exists: bool) -> WindowShowPlan {
    if window_exists {
        WindowShowPlan::ShowAndMoveInPlace
    } else {
        WindowShowPlan::OpenNew
    }
}

struct CalendarGeometry {
    win_w: f32,
    win_h: f32,
    logical_pos: Option<(f32, f32)>,
    phys_pos: Option<(i32, i32)>,
    fallback_phys_rect: Option<RectPx>,
}

struct SidePopupGeometry {
    logical_pos: Option<(f32, f32)>,
    phys_pos: Option<(i32, i32)>,
}

enum WorkerEvent {
    HolidaySynced(Result<SyncReport, String>),
    WeatherUpdated {
        req_id: u64,
        result: Result<WeatherData, String>,
    },
    CitiesFound(Result<Vec<CityResult>, String>),
    UpdateChecked {
        manual: bool,
        result: Result<ReleaseInfo, String>,
    },
    UpdateDownloadProgress {
        downloaded: u64,
        total: Option<u64>,
    },
    UpdateDownloaded(Result<PathBuf, String>),
}

pub struct CalendarApp {
    data_dir: PathBuf,
    config: AppConfig,
    holidays: HolidayStore,
    diaries: DiaryStore,
    reminders: ReminderStore,
    weather: Option<WeatherData>,
    app_icon: Option<Bitmap>,
    view_year: i32,
    view_month: u32,
    selected_date: NaiveDate,
    last_known_today: NaiveDate,
    picker_year: i32,
    body_mode: CalendarBodyMode,
    settings_tab: SettingsTab,

    // Diary editor state
    diary_draft_date: NaiveDate,
    diary_draft: String,
    diary_dirty: bool,
    diary_last_edit: Option<Instant>,
    diary_saved_hint: String,

    // Reminder editor & alert popup state
    reminder_hour_input: String,
    reminder_minute_input: String,
    reminder_content_draft: String,
    reminder_error: String,
    reminder_popup_visible: bool,
    reminder_preview_mode: bool,
    active_due_reminders: Vec<ReminderItem>,
    last_alerted_key: Option<(u64, i64)>,
    custom_snooze_value: String,
    custom_snooze_unit: CustomSnoozeUnit,
    custom_snooze_error: String,

    // Async UI status
    syncing_holidays: bool,
    sync_status: String,
    weather_status: String,
    system_status: String,
    weather_req_id: u64,
    weather_refreshing: bool,
    weather_spin_started: Option<Instant>,
    weather_spin_target_turns: u32,
    city_query: String,
    city_results: Vec<CityResult>,
    searching_city: bool,
    checking_update: bool,
    downloading_update: bool,
    update_progress: Option<(u64, Option<u64>)>,
    available_update: Option<ReleaseInfo>,
    update_status: String,
    update_error: bool,

    // Platform & worker channels
    platform: Option<PlatformHandle>,
    platform_rx: Option<Receiver<PlatformEvent>>,
    worker_tx: Sender<WorkerEvent>,
    worker_rx: Receiver<WorkerEvent>,
    waker: Option<Waker>,
    show_on_start: bool,
    initialized: bool,
    popup_visible: bool,
    weather_popup_visible: bool,
    day_detail_visible: bool,
    pending_hide: bool,
    pending_open_settings: bool,
    pending_toggle_weather: bool,
    pending_hide_weather: bool,
    pending_open_day_detail: bool,
    pending_hide_day_detail: bool,
    pending_show_reminder_preview: bool,
    pending_reposition_reminder: bool,
    pending_hide_reminder: bool,
    pending_resize_calendar: bool,
    pending_resize_weather: bool,
    pending_resize_day_detail: bool,
    pending_show_calendar_preview: bool,
    pending_quit: bool,
    pending_phys_pos: Option<(i32, i32)>,
    pending_weather_phys_pos: Option<(i32, i32)>,
    pending_day_detail_phys_pos: Option<(i32, i32)>,
    pending_reminder_phys_pos: Option<(i32, i32)>,
}

impl CalendarApp {
    pub fn new(show_on_start: bool) -> Self {
        let data_dir = app_data_dir();
        let config_path = data_dir.join("config.json");
        let holiday_path = data_dir.join("holidays.json");
        let diary_path = data_dir.join("diaries.json");
        let reminder_path = data_dir.join("reminders.json");
        let weather_path = data_dir.join("weather.json");

        let mut config = load_config(&config_path);
        config.autostart_enabled = is_autostart_enabled();

        let holidays = HolidayStore::load_or_default(&holiday_path);
        let diaries = DiaryStore::load_or_default(&diary_path);
        let reminders = ReminderStore::load_or_default(&reminder_path);
        let weather = load_weather_cache(&weather_path).filter(|w| w.city_name == config.city_name);
        let now = Local::now();
        let today = now.date_naive();
        let (def_h, def_m) = default_time_for_date(today, now);
        let initial_draft = diaries.get(today).to_string();
        let initial_saved_hint = if initial_draft.is_empty() {
            String::new()
        } else {
            "已保存".to_string()
        };
        let (worker_tx, worker_rx) = channel();

        Self {
            data_dir,
            config,
            holidays,
            diaries,
            reminders,
            weather,
            app_icon: app_icon_bitmap(),
            view_year: today.year(),
            view_month: today.month(),
            selected_date: today,
            last_known_today: today,
            picker_year: today.year(),
            body_mode: CalendarBodyMode::Calendar,
            settings_tab: SettingsTab::General,
            diary_draft_date: today,
            diary_draft: initial_draft,
            diary_dirty: false,
            diary_last_edit: None,
            diary_saved_hint: initial_saved_hint,
            reminder_hour_input: format!("{def_h:02}"),
            reminder_minute_input: format!("{def_m:02}"),
            reminder_content_draft: String::new(),
            reminder_error: String::new(),
            reminder_popup_visible: false,
            reminder_preview_mode: false,
            active_due_reminders: Vec::new(),
            last_alerted_key: None,
            custom_snooze_value: "15".to_string(),
            custom_snooze_unit: CustomSnoozeUnit::Minutes,
            custom_snooze_error: String::new(),
            syncing_holidays: false,
            sync_status: String::new(),
            weather_status: String::new(),
            system_status: String::new(),
            weather_req_id: 0,
            weather_refreshing: false,
            weather_spin_started: None,
            weather_spin_target_turns: 1,
            city_query: String::new(),
            city_results: Vec::new(),
            searching_city: false,
            checking_update: false,
            downloading_update: false,
            update_progress: None,
            available_update: None,
            update_status: String::new(),
            update_error: false,
            platform: None,
            platform_rx: None,
            worker_tx,
            worker_rx,
            waker: None,
            show_on_start,
            initialized: false,
            popup_visible: false,
            weather_popup_visible: false,
            day_detail_visible: false,
            pending_hide: false,
            pending_open_settings: false,
            pending_toggle_weather: false,
            pending_hide_weather: false,
            pending_open_day_detail: false,
            pending_hide_day_detail: false,
            pending_show_reminder_preview: false,
            pending_reposition_reminder: false,
            pending_hide_reminder: false,
            pending_resize_calendar: false,
            pending_resize_weather: false,
            pending_resize_day_detail: false,
            pending_show_calendar_preview: false,
            pending_quit: false,
            pending_phys_pos: None,
            pending_weather_phys_pos: None,
            pending_day_detail_phys_pos: None,
            pending_reminder_phys_pos: None,
        }
    }

    fn popup_window() -> Window {
        Window::named(POPUP_WINDOW_NAME)
    }

    fn settings_window() -> Window {
        Window::named(SETTINGS_WINDOW_NAME)
    }

    fn weather_window() -> Window {
        Window::named(WEATHER_WINDOW_NAME)
    }

    fn day_detail_window() -> Window {
        Window::named(DAY_DETAIL_WINDOW_NAME)
    }

    fn reminder_window() -> Window {
        Window::named(REMINDER_WINDOW_NAME)
    }

    pub fn total_window_size() -> (f32, f32) {
        Self::total_window_size_for_scale(1.0)
    }

    pub fn total_window_size_for_scale(scale: f32) -> (f32, f32) {
        let s = clamp_calendar_scale(scale);
        (
            theme::CARD_WIDTH * s + theme::WINDOW_MARGIN * 2.0,
            theme::CARD_HEIGHT * s + theme::WINDOW_MARGIN * 2.0,
        )
    }

    fn weather_window_size_for_scale(scale: f32) -> (f32, f32) {
        let s = clamp_calendar_scale(scale);
        (
            theme::WEATHER_POPUP_WIDTH * s + theme::WINDOW_MARGIN * 2.0,
            theme::WEATHER_POPUP_HEIGHT * s + theme::WINDOW_MARGIN * 2.0,
        )
    }

    fn day_detail_window_size_for_scale(scale: f32) -> (f32, f32) {
        let s = clamp_calendar_scale(scale);
        (
            theme::DAY_DETAIL_WIDTH * s + theme::WINDOW_MARGIN * 2.0,
            theme::DAY_DETAIL_HEIGHT * s + theme::WINDOW_MARGIN * 2.0,
        )
    }

    fn reminder_window_size() -> (f32, f32) {
        (
            theme::REMINDER_POPUP_WIDTH + theme::WINDOW_MARGIN * 2.0,
            theme::REMINDER_POPUP_HEIGHT + theme::WINDOW_MARGIN * 2.0,
        )
    }

    fn persist_reminders(&self) -> std::io::Result<()> {
        self.reminders.save(&self.data_dir.join("reminders.json"))
    }

    fn reset_reminder_inputs_for_date(&mut self, date: NaiveDate, now: DateTime<Local>) {
        let (h, m) = default_time_for_date(date, now);
        self.reminder_hour_input = format!("{h:02}");
        self.reminder_minute_input = format!("{m:02}");
        self.reminder_error.clear();
    }

    fn step_reminder_hour(&mut self, delta: i32) {
        let cur = self.reminder_hour_input.trim().parse::<i32>().unwrap_or(9);
        let next = (cur + delta).rem_euclid(24);
        self.reminder_hour_input = format!("{next:02}");
        self.reminder_error.clear();
    }

    fn step_reminder_minute(&mut self, delta: i32) {
        let cur = self
            .reminder_minute_input
            .trim()
            .parse::<i32>()
            .unwrap_or(0);
        let next = (cur + delta).rem_euclid(60);
        self.reminder_minute_input = format!("{next:02}");
        self.reminder_error.clear();
    }

    fn add_reminder_from_inputs(&mut self, now: DateTime<Local>) -> Result<u64, String> {
        let hour = self
            .reminder_hour_input
            .trim()
            .parse::<u32>()
            .map_err(|_| "请输入有效的小时（00 - 23）".to_string())?;
        let minute = self
            .reminder_minute_input
            .trim()
            .parse::<u32>()
            .map_err(|_| "请输入有效的分钟（00 - 59）".to_string())?;
        let id = self.reminders.add(
            self.selected_date,
            hour,
            minute,
            &self.reminder_content_draft,
            now,
        )?;
        if let Err(err) = self.persist_reminders() {
            self.reminders.remove(id);
            return Err(format!("保存提醒失败：{err}"));
        }
        self.reminder_content_draft.clear();
        self.reminder_error.clear();
        self.reset_reminder_inputs_for_date(self.selected_date, now);
        Ok(id)
    }

    fn delete_reminder(&mut self, id: u64) {
        if self.reminders.remove(id) {
            let _ = self.persist_reminders();
            self.active_due_reminders.retain(|i| i.id != id);
            if !self.reminder_preview_mode
                && self.reminder_popup_visible
                && self.active_due_reminders.is_empty()
            {
                self.pending_hide_reminder = true;
                if let Some(waker) = &self.waker {
                    waker.wake();
                }
            }
        }
    }

    fn poll_due_reminders(&mut self, now_unix: i64) -> bool {
        let due = self.reminders.due_reminders(now_unix);
        if due.is_empty() {
            if !self.reminder_preview_mode && self.reminder_popup_visible {
                self.active_due_reminders.clear();
                self.pending_hide_reminder = true;
            }
            return false;
        }
        let first_key = (
            due[0].id,
            due[0].effective_trigger_unix().unwrap_or(now_unix),
        );
        self.reminder_preview_mode = false;
        self.active_due_reminders = due;
        let newly_triggered =
            !self.reminder_popup_visible || self.last_alerted_key != Some(first_key);
        if newly_triggered {
            self.last_alerted_key = Some(first_key);
        }
        newly_triggered
    }

    fn dismiss_active_reminder(&mut self, now_unix: i64) {
        if self.reminder_preview_mode {
            self.reminder_preview_mode = false;
            self.custom_snooze_error.clear();
            self.pending_hide_reminder = true;
            if let Some(waker) = &self.waker {
                waker.wake();
            }
            return;
        }
        if let Some(first) = self.active_due_reminders.first().cloned() {
            self.reminders.dismiss(first.id);
            let _ = self.persist_reminders();
            self.custom_snooze_error.clear();
            self.active_due_reminders = self.reminders.due_reminders(now_unix);
            if let Some(next) = self.active_due_reminders.first() {
                self.last_alerted_key =
                    Some((next.id, next.effective_trigger_unix().unwrap_or(now_unix)));
            } else {
                self.last_alerted_key = None;
                self.pending_hide_reminder = true;
                if let Some(waker) = &self.waker {
                    waker.wake();
                }
            }
        }
    }

    fn snooze_active_reminder(&mut self, duration_secs: i64, now_unix: i64) -> Result<(), String> {
        if self.reminder_preview_mode {
            self.reminder_preview_mode = false;
            self.custom_snooze_error.clear();
            self.pending_hide_reminder = true;
            if let Some(waker) = &self.waker {
                waker.wake();
            }
            return Ok(());
        }
        let Some(first) = self.active_due_reminders.first().cloned() else {
            return Ok(());
        };
        self.reminders.snooze(first.id, duration_secs, now_unix)?;
        let _ = self.persist_reminders();
        self.custom_snooze_error.clear();
        self.active_due_reminders = self.reminders.due_reminders(now_unix);
        if let Some(next) = self.active_due_reminders.first() {
            self.last_alerted_key =
                Some((next.id, next.effective_trigger_unix().unwrap_or(now_unix)));
        } else {
            self.last_alerted_key = None;
            self.pending_hide_reminder = true;
            if let Some(waker) = &self.waker {
                waker.wake();
            }
        }
        Ok(())
    }

    fn apply_custom_snooze(&mut self, now_unix: i64) {
        let parsed = self.custom_snooze_value.trim().parse::<i64>();
        let Ok(amount) = parsed else {
            self.custom_snooze_error = "请输入正整数时长".to_string();
            return;
        };
        if amount <= 0 {
            self.custom_snooze_error = "推迟时长必须大于 0".to_string();
            return;
        }
        let Some(secs) = amount.checked_mul(self.custom_snooze_unit.multiplier_secs()) else {
            self.custom_snooze_error = "推迟时长超出范围".to_string();
            return;
        };
        if let Err(err) = self.snooze_active_reminder(secs, now_unix) {
            self.custom_snooze_error = err;
        }
    }

    fn set_reminder_popup_position(&mut self, pos: ReminderPopupPosition) {
        self.config.reminder_popup_position = pos;
        self.persist_config();
        if self.reminder_popup_visible {
            self.pending_reposition_reminder = true;
            if let Some(waker) = &self.waker {
                waker.wake();
            }
        }
    }

    fn persist_config(&self) {
        let _ = save_config(&self.data_dir.join("config.json"), &self.config);
    }

    fn flush_diary_to_disk(&mut self) {
        let changed = self.diaries.set(self.diary_draft_date, &self.diary_draft);
        if changed || self.diary_dirty {
            match self.diaries.save(&self.data_dir.join("diaries.json")) {
                Ok(()) => {
                    self.diary_dirty = false;
                    self.diary_last_edit = None;
                    self.diary_saved_hint = if self.diary_draft.trim().is_empty() {
                        String::new()
                    } else {
                        "已保存".to_string()
                    };
                }
                Err(_) => {
                    self.diary_dirty = true;
                    self.diary_last_edit = None;
                    self.diary_saved_hint = "保存失败".to_string();
                }
            }
        }
    }

    fn load_diary_for_date(&mut self, date: NaiveDate) {
        if self.diary_draft_date != date {
            self.flush_diary_to_disk();
            self.diary_draft_date = date;
            self.diary_draft = self.diaries.get(date).to_string();
            self.diary_dirty = false;
            self.diary_last_edit = None;
            self.diary_saved_hint = if self.diary_draft.is_empty() {
                String::new()
            } else {
                "已保存".to_string()
            };
            self.reset_reminder_inputs_for_date(date, Local::now());
        }
    }

    fn on_diary_draft_changed(&mut self) {
        self.diaries.set(self.diary_draft_date, &self.diary_draft);
        self.diary_dirty = true;
        self.diary_last_edit = Some(Instant::now());
        self.diary_saved_hint = "保存中...".to_string();
    }

    fn on_calendar_date_clicked(&mut self, clicked: NaiveDate) {
        if self.day_detail_visible && clicked == self.selected_date {
            self.pending_hide_day_detail = true;
            self.pending_open_day_detail = false;
        } else {
            self.selected_date = clicked;
            self.view_year = clicked.year();
            self.view_month = clicked.month();
            self.load_diary_for_date(clicked);
            self.pending_open_day_detail = true;
            self.pending_hide_day_detail = false;
        }
        if let Some(waker) = &self.waker {
            waker.wake();
        }
    }

    fn spawn_holiday_sync(&mut self) {
        if self.syncing_holidays {
            return;
        }
        let Some(waker) = self.waker.clone() else {
            return;
        };
        self.syncing_holidays = true;
        self.sync_status = "正在同步国务院放假安排...".to_string();
        let tx = self.worker_tx.clone();
        let year = Local::now().year();
        let years = vec![year, year + 1];

        std::thread::spawn(move || {
            let result = sync_years(&years);
            let _ = tx.send(WorkerEvent::HolidaySynced(result));
            waker.wake();
        });
    }

    fn spawn_weather_fetch(&mut self) {
        let Some(waker) = self.waker.clone() else {
            return;
        };
        self.weather_req_id = self.weather_req_id.wrapping_add(1);
        let req_id = self.weather_req_id;
        self.weather_refreshing = true;
        let tx = self.worker_tx.clone();
        let lat = self.config.latitude;
        let lon = self.config.longitude;
        let city = self.config.city_name.clone();
        self.weather_status = "正在刷新天气...".to_string();

        std::thread::spawn(move || {
            let result = fetch_weather(lat, lon, &city);
            let _ = tx.send(WorkerEvent::WeatherUpdated { req_id, result });
            waker.wake();
        });
    }

    fn apply_weather_result(&mut self, req_id: u64, result: Result<WeatherData, String>) {
        if req_id != self.weather_req_id {
            return;
        }
        self.weather_refreshing = false;
        if let Some(started) = self.weather_spin_started {
            let elapsed_ms = started.elapsed().as_millis() as u64;
            let finish_turns = ((elapsed_ms / WEATHER_SPIN_TURN_MS) as u32)
                .saturating_add(1)
                .max(1);
            self.weather_spin_target_turns = self.weather_spin_target_turns.max(finish_turns);
        }
        match result {
            Ok(data) => {
                let _ = save_weather_cache(&self.data_dir.join("weather.json"), &data);
                self.weather_status = format!(
                    "{} · {} {}°C",
                    data.city_name, data.condition_zh, data.temp_c
                );
                self.weather = Some(data);
            }
            Err(err) => {
                self.weather_status = format!("天气刷新失败：{err}");
            }
        }
    }

    fn trigger_weather_refresh_with_spin(&mut self) {
        if let Some(started) = self.weather_spin_started {
            let cur_turn = (started.elapsed().as_millis() as u64 / WEATHER_SPIN_TURN_MS) as u32;
            self.weather_spin_target_turns = cur_turn.saturating_add(2);
        } else {
            self.weather_spin_started = Some(Instant::now());
            self.weather_spin_target_turns = 1;
        }
        self.spawn_weather_fetch();
    }

    fn spawn_city_search(&mut self) {
        let query = self.city_query.trim().to_string();
        if query.is_empty() || self.searching_city {
            return;
        }
        let Some(waker) = self.waker.clone() else {
            return;
        };
        self.searching_city = true;
        self.weather_status = "正在搜索城市...".to_string();
        let tx = self.worker_tx.clone();

        std::thread::spawn(move || {
            let result = search_cities(&query);
            let _ = tx.send(WorkerEvent::CitiesFound(result));
            waker.wake();
        });
    }

    fn spawn_update_check(&mut self, manual: bool) {
        if self.checking_update || self.downloading_update {
            return;
        }
        let Some(waker) = self.waker.clone() else {
            return;
        };
        self.checking_update = true;
        self.update_error = false;
        if manual {
            self.update_status = "正在检查最新版本...".to_string();
        }
        let tx = self.worker_tx.clone();

        std::thread::spawn(move || {
            let result = fetch_latest_release();
            let _ = tx.send(WorkerEvent::UpdateChecked { manual, result });
            waker.wake();
        });
    }

    fn apply_update_check_result(&mut self, manual: bool, result: Result<ReleaseInfo, String>) {
        self.checking_update = false;
        if self.downloading_update {
            return;
        }
        match result {
            Ok(info) => {
                self.config.last_update_check_unix = Some(Utc::now().timestamp());
                self.persist_config();
                self.update_error = false;
                if is_newer_version(CURRENT_VERSION, &info.version) {
                    self.update_status = format!("发现新版本 v{}，可一键下载更新", info.version);
                    self.available_update = Some(info);
                } else {
                    self.available_update = None;
                    if manual {
                        self.update_status = format!("当前已是最新版本（v{CURRENT_VERSION}）");
                    } else {
                        self.update_status.clear();
                    }
                }
            }
            Err(err) => {
                if manual {
                    self.update_error = true;
                    self.update_status = err;
                }
            }
        }
    }

    fn spawn_update_download(&mut self) {
        if self.downloading_update || self.checking_update {
            return;
        }
        let Some(info) = self.available_update.clone() else {
            return;
        };
        let Some(waker) = self.waker.clone() else {
            return;
        };
        self.downloading_update = true;
        self.update_error = false;
        self.update_progress = Some((0, info.exe_size_bytes));
        self.update_status = format!("正在下载新版本 v{} 并校验 SHA-256...", info.version);
        let staging_dir = self.data_dir.join("updates");
        let tx = self.worker_tx.clone();

        std::thread::spawn(move || {
            let progress_tx = tx.clone();
            let progress_waker = waker.clone();
            let result = download_release_exe(&info, &staging_dir, move |downloaded, total| {
                let _ = progress_tx.send(WorkerEvent::UpdateDownloadProgress { downloaded, total });
                progress_waker.wake();
            });
            let _ = tx.send(WorkerEvent::UpdateDownloaded(result));
            waker.wake();
        });
    }

    fn set_auto_check_updates(&mut self, enabled: bool) {
        self.config.auto_check_updates = enabled;
        self.persist_config();
    }

    fn open_settings_window(&mut self, app: &mut AppControl<'_>) {
        let win = Self::settings_window();
        if app.windows().contains(&win) {
            app.show_window(win);
            app.focus_window(win);
            return;
        }
        let mut opts = Options::new(SETTINGS_WINDOW_TITLE)
            .size(theme::SETTINGS_WIDTH, theme::SETTINGS_HEIGHT)
            .centered()
            .resizable(false)
            .decorations(true)
            .focused(true)
            .visible(true)
            .theme(theme::build_settings_theme());
        if let Some(icon) = self.app_icon.clone() {
            opts = opts.icon(icon);
        }
        app.open_window(win, opts);
        app.focus_window(win);
    }

    fn compute_calendar_target_geometry(&self, anchor: Option<RectPx>) -> CalendarGeometry {
        let (base_win_w, base_win_h) =
            Self::total_window_size_for_scale(self.config.calendar_scale);
        let anchor_info = self
            .platform
            .as_ref()
            .and_then(|p| p.anchor_info_for(anchor));

        if let Some((clock, work, dpi)) = anchor_info {
            let max_logical_w = ((work.width() as f64 / dpi) - 8.0).max(320.0) as f32;
            let max_logical_h = ((work.height() as f64 / dpi) - 8.0).max(320.0) as f32;
            let clamped_w = base_win_w.min(max_logical_w);
            let clamped_h = base_win_h.min(max_logical_h);
            let phys_w = (clamped_w as f64 * dpi).round() as i32;
            let phys_h = (clamped_h as f64 * dpi).round() as i32;
            let gap = 0;
            let (px, py) = compute_popup_position(clock, work, phys_w, phys_h, gap);
            let lx = (px as f64 / dpi) as f32;
            let ly = (py as f64 / dpi) as f32;
            CalendarGeometry {
                win_w: clamped_w,
                win_h: clamped_h,
                logical_pos: Some((lx, ly)),
                phys_pos: Some((px, py)),
                fallback_phys_rect: Some(RectPx {
                    left: px,
                    top: py,
                    right: px + phys_w,
                    bottom: py + phys_h,
                }),
            }
        } else {
            CalendarGeometry {
                win_w: base_win_w,
                win_h: base_win_h,
                logical_pos: None,
                phys_pos: None,
                fallback_phys_rect: None,
            }
        }
    }

    fn show_popup(&mut self, app: &mut AppControl<'_>, anchor: Option<RectPx>) {
        self.show_popup_with_focus(app, anchor, true);
    }

    fn show_popup_with_focus(
        &mut self,
        app: &mut AppControl<'_>,
        anchor: Option<RectPx>,
        focus: bool,
    ) {
        let today = Local::now().date_naive();
        if today != self.last_known_today {
            self.last_known_today = today;
            self.view_year = today.year();
            self.view_month = today.month();
            self.selected_date = today;
            self.picker_year = today.year();
        }

        let geom = self.compute_calendar_target_geometry(anchor);
        let (win_w, win_h, logical_pos, phys_pos, fallback_phys_rect) = (
            geom.win_w,
            geom.win_h,
            geom.logical_pos,
            geom.phys_pos,
            geom.fallback_phys_rect,
        );

        let win = Self::popup_window();
        match plan_window_show(app.windows().contains(&win)) {
            WindowShowPlan::ShowAndMoveInPlace => {
                app.show_window(win);
                if focus {
                    app.focus_window(win);
                }
                self.pending_resize_calendar = true;
                let actual_rect = phys_pos.and_then(|(px, py)| {
                    self.platform
                        .as_ref()
                        .and_then(|p| p.reposition_popup_window(POPUP_WINDOW_TITLE, px, py))
                });
                self.pending_phys_pos = if actual_rect.is_none() { phys_pos } else { None };
                if let Some(p) = &self.platform {
                    p.set_popup_state(true, actual_rect.or(fallback_phys_rect));
                }
                self.reposition_open_side_popup();
            }
            WindowShowPlan::OpenNew => {
                let mut opts = Options::new(POPUP_WINDOW_TITLE)
                    .size(win_w, win_h)
                    .resizable(false)
                    .decorations(false)
                    .transparent(true)
                    .always_on_top(true)
                    .skip_taskbar(true)
                    .focused(focus)
                    .visible(true)
                    .theme(theme::build_theme());
                if let Some(icon) = self.app_icon.clone() {
                    opts = opts.icon(icon);
                }
                if let Some((lx, ly)) = logical_pos {
                    opts = opts.position(lx, ly);
                } else {
                    opts = opts.centered();
                }
                app.open_window(win, opts);
                if focus {
                    app.focus_window(win);
                }
                self.pending_phys_pos = phys_pos;
                if let Some(p) = &self.platform {
                    p.set_popup_state(true, fallback_phys_rect);
                }
            }
        }

        self.popup_visible = true;
    }

    fn compute_side_popup_geometry(&self, base_ww: f32, base_wh: f32) -> CalendarGeometry {
        let cal_rect = self
            .platform
            .as_ref()
            .and_then(|p| p.current_calendar_popup_rect());

        if let Some(cal) = cal_rect {
            let (work, dpi) = self
                .platform
                .as_ref()
                .map(|p| p.work_area_and_dpi_for(cal))
                .unwrap_or((
                    RectPx {
                        left: 0,
                        top: 0,
                        right: 1920,
                        bottom: 1040,
                    },
                    1.0,
                ));
            let max_logical_w = ((work.width() as f64 / dpi) - 8.0).max(280.0) as f32;
            let max_logical_h = ((work.height() as f64 / dpi) - 8.0).max(280.0) as f32;
            let clamped_w = base_ww.min(max_logical_w);
            let clamped_h = base_wh.min(max_logical_h);
            let phys_w = (clamped_w as f64 * dpi).round() as i32;
            let phys_h = (clamped_h as f64 * dpi).round() as i32;
            let gap = -(theme::WINDOW_MARGIN as f64 * dpi).round() as i32;
            let (px, py) = compute_weather_popup_position(cal, work, phys_w, phys_h, gap);
            let lx = (px as f64 / dpi) as f32;
            let ly = (py as f64 / dpi) as f32;
            CalendarGeometry {
                win_w: clamped_w,
                win_h: clamped_h,
                logical_pos: Some((lx, ly)),
                phys_pos: Some((px, py)),
                fallback_phys_rect: Some(RectPx {
                    left: px,
                    top: py,
                    right: px + phys_w,
                    bottom: py + phys_h,
                }),
            }
        } else {
            CalendarGeometry {
                win_w: base_ww,
                win_h: base_wh,
                logical_pos: None,
                phys_pos: None,
                fallback_phys_rect: None,
            }
        }
    }

    fn reposition_open_side_popup(&mut self) {
        if self.day_detail_visible {
            let (ww, wh) = Self::day_detail_window_size_for_scale(self.config.calendar_scale);
            let geom = self.compute_side_popup_geometry(ww, wh);
            if let Some((px, py)) = geom.phys_pos {
                let moved = self
                    .platform
                    .as_ref()
                    .and_then(|p| p.reposition_weather_window(DAY_DETAIL_WINDOW_TITLE, px, py));
                self.pending_day_detail_phys_pos =
                    if moved.is_none() { Some((px, py)) } else { None };
            }
        } else if self.weather_popup_visible {
            let (ww, wh) = Self::weather_window_size_for_scale(self.config.calendar_scale);
            let geom = self.compute_side_popup_geometry(ww, wh);
            if let Some((px, py)) = geom.phys_pos {
                let moved = self
                    .platform
                    .as_ref()
                    .and_then(|p| p.reposition_weather_window(WEATHER_WINDOW_TITLE, px, py));
                self.pending_weather_phys_pos =
                    if moved.is_none() { Some((px, py)) } else { None };
            }
        }
    }

    fn show_weather_popup(&mut self, app: &mut AppControl<'_>) {
        if self.day_detail_visible {
            self.hide_day_detail_popup(app, false);
        }
        if self.weather.as_ref().is_none_or(|w| w.daily.is_empty()) {
            self.spawn_weather_fetch();
        }

        let (base_w, base_h) = Self::weather_window_size_for_scale(self.config.calendar_scale);
        let CalendarGeometry {
            win_w: ww,
            win_h: wh,
            logical_pos,
            phys_pos,
            fallback_phys_rect,
        } = self.compute_side_popup_geometry(base_w, base_h);

        let win = Self::weather_window();
        match plan_window_show(app.windows().contains(&win)) {
            WindowShowPlan::ShowAndMoveInPlace => {
                app.show_window(win);
                app.focus_window(win);
                self.pending_resize_weather = true;
                let actual_rect = phys_pos.and_then(|(px, py)| {
                    self.platform
                        .as_ref()
                        .and_then(|p| p.reposition_weather_window(WEATHER_WINDOW_TITLE, px, py))
                });
                self.pending_weather_phys_pos =
                    if actual_rect.is_none() { phys_pos } else { None };
                if let Some(p) = &self.platform {
                    p.set_weather_popup_state(true, actual_rect.or(fallback_phys_rect));
                }
            }
            WindowShowPlan::OpenNew => {
                let mut opts = Options::new(WEATHER_WINDOW_TITLE)
                    .size(ww, wh)
                    .resizable(false)
                    .decorations(false)
                    .transparent(true)
                    .always_on_top(true)
                    .skip_taskbar(true)
                    .focused(true)
                    .visible(true)
                    .theme(theme::build_theme());
                if let Some(icon) = self.app_icon.clone() {
                    opts = opts.icon(icon);
                }
                if let Some((lx, ly)) = logical_pos {
                    opts = opts.position(lx, ly);
                } else {
                    opts = opts.centered();
                }
                app.open_window(win, opts);
                app.focus_window(win);
                self.pending_weather_phys_pos = phys_pos;
                if let Some(p) = &self.platform {
                    p.set_weather_popup_state(true, fallback_phys_rect);
                }
            }
        }

        self.weather_popup_visible = true;
    }

    fn hide_weather_popup(&mut self, app: &mut AppControl<'_>, refocus_calendar: bool) {
        let win = Self::weather_window();
        if app.windows().contains(&win) {
            app.hide_window(win);
        }
        self.weather_popup_visible = false;
        self.pending_weather_phys_pos = None;
        if !self.day_detail_visible
            && let Some(p) = &self.platform
        {
            p.set_weather_popup_state(false, None);
        }
        if refocus_calendar && self.popup_visible {
            app.focus_window(Self::popup_window());
        }
    }

    fn show_day_detail_popup(&mut self, app: &mut AppControl<'_>) {
        if self.weather_popup_visible {
            self.hide_weather_popup(app, false);
        }
        self.load_diary_for_date(self.selected_date);

        let (base_w, base_h) = Self::day_detail_window_size_for_scale(self.config.calendar_scale);
        let CalendarGeometry {
            win_w: ww,
            win_h: wh,
            logical_pos,
            phys_pos,
            fallback_phys_rect,
        } = self.compute_side_popup_geometry(base_w, base_h);

        let win = Self::day_detail_window();
        match plan_window_show(app.windows().contains(&win)) {
            WindowShowPlan::ShowAndMoveInPlace => {
                app.show_window(win);
                self.pending_resize_day_detail = true;
                let actual_rect = phys_pos.and_then(|(px, py)| {
                    self.platform.as_ref().and_then(|p| {
                        p.reposition_weather_window(DAY_DETAIL_WINDOW_TITLE, px, py)
                    })
                });
                self.pending_day_detail_phys_pos =
                    if actual_rect.is_none() { phys_pos } else { None };
                if let Some(p) = &self.platform {
                    p.set_weather_popup_state(true, actual_rect.or(fallback_phys_rect));
                }
            }
            WindowShowPlan::OpenNew => {
                let mut opts = Options::new(DAY_DETAIL_WINDOW_TITLE)
                    .size(ww, wh)
                    .resizable(false)
                    .decorations(false)
                    .transparent(true)
                    .always_on_top(true)
                    .skip_taskbar(true)
                    .focused(false)
                    .visible(true)
                    .theme(theme::build_theme());
                if let Some(icon) = self.app_icon.clone() {
                    opts = opts.icon(icon);
                }
                if let Some((lx, ly)) = logical_pos {
                    opts = opts.position(lx, ly);
                } else {
                    opts = opts.centered();
                }
                app.open_window(win, opts);
                self.pending_day_detail_phys_pos = phys_pos;
                if let Some(p) = &self.platform {
                    p.set_weather_popup_state(true, fallback_phys_rect);
                }
            }
        }

        self.day_detail_visible = true;
    }

    fn hide_day_detail_popup(&mut self, app: &mut AppControl<'_>, refocus_calendar: bool) {
        self.flush_diary_to_disk();
        let win = Self::day_detail_window();
        if app.windows().contains(&win) {
            app.hide_window(win);
        }
        self.day_detail_visible = false;
        self.pending_day_detail_phys_pos = None;
        if !self.weather_popup_visible
            && let Some(p) = &self.platform
        {
            p.set_weather_popup_state(false, None);
        }
        if refocus_calendar && self.popup_visible {
            app.focus_window(Self::popup_window());
        }
    }

    fn compute_reminder_geometry(&self) -> SidePopupGeometry {
        let (rw, rh) = Self::reminder_window_size();
        if let Some(p) = &self.platform {
            let (work, dpi) = p.primary_work_area_and_dpi();
            let phys_w = (rw as f64 * dpi).round() as i32;
            let phys_h = (rh as f64 * dpi).round() as i32;
            let (px, py) = compute_reminder_popup_position(
                self.config.reminder_popup_position,
                work,
                phys_w,
                phys_h,
                0,
            );
            let lx = (px as f64 / dpi) as f32;
            let ly = (py as f64 / dpi) as f32;
            SidePopupGeometry {
                logical_pos: Some((lx, ly)),
                phys_pos: Some((px, py)),
            }
        } else {
            SidePopupGeometry {
                logical_pos: None,
                phys_pos: None,
            }
        }
    }

    fn show_reminder_popup(&mut self, app: &mut AppControl<'_>, play_sound: bool) {
        let (rw, rh) = Self::reminder_window_size();
        let SidePopupGeometry {
            logical_pos,
            phys_pos,
        } = self.compute_reminder_geometry();

        let win = Self::reminder_window();
        match plan_window_show(app.windows().contains(&win)) {
            WindowShowPlan::ShowAndMoveInPlace => {
                app.show_window(win);
                let moved = phys_pos.and_then(|(px, py)| {
                    self.platform
                        .as_ref()
                        .and_then(|p| p.reposition_reminder_window(REMINDER_WINDOW_TITLE, px, py))
                });
                self.pending_reminder_phys_pos = if moved.is_none() { phys_pos } else { None };
            }
            WindowShowPlan::OpenNew => {
                let mut opts = Options::new(REMINDER_WINDOW_TITLE)
                    .size(rw, rh)
                    .resizable(false)
                    .decorations(false)
                    .transparent(true)
                    .always_on_top(true)
                    .skip_taskbar(true)
                    .focused(false)
                    .visible(true)
                    .theme(theme::build_theme());
                if let Some(icon) = self.app_icon.clone() {
                    opts = opts.icon(icon);
                }
                if let Some((lx, ly)) = logical_pos {
                    opts = opts.position(lx, ly);
                } else {
                    opts = opts.centered();
                }
                app.open_window(win, opts);
                self.pending_reminder_phys_pos = phys_pos;
            }
        }

        self.reminder_popup_visible = true;
        if play_sound {
            play_reminder_sound();
        }
    }

    fn hide_reminder_popup(&mut self, app: &mut AppControl<'_>) {
        let win = Self::reminder_window();
        if app.windows().contains(&win) {
            app.hide_window(win);
        }
        self.reminder_popup_visible = false;
        self.reminder_preview_mode = false;
        self.pending_reminder_phys_pos = None;
    }

    fn hide_popup(&mut self, app: &mut AppControl<'_>) {
        self.hide_weather_popup(app, false);
        self.hide_day_detail_popup(app, false);
        let win = Self::popup_window();
        if app.windows().contains(&win) {
            app.hide_window(win);
        }
        self.popup_visible = false;
        self.pending_phys_pos = None;
        self.body_mode = CalendarBodyMode::Calendar;
        if let Some(p) = &self.platform {
            p.set_suppress_outside_hide(false);
            p.set_popup_state(false, None);
        }
    }

    fn set_takeover(&mut self, enabled: bool) {
        self.config.takeover_enabled = enabled;
        self.system_status.clear();
        // Safety invariant: disabling taskbar clock takeover automatically enables & locks the tray icon
        if !enabled && !self.config.show_tray_icon {
            self.config.show_tray_icon = true;
            if let Some(p) = &self.platform {
                p.set_tray_icon_visible(true);
            }
        }
        self.persist_config();
        if let Some(p) = &self.platform {
            p.set_takeover_enabled(enabled);
        }
    }

    fn set_tray_visible(&mut self, visible: bool) {
        // Cannot hide tray icon while taskbar clock takeover is disabled
        let effective = if !self.config.takeover_enabled {
            true
        } else {
            visible
        };
        self.config.show_tray_icon = effective;
        self.system_status.clear();
        self.persist_config();
        if let Some(p) = &self.platform {
            p.set_tray_icon_visible(effective);
        }
    }

    fn set_auto_hide_on_blur(&mut self, enabled: bool) {
        self.config.auto_hide_on_blur = enabled;
        self.system_status.clear();
        self.persist_config();
        if let Some(p) = &self.platform {
            p.set_auto_hide_on_blur(enabled);
        }
    }

    fn set_calendar_scale(&mut self, scale: f32) {
        let clamped = clamp_calendar_scale(scale);
        let changed = (self.config.calendar_scale - clamped).abs() >= 0.002;
        if changed {
            self.config.calendar_scale = clamped;
            self.persist_config();
            self.pending_resize_calendar = true;
            self.pending_resize_weather = true;
            self.pending_resize_day_detail = true;
        }
        // Always ensure calendar popup is visible while adjusting size so user can preview live
        if !self.popup_visible {
            self.pending_show_calendar_preview = true;
        }
        if (changed || self.pending_show_calendar_preview)
            && let Some(waker) = &self.waker
        {
            waker.wake();
        }
    }

    fn set_autostart_state(&mut self, enabled: bool) {
        match set_autostart(enabled) {
            Ok(()) => {
                self.config.autostart_enabled = enabled;
                self.system_status.clear();
                self.persist_config();
                if let Some(p) = &self.platform {
                    p.set_autostart_checked(enabled);
                }
            }
            Err(e) => {
                self.system_status = e;
            }
        }
    }

    fn format_last_sync(&self) -> String {
        match self.config.last_holiday_sync_unix {
            None => "使用内置数据".to_string(),
            Some(ts) => Local
                .timestamp_opt(ts, 0)
                .single()
                .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
                .unwrap_or_else(|| "已同步".to_string()),
        }
    }

    fn render_calendar_card(&mut self, ui: &mut Ui<'_>, now: DateTime<Local>) {
        let today = now.date_naive();
        let scale = clamp_calendar_scale(self.config.calendar_scale);

        ui.container(Style::column().fill().p(theme::WINDOW_MARGIN))
            .children(|ui| {
                ui.container(
                    Style::column()
                        .fill()
                        .rounded(16.0 * scale)
                        .box_shadow(theme::popup_ambient_shadow()),
                )
                .children(|ui| {
                    ui.container(
                        Style::stack()
                            .fill()
                            .bg(theme::BG_CARD)
                            .rounded(16.0 * scale)
                            .border(1, theme::BORDER_CARD)
                            .box_shadow(theme::popup_key_shadow())
                            .overflow_hidden(),
                    )
                    .children(|ui| {
                        ui.container(Style::column().fill()).children(|ui| {
                    if render_header(ui, now, self.weather.as_ref(), scale)
                        == HeaderAction::ToggleWeatherPopup
                    {
                        self.pending_toggle_weather = true;
                        if let Some(waker) = &self.waker {
                            waker.wake();
                        }
                    }

                    ui.container(Style::row().w_fill().px(20.0 * scale))
                        .children(|ui| {
                            ui.container(Style::row().w_fill().h(1).bg(theme::DIVIDER))
                                .children(|_| {});
                        });

                    let is_current_month =
                        self.view_year == today.year() && self.view_month == today.month();
                    let toolbar_action = render_toolbar(
                        ui,
                        self.view_year,
                        self.view_month,
                        is_current_month,
                        self.body_mode == CalendarBodyMode::MonthPicker,
                        scale,
                    );

                    match toolbar_action {
                        ToolbarAction::None => {}
                        ToolbarAction::ToggleMonthPicker => {
                            if self.body_mode == CalendarBodyMode::MonthPicker {
                                self.body_mode = CalendarBodyMode::Calendar;
                            } else {
                                self.picker_year = self.view_year;
                                self.body_mode = CalendarBodyMode::MonthPicker;
                            }
                        }
                        ToolbarAction::GoToday => {
                            self.view_year = today.year();
                            self.view_month = today.month();
                            self.selected_date = today;
                            self.load_diary_for_date(today);
                            self.body_mode = CalendarBodyMode::Calendar;
                        }
                        ToolbarAction::PrevMonth => {
                            let (ny, nm, nd) = shift_month(
                                self.view_year,
                                self.view_month,
                                self.selected_date.day(),
                                -1,
                            );
                            self.view_year = ny;
                            self.view_month = nm;
                            if let Some(d) = NaiveDate::from_ymd_opt(ny, nm, nd) {
                                self.selected_date = d;
                                self.load_diary_for_date(d);
                            }
                        }
                        ToolbarAction::NextMonth => {
                            let (ny, nm, nd) = shift_month(
                                self.view_year,
                                self.view_month,
                                self.selected_date.day(),
                                1,
                            );
                            self.view_year = ny;
                            self.view_month = nm;
                            if let Some(d) = NaiveDate::from_ymd_opt(ny, nm, nd) {
                                self.selected_date = d;
                                self.load_diary_for_date(d);
                            }
                        }
                    }

                    ui.container(Style::column().w_fill().h_fill())
                        .children(|ui| match self.body_mode {
                            CalendarBodyMode::Calendar => {
                                let grid = build_month_grid(
                                    self.view_year,
                                    self.view_month,
                                    today,
                                    self.selected_date,
                                    &self.holidays,
                                );
                                if let Some(clicked) = grid::render_calendar_grid(
                                    ui,
                                    &grid,
                                    &self.diaries,
                                    &self.reminders,
                                    scale,
                                ) {
                                    self.on_calendar_date_clicked(clicked);
                                }
                            }
                            CalendarBodyMode::MonthPicker => {
                                if let Some((y, m)) = render_month_picker(
                                    ui,
                                    &mut self.picker_year,
                                    self.view_year,
                                    self.view_month,
                                    scale,
                                ) {
                                    let (_, _, clamped_day) =
                                        shift_month(y, m, self.selected_date.day(), 0);
                                    self.view_year = y;
                                    self.view_month = m;
                                    if let Some(d) = NaiveDate::from_ymd_opt(y, m, clamped_day) {
                                        self.selected_date = d;
                                        self.load_diary_for_date(d);
                                    }
                                    self.body_mode = CalendarBodyMode::Calendar;
                                }
                            }
                        });

                        });

                        let corner_inset = 10.0 * scale;
                        let btn_size = 24.0 * scale;
                        let has_update = self.available_update.is_some();
                        let (_, settings_resp) = ui
                            .container(
                                Style::stack()
                                    .absolute()
                                    .top(corner_inset)
                                    .right(corner_inset)
                                    .size(btn_size, btn_size)
                                    .rounded(btn_size * 0.5)
                                    .items_center()
                                    .justify_center(),
                            )
                            .hover(|s| s.bg(theme::CELL_HOVER_BG))
                            .children_with_response(|ui| {
                                ui.icon(IconName::Gear)
                                    .size(14.5 * scale)
                                    .text_color(theme::ICON_SUBTLE);
                                if has_update {
                                    let dot = 6.5 * scale;
                                    ui.container(
                                        Style::row()
                                            .absolute()
                                            .top(1.5 * scale)
                                            .right(1.5 * scale)
                                            .size(dot, dot)
                                            .rounded(dot * 0.5)
                                            .bg(theme::ACCENT_BLUE)
                                            .border(1.0 * scale, theme::BG_CARD),
                                    )
                                    .children(|_| {});
                                }
                            });
                        if theme::pointer(ui, settings_resp).clicked() {
                            self.pending_open_settings = true;
                            if self.config.auto_hide_on_blur {
                                self.pending_hide = true;
                            }
                            if let Some(waker) = &self.waker {
                                waker.wake();
                            }
                        }
                    });
                });
            });
    }

    fn render_settings_dialog(&mut self, ui: &mut Ui<'_>) {
        let covered = self.holidays.covered_years();
        let last_sync_label = self.format_last_sync();
        let city_name = self.config.city_name.clone();
        let sync_status = self.sync_status.clone();
        let weather_status = self.weather_status.clone();
        let system_status = self.system_status.clone();
        let city_results = self.city_results.clone();
        let data_dir_label = self.data_dir.display().to_string();
        let app_icon = self.app_icon.clone();
        let update_status = self.update_status.clone();
        let available_update = self.available_update.clone();

        let action = render_settings_window(
            ui,
            SettingsViewState {
                active_tab: self.settings_tab,
                covered_years: &covered,
                last_sync_label: &last_sync_label,
                sync_status: &sync_status,
                syncing_holidays: self.syncing_holidays,
                city_name: &city_name,
                city_query: &mut self.city_query,
                city_results: &city_results,
                searching_city: self.searching_city,
                weather_status: &weather_status,
                system_status: &system_status,
                data_dir_label: &data_dir_label,
                autostart_enabled: self.config.autostart_enabled,
                show_tray_icon: self.config.show_tray_icon,
                auto_hide_on_blur: self.config.auto_hide_on_blur,
                takeover_enabled: self.config.takeover_enabled,
                calendar_scale: self.config.calendar_scale,
                reminder_popup_position: self.config.reminder_popup_position,
                app_icon: app_icon.as_ref(),
                current_version: CURRENT_VERSION,
                auto_check_updates: self.config.auto_check_updates,
                update_checking: self.checking_update,
                update_downloading: self.downloading_update,
                update_download_progress: self.update_progress,
                update_available: available_update.as_ref(),
                update_status: &update_status,
                update_error: self.update_error,
            },
        );

        match action {
            SettingsAction::None => {}
            SettingsAction::SelectTab(tab) => self.settings_tab = tab,
            SettingsAction::SyncHolidays => self.spawn_holiday_sync(),
            SettingsAction::SearchCity => self.spawn_city_search(),
            SettingsAction::SelectCity(idx) => {
                if let Some(city) = self.city_results.get(idx).cloned() {
                    self.config.city_name = city.name;
                    self.config.latitude = city.latitude;
                    self.config.longitude = city.longitude;
                    self.persist_config();
                    self.weather = None;
                    self.city_results.clear();
                    self.city_query.clear();
                    self.spawn_weather_fetch();
                }
            }
            SettingsAction::RefreshWeather => self.spawn_weather_fetch(),
            SettingsAction::ToggleAutostart(on) => self.set_autostart_state(on),
            SettingsAction::ToggleTrayIcon(on) => self.set_tray_visible(on),
            SettingsAction::ToggleAutoHide(on) => self.set_auto_hide_on_blur(on),
            SettingsAction::ToggleTakeover(on) => self.set_takeover(on),
            SettingsAction::SetCalendarScale(scale) => self.set_calendar_scale(scale),
            SettingsAction::SetReminderPopupPosition(pos) => {
                self.set_reminder_popup_position(pos);
            }
            SettingsAction::PreviewReminderPopup => {
                self.reminder_preview_mode = true;
                self.custom_snooze_error.clear();
                self.pending_show_reminder_preview = true;
                if let Some(waker) = &self.waker {
                    waker.wake();
                }
            }
            SettingsAction::ToggleAutoCheckUpdates(on) => self.set_auto_check_updates(on),
            SettingsAction::CheckForUpdates => self.spawn_update_check(true),
            SettingsAction::StartUpdateDownload => self.spawn_update_download(),
            SettingsAction::OpenReleasesPage => {
                let target_url = self
                    .available_update
                    .as_ref()
                    .map(|r| r.html_url.as_str())
                    .unwrap_or(RELEASES_PAGE_URL);
                if let Err(err) = open_releases_page(target_url) {
                    self.update_error = true;
                    self.update_status = err;
                }
            }
            SettingsAction::QuitApp => {
                self.pending_quit = true;
                if let Some(waker) = &self.waker {
                    waker.wake();
                }
            }
        }
    }

    fn render_weather_dialog(&mut self, ui: &mut Ui<'_>) {
        if self.pending_resize_weather {
            self.pending_resize_weather = false;
            let (base_w, base_h) = Self::weather_window_size_for_scale(self.config.calendar_scale);
            let geom = self.compute_side_popup_geometry(base_w, base_h);
            ui.set_window_size(geom.win_w, geom.win_h);
            self.pending_weather_phys_pos = geom.phys_pos;
            ui.request_repaint();
        } else if let Some((px, py)) = self.pending_weather_phys_pos
            && let Some(p) = &self.platform
            && p.reposition_weather_window(WEATHER_WINDOW_TITLE, px, py)
                .is_some()
        {
            self.pending_weather_phys_pos = None;
        }

        if ui.key_pressed(Key::Escape) {
            self.pending_hide_weather = true;
            if let Some(waker) = &self.waker {
                waker.wake();
            }
        }

        let today = Local::now().date_naive();
        let scale = clamp_calendar_scale(self.config.calendar_scale);
        let spin_rad = if let Some(started) = self.weather_spin_started {
            let elapsed_ms = started.elapsed().as_millis() as u64;
            match refresh_spin_angle(
                elapsed_ms,
                self.weather_refreshing,
                self.weather_spin_target_turns,
            ) {
                Some(rad) => {
                    ui.request_repaint_after(Duration::from_millis(16));
                    Some(rad)
                }
                None => {
                    self.weather_spin_started = None;
                    None
                }
            }
        } else {
            None
        };

        match render_weather_popup(
            ui,
            &self.config.city_name,
            self.weather.as_ref(),
            today,
            scale,
            spin_rad,
        ) {
            WeatherPopupAction::None => {}
            WeatherPopupAction::Refresh => {
                self.trigger_weather_refresh_with_spin();
                ui.request_repaint();
            }
            WeatherPopupAction::Close => {
                self.pending_hide_weather = true;
                if let Some(waker) = &self.waker {
                    waker.wake();
                }
            }
        }
    }
    fn render_day_detail_dialog(&mut self, ui: &mut Ui<'_>) {
        if self.pending_resize_day_detail {
            self.pending_resize_day_detail = false;
            let (base_w, base_h) =
                Self::day_detail_window_size_for_scale(self.config.calendar_scale);
            let geom = self.compute_side_popup_geometry(base_w, base_h);
            ui.set_window_size(geom.win_w, geom.win_h);
            self.pending_day_detail_phys_pos = geom.phys_pos;
            ui.request_repaint();
        } else if let Some((px, py)) = self.pending_day_detail_phys_pos
            && let Some(p) = &self.platform
            && p.reposition_weather_window(DAY_DETAIL_WINDOW_TITLE, px, py)
                .is_some()
        {
            self.pending_day_detail_phys_pos = None;
        }

        if self.diary_draft_date != self.selected_date {
            self.load_diary_for_date(self.selected_date);
        }

        if self.diary_dirty {
            if self
                .diary_last_edit
                .is_some_and(|t| t.elapsed() >= Duration::from_millis(DIARY_SAVE_DEBOUNCE_MS))
            {
                self.flush_diary_to_disk();
            } else {
                ui.request_repaint_after(Duration::from_millis(200));
            }
        }

        if ui.key_pressed(Key::Escape) {
            self.flush_diary_to_disk();
            self.pending_hide_day_detail = true;
            if let Some(waker) = &self.waker {
                waker.wake();
            }
        }

        let almanac = almanac_for_date(self.selected_date);
        let upcoming = self.holidays.next_upcoming_holiday(self.selected_date);
        let upcoming_ref = upcoming.as_ref().map(|(name, days)| (name.as_str(), *days));
        let saved_hint = self.diary_saved_hint.clone();
        let today = Local::now().date_naive();
        let can_add = can_add_for_date(self.selected_date, today);
        let reminders_owned: Vec<ReminderItem> = self
            .reminders
            .items_for_date(self.selected_date)
            .into_iter()
            .cloned()
            .collect();
        let reminder_refs: Vec<&ReminderItem> = reminders_owned.iter().collect();
        let reminder_err = self.reminder_error.clone();
        let scale = clamp_calendar_scale(self.config.calendar_scale);

        let outcome = render_day_detail_popup(
            ui,
            DayDetailViewState {
                almanac: &almanac,
                upcoming_holiday: upcoming_ref,
                diary_draft: &mut self.diary_draft,
                diary_saved_hint: &saved_hint,
                can_add_reminder: can_add,
                reminders: &reminder_refs,
                reminder_hour_input: &mut self.reminder_hour_input,
                reminder_minute_input: &mut self.reminder_minute_input,
                reminder_content_draft: &mut self.reminder_content_draft,
                reminder_error: &reminder_err,
                scale,
            },
        );

        match outcome.action {
            DayDetailAction::None => {}
            DayDetailAction::Close => {
                self.flush_diary_to_disk();
                self.pending_hide_day_detail = true;
                if let Some(waker) = &self.waker {
                    waker.wake();
                }
            }
            DayDetailAction::DiaryChanged => {
                self.on_diary_draft_changed();
            }
            DayDetailAction::ClearDiary => {
                self.diary_draft.clear();
                self.diary_dirty = true;
                self.flush_diary_to_disk();
            }
            DayDetailAction::StepReminderHour(delta) => self.step_reminder_hour(delta),
            DayDetailAction::StepReminderMinute(delta) => self.step_reminder_minute(delta),
            DayDetailAction::AddReminder => {
                if let Err(err) = self.add_reminder_from_inputs(Local::now()) {
                    self.reminder_error = err;
                }
            }
            DayDetailAction::DeleteReminder(id) => self.delete_reminder(id),
        }
    }

    fn render_reminder_dialog(&mut self, ui: &mut Ui<'_>) {
        if let Some((px, py)) = self.pending_reminder_phys_pos
            && let Some(p) = &self.platform
            && p.reposition_reminder_window(REMINDER_WINDOW_TITLE, px, py)
                .is_some()
        {
            self.pending_reminder_phys_pos = None;
        }

        if self.reminder_preview_mode && ui.key_pressed(Key::Escape) {
            self.reminder_preview_mode = false;
            self.pending_hide_reminder = true;
            if let Some(waker) = &self.waker {
                waker.wake();
            }
        }

        let preview_item = ReminderItem {
            id: 0,
            date: Local::now().date_naive().format("%Y-%m-%d").to_string(),
            hour: Local::now().format("%H").to_string().parse().unwrap_or(10),
            minute: Local::now().format("%M").to_string().parse().unwrap_or(0),
            content: format!(
                "这是一条日程提醒位置预览（当前位置：{}）。",
                self.config.reminder_popup_position.label()
            ),
            snoozed_until_unix: None,
            dismissed: false,
        };

        let (item, queue_total, is_preview) = if self.reminder_preview_mode {
            (preview_item, 1, true)
        } else if let Some(first) = self.active_due_reminders.first().cloned() {
            (first, self.active_due_reminders.len(), false)
        } else {
            self.pending_hide_reminder = true;
            if let Some(waker) = &self.waker {
                waker.wake();
            }
            return;
        };

        let err_copy = self.custom_snooze_error.clone();
        let action = render_reminder_popup(
            ui,
            ReminderPopupViewState {
                item: &item,
                queue_total,
                is_preview,
                custom_value: &mut self.custom_snooze_value,
                custom_unit: self.custom_snooze_unit,
                custom_error: &err_copy,
            },
        );

        let now_unix = Utc::now().timestamp();
        match action {
            ReminderPopupAction::None => {}
            ReminderPopupAction::Dismiss => self.dismiss_active_reminder(now_unix),
            ReminderPopupAction::SnoozeSecs(secs) => {
                if let Err(err) = self.snooze_active_reminder(secs, now_unix) {
                    self.custom_snooze_error = err;
                }
            }
            ReminderPopupAction::ToggleCustomUnit => {
                self.custom_snooze_unit = self.custom_snooze_unit.toggle();
                self.custom_snooze_error.clear();
            }
            ReminderPopupAction::ApplyCustomSnooze => self.apply_custom_snooze(now_unix),
        }
    }
}

impl App for CalendarApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if ui.window() == Self::settings_window() {
            self.render_settings_dialog(ui);
            return;
        }
        if ui.window() == Self::weather_window() {
            self.render_weather_dialog(ui);
            return;
        }
        if ui.window() == Self::day_detail_window() {
            self.render_day_detail_dialog(ui);
            return;
        }
        if ui.window() == Self::reminder_window() {
            self.render_reminder_dialog(ui);
            return;
        }

        // Apply live resize when user adjusts scale slider in Settings.
        // Reposition on the next frame after winit applies the new size so anchor stays crisp.
        if self.pending_resize_calendar {
            self.pending_resize_calendar = false;
            let geom = self.compute_calendar_target_geometry(None);
            ui.set_window_size(geom.win_w, geom.win_h);
            self.pending_phys_pos = geom.phys_pos;
            ui.request_repaint();
        } else if let Some((px, py)) = self.pending_phys_pos
            && let Some(p) = &self.platform
            && p.reposition_popup_window(POPUP_WINDOW_TITLE, px, py)
                .is_some()
        {
            self.pending_phys_pos = None;
            self.reposition_open_side_popup();
        }

        if ui.key_pressed(Key::Escape) {
            if self.day_detail_visible {
                self.pending_hide_day_detail = true;
                if let Some(waker) = &self.waker {
                    waker.wake();
                }
            } else if self.weather_popup_visible {
                self.pending_hide_weather = true;
                if let Some(waker) = &self.waker {
                    waker.wake();
                }
            } else if self.body_mode != CalendarBodyMode::Calendar {
                self.body_mode = CalendarBodyMode::Calendar;
            } else {
                self.pending_hide = true;
                if let Some(waker) = &self.waker {
                    waker.wake();
                }
            }
        }

        if self.popup_visible {
            ui.request_repaint_after(Duration::from_millis(250));
        }

        let now = Local::now();
        self.render_calendar_card(ui, now);
    }

    fn close_requested(&mut self, window: Window) -> bool {
        if window == Self::popup_window() {
            self.flush_diary_to_disk();
            self.popup_visible = false;
            self.pending_phys_pos = None;
            if self.day_detail_visible {
                self.pending_hide_day_detail = true;
            }
            if self.weather_popup_visible {
                self.pending_hide_weather = true;
            }
            if let Some(p) = &self.platform {
                p.set_suppress_outside_hide(false);
                p.set_popup_state(false, None);
            }
            if let Some(waker) = &self.waker {
                waker.wake();
            }
        } else if window == Self::weather_window() {
            self.weather_popup_visible = false;
            self.pending_weather_phys_pos = None;
            if !self.day_detail_visible
                && let Some(p) = &self.platform
            {
                p.set_weather_popup_state(false, None);
            }
        } else if window == Self::day_detail_window() {
            self.flush_diary_to_disk();
            self.day_detail_visible = false;
            self.pending_day_detail_phys_pos = None;
            if !self.weather_popup_visible
                && let Some(p) = &self.platform
            {
                p.set_weather_popup_state(false, None);
            }
        } else if window == Self::reminder_window() {
            if !self.reminder_preview_mode {
                return false;
            }
            self.reminder_popup_visible = false;
            self.reminder_preview_mode = false;
            self.pending_reminder_phys_pos = None;
        }
        true
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        if !self.initialized {
            self.initialized = true;
            let waker = app.waker();
            self.waker = Some(waker.clone());

            let (plat_tx, plat_rx) = channel();
            let handle = start_platform(
                PlatformInitOptions {
                    takeover_enabled: self.config.takeover_enabled,
                    autostart_enabled: self.config.autostart_enabled,
                    show_tray_icon: self.config.show_tray_icon,
                    auto_hide_on_blur: self.config.auto_hide_on_blur,
                },
                plat_tx.clone(),
                waker.clone(),
            );
            self.platform = Some(handle);
            self.platform_rx = Some(plat_rx);

            let timer_tx = plat_tx.clone();
            let timer_waker = waker.clone();
            std::thread::Builder::new()
                .name("weather-timer".into())
                .spawn(move || {
                    loop {
                        std::thread::sleep(Duration::from_secs(WEATHER_REFRESH_SECS));
                        if timer_tx.send(PlatformEvent::RefreshWeather).is_err() {
                            break;
                        }
                        timer_waker.wake();
                    }
                })
                .ok();

            let rem_tx = plat_tx;
            let rem_waker = waker;
            std::thread::Builder::new()
                .name("reminder-timer".into())
                .spawn(move || {
                    loop {
                        std::thread::sleep(Duration::from_secs(1));
                        if rem_tx.send(PlatformEvent::CheckReminders).is_err() {
                            break;
                        }
                        rem_waker.wake();
                    }
                })
                .ok();

            if HolidayStore::needs_auto_sync(
                self.config.last_holiday_sync_unix,
                Utc::now().timestamp(),
            ) {
                self.spawn_holiday_sync();
            }
            if needs_auto_check(
                self.config.last_update_check_unix,
                Utc::now().timestamp(),
                self.config.auto_check_updates,
            ) {
                self.spawn_update_check(false);
            }
            self.spawn_weather_fetch();

            if self.show_on_start {
                self.show_popup(app, None);
            }
        }

        if self.pending_quit {
            self.pending_quit = false;
            self.flush_diary_to_disk();
            if let Some(p) = &self.platform {
                p.shutdown();
            }
            app.quit();
            return;
        }

        if self.pending_hide_reminder {
            self.pending_hide_reminder = false;
            if self.reminder_popup_visible {
                self.hide_reminder_popup(app);
            }
        }

        if self.pending_show_reminder_preview {
            self.pending_show_reminder_preview = false;
            self.show_reminder_popup(app, false);
        }

        if self.pending_reposition_reminder {
            self.pending_reposition_reminder = false;
            if self.reminder_popup_visible {
                let geom = self.compute_reminder_geometry();
                if let Some((px, py)) = geom.phys_pos {
                    let moved = self.platform.as_ref().and_then(|p| {
                        p.reposition_reminder_window(REMINDER_WINDOW_TITLE, px, py)
                    });
                    self.pending_reminder_phys_pos =
                        if moved.is_none() { Some((px, py)) } else { None };
                }
            }
        }

        if self.pending_hide_day_detail {
            self.pending_hide_day_detail = false;
            if self.day_detail_visible {
                self.hide_day_detail_popup(app, true);
            }
        }

        if self.pending_open_day_detail {
            self.pending_open_day_detail = false;
            self.show_day_detail_popup(app);
        }

        if self.pending_hide_weather {
            self.pending_hide_weather = false;
            if self.weather_popup_visible {
                self.hide_weather_popup(app, true);
            }
        }

        if self.pending_toggle_weather {
            self.pending_toggle_weather = false;
            if self.weather_popup_visible {
                self.hide_weather_popup(app, true);
            } else {
                self.show_weather_popup(app);
            }
        }

        if self.pending_hide {
            self.pending_hide = false;
            if self.popup_visible {
                self.hide_popup(app);
            }
        }

        if self.pending_show_calendar_preview {
            self.pending_show_calendar_preview = false;
            if !self.popup_visible {
                // Open/show without stealing focus so dragging the size slider stays uninterrupted
                self.show_popup_with_focus(app, None, false);
            }
        }

        if self.pending_open_settings {
            self.pending_open_settings = false;
            self.open_settings_window(app);
        }

        let mut pending_platform = Vec::new();
        if let Some(rx) = &self.platform_rx {
            while let Ok(ev) = rx.try_recv() {
                pending_platform.push(ev);
            }
        }
        for ev in pending_platform {
            match ev {
                PlatformEvent::TogglePopup { anchor } => {
                    if self.popup_visible {
                        self.hide_popup(app);
                    } else {
                        self.show_popup(app, anchor);
                    }
                }
                PlatformEvent::ShowPopup { anchor } => {
                    self.show_popup(app, anchor);
                }
                PlatformEvent::HidePopup => {
                    if self.popup_visible {
                        self.hide_popup(app);
                    }
                }
                PlatformEvent::OpenSettings => {
                    self.open_settings_window(app);
                }
                PlatformEvent::SyncHolidays => {
                    self.spawn_holiday_sync();
                }
                PlatformEvent::RefreshWeather => {
                    self.spawn_weather_fetch();
                }
                PlatformEvent::CheckReminders => {
                    if self.poll_due_reminders(Utc::now().timestamp()) {
                        self.show_reminder_popup(app, true);
                    } else if self.pending_hide_reminder {
                        self.pending_hide_reminder = false;
                        if self.reminder_popup_visible {
                            self.hide_reminder_popup(app);
                        }
                    }
                }
                PlatformEvent::ToggleTakeover => {
                    self.set_takeover(!self.config.takeover_enabled);
                }
                PlatformEvent::ToggleAutostart => {
                    self.set_autostart_state(!self.config.autostart_enabled);
                }
                PlatformEvent::Quit => {
                    self.flush_diary_to_disk();
                    if let Some(p) = &self.platform {
                        p.shutdown();
                    }
                    app.quit();
                    return;
                }
            }
        }

        let mut pending_worker = Vec::new();
        while let Ok(ev) = self.worker_rx.try_recv() {
            pending_worker.push(ev);
        }
        for ev in pending_worker {
            match ev {
                WorkerEvent::HolidaySynced(Ok(report)) => {
                    self.syncing_holidays = false;
                    let synced_years: Vec<String> = report
                        .synced
                        .iter()
                        .map(|(y, _)| format!("{y}年"))
                        .collect();
                    for (year, entries) in report.synced {
                        self.holidays.merge_year(year, entries);
                    }
                    let _ = self.holidays.save(&self.data_dir.join("holidays.json"));
                    if report.errors.is_empty() {
                        self.config.last_holiday_sync_unix = Some(Utc::now().timestamp());
                        self.persist_config();
                        self.sync_status = format!("同步成功（{}）", synced_years.join("、"));
                    } else {
                        self.sync_status = format!(
                            "部分同步成功（{}），另有年份失败：{}",
                            synced_years.join("、"),
                            report.errors.join("; ")
                        );
                    }
                }
                WorkerEvent::HolidaySynced(Err(err)) => {
                    self.syncing_holidays = false;
                    self.sync_status = format!("同步失败（保留本地数据）：{err}");
                }
                WorkerEvent::WeatherUpdated { req_id, result } => {
                    self.apply_weather_result(req_id, result);
                }
                WorkerEvent::CitiesFound(Ok(cities)) => {
                    self.searching_city = false;
                    if cities.is_empty() {
                        self.weather_status = "未找到匹配城市".to_string();
                    } else {
                        self.weather_status = format!("找到 {} 个城市，点击选择", cities.len());
                    }
                    self.city_results = cities;
                }
                WorkerEvent::CitiesFound(Err(err)) => {
                    self.searching_city = false;
                    self.weather_status = err;
                }
                WorkerEvent::UpdateChecked { manual, result } => {
                    self.apply_update_check_result(manual, result);
                }
                WorkerEvent::UpdateDownloadProgress { downloaded, total } => {
                    self.update_progress = Some((downloaded, total));
                }
                WorkerEvent::UpdateDownloaded(Ok(staged_path)) => {
                    self.downloading_update = false;
                    self.update_progress = None;
                    match launch_replace_and_relaunch(&staged_path) {
                        Ok(()) => {
                            self.flush_diary_to_disk();
                            self.update_error = false;
                            self.update_status = "校验通过，正在重启并应用更新...".to_string();
                            if let Some(p) = &self.platform {
                                p.shutdown();
                            }
                            app.quit();
                            return;
                        }
                        Err(err) => {
                            self.update_error = true;
                            self.update_status = err;
                        }
                    }
                }
                WorkerEvent::UpdateDownloaded(Err(err)) => {
                    self.downloading_update = false;
                    self.update_progress = None;
                    self.update_error = true;
                    self.update_status = err;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weather::{DailyForecast, WeatherKind};
    use cpui::{Context, Offscreen};

    struct CardSnapshotHarness {
        app: CalendarApp,
        now: DateTime<Local>,
    }

    impl App for CardSnapshotHarness {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            self.app.render_calendar_card(ui, self.now);
        }
    }

    struct SettingsDialogSnapshotHarness {
        app: CalendarApp,
    }

    impl App for SettingsDialogSnapshotHarness {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            self.app.render_settings_dialog(ui);
        }
    }

    struct WeatherPopupSnapshotHarness {
        app: CalendarApp,
    }

    impl App for WeatherPopupSnapshotHarness {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            self.app.render_weather_dialog(ui);
        }
    }

    fn write_bmp_32(path: &std::path::Path, width: u32, height: u32, pixels: &[u32]) {
        let row_bytes = width * 4;
        let pixel_bytes = row_bytes * height;
        let file_size = 54 + pixel_bytes;
        let mut buf = Vec::with_capacity(file_size as usize);
        buf.extend_from_slice(b"BM");
        buf.extend_from_slice(&file_size.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&54u32.to_le_bytes());
        buf.extend_from_slice(&40u32.to_le_bytes());
        buf.extend_from_slice(&(width as i32).to_le_bytes());
        buf.extend_from_slice(&(-(height as i32)).to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&32u16.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&pixel_bytes.to_le_bytes());
        buf.extend_from_slice(&2835i32.to_le_bytes());
        buf.extend_from_slice(&2835i32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        for &px in pixels {
            let a = (px >> 24) & 0xFF;
            let r = (px >> 16) & 0xFF;
            let g = (px >> 8) & 0xFF;
            let b = px & 0xFF;
            let bg = 240u32;
            let cr = (r * a + bg * (255 - a)) / 255;
            let cg = (g * a + bg * (255 - a)) / 255;
            let cb = (b * a + bg * (255 - a)) / 255;
            buf.push(cb as u8);
            buf.push(cg as u8);
            buf.push(cr as u8);
            buf.push(255u8);
        }
        std::fs::write(path, buf).unwrap();
    }

    #[test]
    fn embedded_app_icon_bitmap_decodes() {
        let bmp = app_icon_bitmap().expect("app_icon.png must decode");
        assert_eq!(bmp.size(), (64, 64));
    }

    #[test]
    fn compact_card_height_fits_200_percent_1080p_work_area() {
        let (_, total_h) = CalendarApp::total_window_size();
        assert!(
            total_h * 2.0 <= 1000.0,
            "total logical height {total_h} exceeds 1080p@200% work area"
        );
    }

    #[test]
    fn window_show_plan_reuses_and_moves_existing_window_in_place() {
        assert_eq!(plan_window_show(false), WindowShowPlan::OpenNew);
        assert_eq!(plan_window_show(true), WindowShowPlan::ShowAndMoveInPlace);
    }

    #[test]
    fn adjusting_scale_requests_calendar_preview_when_hidden() {
        let mut app = CalendarApp::new(false);
        app.data_dir = std::env::temp_dir().join("rust_calendar_preview_test");
        app.popup_visible = false;
        app.set_calendar_scale(1.3);
        assert!(app.pending_resize_calendar);
        assert!(app.pending_resize_weather);
        assert!(app.pending_resize_day_detail);
        assert!(app.pending_show_calendar_preview);
        assert!((app.config.calendar_scale - 1.3).abs() < 0.001);
        let (w1, h1) = CalendarApp::weather_window_size_for_scale(1.0);
        let (w2, h2) = CalendarApp::weather_window_size_for_scale(1.35);
        assert!(w2 > w1 && h2 > h1);
        let (dw1, dh1) = CalendarApp::day_detail_window_size_for_scale(1.0);
        let (dw2, dh2) = CalendarApp::day_detail_window_size_for_scale(1.35);
        assert!(dw2 > dw1 && dh2 > dh1);
        let (_, ch2) = CalendarApp::total_window_size_for_scale(1.35);
        assert!((dh2 - ch2).abs() < 0.01);
        let _ = std::fs::remove_dir_all(&app.data_dir);
    }

    #[test]
    fn disabling_takeover_forces_tray_icon_on_and_blocks_hiding() {
        let mut app = CalendarApp::new(false);
        app.data_dir = std::env::temp_dir().join("rust_calendar_tray_guard_app");
        app.config.takeover_enabled = true;
        app.config.show_tray_icon = false;

        // Turning off takeover auto-enables tray icon
        app.set_takeover(false);
        assert!(!app.config.takeover_enabled);
        assert!(app.config.show_tray_icon);

        // Attempting to turn off tray icon while takeover is off is blocked
        app.set_tray_visible(false);
        assert!(app.config.show_tray_icon);

        // Re-enabling takeover allows hiding tray icon again
        app.set_takeover(true);
        app.set_tray_visible(false);
        assert!(!app.config.show_tray_icon);
        let _ = std::fs::remove_dir_all(&app.data_dir);
    }

    #[test]
    fn stale_weather_response_is_ignored_after_city_switch() {
        let mut app = CalendarApp::new(false);
        app.data_dir = std::env::temp_dir().join("rust_calendar_stale_weather_test");
        app.weather_req_id = 2;
        app.weather = Some(WeatherData {
            city_name: "上海".into(),
            temp_c: 12,
            kind: WeatherKind::Clear,
            condition_zh: "晴".into(),
            updated_at_unix: 200,
            feels_like_c: None,
            humidity_pct: None,
            wind_kmh: None,
            daily: Vec::new(),
        });

        app.apply_weather_result(
            1,
            Ok(WeatherData {
                city_name: "北京".into(),
                temp_c: 1,
                kind: WeatherKind::Snow,
                condition_zh: "小雪".into(),
                updated_at_unix: 100,
                feels_like_c: None,
                humidity_pct: None,
                wind_kmh: None,
                daily: Vec::new(),
            }),
        );
        assert_eq!(app.weather.as_ref().unwrap().city_name, "上海");
        assert_eq!(app.weather.as_ref().unwrap().temp_c, 12);
    }

    #[test]
    fn update_check_result_sets_available_only_when_newer_and_persists_timestamp() {
        let mut app = CalendarApp::new(false);
        app.data_dir = std::env::temp_dir().join("rust_calendar_update_check_state_test");
        let _ = std::fs::remove_dir_all(&app.data_dir);
        let _ = std::fs::create_dir_all(&app.data_dir);

        let same_ver = crate::updater::ReleaseInfo {
            tag_name: format!("v{}", crate::updater::CURRENT_VERSION),
            version: crate::updater::CURRENT_VERSION.to_string(),
            html_url: "https://github.com/niosn/rust-calendar/releases/tag/v0.3.0".into(),
            body: String::new(),
            exe_download_url:
                "https://github.com/niosn/rust-calendar/releases/download/v0.3.0/rust-calendar.exe"
                    .into(),
            sha256_url: None,
            exe_size_bytes: Some(8_800_000),
        };
        app.apply_update_check_result(true, Ok(same_ver));
        assert!(app.available_update.is_none());
        assert!(app.update_status.contains("最新"));
        assert!(app.config.last_update_check_unix.is_some());

        let newer = crate::updater::ReleaseInfo {
            tag_name: "v99.0.0".into(),
            version: "99.0.0".into(),
            html_url: "https://github.com/niosn/rust-calendar/releases/tag/v99.0.0".into(),
            body: "- 全新版本".into(),
            exe_download_url:
                "https://github.com/niosn/rust-calendar/releases/download/v99.0.0/rust-calendar.exe"
                    .into(),
            sha256_url: None,
            exe_size_bytes: Some(9_000_000),
        };
        app.apply_update_check_result(false, Ok(newer.clone()));
        assert_eq!(app.available_update, Some(newer.clone()));
        assert!(app.update_status.contains("99.0.0"));
        assert!(!app.update_error);

        // Concurrent check finishing mid-download must not overwrite active download state
        app.downloading_update = true;
        app.update_status = "正在下载新版本 v99.0.0...".into();
        app.apply_update_check_result(true, Err("network timeout".into()));
        assert_eq!(app.available_update, Some(newer));
        assert!(app.update_status.contains("正在下载"));
        assert!(!app.update_error);

        // Download cannot start while a check is actively running
        app.downloading_update = false;
        app.checking_update = true;
        app.spawn_update_download();
        assert!(!app.downloading_update);

        let _ = std::fs::remove_dir_all(&app.data_dir);
    }

    #[test]
    fn date_click_toggles_day_detail_and_flushes_diary_without_cross_contamination() {
        let mut app = CalendarApp::new(false);
        app.data_dir = std::env::temp_dir().join("rust_calendar_day_detail_state_test");
        let _ = std::fs::remove_dir_all(&app.data_dir);
        let _ = std::fs::create_dir_all(&app.data_dir);

        let d1 = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 12, 29).unwrap();

        // Clicking d1 opens day detail and selects d1
        app.on_calendar_date_clicked(d1);
        assert_eq!(app.selected_date, d1);
        assert!(app.pending_open_day_detail);
        assert!(!app.pending_hide_day_detail);
        app.pending_open_day_detail = false;
        app.day_detail_visible = true;

        // Typing diary on d1 updates store immediately for red dot
        app.diary_draft = "12月28日完成黄历弹窗".into();
        app.on_diary_draft_changed();
        assert!(app.diaries.has_entry(d1));

        // Switching to d2 flushes d1 to disk and loads empty draft for d2 (no cross-contamination)
        app.on_calendar_date_clicked(d2);
        assert_eq!(app.selected_date, d2);
        assert_eq!(app.diary_draft_date, d2);
        assert_eq!(app.diary_draft, "");
        assert!(app.pending_open_day_detail);
        assert!(app.diaries.has_entry(d1));
        assert!(!app.diaries.has_entry(d2));

        // Reloading from disk confirms d1 persisted cleanly
        let reloaded = crate::diary::DiaryStore::load_or_default(&app.data_dir.join("diaries.json"));
        assert_eq!(reloaded.get(d1), "12月28日完成黄历弹窗");

        // Clicking already-selected d2 while visible toggles close
        app.pending_open_day_detail = false;
        app.on_calendar_date_clicked(d2);
        assert!(app.pending_hide_day_detail);

        // Saving to an unwritable path (directory instead of file) keeps diary_dirty and surfaces error hint
        let bad_dir = app.data_dir.join("diaries_is_a_dir");
        std::fs::create_dir_all(bad_dir.join("diaries.json")).unwrap();
        app.data_dir = bad_dir.clone();
        app.diary_draft_date = d2;
        app.diary_draft = "无法写入测试".into();
        app.on_diary_draft_changed();
        app.flush_diary_to_disk();
        assert!(app.diary_dirty, "failed save must remain dirty");
        assert!(
            app.diary_saved_hint.contains("失败"),
            "expected failure hint, got: {}",
            app.diary_saved_hint
        );

        // Closing popup_window directly schedules side popups to close too
        app.popup_visible = true;
        app.day_detail_visible = true;
        app.weather_popup_visible = true;
        app.pending_hide_day_detail = false;
        app.pending_hide_weather = false;
        app.close_requested(CalendarApp::popup_window());
        assert!(app.pending_hide_day_detail);
        assert!(app.pending_hide_weather);

        let _ = std::fs::remove_dir_all(std::env::temp_dir().join("rust_calendar_day_detail_state_test"));
    }

    #[test]
    fn reminder_lifecycle_validates_queues_snoozes_dismisses_and_repositions() {
        let mut app = CalendarApp::new(false);
        app.data_dir = std::env::temp_dir().join("rust_calendar_reminder_lifecycle_test");
        let _ = std::fs::remove_dir_all(&app.data_dir);
        let _ = std::fs::create_dir_all(&app.data_dir);

        let now = Local.with_ymd_and_hms(2026, 12, 29, 9, 50, 0).unwrap();
        let today = now.date_naive();
        let yesterday = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();

        // Past date rejected
        app.selected_date = yesterday;
        app.reminder_hour_input = "23".into();
        app.reminder_minute_input = "59".into();
        app.reminder_content_draft = "过去日期".into();
        assert!(app.add_reminder_from_inputs(now).is_err());

        // Past time today rejected
        app.selected_date = today;
        app.reminder_hour_input = "09".into();
        app.reminder_minute_input = "50".into();
        app.reminder_content_draft = "当前时间".into();
        assert!(app.add_reminder_from_inputs(now).is_err());

        // Add two future reminders today
        app.reminder_hour_input = "10".into();
        app.reminder_minute_input = "00".into();
        app.reminder_content_draft = "站会".into();
        let id1 = app.add_reminder_from_inputs(now).expect("first add");
        assert!(app.reminder_content_draft.is_empty());

        app.reminder_hour_input = "10".into();
        app.reminder_minute_input = "00".into();
        app.reminder_content_draft = "喝水".into();
        let id2 = app.add_reminder_from_inputs(now).expect("second add");

        // Trigger at 10:00 -> newly triggered once, not re-triggered on duplicate tick
        let t_1000 = Local.with_ymd_and_hms(2026, 12, 29, 10, 0, 0).unwrap().timestamp();
        assert!(app.poll_due_reminders(t_1000));
        app.reminder_popup_visible = true;
        assert!(!app.poll_due_reminders(t_1000 + 1));
        assert_eq!(app.active_due_reminders.len(), 2);
        assert_eq!(app.active_due_reminders[0].id, id1);

        // Invalid custom snooze sets error and leaves queue intact
        app.custom_snooze_value = "0".into();
        app.apply_custom_snooze(t_1000);
        assert!(!app.custom_snooze_error.is_empty());
        assert_eq!(app.active_due_reminders.len(), 2);

        // Valid custom snooze (15 min) advances queue to id2 without closing popup
        app.custom_snooze_value = "15".into();
        app.custom_snooze_unit = CustomSnoozeUnit::Minutes;
        app.apply_custom_snooze(t_1000);
        assert!(app.custom_snooze_error.is_empty());
        assert!(!app.pending_hide_reminder);
        assert_eq!(app.active_due_reminders.len(), 1);
        assert_eq!(app.active_due_reminders[0].id, id2);

        // Changing position while visible queues reposition
        app.set_reminder_popup_position(ReminderPopupPosition::TopLeft);
        assert_eq!(app.config.reminder_popup_position, ReminderPopupPosition::TopLeft);
        assert!(app.pending_reposition_reminder);

        // Dismissing final due item hides popup
        app.dismiss_active_reminder(t_1000);
        assert!(app.pending_hide_reminder);
        assert!(app.active_due_reminders.is_empty());

        // Snoozed id1 triggers again at +15 min
        app.reminder_popup_visible = false;
        app.pending_hide_reminder = false;
        assert!(!app.poll_due_reminders(t_1000 + 15 * 60 - 1));
        assert!(app.poll_due_reminders(t_1000 + 15 * 60));
        assert_eq!(app.active_due_reminders[0].id, id1);

        // Active real alert blocks accidental OS close (prevents 1s reopen+beep loop),
        // while preview mode allows closing cleanly.
        app.reminder_popup_visible = true;
        app.reminder_preview_mode = false;
        assert!(!app.close_requested(CalendarApp::reminder_window()));
        assert!(app.reminder_popup_visible);

        app.reminder_preview_mode = true;
        assert!(app.close_requested(CalendarApp::reminder_window()));
        assert!(!app.reminder_popup_visible);
        assert!(!app.reminder_preview_mode);

        let _ = std::fs::remove_dir_all(&app.data_dir);
    }

    #[test]
    fn render_scaled_card_settings_and_7day_weather_snapshots() {
        let out_dir = std::env::var("CALENDAR_SNAPSHOT_DIR").ok();
        let now = Local.with_ymd_and_hms(2026, 12, 28, 16, 29, 51).unwrap();

        let sample_weather = WeatherData {
            city_name: "北京".into(),
            temp_c: 2,
            kind: WeatherKind::Clear,
            condition_zh: "晴".into(),
            updated_at_unix: 0,
            feels_like_c: Some(-1),
            humidity_pct: Some(42),
            wind_kmh: Some(11.0),
            daily: vec![
                DailyForecast {
                    date: "2026-12-28".into(),
                    kind: WeatherKind::Clear,
                    condition_zh: "晴".into(),
                    temp_min_c: -4,
                    temp_max_c: 5,
                    precip_prob_pct: Some(0),
                },
                DailyForecast {
                    date: "2026-12-29".into(),
                    kind: WeatherKind::PartlyCloudy,
                    condition_zh: "多云".into(),
                    temp_min_c: -5,
                    temp_max_c: 4,
                    precip_prob_pct: Some(10),
                },
                DailyForecast {
                    date: "2026-12-30".into(),
                    kind: WeatherKind::Cloudy,
                    condition_zh: "阴".into(),
                    temp_min_c: -3,
                    temp_max_c: 3,
                    precip_prob_pct: Some(20),
                },
                DailyForecast {
                    date: "2026-12-31".into(),
                    kind: WeatherKind::Rain,
                    condition_zh: "小雨".into(),
                    temp_min_c: -1,
                    temp_max_c: 4,
                    precip_prob_pct: Some(75),
                },
                DailyForecast {
                    date: "2027-01-01".into(),
                    kind: WeatherKind::Snow,
                    condition_zh: "小雪".into(),
                    temp_min_c: -8,
                    temp_max_c: -1,
                    precip_prob_pct: Some(60),
                },
                DailyForecast {
                    date: "2027-01-02".into(),
                    kind: WeatherKind::Clear,
                    condition_zh: "晴".into(),
                    temp_min_c: -6,
                    temp_max_c: 2,
                    precip_prob_pct: Some(0),
                },
                DailyForecast {
                    date: "2027-01-03".into(),
                    kind: WeatherKind::Fog,
                    condition_zh: "雾".into(),
                    temp_min_c: -4,
                    temp_max_c: 4,
                    precip_prob_pct: Some(5),
                },
            ],
        };

        // 1. Scaled calendar card (1.35x)
        let (sw, sh) = CalendarApp::total_window_size_for_scale(1.35);
        let mut cal_app = CalendarApp::new(false);
        cal_app.holidays = HolidayStore::from_embedded();
        cal_app.config.calendar_scale = 1.35;
        cal_app.weather = Some(sample_weather.clone());
        cal_app.view_year = 2026;
        cal_app.view_month = 12;
        cal_app.selected_date = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();

        let preview_theme = cpui::Theme {
            background: cpui::Color::hex(0xEEF1F6),
            ..theme::build_theme()
        };

        let mut target = Offscreen::new(sw, sh, 2.0).unwrap();
        let mut ctx = Context::new(preview_theme);
        let mut harness = CardSnapshotHarness { app: cal_app, now };
        ctx.frame(&mut target, &mut harness);
        let snap = target.snapshot();
        assert!(snap.pixels.iter().any(|&px| px != 0));
        if let Some(dir) = &out_dir {
            let p = PathBuf::from(dir);
            let _ = std::fs::create_dir_all(&p);
            write_bmp_32(&p.join("calendar_scaled_135.bmp"), snap.width, snap.height, &snap.pixels);
        }

        // 2. Settings dialog with size slider & takeover-off tray guard
        for (tag, takeover) in [
            ("settings_v2_normal", true),
            ("settings_v2_tray_locked", false),
        ] {
            let mut s_app = CalendarApp::new(false);
            s_app.config.autostart_enabled = true;
            s_app.config.takeover_enabled = takeover;
            s_app.config.show_tray_icon = true;
            s_app.config.auto_hide_on_blur = true;
            s_app.config.calendar_scale = 1.25;
            s_app.settings_tab = SettingsTab::General;

            let mut st = Offscreen::new(theme::SETTINGS_WIDTH, theme::SETTINGS_HEIGHT, 2.0).unwrap();
            let mut sctx = Context::new(theme::build_settings_theme());
            let mut sharness = SettingsDialogSnapshotHarness { app: s_app };
            sctx.frame(&mut st, &mut sharness);
            let ssnap = st.snapshot();
            assert!(ssnap.pixels.iter().any(|&px| px != 0));
            if let Some(dir) = &out_dir {
                let p = PathBuf::from(dir);
                write_bmp_32(&p.join(format!("{tag}.bmp")), ssnap.width, ssnap.height, &ssnap.pixels);
            }
        }

        // 3. 7-day weather forecast popup (scaled 1.35x to match calendar)
        let (ww, wh) = CalendarApp::weather_window_size_for_scale(1.35);
        let mut w_app = CalendarApp::new(false);
        w_app.config.calendar_scale = 1.35;
        w_app.config.city_name = "北京".into();
        w_app.weather = Some(sample_weather);
        let mut wt = Offscreen::new(ww, wh, 2.0).unwrap();
        let mut wctx = Context::new(preview_theme);
        let mut wharness = WeatherPopupSnapshotHarness { app: w_app };
        wctx.frame(&mut wt, &mut wharness);
        let wsnap = wt.snapshot();
        assert!(wsnap.pixels.iter().any(|&px| px != 0));
        if let Some(dir) = &out_dir {
            let p = PathBuf::from(dir);
            write_bmp_32(&p.join("weather_7day_popup.bmp"), wsnap.width, wsnap.height, &wsnap.pixels);
        }

        // 4. About tab with update available + calendar with subtle update dot
        let sample_release = ReleaseInfo {
            tag_name: "v0.4.0".into(),
            version: "0.4.0".into(),
            html_url: "https://github.com/niosn/rust-calendar/releases/tag/v0.4.0".into(),
            body: "## 更新亮点\n- 支持软件自动检查更新、SHA-256 校验与一键替换重启\n- 优化日历右上角设置按钮与双层悬浮阴影".into(),
            exe_download_url: "https://github.com/niosn/rust-calendar/releases/download/v0.4.0/rust-calendar.exe".into(),
            sha256_url: None,
            exe_size_bytes: Some(8_856_576),
        };
        let mut about_app = CalendarApp::new(false);
        about_app.settings_tab = SettingsTab::About;
        about_app.available_update = Some(sample_release.clone());
        about_app.update_status = "发现新版本 v0.4.0，可一键下载更新".to_string();
        let mut at = Offscreen::new(theme::SETTINGS_WIDTH, theme::SETTINGS_HEIGHT, 2.0).unwrap();
        let mut actx = Context::new(theme::build_settings_theme());
        let mut aharness = SettingsDialogSnapshotHarness { app: about_app };
        actx.frame(&mut at, &mut aharness);
        let asnap = at.snapshot();
        assert!(asnap.pixels.iter().any(|&px| px != 0));
        if let Some(dir) = &out_dir {
            let p = PathBuf::from(dir);
            write_bmp_32(&p.join("about_update_available.bmp"), asnap.width, asnap.height, &asnap.pixels);
        }

        let mut cal_dot_app = CalendarApp::new(false);
        cal_dot_app.holidays = HolidayStore::from_embedded();
        cal_dot_app.config.calendar_scale = 1.35;
        cal_dot_app.available_update = Some(sample_release);
        cal_dot_app.view_year = 2026;
        cal_dot_app.view_month = 12;
        cal_dot_app.selected_date = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        cal_dot_app
            .diaries
            .set(NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(), "艾滋病日记录");
        cal_dot_app
            .diaries
            .set(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap(), "圣诞节聚餐");
        cal_dot_app
            .diaries
            .set(NaiveDate::from_ymd_opt(2026, 12, 28).unwrap(), "今天完成了黄历与日记功能！");
        cal_dot_app
            .diaries
            .set(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(), "新年计划");
        let rem_now = Local.with_ymd_and_hms(2026, 12, 1, 8, 0, 0).unwrap();
        let _ = cal_dot_app.reminders.add(
            NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            10,
            0,
            "会议",
            rem_now,
        );
        let _ = cal_dot_app.reminders.add(
            NaiveDate::from_ymd_opt(2026, 12, 28).unwrap(),
            17,
            30,
            "发版确认",
            rem_now,
        );
        let _ = cal_dot_app.reminders.add(
            NaiveDate::from_ymd_opt(2026, 12, 29).unwrap(),
            14,
            0,
            "评审",
            rem_now,
        );
        if let Ok(done_id) = cal_dot_app.reminders.add(
            NaiveDate::from_ymd_opt(2026, 12, 30).unwrap(),
            9,
            0,
            "已完成事项",
            rem_now,
        ) {
            cal_dot_app.reminders.dismiss(done_id);
        }
        let _ = cal_dot_app.reminders.add(
            NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
            10,
            0,
            "元旦出行",
            rem_now,
        );
        let mut dt = Offscreen::new(sw, sh, 2.0).unwrap();
        let mut dctx = Context::new(preview_theme);
        let mut dharness = CardSnapshotHarness { app: cal_dot_app, now };
        dctx.frame(&mut dt, &mut dharness);
        let dsnap = dt.snapshot();
        assert!(dsnap.pixels.iter().any(|&px| px != 0));
        if let Some(dir) = &out_dir {
            let p = PathBuf::from(dir);
            write_bmp_32(&p.join("calendar_with_diary_dot.bmp"), dsnap.width, dsnap.height, &dsnap.pixels);
        }

        // 5. Day Detail (Almanac + Diary) side popup
        struct DayDetailSnapshotHarness {
            app: CalendarApp,
        }
        impl App for DayDetailSnapshotHarness {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                self.app.render_day_detail_dialog(ui);
            }
        }
        let (dw, dh) = CalendarApp::day_detail_window_size_for_scale(1.35);
        let mut dd_app = CalendarApp::new(false);
        dd_app.config.calendar_scale = 1.35;
        dd_app.holidays = HolidayStore::from_embedded();
        let dec28 = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        dd_app.selected_date = dec28;
        dd_app.diary_draft_date = dec28;
        dd_app.diary_draft = "今天上线了黄历侧边浮窗与简易日记功能，支持自动保存和红点提醒。".into();
        dd_app.diary_saved_hint = "已保存".into();
        let mut ddt = Offscreen::new(dw, dh, 2.0).unwrap();
        let mut ddctx = Context::new(preview_theme);
        let mut ddharness = DayDetailSnapshotHarness { app: dd_app };
        ddctx.frame(&mut ddt, &mut ddharness);
        let ddsnap = ddt.snapshot();
        assert!(ddsnap.pixels.iter().any(|&px| px != 0));
        if let Some(dir) = &out_dir {
            let p = PathBuf::from(dir);
            write_bmp_32(&p.join("day_detail_popup.bmp"), ddsnap.width, ddsnap.height, &ddsnap.pixels);
        }

        // 6. Reminder alert popup snapshot
        struct ReminderAlertSnapshotHarness {
            app: CalendarApp,
        }
        impl App for ReminderAlertSnapshotHarness {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                self.app.render_reminder_dialog(ui);
            }
        }
        let (rw, rh) = CalendarApp::reminder_window_size();
        let mut rem_app = CalendarApp::new(false);
        rem_app.active_due_reminders = vec![
            ReminderItem {
                id: 1,
                date: "2026-12-29".into(),
                hour: 10,
                minute: 30,
                content: "产品评审会议：同步本周日历更新进度与下阶段排期。".into(),
                snoozed_until_unix: None,
                dismissed: false,
            },
            ReminderItem {
                id: 2,
                date: "2026-12-29".into(),
                hour: 10,
                minute: 30,
                content: "喝水休息 5 分钟".into(),
                snoozed_until_unix: None,
                dismissed: false,
            },
        ];
        rem_app.custom_snooze_value = "15".into();
        let mut rt = Offscreen::new(rw, rh, 2.0).unwrap();
        let mut rctx = Context::new(preview_theme);
        let mut rharness = ReminderAlertSnapshotHarness { app: rem_app };
        rctx.frame(&mut rt, &mut rharness);
        let rsnap = rt.snapshot();
        assert!(rsnap.pixels.iter().any(|&px| px != 0));
        if let Some(dir) = &out_dir {
            let p = PathBuf::from(dir);
            write_bmp_32(&p.join("reminder_alert_popup.bmp"), rsnap.width, rsnap.height, &rsnap.pixels);
        }
    }
}
