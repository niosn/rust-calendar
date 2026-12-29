use super::{
    CURRENT_VERSION, LATEST_RELEASE_API_URL, RELEASE_EXE_NAME, ReleaseInfo,
    is_trusted_download_url, parse_github_release_json, parse_sha256_for_asset,
    verify_downloaded_exe,
};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const MAX_REDIRECTS: usize = 5;

fn user_agent() -> String {
    format!("rust-calendar/{CURRENT_VERSION}")
}

fn get_with_validated_redirects(
    initial_url: &str,
    accept: Option<&str>,
    connect_secs: u64,
    global_secs: u64,
    require_trusted_initial: bool,
) -> Result<ureq::http::Response<ureq::Body>, String> {
    if require_trusted_initial && !is_trusted_download_url(initial_url) {
        return Err("请求地址不受信任".to_string());
    }

    let agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(connect_secs)))
        .timeout_global(Some(Duration::from_secs(global_secs)))
        .build()
        .new_agent();

    let mut current_url = initial_url.to_string();
    for _ in 0..=MAX_REDIRECTS {
        let mut req = agent.get(&current_url).header("User-Agent", &user_agent());
        if let Some(a) = accept {
            req = req.header("Accept", a);
        }
        let resp = req
            .call()
            .map_err(|e| format!("网络请求异常：{e}"))?;

        let status = resp.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let location = resp
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| "重定向响应缺少 Location 地址".to_string())?;
            if !is_trusted_download_url(location) {
                return Err("重定向目标地址不受信任，已中止请求".to_string());
            }
            current_url = location.to_string();
            continue;
        }
        if !(200..300).contains(&status) {
            return Err(format!("服务器返回异常状态码：HTTP {status}"));
        }
        return Ok(resp);
    }

    Err("重定向次数过多".to_string())
}

pub fn fetch_latest_release() -> Result<ReleaseInfo, String> {
    fetch_latest_release_from(LATEST_RELEASE_API_URL)
}

pub fn fetch_latest_release_from(url: &str) -> Result<ReleaseInfo, String> {
    let mut response = get_with_validated_redirects(
        url,
        Some("application/vnd.github+json"),
        10,
        20,
        false,
    )
    .map_err(|e| format!("检查更新失败（{e}）"))?;

    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("读取更新响应失败：{e}"))?;

    parse_github_release_json(&body)
}

fn fetch_expected_sha256(sha256_url: &str) -> Result<String, String> {
    let mut response = get_with_validated_redirects(sha256_url, None, 10, 20, true)
        .map_err(|e| format!("下载 SHA256SUMS.txt 失败（{e}）"))?;

    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("读取 SHA256SUMS.txt 失败：{e}"))?;

    parse_sha256_for_asset(&text, RELEASE_EXE_NAME)
        .ok_or_else(|| format!("SHA256SUMS.txt 中未找到 {RELEASE_EXE_NAME} 的校验值"))
}

pub fn download_release_exe<F>(
    info: &ReleaseInfo,
    staging_dir: &Path,
    on_progress: F,
) -> Result<PathBuf, String>
where
    F: Fn(u64, Option<u64>),
{
    if !is_trusted_download_url(&info.exe_download_url) {
        return Err("安装包下载地址不受信任".to_string());
    }

    let expected_sha256 = match info.sha256_url.as_deref() {
        Some(url) => Some(fetch_expected_sha256(url)?),
        None => None,
    };

    fs::create_dir_all(staging_dir).map_err(|e| format!("无法创建更新缓存目录：{e}"))?;

    let safe_ver: String = info
        .version
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' { c } else { '_' })
        .collect();
    let final_path = staging_dir.join(format!("rust-calendar-update-{safe_ver}.exe"));
    let part_path = staging_dir.join(format!("rust-calendar-update-{safe_ver}.exe.part"));
    let _ = fs::remove_file(&part_path);

    let mut response =
        get_with_validated_redirects(&info.exe_download_url, None, 15, 300, true)
            .map_err(|e| format!("下载新版安装包失败（{e}）"))?;

    let total_bytes = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .or(info.exe_size_bytes);

    let mut out = File::create(&part_path).map_err(|e| format!("创建临时安装包失败：{e}"))?;
    let mut reader = response.body_mut().as_reader();
    let mut buf = [0u8; 64 * 1024];
    let mut downloaded: u64 = 0;
    let mut last_reported: u64 = 0;
    on_progress(0, total_bytes);

    let copy_res: Result<(), String> = (|| {
        loop {
            let n = reader
                .read(&mut buf)
                .map_err(|e| format!("下载中断：{e}"))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])
                .map_err(|e| format!("写入临时安装包失败：{e}"))?;
            downloaded += n as u64;
            if downloaded.saturating_sub(last_reported) >= 128 * 1024 {
                last_reported = downloaded;
                on_progress(downloaded, total_bytes);
            }
        }
        out.flush()
            .map_err(|e| format!("刷新临时安装包失败：{e}"))?;
        Ok(())
    })();
    drop(out);

    if let Err(err) = copy_res {
        let _ = fs::remove_file(&part_path);
        return Err(err);
    }

    on_progress(downloaded, total_bytes.or(Some(downloaded)));

    if let Err(err) = verify_downloaded_exe(&part_path, expected_sha256.as_deref()) {
        let _ = fs::remove_file(&part_path);
        return Err(err);
    }

    let _ = fs::remove_file(&final_path);
    if let Err(e) = fs::rename(&part_path, &final_path) {
        let _ = fs::remove_file(&part_path);
        return Err(format!("保存已校验安装包失败：{e}"));
    }

    Ok(final_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fetch_from_unreachable_url_returns_err_without_panic() {
        let err = fetch_latest_release_from("http://127.0.0.1:1/unreachable-release.json")
            .expect_err("unreachable endpoint must return Err");
        assert!(
            !err.contains("not implemented"),
            "must return real network error, got: {err}"
        );
    }

    #[test]
    fn download_rejects_untrusted_url_before_touching_network() {
        let dir = std::env::temp_dir().join("rust_calendar_dl_untrusted_test");
        let info = ReleaseInfo {
            tag_name: "v9.9.9".into(),
            version: "9.9.9".into(),
            html_url: "https://github.com/niosn/rust-calendar/releases/tag/v9.9.9".into(),
            body: String::new(),
            exe_download_url: "https://evil.example.com/rust-calendar.exe".into(),
            sha256_url: None,
            exe_size_bytes: Some(1234),
        };
        let err = download_release_exe(&info, &dir, |_, _| {})
            .expect_err("untrusted download URL must fail");
        assert!(err.contains("不受信任"), "unexpected error: {err}");
    }
}
