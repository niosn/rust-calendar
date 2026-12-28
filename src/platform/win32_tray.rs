use super::win32_hook::wide;
use super::{PlatformEvent, PlatformSharedState};
use std::ptr::null_mut;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, GetDC, ReleaseDC,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, DestroyWindow, GetCursorPos, HICON, ICONINFO, MF_CHECKED,
    MF_SEPARATOR, MF_STRING, MF_UNCHECKED, RegisterClassW, SetForegroundWindow, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_COMMAND, WM_LBUTTONUP,
    WM_RBUTTONUP, WNDCLASSW,
};

const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
const TRAY_UID: u32 = 0x5243;

const CMD_OPEN: usize = 1001;
const CMD_SYNC_HOLIDAYS: usize = 1002;
const CMD_REFRESH_WEATHER: usize = 1003;
const CMD_TOGGLE_TAKEOVER: usize = 1004;
const CMD_TOGGLE_AUTOSTART: usize = 1005;
const CMD_QUIT: usize = 1006;

static TRAY_STATE: OnceLock<Mutex<Option<Arc<PlatformSharedState>>>> = OnceLock::new();

fn tray_state_slot() -> &'static Mutex<Option<Arc<PlatformSharedState>>> {
    TRAY_STATE.get_or_init(|| Mutex::new(None))
}

fn current_tray_shared() -> Option<Arc<PlatformSharedState>> {
    tray_state_slot().lock().ok()?.clone()
}

/// Builds a crisp 32x32 procedural blue-and-white calendar tray icon (BGRA premultiplied).
unsafe fn create_calendar_hicon() -> HICON {
    const W: i32 = 32;
    const H: i32 = 32;

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: W,
            biHeight: -H, // top-down DIB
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
    let hbm_color = unsafe { CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, null_mut(), 0) };
    unsafe { ReleaseDC(null_mut(), hdc) };

    if hbm_color.is_null() || bits_ptr.is_null() {
        return null_mut();
    }

    let pixels = unsafe { std::slice::from_raw_parts_mut(bits_ptr as *mut u32, (W * H) as usize) };
    for y in 0..H {
        for x in 0..W {
            let idx = (y * W + x) as usize;
            let in_card = x >= 2 && x <= 29 && y >= 4 && y <= 29;
            let corner_cut = (x == 2 || x == 29) && (y == 4 || y == 29);
            let ring_pin = (y >= 2 && y <= 6) && ((x >= 8 && x <= 10) || (x >= 21 && x <= 23));

            let bgra: u32 = if ring_pin {
                // Dark blue binder pins
                0xFF_1D_5E_D8
            } else if in_card && !corner_cut {
                if y <= 11 {
                    // Vibrant blue header (#3385FF -> BGRA: B=FF, G=85, R=33, A=FF)
                    0xFF_33_85_FF
                } else if x == 2 || x == 29 || y == 29 {
                    // Soft border
                    0xFF_C8_D6_EA
                } else {
                    // White body with clean 3x2 blue calendar dots
                    let dot_row = (y >= 15 && y <= 18) || (y >= 22 && y <= 25);
                    let dot_col = (x >= 7 && x <= 10) || (x >= 14 && x <= 17) || (x >= 21 && x <= 24);
                    if dot_row && dot_col {
                        if x >= 14 && x <= 17 && y >= 22 && y <= 25 {
                            0xFF_33_85_FF // highlighted blue square
                        } else {
                            0xFF_4B_55_63
                        }
                    } else {
                        0xFF_FF_FF_FF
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
            if let Some(shared) = current_tray_shared() {
                if event == WM_LBUTTONUP {
                    shared.emit(PlatformEvent::TogglePopup { anchor: None });
                } else if event == WM_RBUTTONUP {
                    unsafe { show_context_menu(hwnd, &shared) };
                }
            }
            0
        }
        WM_COMMAND => {
            let cmd = wparam & 0xFFFF;
            if let Some(shared) = current_tray_shared() {
                match cmd {
                    CMD_OPEN => shared.emit(PlatformEvent::ShowPopup { anchor: None }),
                    CMD_SYNC_HOLIDAYS => shared.emit(PlatformEvent::SyncHolidays),
                    CMD_REFRESH_WEATHER => shared.emit(PlatformEvent::RefreshWeather),
                    CMD_TOGGLE_TAKEOVER => shared.emit(PlatformEvent::ToggleTakeover),
                    CMD_TOGGLE_AUTOSTART => shared.emit(PlatformEvent::ToggleAutostart),
                    CMD_QUIT => shared.emit(PlatformEvent::Quit),
                    _ => {}
                }
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub struct TrayIconGuard {
    hwnd: HWND,
    hicon: HICON,
}

impl TrayIconGuard {
    pub(crate) fn create(shared: Arc<PlatformSharedState>) -> Option<Self> {
        if let Ok(mut slot) = tray_state_slot().lock() {
            *slot = Some(shared);
        }

        unsafe {
            let hinst = GetModuleHandleW(null_mut());
            let class_name = wide("RustCalendarTrayClass");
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

            let hicon = create_calendar_hicon();
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = hwnd;
            nid.uID = TRAY_UID;
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.uCallbackMessage = WM_TRAY_CALLBACK;
            nid.hIcon = hicon;

            let tip = wide("Rust 日历");
            let len = tip.len().min(nid.szTip.len());
            nid.szTip[..len].copy_from_slice(&tip[..len]);

            Shell_NotifyIconW(NIM_ADD, &nid);
            Some(Self { hwnd, hicon })
        }
    }
}

impl Drop for TrayIconGuard {
    fn drop(&mut self) {
        unsafe {
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.hwnd;
            nid.uID = TRAY_UID;
            Shell_NotifyIconW(NIM_DELETE, &nid);
            if !self.hicon.is_null() {
                DestroyIcon(self.hicon);
            }
            if !self.hwnd.is_null() {
                DestroyWindow(self.hwnd);
            }
        }
        if let Ok(mut slot) = tray_state_slot().lock() {
            *slot = None;
        }
    }
}
