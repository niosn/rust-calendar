pub mod client;

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WeatherKind {
    Clear,
    PartlyCloudy,
    Cloudy,
    Fog,
    Rain,
    Snow,
    Thunder,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyForecast {
    pub date: String,
    pub kind: WeatherKind,
    pub condition_zh: String,
    pub temp_min_c: i32,
    pub temp_max_c: i32,
    #[serde(default)]
    pub precip_prob_pct: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeatherData {
    pub city_name: String,
    pub temp_c: i32,
    pub kind: WeatherKind,
    pub condition_zh: String,
    pub updated_at_unix: i64,
    #[serde(default)]
    pub feels_like_c: Option<i32>,
    #[serde(default)]
    pub humidity_pct: Option<u32>,
    #[serde(default)]
    pub wind_kmh: Option<f32>,
    #[serde(default)]
    pub daily: Vec<DailyForecast>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CityResult {
    pub name: String,
    pub admin1: String,
    pub country: String,
    pub latitude: f64,
    pub longitude: f64,
}

impl CityResult {
    pub fn display_label(&self) -> String {
        let mut parts = vec![self.name.as_str()];
        if !self.admin1.is_empty() && self.admin1 != self.name {
            parts.push(self.admin1.as_str());
        }
        if !self.country.is_empty() {
            parts.push(self.country.as_str());
        }
        parts.join(" · ")
    }
}

pub fn wmo_to_weather(code: u32) -> (WeatherKind, &'static str) {
    match code {
        0 => (WeatherKind::Clear, "晴"),
        1 => (WeatherKind::PartlyCloudy, "晴间多云"),
        2 => (WeatherKind::PartlyCloudy, "多云"),
        3 => (WeatherKind::Cloudy, "阴"),
        45 | 48 => (WeatherKind::Fog, "雾"),
        51 | 53 | 55 => (WeatherKind::Rain, "毛毛雨"),
        56 | 57 => (WeatherKind::Rain, "冻毛毛雨"),
        61 => (WeatherKind::Rain, "小雨"),
        63 => (WeatherKind::Rain, "中雨"),
        65 => (WeatherKind::Rain, "大雨"),
        66 | 67 => (WeatherKind::Rain, "冻雨"),
        71 => (WeatherKind::Snow, "小雪"),
        73 => (WeatherKind::Snow, "中雪"),
        75 => (WeatherKind::Snow, "大雪"),
        77 => (WeatherKind::Snow, "雪粒"),
        80..=82 => (WeatherKind::Rain, "阵雨"),
        85 | 86 => (WeatherKind::Snow, "阵雪"),
        95..=99 => (WeatherKind::Thunder, "雷阵雨"),
        _ => (WeatherKind::Cloudy, "多云"),
    }
}

pub fn load_weather_cache(path: &Path) -> Option<WeatherData> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save_weather_cache(path: &Path, data: &WeatherData) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(data)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(path, json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wmo_codes_map_to_expected_kinds() {
        assert_eq!(wmo_to_weather(0), (WeatherKind::Clear, "晴"));
        assert_eq!(wmo_to_weather(2), (WeatherKind::PartlyCloudy, "多云"));
        assert_eq!(wmo_to_weather(3), (WeatherKind::Cloudy, "阴"));
        assert_eq!(wmo_to_weather(45), (WeatherKind::Fog, "雾"));
        assert_eq!(wmo_to_weather(61), (WeatherKind::Rain, "小雨"));
        assert_eq!(wmo_to_weather(73), (WeatherKind::Snow, "中雪"));
        assert_eq!(wmo_to_weather(95), (WeatherKind::Thunder, "雷阵雨"));
    }

    #[test]
    fn weather_cache_roundtrip_and_corrupt_fallback() {
        let dir = std::env::temp_dir().join("rust_calendar_weather_cache");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("weather.json");

        let sample = WeatherData {
            city_name: "北京".into(),
            temp_c: 2,
            kind: WeatherKind::Clear,
            condition_zh: "晴".into(),
            updated_at_unix: 1_798_446_598,
            feels_like_c: Some(0),
            humidity_pct: Some(42),
            wind_kmh: Some(11.5),
            daily: vec![DailyForecast {
                date: "2026-12-28".into(),
                kind: WeatherKind::Clear,
                condition_zh: "晴".into(),
                temp_min_c: -4,
                temp_max_c: 5,
                precip_prob_pct: Some(10),
            }],
        };
        save_weather_cache(&path, &sample).unwrap();
        assert_eq!(load_weather_cache(&path), Some(sample));

        std::fs::write(&path, "not json").unwrap();
        assert!(load_weather_cache(&path).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
