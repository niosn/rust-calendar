#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use cpui::Options;
use rust_calendar::platform::notify_existing_instance_show;
use rust_calendar::ui::{CalendarApp, app_icon_bitmap, theme};

#[cfg(windows)]
fn acquire_single_instance_mutex() -> Option<windows_sys::Win32::Foundation::HANDLE> {
    use rust_calendar::platform::win32_hook::wide;
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    unsafe {
        let name = wide("Local\\RustCalendarSingleInstanceMutex");
        let handle = CreateMutexW(null_mut(), 1, name.as_ptr());
        if handle.is_null() {
            return None;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            windows_sys::Win32::Foundation::CloseHandle(handle);
            return None;
        }
        Some(handle)
    }
}

fn main() -> Result<(), cpui::Error> {
    #[cfg(windows)]
    let _instance_guard = match acquire_single_instance_mutex() {
        Some(h) => h,
        None => {
            // Wake existing running instance so user can still reopen calendar even if tray icon is hidden
            notify_existing_instance_show();
            return Ok(());
        }
    };

    let background = std::env::args().any(|a| a == "--background");
    let show_on_start = !background;

    let mut options = Options::new("Rust 日历").theme(theme::build_theme());
    if let Some(icon) = app_icon_bitmap() {
        options = options.icon(icon);
    }
    cpui::run_in_background(options, CalendarApp::new(show_on_start))
}
