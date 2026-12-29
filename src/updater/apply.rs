use super::is_trusted_download_url;
use std::fs::{self, OpenOptions};
use std::path::Path;

pub fn can_write_to_exe_dir(exe_path: &Path) -> bool {
    let Some(dir) = exe_path.parent() else {
        return false;
    };
    if !dir.is_dir() {
        return false;
    }
    let probe = dir.join(format!(
        ".rust-calendar-write-probe-{}.tmp",
        std::process::id()
    ));
    match OpenOptions::new().create_new(true).write(true).open(&probe) {
        Ok(file) => {
            drop(file);
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn escape_ps_single_quoted(value: &str) -> String {
    value.replace('\'', "''")
}

pub fn build_replace_powershell_script(
    pid: u32,
    current_exe: &Path,
    staged_exe: &Path,
) -> String {
    let cur = escape_ps_single_quoted(&current_exe.to_string_lossy());
    let staged = escape_ps_single_quoted(&staged_exe.to_string_lossy());

    format!(
        r#"$ErrorActionPreference = 'Stop'
$oldPid = {pid}
$target = '{cur}'
$staged = '{staged}'
$stagedLocal = "$target.new"
$backup = "$target.bak"
$selfScript = $MyInvocation.MyCommand.Path

try {{
    for ($i = 0; $i -lt 40; $i++) {{
        if (-not (Get-Process -Id $oldPid -ErrorAction SilentlyContinue)) {{
            break
        }}
        Start-Sleep -Milliseconds 250
    }}

    if (Get-Process -Id $oldPid -ErrorAction SilentlyContinue) {{
        throw "Old process did not exit in time"
    }}

    if (-not (Test-Path -LiteralPath $staged)) {{
        throw "Staged binary missing"
    }}

    # Stage onto the same volume as $target before touching the installed executable
    Copy-Item -LiteralPath $staged -Destination $stagedLocal -Force

    if ((Test-Path -LiteralPath $target) -and (Test-Path -LiteralPath $backup)) {{
        Remove-Item -LiteralPath $backup -Force -ErrorAction SilentlyContinue
    }}

    $backedUp = $false
    for ($i = 0; $i -lt 15; $i++) {{
        try {{
            if (-not $backedUp -and (Test-Path -LiteralPath $target)) {{
                Move-Item -LiteralPath $target -Destination $backup -Force
                $backedUp = $true
            }}
            Move-Item -LiteralPath $stagedLocal -Destination $target -Force
            break
        }} catch {{
            if ($backedUp -and (Test-Path -LiteralPath $backup)) {{
                if (Test-Path -LiteralPath $target) {{
                    Remove-Item -LiteralPath $target -Force -ErrorAction SilentlyContinue
                }}
                Move-Item -LiteralPath $backup -Destination $target -Force -ErrorAction SilentlyContinue
                if (Test-Path -LiteralPath $target) {{
                    $backedUp = $false
                }}
            }}
            if ($i -eq 14) {{
                throw
            }}
            Start-Sleep -Milliseconds 300
        }}
    }}

    if (Test-Path -LiteralPath $backup) {{
        Remove-Item -LiteralPath $backup -Force -ErrorAction SilentlyContinue
    }}
    if (Test-Path -LiteralPath $staged) {{
        Remove-Item -LiteralPath $staged -Force -ErrorAction SilentlyContinue
    }}

    Start-Sleep -Milliseconds 250
    Start-Process -FilePath $target
}} finally {{
    if (Test-Path -LiteralPath $stagedLocal) {{
        Remove-Item -LiteralPath $stagedLocal -Force -ErrorAction SilentlyContinue
    }}
    if ($selfScript -and (Test-Path -LiteralPath $selfScript)) {{
        Remove-Item -LiteralPath $selfScript -Force -ErrorAction SilentlyContinue
    }}
}}
"#
    )
}

#[cfg(windows)]
pub fn launch_replace_and_relaunch(staged_exe: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    if !staged_exe.is_file() {
        return Err("更新安装包不存在，请重新下载".to_string());
    }

    let current_exe =
        std::env::current_exe().map_err(|e| format!("无法获取当前程序路径：{e}"))?;
    if !can_write_to_exe_dir(&current_exe) {
        return Err("当前程序所在目录无写入权限，请点击「前往发布页」手动下载覆盖。".to_string());
    }

    let pid = std::process::id();
    let script_path = std::env::temp_dir().join(format!("rust-calendar-updater-{pid}.ps1"));
    let script_body = build_replace_powershell_script(pid, &current_exe, staged_exe);

    // Prepend UTF-8 BOM so Windows PowerShell 5.1 reads non-ASCII user directory paths accurately.
    let mut bytes = Vec::with_capacity(3 + script_body.len());
    bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    bytes.extend_from_slice(script_body.as_bytes());
    fs::write(&script_path, bytes).map_err(|e| format!("写入更新脚本失败：{e}"))?;

    Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
        ])
        .arg(&script_path)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| {
            let _ = fs::remove_file(&script_path);
            format!("启动更新替换进程失败：{e}")
        })?;

    Ok(())
}

#[cfg(not(windows))]
pub fn launch_replace_and_relaunch(_staged_exe: &Path) -> Result<(), String> {
    Err("自动替换仅支持 Windows 平台".to_string())
}

pub fn open_releases_page(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if !is_trusted_download_url(trimmed) {
        return Err("仅允许打开受信任的 GitHub HTTPS 链接".to_string());
    }

    #[cfg(windows)]
    {
        use crate::platform::win32_hook::wide;
        use std::ptr::null;
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let verb = wide("open");
        let target = wide(trimmed);
        let rc = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                target.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        if (rc as isize) <= 32 {
            return Err("无法调用系统默认浏览器打开页面".to_string());
        }
        Ok(())
    }

    #[cfg(not(windows))]
    {
        let _ = trimmed;
        Err("仅支持在 Windows 上打开默认浏览器".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn can_write_to_temp_dir_and_rejects_nonexistent_parent() {
        let dir = std::env::temp_dir().join("rust_calendar_writable_probe_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let fake_exe = dir.join("rust-calendar.exe");
        assert!(can_write_to_exe_dir(&fake_exe));
        let _ = std::fs::remove_dir_all(&dir);

        let missing = PathBuf::from(r"Z:\definitely_nonexistent_dir_xyz\rust-calendar.exe");
        assert!(!can_write_to_exe_dir(&missing));
    }

    #[test]
    fn replace_script_escapes_single_quotes_and_preserves_rollback() {
        let cur = PathBuf::from(r"C:\Users\O'Connor\Apps\rust-calendar.exe");
        let staged =
            PathBuf::from(r"C:\Users\O'Connor\AppData\Roaming\rust-calendar\updates\new.exe");
        let script = build_replace_powershell_script(4242, &cur, &staged);
        assert!(script.contains("4242"));
        assert!(script.contains(r"C:\Users\O''Connor\Apps\rust-calendar.exe"));
        assert!(script.contains(".bak"));
        assert!(script.contains(".new"));
        assert!(script.contains("Old process did not exit in time"));
        assert!(script.contains("Start-Process"));
        assert!(script.contains("Remove-Item"));
    }

    #[test]
    fn open_releases_page_rejects_non_https_and_untrusted_urls() {
        let err = open_releases_page("http://github.com/niosn/rust-calendar/releases")
            .expect_err("non-https url must be rejected");
        assert!(err.contains("HTTPS") || err.contains("受信任"), "unexpected error: {err}");

        assert!(
            open_releases_page("https://evil.com\\.githubusercontent.com/rust-calendar.exe")
                .is_err()
        );
    }
}
