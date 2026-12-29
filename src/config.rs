use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const MIN_CALENDAR_SCALE: f32 = 1.0;
pub const MAX_CALENDAR_SCALE: f32 = 1.8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReminderPopupPosition {
    TopLeft,
    BottomLeft,
    Center,
    TopRight,
    #[default]
    BottomRight,
}

impl ReminderPopupPosition {
    pub const ALL: [ReminderPopupPosition; 5] = [
        ReminderPopupPosition::TopLeft,
        ReminderPopupPosition::BottomLeft,
        ReminderPopupPosition::Center,
        ReminderPopupPosition::TopRight,
        ReminderPopupPosition::BottomRight,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ReminderPopupPosition::TopLeft => "左上",
            ReminderPopupPosition::BottomLeft => "左下",
            ReminderPopupPosition::Center => "居中",
            ReminderPopupPosition::TopRight => "右上",
            ReminderPopupPosition::BottomRight => "右下",
        }
    }
}

pub fn clamp_calendar_scale(scale: f32) -> f32 {
    if !scale.is_finite() {
        return MIN_CALENDAR_SCALE;
    }
    scale.clamp(MIN_CALENDAR_SCALE, MAX_CALENDAR_SCALE)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub city_name: String,
    pub latitude: f64,
    pub longitude: f64,
    pub takeover_enabled: bool,
    pub autostart_enabled: bool,
    pub show_tray_icon: bool,
    pub auto_hide_on_blur: bool,
    pub calendar_scale: f32,
    pub last_holiday_sync_unix: Option<i64>,
    pub auto_check_updates: bool,
    pub last_update_check_unix: Option<i64>,
    pub reminder_popup_position: ReminderPopupPosition,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            city_name: "北京".to_string(),
            latitude: 39.9042,
            longitude: 116.4074,
            takeover_enabled: true,
            autostart_enabled: false,
            show_tray_icon: true,
            auto_hide_on_blur: true,
            calendar_scale: MIN_CALENDAR_SCALE,
            last_holiday_sync_unix: None,
            auto_check_updates: true,
            last_update_check_unix: None,
            reminder_popup_position: ReminderPopupPosition::BottomRight,
        }
    }
}

pub fn app_data_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA")
        && !appdata.trim().is_empty()
    {
        return PathBuf::from(appdata).join("rust-calendar");
    }
    PathBuf::from(".").join("rust-calendar-data")
}

pub fn load_config(path: &Path) -> AppConfig {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return AppConfig::default();
    };
    let mut cfg: AppConfig = serde_json::from_str(&raw).unwrap_or_default();
    cfg.calendar_scale = clamp_calendar_scale(cfg.calendar_scale);
    if !cfg.takeover_enabled {
        cfg.show_tray_icon = true;
    }
    cfg
}

pub fn save_config(path: &Path, config: &AppConfig) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(config)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(path, json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_config_missing_file_returns_default() {
        let dir = std::env::temp_dir().join("rust_calendar_cfg_missing");
        let _ = std::fs::remove_dir_all(&dir);
        let cfg = load_config(&dir.join("config.json"));
        assert_eq!(cfg.city_name, "北京");
        assert!(cfg.takeover_enabled);
        assert!(!cfg.autostart_enabled);
        assert!(cfg.show_tray_icon);
        assert!(cfg.auto_hide_on_blur);
        assert_eq!(cfg.calendar_scale, 1.0);
        assert!(cfg.auto_check_updates);
        assert_eq!(cfg.last_update_check_unix, None);
        assert_eq!(cfg.reminder_popup_position, ReminderPopupPosition::BottomRight);
    }

    #[test]
    fn load_config_legacy_json_defaults_auto_check_updates_true() {
        let dir = std::env::temp_dir().join("rust_calendar_cfg_legacy_update");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        std::fs::write(&path, r#"{"city_name": "深圳"}"#).unwrap();
        let cfg = load_config(&path);
        assert_eq!(cfg.city_name, "深圳");
        assert!(cfg.auto_check_updates);
        assert_eq!(cfg.last_update_check_unix, None);
        assert_eq!(cfg.reminder_popup_position, ReminderPopupPosition::BottomRight);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_config_clamps_out_of_range_scale() {
        let dir = std::env::temp_dir().join("rust_calendar_cfg_scale_clamp");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("config.json");
        std::fs::write(&path, r#"{"calendar_scale": 0.4}"#).unwrap();
        assert_eq!(load_config(&path).calendar_scale, MIN_CALENDAR_SCALE);
        std::fs::write(&path, r#"{"calendar_scale": 5.0}"#).unwrap();
        assert_eq!(load_config(&path).calendar_scale, MAX_CALENDAR_SCALE);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_config_corrupt_json_falls_back_to_default() {
        let dir = std::env::temp_dir().join("rust_calendar_cfg_corrupt");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("config.json");
        std::fs::write(&path, "{not valid json").unwrap();
        let cfg = load_config(&path);
        assert_eq!(cfg, AppConfig::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_config_forces_tray_icon_on_when_takeover_disabled() {
        let dir = std::env::temp_dir().join("rust_calendar_cfg_tray_guard");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("config.json");
        std::fs::write(&path, r#"{"takeover_enabled": false, "show_tray_icon": false}"#).unwrap();
        let cfg = load_config(&path);
        assert!(!cfg.takeover_enabled);
        assert!(cfg.show_tray_icon);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_and_reload_config_roundtrip() {
        let dir = std::env::temp_dir().join("rust_calendar_cfg_roundtrip");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("nested").join("config.json");
        let cfg = AppConfig {
            city_name: "上海".into(),
            latitude: 31.2304,
            longitude: 121.4737,
            takeover_enabled: true,
            autostart_enabled: true,
            show_tray_icon: false,
            auto_hide_on_blur: false,
            calendar_scale: 1.35,
            last_holiday_sync_unix: Some(1_798_446_598),
            auto_check_updates: false,
            last_update_check_unix: Some(1_798_450_000),
            reminder_popup_position: ReminderPopupPosition::TopLeft,
        };
        save_config(&path, &cfg).unwrap();
        assert_eq!(load_config(&path), cfg);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
