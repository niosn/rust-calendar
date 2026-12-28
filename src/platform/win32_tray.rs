use super::win32_hook::{refresh_cached_rects, wide};
use super::{PlatformEvent, PlatformSharedState, RectPx};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, GetDC, ReleaseDC,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, NOTIFYICONIDENTIFIER,
    Shell_NotifyIconGetRect, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, DestroyWindow, FindWindowW, GetCursorPos, HICON, ICONINFO,
    IMAGE_ICON, KillTimer, LR_DEFAULTSIZE, LR_SHARED, LoadImageW, MF_CHECKED, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, PostMessageW, RegisterClassW, SetForegroundWindow, SetTimer,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_COMMAND,
    WM_DISPLAYCHANGE, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW,
};

const TRAY_CLASS_NAME: &str = "RustCalendarTrayClass";
const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
pub(crate) const WM_APP_SET_TRAY_VISIBLE: u32 = WM_APP + 2;
pub(crate) const WM_APP_SHOW_CALENDAR: u32 = WM_APP + 3;
const TRAY_UID: u32 = 0x5243;
const TIMER_REFRESH_RECTS: usize = 1;

const CMD_OPEN: usize = 1001;
const CMD_SETTINGS: usize = 1002;
const CMD_SYNC_HOLIDAYS: usize = 1003;
const CMD_REFRESH_WEATHER: usize = 1004;
const CMD_TOGGLE_TAKEOVER: usize = 1005;
const CMD_TOGGLE_AUTOSTART: usize = 1006;
const CMD_QUIT: usize = 1007;

struct TrayRuntime {
    shared: Arc<PlatformSharedState>,
    hicon: usize,
    owns_hicon: bool,
    icon_added: AtomicBool,
}

static TRAY_STATE: OnceLock<Mutex<Option<Arc<TrayRuntime>>>> = OnceLock::new();

fn tray_state_slot() -> &'static Mutex<Option<Arc<TrayRuntime>>> {
    TRAY_STATE.get_or_init(|| Mutex::new(None))
}

fn current_tray_runtime() -> Option<Arc<TrayRuntime>> {
    tray_state_slot().lock().ok()?.clone()
}

pub fn notify_existing_instance_show() {
    unsafe {
        let hwnd = FindWindowW(wide(TRAY_CLASS_NAME).as_ptr(), null_mut());
        if !hwnd.is_null() {
            PostMessageW(hwnd, WM_APP_SHOW_CALENDAR, 0, 0);
        }
    }
}

fn query_tray_icon_rect(hwnd: HWND) -> Option<RectPx> {
    if hwnd.is_null() {
        return None;
    }
    unsafe {
        let mut id: NOTIFYICONIDENTIFIER = std::mem::zeroed();
        id.cbSize = std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32;
        id.hWnd = hwnd;
        id.uID = TRAY_UID;
        let mut rect: RECT = std::mem::zeroed();
        if Shell_NotifyIconGetRect(&id, &mut rect) == 0
            && rect.right > rect.left
            && rect.bottom > rect.top
        {
            Some(RectPx {
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
            })
        } else {
            None
        }
    }
}

/// Loads the embedded `.exe` calendar icon resource (#1) if available, otherwise
/// creates a matching 32x32 procedural blue-and-gold calendar icon.
unsafe fn load_or_create_calendar_hicon() -> (HICON, bool) {
    unsafe {
        let hinst = GetModuleHandleW(null_mut());
        // winresource embeds the main icon at integer resource ID 1 (MAKEINTRESOURCEW(1))
        let res_id = std::ptr::without_provenance::<u16>(1);
        let loaded = LoadImageW(hinst, res_id, IMAGE_ICON, 32, 32, LR_SHARED | LR_DEFAULTSIZE);
        if !loaded.is_null() {
            return (loaded as HICON, false);
        }
        (create_procedural_calendar_hicon(), true)
    }
}

unsafe fn create_procedural_calendar_hicon() -> HICON {
    const W: i32 = 32;
    const H: i32 = 32;

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: W,
            biHeight: -H,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        },
        bmiColors: [unsafe { std::mem::zeroed() }; 1],
    };

    let mut bits_ptr: *mut core::ffi::c_void = null_mut();
    let hdc = unsafe { GetDC(null_mut()) };
    let hbm_color =
        unsafe { CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, null_mut(), 0) };
    unsafe { ReleaseDC(null_mut(), hdc) };

    if hbm_color.is_null() || bits_ptr.is_null() {
        return null_mut();
    }

    let pixels = unsafe { std::slice::from_raw_parts_mut(bits_ptr as *mut u32, (W * H) as usize) };
    for y in 0..H {
        for x in 0..W {
            let idx = (y * W + x) as usize;
            let in_card = (2..=29).contains(&x) && (4..=29).contains(&y);
            let corner_cut = (x == 2 || x == 29) && (y == 4 || y == 29);
            let ring_pin =
                (2..=6).contains(&y) && ((8..=10).contains(&x) || (21..=23).contains(&x));

            let bgra: u32 = if ring_pin {
                0xFF_F5_F8_FF
            } else if in_card && !corner_cut {
                if y <= 11 {
                    // Gold header (#FFB422 -> BGRA: B=22, G=B4, R=FF, A=FF)
                    0xFF_FF_B4_22
                } else {
                    let dot_row = (15..=18).contains(&y) || (22..=25).contains(&y);
                    let dot_col = (7..=10).contains(&x)
                        || (14..=17).contains(&x)
                        || (21..=24).contains(&x);
                    if dot_row && dot_col {
                        if (21..=24).contains(&x) && (22..=25).contains(&y) {
                            0xFF_FF_D6_4F
                        } else {
                            0xFF_FF_FF_FF
                        }
                    } else {
                        0xFF_2A_7B_F6
                    }
                }
            } else {
                0x00_00_00_00
            };
            pixels[idx] = bgra;
        }
    }

    let hbm_mask = unsafe { CreateBitmap(W, H, 1, 1, null_mut()) };
    let icon_info = ICONINFO {
        fIcon: 1,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: hbm_mask,
        hbmColor: hbm_color,
    };
    let hicon = unsafe { CreateIconIndirect(&icon_info) };
    unsafe {
        DeleteObject(hbm_color);
        DeleteObject(hbm_mask);
    }
    hicon
}

unsafe fn set_tray_icon_state(hwnd: HWND, rt: &TrayRuntime, visible: bool) {
    let currently_added = rt.icon_added.load(Ordering::SeqCst);
    if visible && !currently_added {
        unsafe {
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = hwnd;
            nid.uID = TRAY_UID;
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.uCallbackMessage = WM_TRAY_CALLBACK;
            nid.hIcon = rt.hicon as HICON;

            let tip = wide("Rust 日历");
            let len = tip.len().min(nid.szTip.len());
            nid.szTip[..len].copy_from_slice(&tip[..len]);

            if Shell_NotifyIconW(NIM_ADD, &nid) != 0 {
                rt.icon_added.store(true, Ordering::SeqCst);
            }
        }
        refresh_cached_rects(&rt.shared, query_tray_icon_rect(hwnd));
    } else if !visible && currently_added {
        unsafe {
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = hwnd;
            nid.uID = TRAY_UID;
            Shell_NotifyIconW(NIM_DELETE, &nid);
        }
        rt.icon_added.store(false, Ordering::SeqCst);
        refresh_cached_rects(&rt.shared, None);
    }
}

unsafe fn show_context_menu(hwnd: HWND, shared: &PlatformSharedState) {
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return;
    }
    let takeover_flags = if shared.takeover_enabled.load(Ordering::Relaxed) {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING | MF_UNCHECKED
    };
    let autostart_flags = if shared.autostart_checked.load(Ordering::Relaxed) {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING | MF_UNCHECKED
    };

    unsafe {
        AppendMenuW(menu, MF_STRING, CMD_OPEN, wide("打开日历").as_ptr());
        AppendMenuW(menu, MF_STRING, CMD_SETTINGS, wide("软件设置").as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null_mut());
        AppendMenuW(
            menu,
            MF_STRING,
            CMD_SYNC_HOLIDAYS,
            wide("立即同步法定节假日").as_ptr(),
        );
        AppendMenuW(
            menu,
            MF_STRING,
            CMD_REFRESH_WEATHER,
            wide("刷新天气").as_ptr(),
        );
        AppendMenuW(menu, MF_SEPARATOR, 0, null_mut());
        AppendMenuW(
            menu,
            takeover_flags,
            CMD_TOGGLE_TAKEOVER,
            wide("接管系统时钟点击").as_ptr(),
        );
        AppendMenuW(
            menu,
            autostart_flags,
            CMD_TOGGLE_AUTOSTART,
            wide("开机自动启动").as_ptr(),
        );
        AppendMenuW(menu, MF_SEPARATOR, 0, null_mut());
        AppendMenuW(menu, MF_STRING, CMD_QUIT, wide("退出").as_ptr());

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd,
            null_mut(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TRAY_CALLBACK => {
            let event = (lparam as u32) & 0xFFFF;
            if let Some(rt) = current_tray_runtime() {
                if event == WM_LBUTTONUP {
                    rt.shared.emit(PlatformEvent::TogglePopup { anchor: None });
                } else if event == WM_RBUTTONUP {
                    unsafe { show_context_menu(hwnd, &rt.shared) };
                }
            }
            0
        }
        WM_APP_SET_TRAY_VISIBLE => {
            if let Some(rt) = current_tray_runtime() {
                unsafe { set_tray_icon_state(hwnd, &rt, wparam != 0) };
            }
            0
        }
        WM_APP_SHOW_CALENDAR => {
            if let Some(rt) = current_tray_runtime() {
                rt.shared.emit(PlatformEvent::ShowPopup { anchor: None });
            }
            0
        }
        WM_COMMAND => {
            let cmd = wparam & 0xFFFF;
            if let Some(rt) = current_tray_runtime() {
                match cmd {
                    CMD_OPEN => rt.shared.emit(PlatformEvent::ShowPopup { anchor: None }),
                    CMD_SETTINGS => rt.shared.emit(PlatformEvent::OpenSettings),
                    CMD_SYNC_HOLIDAYS => rt.shared.emit(PlatformEvent::SyncHolidays),
                    CMD_REFRESH_WEATHER => rt.shared.emit(PlatformEvent::RefreshWeather),
                    CMD_TOGGLE_TAKEOVER => rt.shared.emit(PlatformEvent::ToggleTakeover),
                    CMD_TOGGLE_AUTOSTART => rt.shared.emit(PlatformEvent::ToggleAutostart),
                    CMD_QUIT => rt.shared.emit(PlatformEvent::Quit),
                    _ => {}
                }
            }
            0
        }
        WM_TIMER | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            if let Some(rt) = current_tray_runtime() {
                let tray_rect = if rt.icon_added.load(Ordering::Relaxed) {
                    query_tray_icon_rect(hwnd)
                } else {
                    None
                };
                refresh_cached_rects(&rt.shared, tray_rect);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub struct TrayIconGuard {
    hwnd: HWND,
    runtime: Arc<TrayRuntime>,
}

impl TrayIconGuard {
    pub(crate) fn create(shared: Arc<PlatformSharedState>) -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(null_mut());
            let class_name = wide(TRAY_CLASS_NAME);
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(tray_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: null_mut(),
                lpszMenuName: null_mut(),
                lpszClassName: class_name.as_ptr(),
            };
            RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                wide("RustCalendarTray").as_ptr(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                hinst,
                null_mut(),
            );
            if hwnd.is_null() {
                return None;
            }

            let (hicon, owns_hicon) = load_or_create_calendar_hicon();
            let show_tray = shared.tray_icon_visible.load(Ordering::SeqCst);
            shared.tray_hwnd.store(hwnd as usize, Ordering::SeqCst);

            let runtime = Arc::new(TrayRuntime {
                shared,
                hicon: hicon as usize,
                owns_hicon,
                icon_added: AtomicBool::new(false),
            });

            if let Ok(mut slot) = tray_state_slot().lock() {
                *slot = Some(Arc::clone(&runtime));
            }

            if show_tray {
                set_tray_icon_state(hwnd, &runtime, true);
            }
            SetTimer(hwnd, TIMER_REFRESH_RECTS, 2000, None);
            Some(Self { hwnd, runtime })
        }
    }

    pub(crate) fn icon_rect(&self) -> Option<RectPx> {
        if self.runtime.icon_added.load(Ordering::Relaxed) {
            query_tray_icon_rect(self.hwnd)
        } else {
            None
        }
    }
}

impl Drop for TrayIconGuard {
    fn drop(&mut self) {
        unsafe {
            KillTimer(self.hwnd, TIMER_REFRESH_RECTS);
            set_tray_icon_state(self.hwnd, &self.runtime, false);
            if self.runtime.owns_hicon && self.runtime.hicon != 0 {
                DestroyIcon(self.runtime.hicon as HICON);
            }
            if !self.hwnd.is_null() {
                DestroyWindow(self.hwnd);
            }
        }
        self.runtime.shared.tray_hwnd.store(0, Ordering::SeqCst);
        if let Ok(mut slot) = tray_state_slot().lock() {
            *slot = None;
        }
    }
}
