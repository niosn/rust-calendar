pub mod autostart;
#[cfg(windows)]
pub mod win32_hook;
#[cfg(windows)]
pub mod win32_tray;

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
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
    pub fn on_left_down(
        &mut self,
        x: i32,
        y: i32,
        popup_visible: bool,
        shift_held: bool,
        clock_rect: Option<RectPx>,
        popup_rect: Option<RectPx>,
    ) -> HookDecision {
        let on_clock = clock_rect.is_some_and(|r| r.contains(x, y));
        if on_clock && !shift_held {
            self.pressed_on_clock = true;
            return HookDecision::SwallowOnly;
        }
        self.pressed_on_clock = false;

        if popup_visible {
            let inside_popup = popup_rect.is_some_and(|r| r.contains(x, y));
            if !inside_popup {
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

    pub fn on_other_button_down(
        &mut self,
        x: i32,
        y: i32,
        popup_visible: bool,
        clock_rect: Option<RectPx>,
        popup_rect: Option<RectPx>,
    ) -> HookDecision {
        self.pressed_on_clock = false;
        if popup_visible {
            let inside_popup = popup_rect.is_some_and(|r| r.contains(x, y));
            let on_clock = clock_rect.is_some_and(|r| r.contains(x, y));
            if !inside_popup && !on_clock {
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
    SyncHolidays,
    RefreshWeather,
    ToggleTakeover,
    ToggleAutostart,
    Quit,
}

pub(crate) struct PlatformSharedState {
    pub takeover_enabled: AtomicBool,
    pub autostart_checked: AtomicBool,
    pub popup_visible: AtomicBool,
    pub last_show_ms: AtomicU64,
    pub popup_rect: Mutex<Option<RectPx>>,
    pub tracker: Mutex<ClockClickTracker>,
    pub sender: Sender<PlatformEvent>,
    pub waker: cpui::Waker,
    pub thread_id: AtomicU32,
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
}

impl PlatformHandle {
    pub fn set_takeover_enabled(&self, enabled: bool) {
        self.shared.takeover_enabled.store(enabled, Ordering::SeqCst);
    }

    pub fn set_autostart_checked(&self, enabled: bool) {
        self.shared
            .autostart_checked
            .store(enabled, Ordering::SeqCst);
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
    }
}

pub fn start_platform(
    takeover_enabled: bool,
    autostart_enabled: bool,
    sender: Sender<PlatformEvent>,
    waker: cpui::Waker,
) -> PlatformHandle {
    let shared = Arc::new(PlatformSharedState {
        takeover_enabled: AtomicBool::new(takeover_enabled),
        autostart_checked: AtomicBool::new(autostart_enabled),
        popup_visible: AtomicBool::new(false),
        last_show_ms: AtomicU64::new(0),
        popup_rect: Mutex::new(None),
        tracker: Mutex::new(ClockClickTracker::default()),
        sender,
        waker,
        thread_id: AtomicU32::new(0),
    });

    #[cfg(windows)]
    {
        let thread_shared = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("win32-platform".into())
            .spawn(move || {
                win32_hook::run_platform_loop(thread_shared);
            })
            .expect("failed to spawn win32 platform thread");
    }

    PlatformHandle { shared }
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
        // Taskbar at bottom
        (work_area.right - popup_w - gap, work_area.bottom - popup_h - gap)
    } else if clock_rect.bottom <= work_area.top {
        // Taskbar at top
        (work_area.right - popup_w - gap, work_area.top + gap)
    } else if clock_rect.right <= work_area.left {
        // Taskbar on left
        (work_area.left + gap, work_area.bottom - popup_h - gap)
    } else if clock_rect.left >= work_area.right {
        // Taskbar on right
        (work_area.right - popup_w - gap, work_area.bottom - popup_h - gap)
    } else {
        // Fallback: right-align near clock
        (clock_rect.right - popup_w, clock_rect.top - popup_h - gap)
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

        assert_eq!(
            tracker.on_left_down(1860, 1060, true, false, Some(clock), Some(popup)),
            HookDecision::SwallowOnly
        );
        assert_eq!(
            tracker.on_left_up(1860, 1060, true, false, Some(clock), Some(popup)),
            HookDecision::SwallowAndEmit(HookEmit::ToggleClock)
        );

        assert_eq!(
            tracker.on_left_down(1600, 700, true, false, Some(clock), Some(popup)),
            HookDecision::PassThrough
        );

        assert_eq!(
            tracker.on_left_down(200, 200, true, false, Some(clock), Some(popup)),
            HookDecision::PassAndEmit(HookEmit::HideOutside)
        );

        assert_eq!(
            tracker.on_left_down(1860, 1060, false, true, Some(clock), None),
            HookDecision::PassThrough
        );
    }
}
