#[cfg(windows)]
mod imp {
    use super::super::win32_hook::wide;
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ, RegCloseKey, RegDeleteValueW,
        RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    };

    const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const VALUE_NAME: &str = "RustCalendar";

    pub fn is_autostart_enabled() -> bool {
        unsafe {
            let mut key: HKEY = null_mut();
            let subkey = wide(RUN_SUBKEY);
            if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut key)
                != ERROR_SUCCESS
            {
                return false;
            }
            let val_name = wide(VALUE_NAME);
            let mut size: u32 = 0;
            let status = RegQueryValueExW(
                key,
                val_name.as_ptr(),
                null_mut(),
                null_mut(),
                null_mut(),
                &mut size,
            );
            RegCloseKey(key);
            status == ERROR_SUCCESS && size > 0
        }
    }

    pub fn set_autostart(enabled: bool) -> Result<(), String> {
        unsafe {
            let mut key: HKEY = null_mut();
            let subkey = wide(RUN_SUBKEY);
            let open_status =
                RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_WRITE, &mut key);
            if open_status != ERROR_SUCCESS {
                return Err(format!("无法打开启动项注册表 (code {open_status})"));
            }

            let val_name = wide(VALUE_NAME);
            let result = if enabled {
                let exe = std::env::current_exe()
                    .map_err(|e| format!("无法获取当前程序路径: {e}"))?;
                let cmd = format!("\"{}\" --background", exe.display());
                let data = wide(&cmd);
                let bytes = (data.len() * std::mem::size_of::<u16>()) as u32;
                let st = RegSetValueExW(
                    key,
                    val_name.as_ptr(),
                    0,
                    REG_SZ,
                    data.as_ptr() as *const u8,
                    bytes,
                );
                if st == ERROR_SUCCESS {
                    Ok(())
                } else {
                    Err(format!("写入开机启动项失败 (code {st})"))
                }
            } else {
                let st = RegDeleteValueW(key, val_name.as_ptr());
                if st == ERROR_SUCCESS || st == 2 {
                    // 2 = ERROR_FILE_NOT_FOUND
                    Ok(())
                } else {
                    Err(format!("移除开机启动项失败 (code {st})"))
                }
            };

            RegCloseKey(key);
            result
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn is_autostart_enabled() -> bool {
        false
    }
    pub fn set_autostart(_enabled: bool) -> Result<(), String> {
        Ok(())
    }
}

pub use imp::{is_autostart_enabled, set_autostart};
