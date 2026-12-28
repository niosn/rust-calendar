use super::{CityResult, DailyForecast, WeatherData, wmo_to_weather};
use chrono::Utc;
use serde::Deserialize;
use std::time::Duration;

#[derive(Debug, Deserialize)]
struct ForecastPayload {
    current: ForecastCurrent,
    #[serde(default)]
    daily: Option<ForecastDaily>,
}

#[derive(Debug, Deserialize)]
struct ForecastCurrent {
    temperature_2m: f64,
    weather_code: u32,
    #[serde(default)]
    apparent_temperature: Option<f64>,
    #[serde(default)]
    relative_humidity_2m: Option<f64>,
    #[serde(default)]
    wind_speed_10m: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct ForecastDaily {
    #[serde(default)]
    time: Vec<String>,
    #[serde(default)]
    weather_code: Vec<u32>,
    #[serde(default)]
    temperature_2m_max: Vec<f64>,
    #[serde(default)]
    temperature_2m_min: Vec<f64>,
    #[serde(default)]
    precipitation_probability_max: Vec<Option<f64>>,
}

#[derive(Debug, Deserialize)]
struct GeocodingPayload {
    #[serde(default)]
    results: Vec<GeocodingItem>,
}

#[derive(Debug, Deserialize)]
struct GeocodingItem {
    name: String,
    #[serde(default)]
    admin1: String,
    #[serde(default)]
    country: String,
    latitude: f64,
    longitude: f64,
}

fn percent_encode_utf8(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for byte in input.as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            _ => {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    out
}

pub fn parse_forecast_json(
    raw: &str,
    city_name: &str,
    now_unix: i64,
) -> Result<WeatherData, String> {
    let payload: ForecastPayload =
        serde_json::from_str(raw).map_err(|e| format!("天气 JSON 解析失败: {e}"))?;
    let (kind, condition_zh) = wmo_to_weather(payload.current.weather_code);

    let daily = if let Some(d) = payload.daily {
        let len = d
            .time
            .len()
            .min(d.weather_code.len())
            .min(d.temperature_2m_max.len())
            .min(d.temperature_2m_min.len())
            .min(7);
        (0..len)
            .map(|i| {
                let (dkind, dcond) = wmo_to_weather(d.weather_code[i]);
                let precip = d
                    .precipitation_probability_max
                    .get(i)
                    .copied()
                    .flatten()
                    .map(|v| v.round().clamp(0.0, 100.0) as u32);
                DailyForecast {
                    date: d.time[i].clone(),
                    kind: dkind,
                    condition_zh: dcond.to_string(),
                    temp_min_c: d.temperature_2m_min[i].round() as i32,
                    temp_max_c: d.temperature_2m_max[i].round() as i32,
                    precip_prob_pct: precip,
                }
            })
            .collect()
    } else {
        Vec::new()
    };

    Ok(WeatherData {
        city_name: city_name.to_string(),
        temp_c: payload.current.temperature_2m.round() as i32,
        kind,
        condition_zh: condition_zh.to_string(),
        updated_at_unix: now_unix,
        feels_like_c: payload
            .current
            .apparent_temperature
            .map(|v| v.round() as i32),
        humidity_pct: payload
            .current
            .relative_humidity_2m
            .map(|v| v.round().clamp(0.0, 100.0) as u32),
        wind_kmh: payload.current.wind_speed_10m.map(|v| v as f32),
        daily,
    })
}

pub fn parse_geocoding_json(raw: &str) -> Result<Vec<CityResult>, String> {
    let payload: GeocodingPayload =
        serde_json::from_str(raw).map_err(|e| format!("城市搜索 JSON 解析失败: {e}"))?;
    Ok(payload
        .results
        .into_iter()
        .map(|item| CityResult {
            name: item.name,
            admin1: item.admin1,
            country: item.country,
            latitude: item.latitude,
            longitude: item.longitude,
        })
        .collect())
}

pub fn fetch_weather(lat: f64, lon: f64, city_name: &str) -> Result<WeatherData, String> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(8)))
        .build()
        .new_agent();
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,relative_humidity_2m,apparent_temperature,wind_speed_10m,weather_code&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max&forecast_days=7&timezone=auto"
    );
    let mut response = agent
        .get(&url)
        .call()
        .map_err(|e| format!("获取天气失败: {e}"))?;
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("读取天气响应失败: {e}"))?;
    parse_forecast_json(&body, city_name, Utc::now().timestamp())
}

pub fn search_cities(query: &str) -> Result<Vec<CityResult>, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(8)))
        .build()
        .new_agent();
    let encoded = percent_encode_utf8(trimmed);
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={encoded}&count=6&language=zh&format=json"
    );
    let mut response = agent
        .get(&url)
        .call()
        .map_err(|e| format!("搜索城市失败: {e}"))?;
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("读取城市结果失败: {e}"))?;
    parse_geocoding_json(&body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weather::WeatherKind;

    #[test]
    fn parse_forecast_and_geocoding_json() {
        let raw = r#"{
            "current": {
                "temperature_2m": 2.4,
                "weather_code": 0,
                "apparent_temperature": -0.6,
                "relative_humidity_2m": 45.0,
                "wind_speed_10m": 12.3
            },
            "daily": {
                "time": ["2026-12-28","2026-12-29","2026-12-30","2026-12-31","2027-01-01","2027-01-02","2027-01-03"],
                "weather_code": [0, 2, 3, 61, 71, 0, 1],
                "temperature_2m_max": [5.1, 4.2, 3.0, 1.4, -1.2, 2.0, 4.8],
                "temperature_2m_min": [-4.2, -5.0, -3.5, -4.1, -8.3, -6.0, -3.9],
                "precipitation_probability_max": [0, 10, 20, 75, 60, 0, 5]
            }
        }"#;
        let w = parse_forecast_json(raw, "北京", 1000).unwrap();
        assert_eq!(w.temp_c, 2);
        assert_eq!(w.kind, WeatherKind::Clear);
        assert_eq!(w.city_name, "北京");
        assert_eq!(w.feels_like_c, Some(-1));
        assert_eq!(w.humidity_pct, Some(45));
        assert_eq!(w.daily.len(), 7);
        assert_eq!(w.daily[0].date, "2026-12-28");
        assert_eq!(w.daily[0].temp_max_c, 5);
        assert_eq!(w.daily[0].temp_min_c, -4);
        assert_eq!(w.daily[3].kind, WeatherKind::Rain);
        assert_eq!(w.daily[3].precip_prob_pct, Some(75));

        let geo = r#"{"results":[{"name":"上海","admin1":"上海市","country":"中国","latitude":31.22,"longitude":121.46}]}"#;
        let cities = parse_geocoding_json(geo).unwrap();
        assert_eq!(cities.len(), 1);
        assert_eq!(cities[0].name, "上海");
    }

    #[test]
    fn corrupt_weather_json_fails_gracefully() {
        assert!(parse_forecast_json("{bad", "北京", 0).is_err());
        assert!(parse_geocoding_json("{}").unwrap().is_empty());
    }
}
