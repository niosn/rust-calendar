pub mod grid;
pub mod header;
pub mod settings;
pub mod theme;
pub mod toolbar;
pub mod weather_popup;

use crate::calendar::{build_month_grid, shift_month};
use crate::config::{AppConfig, app_data_dir, clamp_calendar_scale, load_config, save_config};
use crate::holiday::HolidayStore;
use crate::holiday::sync::{SyncReport, sync_years};
use crate::platform::autostart::{is_autostart_enabled, set_autostart};
use crate::platform::{
    PlatformEvent, PlatformHandle, PlatformInitOptions, RectPx, compute_popup_position,
    compute_weather_popup_position, start_platform,
};
use crate::ui::header::{HeaderAction, render_header};
use crate::ui::settings::{SettingsAction, SettingsTab, SettingsViewState, render_settings_window};
use crate::ui::toolbar::{ToolbarAction, render_month_picker, render_toolbar};
use crate::ui::weather_popup::{WeatherPopupAction, render_weather_popup};
use crate::weather::client::{fetch_weather, search_cities};
use crate::weather::{CityResult, WeatherData, load_weather_cache, save_weather_cache};
use chrono::{DateTime, Datelike, Local, NaiveDate, TimeZone, Utc};
use cpui::{App, AppControl, Bitmap, IconName, Key, Options, Style, Ui, Waker, Window};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

const POPUP_WINDOW_NAME: &str = "rust_calendar_popup";
const POPUP_WINDOW_TITLE: &str = "Rust 日历";
const SETTINGS_WINDOW_NAME: &str = "rust_calendar_settings";
const SETTINGS_WINDOW_TITLE: &str = "Rust 日历 - 软件设置";
const WEATHER_WINDOW_NAME: &str = "rust_calendar_weather";
const WEATHER_WINDOW_TITLE: &str = "Rust 日历 - 7日天气";
const WEATHER_REFRESH_SECS: u64 = 30 * 60;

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

enum WorkerEvent {
    HolidaySynced(Result<SyncReport, String>),
    WeatherUpdated {
        req_id: u64,
        result: Result<WeatherData, String>,
    },
    CitiesFound(Result<Vec<CityResult>, String>),
}

pub struct CalendarApp {
    data_dir: PathBuf,
    config: AppConfig,
    holidays: HolidayStore,
    weather: Option<WeatherData>,
    app_icon: Option<Bitmap>,
    view_year: i32,
    view_month: u32,
    selected_date: NaiveDate,
    last_known_today: NaiveDate,
    picker_year: i32,
    body_mode: CalendarBodyMode,
    settings_tab: SettingsTab,

    // Async UI status
    syncing_holidays: bool,
    sync_status: String,
    weather_status: String,
    system_status: String,
    weather_req_id: u64,
    city_query: String,
    city_results: Vec<CityResult>,
    searching_city: bool,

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
    pending_hide: bool,
    pending_open_settings: bool,
    pending_toggle_weather: bool,
    pending_hide_weather: bool,
    pending_resize_calendar: bool,
    pending_show_calendar_preview: bool,
    pending_quit: bool,
    pending_phys_pos: Option<(i32, i32)>,
    pending_weather_phys_pos: Option<(i32, i32)>,
}

impl CalendarApp {
    pub fn new(show_on_start: bool) -> Self {
        let data_dir = app_data_dir();
        let config_path = data_dir.join("config.json");
        let holiday_path = data_dir.join("holidays.json");
        let weather_path = data_dir.join("weather.json");

        let mut config = load_config(&config_path);
        config.autostart_enabled = is_autostart_enabled();

        let holidays = HolidayStore::load_or_default(&holiday_path);
        let weather = load_weather_cache(&weather_path).filter(|w| w.city_name == config.city_name);
        let today = Local::now().date_naive();
        let (worker_tx, worker_rx) = channel();

        Self {
            data_dir,
            config,
            holidays,
            weather,
            app_icon: app_icon_bitmap(),
            view_year: today.year(),
            view_month: today.month(),
            selected_date: today,
            last_known_today: today,
            picker_year: today.year(),
            body_mode: CalendarBodyMode::Calendar,
            settings_tab: SettingsTab::General,
            syncing_holidays: false,
            sync_status: String::new(),
            weather_status: String::new(),
            system_status: String::new(),
            weather_req_id: 0,
            city_query: String::new(),
            city_results: Vec::new(),
            searching_city: false,
            platform: None,
            platform_rx: None,
            worker_tx,
            worker_rx,
            waker: None,
            show_on_start,
            initialized: false,
            popup_visible: false,
            weather_popup_visible: false,
            pending_hide: false,
            pending_open_settings: false,
            pending_toggle_weather: false,
            pending_hide_weather: false,
            pending_resize_calendar: false,
            pending_show_calendar_preview: false,
            pending_quit: false,
            pending_phys_pos: None,
            pending_weather_phys_pos: None,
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

    fn weather_window_size() -> (f32, f32) {
        (
            theme::WEATHER_POPUP_WIDTH + theme::WINDOW_MARGIN * 2.0,
            theme::WEATHER_POPUP_HEIGHT + theme::WINDOW_MARGIN * 2.0,
        )
    }

    fn persist_config(&self) {
        let _ = save_config(&self.data_dir.join("config.json"), &self.config);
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

    fn show_weather_popup(&mut self, app: &mut AppControl<'_>) {
        if self.weather.as_ref().is_none_or(|w| w.daily.is_empty()) {
            self.spawn_weather_fetch();
        }

        let (ww, wh) = Self::weather_window_size();
        let cal_rect = self
            .platform
            .as_ref()
            .and_then(|p| p.current_calendar_popup_rect());

        let (logical_pos, phys_pos, fallback_phys_rect) = if let Some(cal) = cal_rect {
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
            let phys_w = (ww as f64 * dpi).round() as i32;
            let phys_h = (wh as f64 * dpi).round() as i32;
            let gap = -(theme::WINDOW_MARGIN as f64 * dpi).round() as i32;
            let (px, py) = compute_weather_popup_position(cal, work, phys_w, phys_h, gap);
            let lx = (px as f64 / dpi) as f32;
            let ly = (py as f64 / dpi) as f32;
            (
                Some((lx, ly)),
                Some((px, py)),
                Some(RectPx {
                    left: px,
                    top: py,
                    right: px + phys_w,
                    bottom: py + phys_h,
                }),
            )
        } else {
            (None, None, None)
        };

        let win = Self::weather_window();
        match plan_window_show(app.windows().contains(&win)) {
            WindowShowPlan::ShowAndMoveInPlace => {
                app.show_window(win);
                app.focus_window(win);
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

    fn hide_weather_popup(&mut self, app: &mut AppControl<'_>) {
        let win = Self::weather_window();
        if app.windows().contains(&win) {
            app.hide_window(win);
        }
        self.weather_popup_visible = false;
        self.pending_weather_phys_pos = None;
        if let Some(p) = &self.platform {
            p.set_weather_popup_state(false, None);
        }
    }

    fn hide_popup(&mut self, app: &mut AppControl<'_>) {
        self.hide_weather_popup(app);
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
                                if let Some(clicked) = grid::render_calendar_grid(ui, &grid, scale)
                                {
                                    self.selected_date = clicked;
                                    self.view_year = clicked.year();
                                    self.view_month = clicked.month();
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
                                    }
                                    self.body_mode = CalendarBodyMode::Calendar;
                                }
                            }
                        });

                        });

                        let corner_inset = 10.0 * scale;
                        let btn_size = 24.0 * scale;
                        let (_, settings_resp) = ui
                            .container(
                                Style::row()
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
                app_icon: app_icon.as_ref(),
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
            SettingsAction::QuitApp => {
                self.pending_quit = true;
                if let Some(waker) = &self.waker {
                    waker.wake();
                }
            }
        }
    }

    fn render_weather_dialog(&mut self, ui: &mut Ui<'_>) {
        if let Some((px, py)) = self.pending_weather_phys_pos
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
        match render_weather_popup(ui, &self.config.city_name, self.weather.as_ref(), today) {
            WeatherPopupAction::None => {}
            WeatherPopupAction::Refresh => self.spawn_weather_fetch(),
            WeatherPopupAction::Close => {
                self.pending_hide_weather = true;
                if let Some(waker) = &self.waker {
                    waker.wake();
                }
            }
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
        }

        if ui.key_pressed(Key::Escape) {
            if self.weather_popup_visible {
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
            self.popup_visible = false;
            self.pending_phys_pos = None;
            if let Some(p) = &self.platform {
                p.set_suppress_outside_hide(false);
                p.set_popup_state(false, None);
            }
        } else if window == Self::weather_window() {
            self.weather_popup_visible = false;
            self.pending_weather_phys_pos = None;
            if let Some(p) = &self.platform {
                p.set_weather_popup_state(false, None);
            }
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

            let timer_tx = plat_tx;
            let timer_waker = waker;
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

            if HolidayStore::needs_auto_sync(
                self.config.last_holiday_sync_unix,
                Utc::now().timestamp(),
            ) {
                self.spawn_holiday_sync();
            }
            self.spawn_weather_fetch();

            if self.show_on_start {
                self.show_popup(app, None);
            }
        }

        if self.pending_quit {
            self.pending_quit = false;
            if let Some(p) = &self.platform {
                p.shutdown();
            }
            app.quit();
            return;
        }

        if self.pending_hide_weather {
            self.pending_hide_weather = false;
            if self.weather_popup_visible {
                self.hide_weather_popup(app);
            }
        }

        if self.pending_toggle_weather {
            self.pending_toggle_weather = false;
            if self.weather_popup_visible {
                self.hide_weather_popup(app);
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
                PlatformEvent::ToggleTakeover => {
                    self.set_takeover(!self.config.takeover_enabled);
                }
                PlatformEvent::ToggleAutostart => {
                    self.set_autostart_state(!self.config.autostart_enabled);
                }
                PlatformEvent::Quit => {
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
        assert!(app.pending_show_calendar_preview);
        assert!((app.config.calendar_scale - 1.3).abs() < 0.001);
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

        // 3. 7-day weather forecast popup
        let (ww, wh) = CalendarApp::weather_window_size();
        let mut w_app = CalendarApp::new(false);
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
    }
}
