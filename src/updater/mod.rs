pub mod apply;
pub mod client;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::Path;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_PAGE_URL: &str = "https://github.com/niosn/rust-calendar/releases";
pub const LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/niosn/rust-calendar/releases/latest";
pub const LATEST_RELEASE_WEB_URL: &str = "https://github.com/niosn/rust-calendar/releases/latest";
const REPO_RELEASES_PATH: &str = "/niosn/rust-calendar/releases";
const REPO_RELEASES_TAG_PREFIX: &str = "/niosn/rust-calendar/releases/tag/";
pub const RELEASE_EXE_NAME: &str = "rust-calendar.exe";
pub const SHA256_ASSET_NAME: &str = "SHA256SUMS.txt";
pub const AUTO_CHECK_INTERVAL_SECS: i64 = 24 * 3600;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub version: String,
    pub html_url: String,
    pub body: String,
    pub exe_download_url: String,
    pub sha256_url: Option<String>,
    pub exe_size_bytes: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct GithubReleaseResponse {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    #[serde(default)]
    size: Option<u64>,
    browser_download_url: String,
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let core = stripped.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(cur), Some(cand)) => cand > cur,
        _ => false,
    }
}

pub fn needs_auto_check(last_check_unix: Option<i64>, now_unix: i64, enabled: bool) -> bool {
    if !enabled {
        return false;
    }
    match last_check_unix {
        None => true,
        Some(ts) => now_unix.saturating_sub(ts) >= AUTO_CHECK_INTERVAL_SECS,
    }
}

pub fn is_trusted_download_url(url: &str) -> bool {
    if url
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return false;
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host_port.is_empty() || host_port.contains('@') {
        return false;
    }
    let (host, port) = match host_port.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (host_port, None),
    };
    if let Some(p) = port
        && p != "443"
    {
        return false;
    }
    matches!(
        host.to_ascii_lowercase().as_str(),
        "github.com"
            | "api.github.com"
            | "objects.githubusercontent.com"
            | "release-assets.githubusercontent.com"
    )
}

pub fn parse_github_release_json(raw: &str) -> Result<ReleaseInfo, String> {
    let parsed: GithubReleaseResponse =
        serde_json::from_str(raw).map_err(|e| format!("解析版本信息失败：{e}"))?;

    if parsed.draft || parsed.prerelease {
        return Err("最新条目为草稿或预发布版本，已跳过".to_string());
    }

    let (maj, min, pat) = parse_semver(&parsed.tag_name)
        .ok_or_else(|| format!("无法识别版本号：{}", parsed.tag_name))?;
    let version = format!("{maj}.{min}.{pat}");

    if !is_trusted_download_url(&parsed.html_url) {
        return Err("发布页链接不受信任".to_string());
    }

    let exe_asset = parsed
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(RELEASE_EXE_NAME))
        .ok_or_else(|| format!("该版本未包含 {RELEASE_EXE_NAME} 安装包"))?;

    if !is_trusted_download_url(&exe_asset.browser_download_url) {
        return Err("安装包下载地址不受信任".to_string());
    }

    let sha256_url = match parsed
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(SHA256_ASSET_NAME))
    {
        Some(asset) => {
            if !is_trusted_download_url(&asset.browser_download_url) {
                return Err("校验文件下载地址不受信任".to_string());
            }
            Some(asset.browser_download_url.clone())
        }
        None => None,
    };

    Ok(ReleaseInfo {
        tag_name: parsed.tag_name,
        version,
        html_url: parsed.html_url,
        body: parsed.body.unwrap_or_default().trim().to_string(),
        exe_download_url: exe_asset.browser_download_url.clone(),
        sha256_url,
        exe_size_bytes: exe_asset.size,
    })
}

pub fn parse_release_from_latest_redirect_location(location: &str) -> Result<ReleaseInfo, String> {
    let trimmed = location.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return Err("发布页重定向地址无效".to_string());
    }

    let full_url = if trimmed.starts_with('/') {
        format!("https://github.com{trimmed}")
    } else {
        trimmed.to_string()
    };

    if !is_trusted_download_url(&full_url) {
        return Err("发布页重定向地址不受信任".to_string());
    }

    let without_scheme = full_url
        .strip_prefix("https://")
        .ok_or_else(|| "发布页重定向地址不受信任".to_string())?;
    let (host_port, path_and_query) = without_scheme
        .split_once('/')
        .ok_or_else(|| "发布页重定向缺少路径".to_string())?;
    let host = host_port.split(':').next().unwrap_or("");
    if !host.eq_ignore_ascii_case("github.com") {
        return Err("发布页重定向域名不受信任".to_string());
    }

    let path_only = path_and_query.split(['?', '#']).next().unwrap_or("");
    let normalized_path = format!("/{path_only}");
    let lower_path = normalized_path.to_ascii_lowercase();

    if lower_path == REPO_RELEASES_PATH || lower_path == format!("{REPO_RELEASES_PATH}/") {
        return Err("仓库暂无已发布的正式版本".to_string());
    }

    if !lower_path.starts_with(REPO_RELEASES_TAG_PREFIX) {
        return Err("发布页重定向地址不匹配目标仓库".to_string());
    }

    let tag = &normalized_path[REPO_RELEASES_TAG_PREFIX.len()..];
    if tag.is_empty()
        || !tag
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err(format!("无法识别版本号：{tag}"));
    }

    let (maj, min, pat) =
        parse_semver(tag).ok_or_else(|| format!("无法识别版本号：{tag}"))?;
    let version = format!("{maj}.{min}.{pat}");

    Ok(ReleaseInfo {
        tag_name: tag.to_string(),
        version,
        html_url: format!("{RELEASES_PAGE_URL}/tag/{tag}"),
        body: String::new(),
        exe_download_url: format!("{RELEASES_PAGE_URL}/download/{tag}/{RELEASE_EXE_NAME}"),
        sha256_url: Some(format!(
            "{RELEASES_PAGE_URL}/download/{tag}/{SHA256_ASSET_NAME}"
        )),
        exe_size_bytes: None,
    })
}

pub fn parse_sha256_for_asset(sums_text: &str, filename: &str) -> Option<String> {
    let text = sums_text.strip_prefix('\u{FEFF}').unwrap_or(sums_text);
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let (Some(hash), Some(name)) = (parts.next(), parts.next()) else {
            continue;
        };
        let clean_name = name.strip_prefix('*').unwrap_or(name);
        if clean_name.eq_ignore_ascii_case(filename)
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

pub fn compute_file_sha256_hex(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("无法读取下载文件：{e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("读取下载文件失败：{e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

pub fn verify_downloaded_exe(path: &Path, expected_sha256: Option<&str>) -> Result<(), String> {
    let mut file = File::open(path).map_err(|e| format!("无法打开下载文件：{e}"))?;
    let mut magic = [0u8; 2];
    let n = file
        .read(&mut magic)
        .map_err(|e| format!("读取文件头失败：{e}"))?;
    if n < 2 || &magic != b"MZ" {
        return Err("下载的文件不是有效的 Windows 可执行程序".to_string());
    }
    drop(file);

    if let Some(expected) = expected_sha256 {
        let actual = compute_file_sha256_hex(path)?;
        if !actual.eq_ignore_ascii_case(expected.trim()) {
            return Err("安装包 SHA-256 校验不匹配，已取消更新".to_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_v_prefix_and_numeric_ordering() {
        assert_eq!(parse_semver("0.3.0"), Some((0, 3, 0)));
        assert_eq!(parse_semver("v1.10.2"), Some((1, 10, 2)));
        assert_eq!(parse_semver("V0.4.1"), Some((0, 4, 1)));
        assert_eq!(parse_semver("invalid"), None);
        assert!(is_newer_version("0.3.0", "v0.10.0"));
        assert!(is_newer_version("v0.3.0", "0.3.1"));
        assert!(is_newer_version("0.3.9", "1.0.0"));
        assert!(!is_newer_version("0.3.0", "v0.3.0"));
        assert!(!is_newer_version("0.3.1", "v0.3.0"));
    }

    #[test]
    fn needs_auto_check_respects_enabled_flag_and_24h_threshold() {
        assert!(!needs_auto_check(None, 1_000_000, false));
        assert!(needs_auto_check(None, 1_000_000, true));
        assert!(!needs_auto_check(Some(1_000_000), 1_000_000 + 3600, true));
        assert!(needs_auto_check(
            Some(1_000_000),
            1_000_000 + AUTO_CHECK_INTERVAL_SECS,
            true
        ));
    }

    #[test]
    fn parse_github_release_json_extracts_exe_and_sha256_assets() {
        let json = r###"{
            "tag_name": "v0.4.0",
            "html_url": "https://github.com/niosn/rust-calendar/releases/tag/v0.4.0",
            "body": "## 更新亮点\n- 支持软件自动更新",
            "draft": false,
            "prerelease": false,
            "assets": [
                {
                    "name": "rust-calendar.exe",
                    "size": 8856576,
                    "browser_download_url": "https://github.com/niosn/rust-calendar/releases/download/v0.4.0/rust-calendar.exe"
                },
                {
                    "name": "SHA256SUMS.txt",
                    "size": 192,
                    "browser_download_url": "https://github.com/niosn/rust-calendar/releases/download/v0.4.0/SHA256SUMS.txt"
                }
            ]
        }"###;
        let info = parse_github_release_json(json).expect("valid release JSON");
        assert_eq!(info.tag_name, "v0.4.0");
        assert_eq!(info.version, "0.4.0");
        assert_eq!(
            info.html_url,
            "https://github.com/niosn/rust-calendar/releases/tag/v0.4.0"
        );
        assert!(info.body.contains("支持软件自动更新"));
        assert_eq!(info.exe_size_bytes, Some(8_856_576));
        assert!(info.sha256_url.is_some());
    }

    #[test]
    fn parse_github_release_json_rejects_draft_prerelease_missing_exe_and_untrusted_urls() {
        let draft = r#"{"tag_name":"v0.4.0","html_url":"https://github.com/a/b","draft":true,"prerelease":false,"assets":[]}"#;
        assert!(parse_github_release_json(draft).is_err());

        let pre = r#"{"tag_name":"v0.4.0-rc1","html_url":"https://github.com/a/b","draft":false,"prerelease":true,"assets":[]}"#;
        assert!(parse_github_release_json(pre).is_err());

        let no_exe = r#"{"tag_name":"v0.4.0","html_url":"https://github.com/a/b","draft":false,"prerelease":false,"assets":[{"name":"README.md","browser_download_url":"https://github.com/a/b/README.md"}]}"#;
        assert!(parse_github_release_json(no_exe).is_err());

        let evil_host = r#"{"tag_name":"v0.4.0","html_url":"https://github.com/a/b","draft":false,"prerelease":false,"assets":[{"name":"rust-calendar.exe","browser_download_url":"https://evil.example.com/rust-calendar.exe"}]}"#;
        assert!(parse_github_release_json(evil_host).is_err());

        let insecure_http = r#"{"tag_name":"v0.4.0","html_url":"https://github.com/a/b","draft":false,"prerelease":false,"assets":[{"name":"rust-calendar.exe","browser_download_url":"http://github.com/niosn/rust-calendar/releases/download/v0.4.0/rust-calendar.exe"}]}"#;
        assert!(parse_github_release_json(insecure_http).is_err());

        assert!(is_trusted_download_url(
            "https://objects.githubusercontent.com/github-production-release-asset/123"
        ));
        assert!(is_trusted_download_url(
            "https://release-assets.githubusercontent.com/github-production-release-asset/456"
        ));
        assert!(!is_trusted_download_url(
            "https://github.com.evil.com/rust-calendar.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://evil.com\\.githubusercontent.com/rust-calendar.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://github.com:8443/niosn/rust-calendar/releases"
        ));
        assert!(!is_trusted_download_url(
            "https://raw.githubusercontent.com/attacker/repo/main/rust-calendar.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://gist.githubusercontent.com/attacker/123/raw/rust-calendar.exe"
        ));
    }

    #[test]
    fn parse_sha256_handles_utf8_bom_crlf_and_star_prefix() {
        let hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let bom_crlf = format!(
            "\u{FEFF}{hash}  rust-calendar.exe\r\nffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff  rust-calendar-v0.4.0.zip\r\n"
        );
        assert_eq!(
            parse_sha256_for_asset(&bom_crlf, "rust-calendar.exe").as_deref(),
            Some(hash)
        );

        let star_upper = format!("{} *rust-calendar.exe\n", hash.to_uppercase());
        assert_eq!(
            parse_sha256_for_asset(&star_upper, "rust-calendar.exe").as_deref(),
            Some(hash)
        );

        assert_eq!(parse_sha256_for_asset("notahash  rust-calendar.exe", "rust-calendar.exe"), None);
    }

    #[test]
    fn verify_downloaded_exe_checks_mz_header_and_sha256_digest() {
        let dir = std::env::temp_dir().join("rust_calendar_updater_verify_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let valid_path = dir.join("valid.exe");
        std::fs::write(&valid_path, b"MZ\x90\x00dummy-pe-payload").unwrap();
        let digest = compute_file_sha256_hex(&valid_path).expect("hash computes");
        assert_eq!(digest.len(), 64);
        assert!(verify_downloaded_exe(&valid_path, Some(&digest)).is_ok());
        assert!(verify_downloaded_exe(&valid_path, Some(&digest.to_uppercase())).is_ok());
        assert!(
            verify_downloaded_exe(
                &valid_path,
                Some("0000000000000000000000000000000000000000000000000000000000000000")
            )
            .is_err()
        );

        let bad_magic = dir.join("html_error.exe");
        std::fs::write(&bad_magic, b"<html>404 Not Found</html>").unwrap();
        assert!(verify_downloaded_exe(&bad_magic, None).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_release_from_latest_redirect_location_accepts_valid_and_rejects_untrusted() {
        let info = parse_release_from_latest_redirect_location(
            "https://github.com/niosn/rust-calendar/releases/tag/v0.4.0",
        )
        .expect("valid absolute redirect must parse");
        assert_eq!(info.tag_name, "v0.4.0");
        assert_eq!(info.version, "0.4.0");
        assert_eq!(
            info.html_url,
            "https://github.com/niosn/rust-calendar/releases/tag/v0.4.0"
        );
        assert_eq!(
            info.exe_download_url,
            "https://github.com/niosn/rust-calendar/releases/download/v0.4.0/rust-calendar.exe"
        );
        assert_eq!(
            info.sha256_url.as_deref(),
            Some("https://github.com/niosn/rust-calendar/releases/download/v0.4.0/SHA256SUMS.txt")
        );

        let rel = parse_release_from_latest_redirect_location(
            "/niosn/rust-calendar/releases/tag/v1.2.3?ref=latest#top",
        )
        .expect("valid relative redirect must parse");
        assert_eq!(rel.tag_name, "v1.2.3");
        assert_eq!(rel.version, "1.2.3");

        assert!(
            parse_release_from_latest_redirect_location(
                "https://github.com/niosn/rust-calendar/releases"
            )
            .is_err()
        );
        assert!(
            parse_release_from_latest_redirect_location(
                "https://evil.example.com/niosn/rust-calendar/releases/tag/v9.9.9"
            )
            .is_err()
        );
        assert!(
            parse_release_from_latest_redirect_location(
                "https://github.com/attacker/other/releases/tag/v9.9.9"
            )
            .is_err()
        );
        assert!(
            parse_release_from_latest_redirect_location(
                "https://github.com/niosn/rust-calendar/releases/tag/v0.4.0/extra"
            )
            .is_err()
        );
        assert!(
            parse_release_from_latest_redirect_location(
                "https://github.com/niosn/rust-calendar/releases/tag/not-a-semver"
            )
            .is_err()
        );
    }
}
