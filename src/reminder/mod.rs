use chrono::{DateTime, Duration, Local, NaiveDate, NaiveTime, TimeZone, Timelike};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::Path;

pub const MAX_CUSTOM_SNOOZE_SECS: i64 = 72 * 3600;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReminderItem {
    pub id: u64,
    pub date: String,
    pub hour: u32,
    pub minute: u32,
    pub content: String,
    #[serde(default)]
    pub snoozed_until_unix: Option<i64>,
    #[serde(default)]
    pub dismissed: bool,
}

fn local_trigger_unix(date: NaiveDate, hour: u32, minute: u32) -> Option<i64> {
    let time = NaiveTime::from_hms_opt(hour, minute, 0)?;
    let ndt = date.and_time(time);
    let local_dt = Local
        .from_local_datetime(&ndt)
        .earliest()
        .or_else(|| Local.from_local_datetime(&ndt).latest())?;
    Some(local_dt.timestamp())
}

impl ReminderItem {
    pub fn time_label(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    pub fn scheduled_unix(&self) -> Option<i64> {
        let date = NaiveDate::parse_from_str(&self.date, "%Y-%m-%d").ok()?;
        local_trigger_unix(date, self.hour, self.minute)
    }

    pub fn effective_trigger_unix(&self) -> Option<i64> {
        self.snoozed_until_unix.or_else(|| self.scheduled_unix())
    }

    pub fn status_label(&self) -> String {
        if self.dismissed {
            "已完成".to_string()
        } else if let Some(ts) = self.snoozed_until_unix {
            Local
                .timestamp_opt(ts, 0)
                .single()
                .map(|dt| format!("推迟至 {}", dt.format("%H:%M")))
                .unwrap_or_else(|| "已推迟".to_string())
        } else {
            "待提醒".to_string()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReminderStore {
    #[serde(default = "default_next_id")]
    next_id: u64,
    #[serde(default)]
    items: Vec<ReminderItem>,
}

impl Default for ReminderStore {
    fn default() -> Self {
        Self {
            next_id: 1,
            items: Vec::new(),
        }
    }
}

fn default_next_id() -> u64 {
    1
}

fn date_key(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

pub fn can_add_for_date(date: NaiveDate, today: NaiveDate) -> bool {
    date >= today
}

pub fn default_time_for_date(date: NaiveDate, now: DateTime<Local>) -> (u32, u32) {
    let today = now.date_naive();
    if date > today {
        return (9, 0);
    }
    let plus_ten = now + Duration::minutes(10);
    if plus_ten.date_naive() > today {
        (23, 59)
    } else {
        (plus_ten.hour(), plus_ten.minute())
    }
}

pub fn validate_new_reminder(
    date: NaiveDate,
    hour: u32,
    minute: u32,
    content: &str,
    now: DateTime<Local>,
) -> Result<(), String> {
    if !can_add_for_date(date, now.date_naive()) {
        return Err("历史日期不可添加提醒".to_string());
    }
    if content.trim().is_empty() {
        return Err("请输入提醒内容".to_string());
    }
    if hour > 23 || minute > 59 {
        return Err("请输入有效时间（00:00 - 23:59）".to_string());
    }
    let trigger = local_trigger_unix(date, hour, minute)
        .ok_or_else(|| "无法解析该提醒时间".to_string())?;
    if trigger <= now.timestamp() {
        return Err("只能选择当前时间之后的时间".to_string());
    }
    Ok(())
}

impl ReminderStore {
    pub fn load_or_default(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut store: Self = serde_json::from_str(&raw).unwrap_or_default();
        let max_id = store.items.iter().map(|i| i.id).max().unwrap_or(0);
        if store.next_id <= max_id {
            store.next_id = max_id.saturating_add(1);
        }
        store
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;

        let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
        let write_res: std::io::Result<()> = (|| {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(json.as_bytes())?;
            f.sync_all()?;
            Ok(())
        })();
        if let Err(err) = write_res {
            let _ = fs::remove_file(&tmp);
            return Err(err);
        }

        let mut last_err = None;
        for attempt in 0..3 {
            match fs::rename(&tmp, path) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    last_err = Some(e);
                    if attempt < 2 {
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    }
                }
            }
        }
        let _ = fs::remove_file(&tmp);
        Err(last_err.unwrap_or_else(|| std::io::Error::other("atomic rename failed")))
    }

    pub fn add(
        &mut self,
        date: NaiveDate,
        hour: u32,
        minute: u32,
        content: &str,
        now: DateTime<Local>,
    ) -> Result<u64, String> {
        validate_new_reminder(date, hour, minute, content, now)?;
        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        self.items.push(ReminderItem {
            id,
            date: date_key(date),
            hour,
            minute,
            content: content.trim().to_string(),
            snoozed_until_unix: None,
            dismissed: false,
        });
        Ok(id)
    }

    pub fn items_for_date(&self, date: NaiveDate) -> Vec<&ReminderItem> {
        let key = date_key(date);
        let mut list: Vec<&ReminderItem> = self.items.iter().filter(|i| i.date == key).collect();
        list.sort_by_key(|i| (i.hour, i.minute, i.id));
        list
    }

    pub fn has_any_for_date(&self, date: NaiveDate) -> bool {
        let key = date_key(date);
        self.items.iter().any(|i| i.date == key)
    }

    pub fn has_active_for_date(&self, date: NaiveDate) -> bool {
        let key = date_key(date);
        self.items.iter().any(|i| i.date == key && !i.dismissed)
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|i| i.id != id);
        self.items.len() != before
    }

    pub fn due_reminders(&self, now_unix: i64) -> Vec<ReminderItem> {
        let mut due: Vec<(i64, ReminderItem)> = self
            .items
            .iter()
            .filter(|i| !i.dismissed)
            .filter_map(|i| {
                let trig = i.effective_trigger_unix()?;
                if trig <= now_unix {
                    Some((trig, i.clone()))
                } else {
                    None
                }
            })
            .collect();
        due.sort_by_key(|(trig, item)| (*trig, item.id));
        due.into_iter().map(|(_, item)| item).collect()
    }

    pub fn dismiss(&mut self, id: u64) -> bool {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            item.dismissed = true;
            item.snoozed_until_unix = None;
            true
        } else {
            false
        }
    }

    pub fn snooze(&mut self, id: u64, duration_secs: i64, now_unix: i64) -> Result<i64, String> {
        if duration_secs <= 0 || duration_secs > MAX_CUSTOM_SNOOZE_SECS {
            return Err("推迟时长需在 1 分钟至 72 小时之间".to_string());
        }
        let item = self
            .items
            .iter_mut()
            .find(|i| i.id == id)
            .ok_or_else(|| "提醒不存在".to_string())?;
        let next_ts = now_unix.saturating_add(duration_secs);
        item.snoozed_until_unix = Some(next_ts);
        item.dismissed = false;
        Ok(next_ts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn local_dt(y: i32, m: u32, d: u32, h: u32, min: u32, sec: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(y, m, d, h, min, sec).unwrap()
    }

    #[test]
    fn rejects_past_dates_and_past_or_current_times_today() {
        let now = local_dt(2026, 12, 29, 9, 50, 30);
        let yesterday = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 29).unwrap();
        let tomorrow = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();

        assert!(!can_add_for_date(yesterday, today));
        assert!(can_add_for_date(today, today));
        assert!(can_add_for_date(tomorrow, today));

        assert!(validate_new_reminder(yesterday, 23, 59, "过去日期", now).is_err());
        assert!(validate_new_reminder(today, 9, 50, "当前分钟已过", now).is_err());
        assert!(validate_new_reminder(today, 9, 49, "过去时间", now).is_err());
        assert!(validate_new_reminder(today, 9, 51, "   ", now).is_err());
        assert!(validate_new_reminder(today, 24, 0, "非法小时", now).is_err());
        assert!(validate_new_reminder(today, 9, 51, "开会提醒", now).is_ok());
        assert!(validate_new_reminder(tomorrow, 0, 5, "明早提醒", now).is_ok());

        assert_eq!(default_time_for_date(tomorrow, now), (9, 0));
        assert_eq!(default_time_for_date(today, now), (10, 0));
    }

    #[test]
    fn multiple_reminders_per_day_sort_trigger_snooze_dismiss_and_persist() {
        let dir = std::env::temp_dir().join("rust_calendar_reminder_store_test");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("reminders.json");

        let now = local_dt(2026, 12, 29, 9, 50, 0);
        let today = now.date_naive();

        let mut store = ReminderStore::default();
        let id_late = store.add(today, 14, 30, "下午评审", now).unwrap();
        let id_early = store.add(today, 10, 0, "站会", now).unwrap();
        let id_mid = store.add(today, 10, 0, "喝水", now).unwrap();

        let day_items = store.items_for_date(today);
        assert_eq!(day_items.len(), 3);
        assert_eq!(day_items[0].id, id_early);
        assert_eq!(day_items[1].id, id_mid);
        assert_eq!(day_items[2].id, id_late);

        // Before 10:00 -> none due
        let t_0959 = local_dt(2026, 12, 29, 9, 59, 59).timestamp();
        assert!(store.due_reminders(t_0959).is_empty());

        // At 10:00 -> both 10:00 items due in deterministic order
        let t_1000 = local_dt(2026, 12, 29, 10, 0, 0).timestamp();
        let due = store.due_reminders(t_1000);
        assert_eq!(due.len(), 2);
        assert_eq!(due[0].id, id_early);
        assert_eq!(due[1].id, id_mid);

        // Snooze first by 10 min, dismiss second
        assert!(store.snooze(id_early, 0, t_1000).is_err());
        let next_ts = store.snooze(id_early, 600, t_1000).unwrap();
        assert_eq!(next_ts, t_1000 + 600);
        assert!(store.dismiss(id_mid));

        assert!(store.due_reminders(t_1000 + 599).is_empty());
        let due_snoozed = store.due_reminders(t_1000 + 600);
        assert_eq!(due_snoozed.len(), 1);
        assert_eq!(due_snoozed[0].id, id_early);

        // Persist & reload preserves snooze and dismissed state
        store.save(&path).expect("save succeeds");
        let reloaded = ReminderStore::load_or_default(&path);
        assert_eq!(reloaded, store);

        assert!(store.remove(id_late));
        assert_eq!(store.items_for_date(today).len(), 2);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
