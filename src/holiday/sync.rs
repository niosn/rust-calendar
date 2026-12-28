use super::HolidayEntry;
use chrono::NaiveDate;
use serde::Deserialize;
use std::time::Duration;

pub const DEFAULT_MIRRORS: &[&str] = &[
    "https://cdn.jsdelivr.net/gh/NateScarlet/holiday-cn@master/{year}.json",
    "https://fastly.jsdelivr.net/gh/NateScarlet/holiday-cn@master/{year}.json",
    "https://raw.githubusercontent.com/NateScarlet/holiday-cn/master/{year}.json",
];

#[derive(Debug, Deserialize)]
struct HolidayCnPayload {
    year: i32,
    days: Vec<HolidayEntry>,
}

pub fn parse_holiday_cn_json(raw: &str) -> Result<(i32, Vec<HolidayEntry>), String> {
    let payload: HolidayCnPayload =
        serde_json::from_str(raw).map_err(|e| format!("节假日 JSON 解析失败: {e}"))?;
    if payload.year < 2000 || payload.year > 2100 {
        return Err(format!("无效年份: {}", payload.year));
    }
    for entry in &payload.days {
        NaiveDate::parse_from_str(&entry.date, "%Y-%m-%d")
            .map_err(|e| format!("无效日期 '{}': {e}", entry.date))?;
    }
    Ok((payload.year, payload.days))
}

pub fn fetch_year_from_mirrors(
    year: i32,
    mirrors: &[&str],
) -> Result<(i32, Vec<HolidayEntry>), String> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(8)))
        .build()
        .new_agent();

    let mut last_err = String::from("未配置同步镜像源");
    for template in mirrors {
        let url = template.replace("{year}", &year.to_string());
        match agent.get(&url).call() {
            Ok(mut response) => match response.body_mut().read_to_string() {
                Ok(body) => match parse_holiday_cn_json(&body) {
                    Ok(parsed) => return Ok(parsed),
                    Err(e) => last_err = format!("{url}: {e}"),
                },
                Err(e) => last_err = format!("{url}: 读取响应失败: {e}"),
            },
            Err(e) => last_err = format!("{url}: 请求失败: {e}"),
        }
    }
    Err(format!("{year}年节假日同步失败 ({last_err})"))
}

pub fn sync_years(years: &[i32]) -> Result<Vec<(i32, Vec<HolidayEntry>)>, String> {
    let mut synced = Vec::new();
    let mut errors = Vec::new();

    for &year in years {
        match fetch_year_from_mirrors(year, DEFAULT_MIRRORS) {
            Ok(data) => synced.push(data),
            Err(err) => errors.push(err),
        }
    }

    if synced.is_empty() {
        return Err(errors.join("; "));
    }
    Ok(synced)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_corrupt_or_partial_json_returns_err() {
        assert!(parse_holiday_cn_json("{bad").is_err());
        assert!(parse_holiday_cn_json(r#"{"year": 2027}"#).is_err());
        assert!(
            parse_holiday_cn_json(
                r#"{"year": 2027, "days": [{"date": "not-a-date", "name": "元旦", "isOffDay": true}]}"#
            )
            .is_err()
        );
    }

    #[test]
    fn fetch_from_unreachable_mirrors_returns_err_without_panic() {
        let res = fetch_year_from_mirrors(2027, &["http://127.0.0.1:1/bad/{year}.json"]);
        assert!(res.is_err());
    }
}
