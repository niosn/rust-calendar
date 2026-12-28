pub mod grid;
pub mod header;
pub mod settings;
pub mod theme;
pub mod toolbar;

use crate::calendar::{build_month_grid, shift_month};
use crate::config::{AppConfig, app_data_dir, load_config, save_config};
use crate::holiday::HolidayStore;
use crate::holiday::sync::{SyncReport, sync_years};
use crate::platform::autostart::{is_autostart_enabled, set_autostart};
use crate::platform::{
    PlatformEvent, PlatformHandle, RectPx, compute_popup_position, start_platform,
};
use crate::ui::header::{HeaderAction, render_header};
use crate::ui::settings::{SettingsAction, SettingsViewState, render_settings};
use crate::ui::toolbar::{ToolbarAction, render_month_picker, render_toolbar};
use crate::weather::client::{fetch_weather, search_cities};
use crate::weather::{CityResult, WeatherData, load_weather_cache, save_weather_cache};
use chrono::{DateTime, Datelike, Local, NaiveDate, TimeZone, Utc};
use cpui::{App, AppControl, Color, Key, Options, Style, Ui, Waker, Window};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

const POPUP_WINDOW_NAME: &str = "rust_calendar_popup";
const POPUP_WINDOW_TITLE: &str = "Rust 日历";
const WEATHER_REFRESH_SECS: u64 = 30 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    Calendar,
    MonthPicker,
    Settings,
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
    view_year: i32,
    view_month: u32,
    selected_date: NaiveDate,
    last_known_today: NaiveDate,
    picker_year: i32,
    view_mode: ViewMode,

    // Async UI status
    syncing_holidays: bool,
    sync_status: String,
    weather_status: String,
    system_status: String,
    weather_req_id: u64,
    city_query: String,
    city_results: Vec<CityResult>,
    searching_city: bool,
    settings_input_focused: bool,

    // Platform & worker channels
    platform: Option<PlatformHandle>,
    platform_rx: Option<Receiver<PlatformEvent>>,
    worker_tx: Sender<WorkerEvent>,
    worker_rx: Receiver<WorkerEvent>,
    waker: Option<Waker>,
    show_on_start: bool,
    initialized: bool,
    popup_visible: bool,
    pending_hide: bool,
    pending_phys_pos: Option<(i32, i32)>,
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
        let weather = load_weather_cache(&weather_path)
            .filter(|w| w.city_name == config.city_name);
        let today = Local::now().date_naive();
        let (worker_tx, worker_rx) = channel();

        Self {
            data_dir,
            config,
            holidays,
            weather,
            view_year: today.year(),
            view_month: today.month(),
            selected_date: today,
            last_known_today: today,
            picker_year: today.year(),
            view_mode: ViewMode::Calendar,
            syncing_holidays: false,
            sync_status: String::new(),
            weather_status: String::new(),
            system_status: String::new(),
            weather_req_id: 0,
            city_query: String::new(),
            city_results: Vec::new(),
            searching_city: false,
            settings_input_focused: false,
            platform: None,
            platform_rx: None,
            worker_tx,
            worker_rx,
            waker: None,
            show_on_start,
            initialized: false,
            popup_visible: false,
            pending_hide: false,
            pending_phys_pos: None,
        }
    }

    fn popup_window() -> Window {
        Window::named(POPUP_WINDOW_NAME)
    }

    pub fn total_window_size() -> (f32, f32) {
        (
            theme::CARD_WIDTH + theme::WINDOW_MARGIN * 2.0,
            theme::CARD_HEIGHT + theme::WINDOW_MARGIN * 2.0,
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
                self.weather_status =
                    format!("{} · {} {}°C", data.city_name, data.condition_zh, data.temp_c);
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

    fn show_popup(&mut self, app: &mut AppControl<'_>, anchor: Option<RectPx>) {
        let today = Local::now().date_naive();
        if today != self.last_known_today {
            self.last_known_today = today;
            self.view_year = today.year();
            self.view_month = today.month();
            self.selected_date = today;
            self.picker_year = today.year();
        }

        let (win_w, base_win_h) = Self::total_window_size();
        let anchor_info = self
            .platform
            .as_ref()
            .and_then(|p| p.anchor_info_for(anchor));

        let (win_h, logical_pos, phys_pos, fallback_phys_rect) =
            if let Some((clock, work, dpi)) = anchor_info {
                let max_logical_h = ((work.height() as f64 / dpi) - 8.0).max(320.0) as f32;
                let clamped_h = base_win_h.min(max_logical_h);
                let phys_w = (win_w as f64 * dpi).round() as i32;
                let phys_h = (clamped_h as f64 * dpi).round() as i32;
                let gap = (6.0 * dpi).round() as i32;
                let (px, py) = compute_popup_position(clock, work, phys_w, phys_h, gap);
                let lx = (px as f64 / dpi) as f32;
                let ly = (py as f64 / dpi) as f32;
                (
                    clamped_h,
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
                (base_win_h, None, None, None)
            };

        let win = Self::popup_window();
        match plan_window_show(app.windows().contains(&win)) {
            WindowShowPlan::ShowAndMoveInPlace => {
                app.show_window(win);
                app.focus_window(win);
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
                    .focused(true)
                    .visible(true)
                    .theme(theme::build_theme());
                if let Some((lx, ly)) = logical_pos {
                    opts = opts.position(lx, ly);
                } else {
                    opts = opts.centered();
                }
                app.open_window(win, opts);
                app.focus_window(win);
                // Snap newly created HWND to exact physical pixels once created
                self.pending_phys_pos = phys_pos;
                if let Some(p) = &self.platform {
                    p.set_popup_state(true, fallback_phys_rect);
                }
            }
        }

        self.popup_visible = true;
    }

    fn hide_popup(&mut self, app: &mut AppControl<'_>) {
        let win = Self::popup_window();
        if app.windows().contains(&win) {
            app.hide_window(win);
        }
        self.popup_visible = false;
        self.pending_phys_pos = None;
        self.settings_input_focused = false;
        if self.view_mode == ViewMode::MonthPicker {
            self.view_mode = ViewMode::Calendar;
        }
        if let Some(p) = &self.platform {
            p.set_suppress_outside_hide(false);
            p.set_popup_state(false, None);
        }
    }

    fn set_takeover(&mut self, enabled: bool) {
        self.config.takeover_enabled = enabled;
        self.system_status.clear();
        self.persist_config();
        if let Some(p) = &self.platform {
            p.set_takeover_enabled(enabled);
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

    fn render_card_body(&mut self, ui: &mut Ui<'_>, now: DateTime<Local>) {
        let today = now.date_naive();
        let mut input_focused = false;

        ui.container(Style::column().fill().p(theme::WINDOW_MARGIN))
            .children(|ui| {
                ui.container(
                    Style::column()
                        .fill()
                        .bg(theme::BG_CARD)
                        .rounded(16)
                        .border(1, theme::BORDER_CARD)
                        .shadow(10, 2, Color::hex(0x0F172A).alpha(0.14))
                        .overflow_hidden(),
                )
                .children(|ui| {
                    if render_header(ui, now, self.weather.as_ref()) == HeaderAction::RefreshWeather
                    {
                        self.spawn_weather_fetch();
                    }

                    ui.container(Style::row().w_fill().px(20)).children(|ui| {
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
                        self.view_mode == ViewMode::Settings,
                        self.view_mode == ViewMode::MonthPicker,
                    );

                    match toolbar_action {
                        ToolbarAction::None => {}
                        ToolbarAction::ToggleMonthPicker => {
                            if self.view_mode == ViewMode::MonthPicker {
                                self.view_mode = ViewMode::Calendar;
                            } else {
                                self.picker_year = self.view_year;
                                self.view_mode = ViewMode::MonthPicker;
                            }
                        }
                        ToolbarAction::GoToday => {
                            self.view_year = today.year();
                            self.view_month = today.month();
                            self.selected_date = today;
                            self.view_mode = ViewMode::Calendar;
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
                        ToolbarAction::ToggleSettings => {
                            self.view_mode = if self.view_mode == ViewMode::Settings {
                                ViewMode::Calendar
                            } else {
                                ViewMode::Settings
                            };
                        }
                    }

                    match self.view_mode {
                        ViewMode::Calendar => {
                            let grid = build_month_grid(
                                self.view_year,
                                self.view_month,
                                today,
                                self.selected_date,
                                &self.holidays,
                            );
                            if let Some(clicked) = grid::render_calendar_grid(ui, &grid) {
                                self.selected_date = clicked;
                            }
                        }
                        ViewMode::MonthPicker => {
                            if let Some((y, m)) = render_month_picker(
                                ui,
                                &mut self.picker_year,
                                self.view_year,
                                self.view_month,
                            ) {
                                let (_, _, clamped_day) =
                                    shift_month(y, m, self.selected_date.day(), 0);
                                self.view_year = y;
                                self.view_month = m;
                                if let Some(d) = NaiveDate::from_ymd_opt(y, m, clamped_day) {
                                    self.selected_date = d;
                                }
                                self.view_mode = ViewMode::Calendar;
                            }
                        }
                        ViewMode::Settings => {
                            let covered = self.holidays.covered_years();
                            let last_sync_label = self.format_last_sync();
                            let city_name = self.config.city_name.clone();
                            let sync_status = self.sync_status.clone();
                            let weather_status = self.weather_status.clone();
                            let system_status = self.system_status.clone();
                            let city_results = self.city_results.clone();

                            let out = render_settings(
                                ui,
                                SettingsViewState {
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
                                    takeover_enabled: self.config.takeover_enabled,
                                    autostart_enabled: self.config.autostart_enabled,
                                },
                            );
                            input_focused = out.input_focused;

                            match out.action {
                                SettingsAction::None => {}
                                SettingsAction::Back => self.view_mode = ViewMode::Calendar,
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
                                SettingsAction::ToggleTakeover(on) => self.set_takeover(on),
                                SettingsAction::ToggleAutostart(on) => {
                                    self.set_autostart_state(on)
                                }
                            }
                        }
                    }
                });
            });

        if input_focused != self.settings_input_focused {
            self.settings_input_focused = input_focused;
            if let Some(p) = &self.platform {
                p.set_suppress_outside_hide(input_focused);
            }
        }
    }
}

impl App for CalendarApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        // Snap newly opened popup HWND to exact physical coordinates on mixed-DPI multi-monitor setups
        if let Some((px, py)) = self.pending_phys_pos
            && let Some(p) = &self.platform
            && p.reposition_popup_window(POPUP_WINDOW_TITLE, px, py).is_some()
        {
            self.pending_phys_pos = None;
        }

        if ui.key_pressed(Key::Escape) && !self.settings_input_focused {
            if self.view_mode != ViewMode::Calendar {
                self.view_mode = ViewMode::Calendar;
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
        self.render_card_body(ui, now);
    }

    fn close_requested(&mut self, _window: Window) -> bool {
        self.popup_visible = false;
        self.pending_phys_pos = None;
        if let Some(p) = &self.platform {
            p.set_suppress_outside_hide(false);
            p.set_popup_state(false, None);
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
                self.config.takeover_enabled,
                self.config.autostart_enabled,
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

        if self.pending_hide {
            self.pending_hide = false;
            if self.popup_visible {
                self.hide_popup(app);
            }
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
    use crate::weather::WeatherKind;
    use cpui::{Context, Offscreen};

    struct CardSnapshotHarness {
        app: CalendarApp,
        now: DateTime<Local>,
    }

    impl App for CardSnapshotHarness {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            self.app.render_card_body(ui, self.now);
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
        });

        app.apply_weather_result(
            1,
            Ok(WeatherData {
                city_name: "北京".into(),
                temp_c: 1,
                kind: WeatherKind::Snow,
                condition_zh: "小雪".into(),
                updated_at_unix: 100,
            }),
        );
        assert_eq!(app.weather.as_ref().unwrap().city_name, "上海");
        assert_eq!(app.weather.as_ref().unwrap().temp_c, 12);
    }

    #[test]
    fn render_full_card_offscreen_snapshots() {
        let (w, h) = CalendarApp::total_window_size();
        let out_dir = std::env::var("CALENDAR_SNAPSHOT_DIR").ok();
        let now = Local.with_ymd_and_hms(2026, 12, 28, 16, 29, 51).unwrap();

        let cases = [
            ("2026_12", 2026, 12, 28, ViewMode::Calendar, false),
            ("2027_01", 2027, 1, 28, ViewMode::Calendar, false),
            ("2027_02", 2027, 2, 28, ViewMode::Calendar, false),
            ("settings_crowded", 2026, 12, 28, ViewMode::Settings, true),
        ];

        for (tag, y, m, d, mode, with_cities) in cases {
            let mut app = CalendarApp::new(false);
            app.holidays = HolidayStore::from_embedded();
            app.weather = Some(WeatherData {
                city_name: "北京".into(),
                temp_c: 2,
                kind: WeatherKind::Clear,
                condition_zh: "晴".into(),
                updated_at_unix: 0,
            });
            app.view_year = y;
            app.view_month = m;
            app.selected_date = NaiveDate::from_ymd_opt(y, m, d).unwrap();
            app.view_mode = mode;
            if with_cities {
                app.sync_status = "同步成功（2026年、2027年）".into();
                app.weather_status = "找到 3 个城市，点击选择".into();
                app.system_status = "开机自启状态正常".into();
                app.city_results = vec![
                    CityResult {
                        name: "上海".into(),
                        admin1: "上海市".into(),
                        country: "中国".into(),
                        latitude: 31.23,
                        longitude: 121.47,
                    },
                    CityResult {
                        name: "深圳".into(),
                        admin1: "广东省".into(),
                        country: "中国".into(),
                        latitude: 22.54,
                        longitude: 114.05,
                    },
                    CityResult {
                        name: "杭州".into(),
                        admin1: "浙江省".into(),
                        country: "中国".into(),
                        latitude: 30.27,
                        longitude: 120.15,
                    },
                ];
            }

            let mut target = Offscreen::new(w, h, 2.0).unwrap();
            let mut ctx = Context::new(theme::build_theme());
            let mut harness = CardSnapshotHarness { app, now };
            ctx.frame(&mut target, &mut harness);
            let snap = target.snapshot();
            assert_eq!(snap.width, (w * 2.0) as u32);
            assert_eq!(snap.height, (h * 2.0) as u32);
            assert!(snap.pixels.iter().any(|&px| px != 0));

            if let Some(dir) = &out_dir {
                let p = PathBuf::from(dir);
                let _ = std::fs::create_dir_all(&p);
                write_bmp_32(&p.join(format!("{tag}.bmp")), snap.width, snap.height, &snap.pixels);
            }
        }
    }
}
