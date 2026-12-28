use super::{
    HookDecision, HookEmit, PlatformEvent, PlatformSharedState, RectPx, fallback_win11_clock_rect,
    now_millis, win32_tray,
};
use std::ptr::null_mut;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows_sys::Win32::UI::Accessibility::{
    HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, EVENT_SYSTEM_FOREGROUND, FindWindowExW, FindWindowW,
    GetMessageW, GetWindowRect, GetWindowThreadProcessId, HC_ACTION, HHOOK, HWND_TOPMOST, MSG,
    MSLLHOOKSTRUCT, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOSIZE, SetWindowPos, SetWindowsHookExW,
    SystemParametersInfoW, TranslateMessage, UnhookWindowsHookEx, WH_MOUSE_LL,
    WINEVENT_OUTOFCONTEXT, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_RBUTTONDOWN,
    WindowFromPoint,
};

static HOOK_STATE: OnceLock<Mutex<Option<Arc<PlatformSharedState>>>> = OnceLock::new();

fn hook_state_slot() -> &'static Mutex<Option<Arc<PlatformSharedState>>> {
    HOOK_STATE.get_or_init(|| Mutex::new(None))
}

fn current_shared() -> Option<Arc<PlatformSharedState>> {
    hook_state_slot().lock().ok()?.clone()
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn rect_of_hwnd(hwnd: HWND) -> Option<RectPx> {
    if hwnd.is_null() {
        return None;
    }
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let ok = unsafe { GetWindowRect(hwnd, &mut rect) };
    if ok == 0 || rect.right <= rect.left || rect.bottom <= rect.top {
        return None;
    }
    Some(RectPx {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    })
}

pub fn find_primary_clock_rect() -> Option<RectPx> {
    unsafe {
        let tray = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null_mut());
        if tray.is_null() {
            return None;
        }
        // Check Win11 ClockButton directly under Shell_TrayWnd if present
        let direct_clock = FindWindowExW(
            tray,
            null_mut(),
            wide("ClockButton").as_ptr(),
            null_mut(),
        );
        if let Some(r) = rect_of_hwnd(direct_clock) {
            return Some(r);
        }

        let notify = FindWindowExW(
            tray,
            null_mut(),
            wide("TrayNotifyWnd").as_ptr(),
            null_mut(),
        );
        if !notify.is_null() {
            let clock = FindWindowExW(
                notify,
                null_mut(),
                wide("TrayClockWClass").as_ptr(),
                null_mut(),
            );
            if let Some(r) = rect_of_hwnd(clock) {
                return Some(r);
            }
            let win11_clock = FindWindowExW(
                notify,
                null_mut(),
                wide("ClockButton").as_ptr(),
                null_mut(),
            );
            if let Some(r) = rect_of_hwnd(win11_clock) {
                return Some(r);
            }
            if let Some(nr) = rect_of_hwnd(notify) {
                let (_, dpi) = monitor_work_area_and_dpi(nr);
                return Some(fallback_win11_clock_rect(nr, dpi));
            }
        }
        None
    }
}

pub fn collect_all_clock_rects() -> Vec<RectPx> {
    let mut rects = Vec::new();
    if let Some(primary) = find_primary_clock_rect() {
        rects.push(primary);
    }

    unsafe {
        let sec_class = wide("Shell_SecondaryTrayWnd");
        let clock_classes = [wide("ClockButton"), wide("TrayClockWClass")];
        let mut prev: HWND = null_mut();
        loop {
            let sec = FindWindowExW(null_mut(), prev, sec_class.as_ptr(), null_mut());
            if sec.is_null() {
                break;
            }
            prev = sec;
            for cls in &clock_classes {
                let child = FindWindowExW(sec, null_mut(), cls.as_ptr(), null_mut());
                if let Some(r) = rect_of_hwnd(child) {
                    rects.push(r);
                    break;
                }
            }
        }
    }
    rects
}

pub(crate) fn refresh_cached_rects(shared: &PlatformSharedState, tray_rect: Option<RectPx>) {
    let rects = collect_all_clock_rects();
    if let Ok(mut guard) = shared.clock_rects.lock() {
        *guard = rects;
    }
    if let Ok(mut guard) = shared.tray_icon_rect.lock() {
        *guard = tray_rect;
    }
}

pub fn reposition_own_window_by_title(title: &str, phys_x: i32, phys_y: i32) -> Option<RectPx> {
    unsafe {
        let our_pid = GetCurrentProcessId();
        let wtitle = wide(title);
        let mut prev: HWND = null_mut();
        loop {
            let hwnd = FindWindowExW(null_mut(), prev, null_mut(), wtitle.as_ptr());
            if hwnd.is_null() {
                return None;
            }
            prev = hwnd;
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == our_pid {
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    phys_x,
                    phys_y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE,
                );
                return rect_of_hwnd(hwnd);
            }
        }
    }
}

pub fn monitor_work_area_and_dpi(anchor: RectPx) -> (RectPx, f64) {
    unsafe {
        let pt = POINT {
            x: (anchor.left + anchor.right) / 2,
            y: (anchor.top + anchor.bottom) / 2,
        };
        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut work = RectPx {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };

        if !hmon.is_null() {
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(hmon, &mut info) != 0 {
                work = RectPx {
                    left: info.rcWork.left,
                    top: info.rcWork.top,
                    right: info.rcWork.right,
                    bottom: info.rcWork.bottom,
                };
            }
            let mut dpi_x: u32 = 96;
            let mut dpi_y: u32 = 96;
            if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) == 0 && dpi_x > 0
            {
                return (work, (dpi_x as f64 / 96.0).max(1.0));
            }
        } else {
            let mut rect: RECT = std::mem::zeroed();
            if SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut rect as *mut _ as *mut _, 0) != 0 {
                work = RectPx {
                    left: rect.left,
                    top: rect.top,
                    right: rect.right,
                    bottom: rect.bottom,
                };
            }
        }
        (work, 1.0)
    }
}

pub fn query_primary_clock_anchor() -> Option<(RectPx, RectPx, f64)> {
    let clock = find_primary_clock_rect()?;
    let (work, dpi) = monitor_work_area_and_dpi(clock);
    Some((clock, work, dpi))
}

fn is_point_on_our_process(x: i32, y: i32) -> bool {
    unsafe {
        let hwnd = WindowFromPoint(POINT { x, y });
        if hwnd.is_null() {
            return false;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        pid != 0 && pid == GetCurrentProcessId()
    }
}

unsafe extern "system" fn low_level_mouse_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code == HC_ACTION as i32 && lparam != 0 {
        let msg = wparam as u32;
        if matches!(
            msg,
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_MBUTTONDOWN
        ) && let Some(shared) = current_shared()
        {
            let info = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
            let x = info.pt.x;
            let y = info.pt.y;
            let takeover = shared.takeover_enabled.load(Ordering::Relaxed);
            let visible = shared.popup_visible.load(Ordering::Relaxed);

            if takeover || visible {
                // Zero-allocation cache lookup (never calls FindWindowW on the hook hot path)
                let clock_rect = if takeover {
                    shared
                        .clock_rects
                        .lock()
                        .ok()
                        .and_then(|rects| rects.iter().copied().find(|r| r.contains(x, y)))
                } else {
                    None
                };
                let popup_rect = shared.popup_rect.lock().ok().and_then(|g| *g);
                let weather_popup_rect = shared.weather_popup_rect.lock().ok().and_then(|g| *g);
                let tray_icon_rect = shared.tray_icon_rect.lock().ok().and_then(|g| *g);
                let suppress_outside = !shared.auto_hide_on_blur.load(Ordering::Relaxed)
                    || shared.suppress_outside_hide.load(Ordering::Relaxed)
                    || is_point_on_our_process(x, y);
                let shift_held = unsafe { (GetAsyncKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0 };

                let decision = if let Ok(mut tracker) = shared.tracker.lock() {
                    match msg {
                        WM_LBUTTONDOWN => tracker.on_left_down(
                            x,
                            y,
                            visible,
                            shift_held,
                            suppress_outside,
                            clock_rect,
                            popup_rect,
                            weather_popup_rect,
                            tray_icon_rect,
                        ),
                        WM_LBUTTONUP => {
                            tracker.on_left_up(x, y, visible, shift_held, clock_rect, popup_rect)
                        }
                        _ => tracker.on_other_button_down(
                            x,
                            y,
                            visible,
                            suppress_outside,
                            clock_rect,
                            popup_rect,
                            weather_popup_rect,
                            tray_icon_rect,
                        ),
                    }
                } else {
                    HookDecision::PassThrough
                };

                match decision {
                    HookDecision::SwallowOnly => return 1,
                    HookDecision::SwallowAndEmit(HookEmit::ToggleClock) => {
                        shared.emit(PlatformEvent::TogglePopup { anchor: clock_rect });
                        return 1;
                    }
                    HookDecision::SwallowAndEmit(HookEmit::HideOutside) => {
                        shared.emit(PlatformEvent::HidePopup);
                        return 1;
                    }
                    HookDecision::PassAndEmit(HookEmit::HideOutside) => {
                        shared.emit(PlatformEvent::HidePopup);
                    }
                    HookDecision::PassAndEmit(HookEmit::ToggleClock) => {
                        shared.emit(PlatformEvent::TogglePopup { anchor: clock_rect });
                    }
                    HookDecision::PassThrough => {}
                }
            }
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if event != EVENT_SYSTEM_FOREGROUND || hwnd.is_null() {
        return;
    }
    let Some(shared) = current_shared() else {
        return;
    };
    if !shared.popup_visible.load(Ordering::Relaxed)
        || !shared.auto_hide_on_blur.load(Ordering::Relaxed)
        || shared.suppress_outside_hide.load(Ordering::Relaxed)
    {
        return;
    }
    let elapsed = now_millis().saturating_sub(shared.last_show_ms.load(Ordering::Relaxed));
    if elapsed < 220 {
        return;
    }

    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != 0 && pid != GetCurrentProcessId() {
            shared.emit(PlatformEvent::HidePopup);
        }
    }
}

pub(crate) fn run_platform_loop(shared: Arc<PlatformSharedState>, ready_tx: Sender<()>) {
    unsafe {
        shared.thread_id.store(GetCurrentThreadId(), Ordering::SeqCst);
        if let Ok(mut guard) = hook_state_slot().lock() {
            *guard = Some(Arc::clone(&shared));
        }

        let tray = win32_tray::TrayIconGuard::create(Arc::clone(&shared));
        let tray_rect = tray.as_ref().and_then(|t| t.icon_rect());
        refresh_cached_rects(&shared, tray_rect);

        let hmod = GetModuleHandleW(null_mut());
        let mouse_hook: HHOOK = SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), hmod, 0);
        let fg_hook: HWINEVENTHOOK = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            null_mut(),
            Some(win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );

        let _ = ready_tx.send(());

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        drop(tray);
        if !fg_hook.is_null() {
            UnhookWinEvent(fg_hook);
        }
        if !mouse_hook.is_null() {
            UnhookWindowsHookEx(mouse_hook);
        }
        if let Ok(mut guard) = hook_state_slot().lock() {
            *guard = None;
        }
    }
}
