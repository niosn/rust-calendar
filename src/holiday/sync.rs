use super::HolidayEntry;
use chrono::{Datelike, NaiveDate};
use serde::Deserialize;
use std::time::Duration;

pub const DEFAULT_MIRRORS: &[&str] = &[
    "https://cdn.jsdelivr.net/gh/NateScarlet/holiday-cn@master/{year}.json",
    "https://fastly.jsdelivr.net/gh/NateScarlet/holiday-cn@master/{year}.json",
    "https://raw.githubusercontent.com/NateScarlet/holiday-cn/master/{year}.json",
];

#[derive(Debug, Clone)]
pub struct SyncReport {
    pub synced: Vec<(i32, Vec<HolidayEntry>)>,
    pub errors: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct HolidayCnPayload {
    year: i32,
    days: Vec<HolidayEntry>,
}

pub fn parse_holiday_cn_json(raw: &str) -> Result<(i32, Vec<HolidayEntry>), String> {
    let payload: HolidayCnPayload =
        serde_json::from_str(raw).map_err(|e| format!("节假日 JSON 解析失败: {e}"))?;
    if !(2000..=2100).contains(&payload.year) {
        return Err(format!("无效年份: {}", payload.year));
    }
    if payload.days.is_empty() {
        return Err(format!("{}年节假日数据为空", payload.year));
    }
    for entry in &payload.days {
        let parsed = NaiveDate::parse_from_str(&entry.date, "%Y-%m-%d")
            .map_err(|e| format!("无效日期 '{}': {e}", entry.date))?;
        if parsed.year() != payload.year {
            return Err(format!(
                "日期 '{}' 与年份 {} 不匹配",
                entry.date, payload.year
            ));
        }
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
                    Ok((parsed_year, entries)) if parsed_year == year => {
                        return Ok((parsed_year, entries));
                    }
                    Ok((parsed_year, _)) => {
                        last_err = format!("{url}: 返回年份 {parsed_year} 与请求年份 {year} 不一致");
                    }
                    Err(e) => last_err = format!("{url}: {e}"),
                },
                Err(e) => last_err = format!("{url}: 读取响应失败: {e}"),
            },
            Err(e) => last_err = format!("{url}: 请求失败: {e}"),
        }
    }
    Err(format!("{year}年节假日同步失败 ({last_err})"))
}

pub fn sync_years(years: &[i32]) -> Result<SyncReport, String> {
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
    Ok(SyncReport { synced, errors })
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

    #[test]
    fn parse_rejects_empty_days_and_mismatched_entry_year() {
        assert!(parse_holiday_cn_json(r#"{"year": 2027, "days": []}"#).is_err());
        assert!(
            parse_holiday_cn_json(
                r#"{"year": 2027, "days": [{"date": "2026-01-01", "name": "元旦", "isOffDay": true}]}"#
            )
            .is_err()
        );
    }
}
