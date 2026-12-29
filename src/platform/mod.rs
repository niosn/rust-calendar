pub mod autostart;
#[cfg(windows)]
pub mod win32_hook;
#[cfg(windows)]
pub mod win32_tray;

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RectPx {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl RectPx {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    pub fn width(&self) -> i32 {
        self.right - self.left
    }

    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
}

/// Computes the fallback clock bounding box inside `TrayNotifyWnd` on Windows 11
/// when neither `TrayClockWClass` nor `ClockButton` is directly exposed, scaling
/// with DPI and excluding the far-right Show Desktop sliver.
pub fn fallback_win11_clock_rect(notify_rect: RectPx, dpi_scale: f64) -> RectPx {
    let scale = dpi_scale.max(1.0);
    let show_desktop_inset = (6.0 * scale).round() as i32;
    let clock_width = (96.0 * scale).round() as i32;
    let right = (notify_rect.right - show_desktop_inset).max(notify_rect.left);
    let left = (right - clock_width).max(notify_rect.left);
    RectPx {
        left,
        top: notify_rect.top,
        right,
        bottom: notify_rect.bottom,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookEmit {
    ToggleClock,
    HideOutside,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookDecision {
    PassThrough,
    SwallowOnly,
    SwallowAndEmit(HookEmit),
    PassAndEmit(HookEmit),
}

#[derive(Debug, Default)]
pub struct ClockClickTracker {
    pressed_on_clock: bool,
}

impl ClockClickTracker {
    pub fn reset(&mut self) {
        self.pressed_on_clock = false;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn on_left_down(
        &mut self,
        x: i32,
        y: i32,
        popup_visible: bool,
        shift_held: bool,
        suppress_outside_hide: bool,
        clock_rect: Option<RectPx>,
        popup_rect: Option<RectPx>,
        weather_popup_rect: Option<RectPx>,
        tray_icon_rect: Option<RectPx>,
    ) -> HookDecision {
        let on_clock = clock_rect.is_some_and(|r| r.contains(x, y));
        if on_clock && !shift_held {
            self.pressed_on_clock = true;
            return HookDecision::SwallowOnly;
        }
        self.pressed_on_clock = false;

        if popup_visible && !suppress_outside_hide {
            let inside_popup = popup_rect.is_some_and(|r| r.contains(x, y));
            let inside_weather = weather_popup_rect.is_some_and(|r| r.contains(x, y));
            let on_tray_icon = tray_icon_rect.is_some_and(|r| r.contains(x, y));
            if !inside_popup && !inside_weather && !on_tray_icon {
                return HookDecision::PassAndEmit(HookEmit::HideOutside);
            }
        }
        HookDecision::PassThrough
    }

    pub fn on_left_up(
        &mut self,
        x: i32,
        y: i32,
        _popup_visible: bool,
        shift_held: bool,
        clock_rect: Option<RectPx>,
        _popup_rect: Option<RectPx>,
    ) -> HookDecision {
        if self.pressed_on_clock {
            self.pressed_on_clock = false;
            if !shift_held && clock_rect.is_some_and(|r| r.contains(x, y)) {
                return HookDecision::SwallowAndEmit(HookEmit::ToggleClock);
            }
            return HookDecision::SwallowOnly;
        }
        HookDecision::PassThrough
    }

    #[allow(clippy::too_many_arguments)]
    pub fn on_other_button_down(
        &mut self,
        x: i32,
        y: i32,
        popup_visible: bool,
        suppress_outside_hide: bool,
        clock_rect: Option<RectPx>,
        popup_rect: Option<RectPx>,
        weather_popup_rect: Option<RectPx>,
        tray_icon_rect: Option<RectPx>,
    ) -> HookDecision {
        self.pressed_on_clock = false;
        if popup_visible && !suppress_outside_hide {
            let inside_popup = popup_rect.is_some_and(|r| r.contains(x, y));
            let inside_weather = weather_popup_rect.is_some_and(|r| r.contains(x, y));
            let on_clock = clock_rect.is_some_and(|r| r.contains(x, y));
            let on_tray_icon = tray_icon_rect.is_some_and(|r| r.contains(x, y));
            if !inside_popup && !inside_weather && !on_clock && !on_tray_icon {
                return HookDecision::PassAndEmit(HookEmit::HideOutside);
            }
        }
        HookDecision::PassThrough
    }
}

#[derive(Debug, Clone)]
pub enum PlatformEvent {
    TogglePopup { anchor: Option<RectPx> },
    ShowPopup { anchor: Option<RectPx> },
    HidePopup,
    OpenSettings,
    SyncHolidays,
    RefreshWeather,
    CheckReminders,
    ToggleTakeover,
    ToggleAutostart,
    Quit,
}

#[derive(Debug, Clone, Copy)]
pub struct PlatformInitOptions {
    pub takeover_enabled: bool,
    pub autostart_enabled: bool,
    pub show_tray_icon: bool,
    pub auto_hide_on_blur: bool,
}

pub(crate) struct PlatformSharedState {
    pub takeover_enabled: AtomicBool,
    pub autostart_checked: AtomicBool,
    pub tray_icon_visible: AtomicBool,
    pub auto_hide_on_blur: AtomicBool,
    pub popup_visible: AtomicBool,
    pub suppress_outside_hide: AtomicBool,
    pub last_show_ms: AtomicU64,
    pub popup_rect: Mutex<Option<RectPx>>,
    pub weather_popup_rect: Mutex<Option<RectPx>>,
    pub clock_rects: Mutex<Vec<RectPx>>,
    pub tray_icon_rect: Mutex<Option<RectPx>>,
    pub tracker: Mutex<ClockClickTracker>,
    pub sender: Sender<PlatformEvent>,
    pub waker: cpui::Waker,
    pub thread_id: AtomicU32,
    pub tray_hwnd: AtomicUsize,
}

impl PlatformSharedState {
    pub fn emit(&self, event: PlatformEvent) {
        let _ = self.sender.send(event);
        self.waker.wake();
    }
}

pub(crate) fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Clone)]
pub struct PlatformHandle {
    shared: Arc<PlatformSharedState>,
    join_handle: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl PlatformHandle {
    pub fn set_takeover_enabled(&self, enabled: bool) {
        self.shared.takeover_enabled.store(enabled, Ordering::SeqCst);
        if !enabled && let Ok(mut tracker) = self.shared.tracker.lock() {
            tracker.reset();
        }
    }

    pub fn set_autostart_checked(&self, enabled: bool) {
        self.shared
            .autostart_checked
            .store(enabled, Ordering::SeqCst);
    }

    pub fn set_auto_hide_on_blur(&self, enabled: bool) {
        self.shared
            .auto_hide_on_blur
            .store(enabled, Ordering::SeqCst);
    }

    pub fn set_tray_icon_visible(&self, visible: bool) {
        self.shared
            .tray_icon_visible
            .store(visible, Ordering::SeqCst);
        #[cfg(windows)]
        {
            let raw_hwnd = self.shared.tray_hwnd.load(Ordering::SeqCst);
            if raw_hwnd != 0 {
                unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                        raw_hwnd as windows_sys::Win32::Foundation::HWND,
                        win32_tray::WM_APP_SET_TRAY_VISIBLE,
                        usize::from(visible),
                        0,
                    );
                }
            }
        }
    }

    pub fn set_suppress_outside_hide(&self, suppress: bool) {
        self.shared
            .suppress_outside_hide
            .store(suppress, Ordering::SeqCst);
    }

    pub fn set_popup_state(&self, visible: bool, rect: Option<RectPx>) {
        self.shared.popup_visible.store(visible, Ordering::SeqCst);
        if visible {
            self.shared.last_show_ms.store(now_millis(), Ordering::SeqCst);
        }
        if let Ok(mut guard) = self.shared.popup_rect.lock() {
            *guard = if visible { rect } else { None };
        }
    }

    pub fn set_weather_popup_state(&self, visible: bool, rect: Option<RectPx>) {
        if visible {
            self.shared.last_show_ms.store(now_millis(), Ordering::SeqCst);
        }
        if let Ok(mut guard) = self.shared.weather_popup_rect.lock() {
            *guard = if visible { rect } else { None };
        }
    }

    pub fn current_calendar_popup_rect(&self) -> Option<RectPx> {
        self.shared.popup_rect.lock().ok().and_then(|g| *g)
    }

    pub fn reposition_popup_window(&self, title: &str, phys_x: i32, phys_y: i32) -> Option<RectPx> {
        #[cfg(windows)]
        {
            let rect = win32_hook::reposition_own_window_by_title(title, phys_x, phys_y);
            if let Some(r) = rect {
                self.set_popup_state(true, Some(r));
            }
            rect
        }
        #[cfg(not(windows))]
        {
            let _ = (title, phys_x, phys_y);
            None
        }
    }

    pub fn reposition_weather_window(
        &self,
        title: &str,
        phys_x: i32,
        phys_y: i32,
    ) -> Option<RectPx> {
        #[cfg(windows)]
        {
            let rect = win32_hook::reposition_own_window_by_title(title, phys_x, phys_y);
            if let Some(r) = rect {
                self.set_weather_popup_state(true, Some(r));
            }
            rect
        }
        #[cfg(not(windows))]
        {
            let _ = (title, phys_x, phys_y);
            None
        }
    }

    pub fn reposition_reminder_window(
        &self,
        title: &str,
        phys_x: i32,
        phys_y: i32,
    ) -> Option<RectPx> {
        #[cfg(windows)]
        {
            win32_hook::reposition_own_window_by_title(title, phys_x, phys_y)
        }
        #[cfg(not(windows))]
        {
            let _ = (title, phys_x, phys_y);
            None
        }
    }

    pub fn primary_work_area_and_dpi(&self) -> (RectPx, f64) {
        if let Some((_, work, dpi)) = self.current_clock_anchor() {
            return (work, dpi);
        }
        self.work_area_and_dpi_for(RectPx {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        })
    }

    pub fn work_area_and_dpi_for(&self, rect: RectPx) -> (RectPx, f64) {
        #[cfg(windows)]
        {
            win32_hook::monitor_work_area_and_dpi(rect)
        }
        #[cfg(not(windows))]
        {
            let _ = rect;
            (
                RectPx {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1040,
                },
                1.0,
            )
        }
    }

    pub fn current_clock_anchor(&self) -> Option<(RectPx, RectPx, f64)> {
        #[cfg(windows)]
        {
            win32_hook::query_primary_clock_anchor()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    pub fn anchor_info_for(&self, anchor: Option<RectPx>) -> Option<(RectPx, RectPx, f64)> {
        #[cfg(windows)]
        {
            if let Some(clock) = anchor {
                let (work, dpi) = win32_hook::monitor_work_area_and_dpi(clock);
                Some((clock, work, dpi))
            } else {
                win32_hook::query_primary_clock_anchor()
            }
        }
        #[cfg(not(windows))]
        {
            let _ = anchor;
            None
        }
    }

    pub fn shutdown(&self) {
        #[cfg(windows)]
        {
            let tid = self.shared.thread_id.load(Ordering::SeqCst);
            if tid != 0 {
                unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                        tid,
                        windows_sys::Win32::UI::WindowsAndMessaging::WM_QUIT,
                        0,
                        0,
                    );
                }
            }
        }
        if let Ok(mut guard) = self.join_handle.lock()
            && let Some(handle) = guard.take()
        {
            let _ = handle.join();
        }
    }
}

pub fn notify_existing_instance_show() {
    #[cfg(windows)]
    {
        win32_tray::notify_existing_instance_show();
    }
}

pub fn play_reminder_sound() {
    #[cfg(windows)]
    unsafe {
        // MB_ICONASTERISK (0x40) plays the gentle Windows notification chime.
        windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(0x0000_0040);
    }
}

pub fn start_platform(
    opts: PlatformInitOptions,
    sender: Sender<PlatformEvent>,
    waker: cpui::Waker,
) -> PlatformHandle {
    let shared = Arc::new(PlatformSharedState {
        takeover_enabled: AtomicBool::new(opts.takeover_enabled),
        autostart_checked: AtomicBool::new(opts.autostart_enabled),
        tray_icon_visible: AtomicBool::new(opts.show_tray_icon),
        auto_hide_on_blur: AtomicBool::new(opts.auto_hide_on_blur),
        popup_visible: AtomicBool::new(false),
        suppress_outside_hide: AtomicBool::new(false),
        last_show_ms: AtomicU64::new(0),
        popup_rect: Mutex::new(None),
        weather_popup_rect: Mutex::new(None),
        clock_rects: Mutex::new(Vec::new()),
        tray_icon_rect: Mutex::new(None),
        tracker: Mutex::new(ClockClickTracker::default()),
        sender,
        waker,
        thread_id: AtomicU32::new(0),
        tray_hwnd: AtomicUsize::new(0),
    });

    #[cfg(windows)]
    let join_handle = {
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let thread_shared = Arc::clone(&shared);
        let handle = std::thread::Builder::new()
            .name("win32-platform".into())
            .spawn(move || {
                win32_hook::run_platform_loop(thread_shared, ready_tx);
            })
            .expect("failed to spawn win32 platform thread");
        let _ = ready_rx.recv_timeout(std::time::Duration::from_secs(2));
        Some(handle)
    };

    #[cfg(not(windows))]
    let join_handle: Option<JoinHandle<()>> = None;

    PlatformHandle {
        shared,
        join_handle: Arc::new(Mutex::new(join_handle)),
    }
}

pub fn compute_popup_position(
    clock_rect: RectPx,
    work_area: RectPx,
    popup_w: i32,
    popup_h: i32,
    gap: i32,
) -> (i32, i32) {
    let min_x = work_area.left;
    let max_x = (work_area.right - popup_w).max(work_area.left);
    let min_y = work_area.top;
    let max_y = (work_area.bottom - popup_h).max(work_area.top);

    let (raw_x, raw_y) = if clock_rect.top >= work_area.bottom {
        (work_area.right - popup_w - gap, work_area.bottom - popup_h - gap)
    } else if clock_rect.bottom <= work_area.top {
        (work_area.right - popup_w - gap, work_area.top + gap)
    } else if clock_rect.right <= work_area.left {
        (work_area.left + gap, work_area.bottom - popup_h - gap)
    } else if clock_rect.left >= work_area.right {
        (work_area.right - popup_w - gap, work_area.bottom - popup_h - gap)
    } else {
        (clock_rect.right - popup_w, clock_rect.top - popup_h - gap)
    };

    (raw_x.clamp(min_x, max_x), raw_y.clamp(min_y, max_y))
}

/// Computes the 7-day weather popup position anchored to the right of the calendar
/// weather header, flipping cleanly to the left if there is insufficient room on the right.
pub fn compute_weather_popup_position(
    calendar_rect: RectPx,
    work_area: RectPx,
    popup_w: i32,
    popup_h: i32,
    gap: i32,
) -> (i32, i32) {
    let min_x = work_area.left;
    let max_x = (work_area.right - popup_w).max(work_area.left);
    let min_y = work_area.top;
    let max_y = (work_area.bottom - popup_h).max(work_area.top);

    let right_x = calendar_rect.right + gap;
    let left_x = calendar_rect.left - popup_w - gap;

    let raw_x = if right_x + popup_w <= work_area.right {
        right_x
    } else if left_x >= work_area.left {
        left_x
    } else {
        right_x
    };
    let raw_y = calendar_rect.top;

    (raw_x.clamp(min_x, max_x), raw_y.clamp(min_y, max_y))
}

pub fn compute_reminder_popup_position(
    position: crate::config::ReminderPopupPosition,
    work_area: RectPx,
    popup_w: i32,
    popup_h: i32,
    margin: i32,
) -> (i32, i32) {
    use crate::config::ReminderPopupPosition;
    let min_x = work_area.left;
    let max_x = (work_area.right - popup_w).max(work_area.left);
    let min_y = work_area.top;
    let max_y = (work_area.bottom - popup_h).max(work_area.top);

    let (raw_x, raw_y) = match position {
        ReminderPopupPosition::TopLeft => (work_area.left + margin, work_area.top + margin),
        ReminderPopupPosition::BottomLeft => {
            (work_area.left + margin, work_area.bottom - popup_h - margin)
        }
        ReminderPopupPosition::Center => (
            work_area.left + (work_area.width() - popup_w) / 2,
            work_area.top + (work_area.height() - popup_h) / 2,
        ),
        ReminderPopupPosition::TopRight => {
            (work_area.right - popup_w - margin, work_area.top + margin)
        }
        ReminderPopupPosition::BottomRight => (
            work_area.right - popup_w - margin,
            work_area.bottom - popup_h - margin,
        ),
    };

    (raw_x.clamp(min_x, max_x), raw_y.clamp(min_y, max_y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_position_anchors_above_bottom_taskbar_and_clamps_to_work_area() {
        let work = RectPx {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let clock = RectPx {
            left: 1840,
            top: 1040,
            right: 1920,
            bottom: 1080,
        };
        let (x, y) = compute_popup_position(clock, work, 384, 500, 12);
        assert_eq!(x, 1920 - 384 - 12);
        assert_eq!(y, 1040 - 500 - 12);
        assert!(x >= work.left && x + 384 <= work.right);
        assert!(y >= work.top && y + 500 <= work.bottom);
    }

    #[test]
    fn popup_position_handles_top_taskbar_and_high_dpi_small_work_area() {
        let work = RectPx {
            left: 0,
            top: 60,
            right: 1280,
            bottom: 720,
        };
        let clock = RectPx {
            left: 1180,
            top: 0,
            right: 1280,
            bottom: 60,
        };
        let (x, y) = compute_popup_position(clock, work, 560, 700, 12);
        assert_eq!(x, 1280 - 560 - 12);
        assert_eq!(y, 60);
    }

    #[test]
    fn popup_position_handles_left_and_right_taskbars() {
        let work_left = RectPx {
            left: 80,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let clock_left = RectPx {
            left: 0,
            top: 1000,
            right: 80,
            bottom: 1080,
        };
        let (xl, yl) = compute_popup_position(clock_left, work_left, 384, 500, 12);
        assert_eq!(xl, 80 + 12);
        assert_eq!(yl, 1080 - 500 - 12);

        let work_right = RectPx {
            left: 0,
            top: 0,
            right: 1840,
            bottom: 1080,
        };
        let clock_right = RectPx {
            left: 1840,
            top: 1000,
            right: 1920,
            bottom: 1080,
        };
        let (xr, yr) = compute_popup_position(clock_right, work_right, 384, 500, 12);
        assert_eq!(xr, 1840 - 384 - 12);
        assert_eq!(yr, 1080 - 500 - 12);
    }

    #[test]
    fn clock_click_tracker_toggles_cleanly_without_close_reopen_flicker() {
        let mut tracker = ClockClickTracker::default();
        let clock = RectPx {
            left: 1840,
            top: 1040,
            right: 1920,
            bottom: 1080,
        };
        let popup = RectPx {
            left: 1500,
            top: 500,
            right: 1900,
            bottom: 1020,
        };
        let tray = RectPx {
            left: 1760,
            top: 1044,
            right: 1784,
            bottom: 1076,
        };

        assert_eq!(
            tracker.on_left_down(
                1860,
                1060,
                true,
                false,
                false,
                Some(clock),
                Some(popup),
                None,
                Some(tray)
            ),
            HookDecision::SwallowOnly
        );
        assert_eq!(
            tracker.on_left_up(1860, 1060, true, false, Some(clock), Some(popup)),
            HookDecision::SwallowAndEmit(HookEmit::ToggleClock)
        );

        assert_eq!(
            tracker.on_left_down(
                1600,
                700,
                true,
                false,
                false,
                Some(clock),
                Some(popup),
                None,
                Some(tray)
            ),
            HookDecision::PassThrough
        );

        assert_eq!(
            tracker.on_left_down(
                200,
                200,
                true,
                false,
                false,
                Some(clock),
                Some(popup),
                None,
                Some(tray)
            ),
            HookDecision::PassAndEmit(HookEmit::HideOutside)
        );

        assert_eq!(
            tracker.on_left_down(
                1860,
                1060,
                false,
                true,
                false,
                Some(clock),
                None,
                None,
                Some(tray)
            ),
            HookDecision::PassThrough
        );
    }

    #[test]
    fn tray_icon_click_while_popup_visible_does_not_emit_hide_outside() {
        let mut tracker = ClockClickTracker::default();
        let clock = RectPx {
            left: 1840,
            top: 1040,
            right: 1920,
            bottom: 1080,
        };
        let popup = RectPx {
            left: 1500,
            top: 500,
            right: 1900,
            bottom: 1020,
        };
        let tray = RectPx {
            left: 1760,
            top: 1044,
            right: 1784,
            bottom: 1076,
        };

        assert_eq!(
            tracker.on_left_down(
                1770,
                1060,
                true,
                false,
                false,
                Some(clock),
                Some(popup),
                None,
                Some(tray)
            ),
            HookDecision::PassThrough
        );
    }

    #[test]
    fn suppress_outside_hide_prevents_dismiss_during_input() {
        let mut tracker = ClockClickTracker::default();
        let popup = RectPx {
            left: 1500,
            top: 500,
            right: 1900,
            bottom: 1020,
        };
        assert_eq!(
            tracker.on_left_down(100, 100, true, false, true, None, Some(popup), None, None),
            HookDecision::PassThrough
        );
    }

    #[test]
    fn click_inside_weather_popup_does_not_dismiss_calendar() {
        let mut tracker = ClockClickTracker::default();
        let cal = RectPx { left: 1500, top: 500, right: 1900, bottom: 1020 };
        let weather = RectPx { left: 1160, top: 500, right: 1492, bottom: 940 };
        assert_eq!(
            tracker.on_left_down(1250, 620, true, false, false, None, Some(cal), Some(weather), None),
            HookDecision::PassThrough
        );
    }

    #[test]
    fn weather_popup_prefers_right_and_flips_left_near_right_edge() {
        let work = RectPx { left: 0, top: 0, right: 1920, bottom: 1040 };
        // Room on the right -> opens to the right of calendar weather area
        let cal_left = RectPx { left: 100, top: 500, right: 492, bottom: 984 };
        let (rx, ry) = compute_weather_popup_position(cal_left, work, 332, 440, 8);
        assert_eq!(rx, 492 + 8);
        assert_eq!(ry, 500);

        // Calendar flush at right edge -> flips cleanly to the left without clipping
        let cal_right = RectPx { left: 1520, top: 500, right: 1912, bottom: 984 };
        let (lx, ly) = compute_weather_popup_position(cal_right, work, 332, 440, 8);
        assert_eq!(lx, 1520 - 332 - 8);
        assert_eq!(ly, 500);
        assert!(lx >= work.left && lx + 332 <= work.right);
    }

    #[test]
    fn win11_fallback_clock_rect_scales_with_dpi_and_excludes_show_desktop() {
        let notify = RectPx {
            left: 3200,
            top: 2080,
            right: 3840,
            bottom: 2160,
        };
        let rect = fallback_win11_clock_rect(notify, 2.0);
        assert_eq!(rect.right, 3840 - 12);
        assert_eq!(rect.width(), 192);
    }

    #[test]
    fn reminder_popup_position_places_all_five_anchors_and_clamps() {
        use crate::config::ReminderPopupPosition;
        let work = RectPx {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let (w, h, m) = (360, 260, 12);
        assert_eq!(
            compute_reminder_popup_position(ReminderPopupPosition::TopLeft, work, w, h, m),
            (12, 12)
        );
        assert_eq!(
            compute_reminder_popup_position(ReminderPopupPosition::BottomLeft, work, w, h, m),
            (12, 1040 - 260 - 12)
        );
        assert_eq!(
            compute_reminder_popup_position(ReminderPopupPosition::Center, work, w, h, m),
            ((1920 - 360) / 2, (1040 - 260) / 2)
        );
        assert_eq!(
            compute_reminder_popup_position(ReminderPopupPosition::TopRight, work, w, h, m),
            (1920 - 360 - 12, 12)
        );
        assert_eq!(
            compute_reminder_popup_position(ReminderPopupPosition::BottomRight, work, w, h, m),
            (1920 - 360 - 12, 1040 - 260 - 12)
        );
    }
}
