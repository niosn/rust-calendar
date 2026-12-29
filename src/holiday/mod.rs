pub mod sync;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

const EMBEDDED_2026: &str = include_str!("../../assets/holidays_2026.json");
const EMBEDDED_2027: &str = include_str!("../../assets/holidays_2027.json");
const AUTO_SYNC_INTERVAL_SECS: i64 = 24 * 60 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DayBadge {
    Rest,
    Work,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HolidayEntry {
    pub date: String,
    pub name: String,
    #[serde(rename = "isOffDay")]
    pub is_off_day: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedHolidays {
    years: BTreeMap<i32, Vec<HolidayEntry>>,
}

#[derive(Debug, Clone, Default)]
pub struct HolidayStore {
    years: BTreeMap<i32, Vec<HolidayEntry>>,
    by_date: HashMap<NaiveDate, HolidayEntry>,
}

impl HolidayStore {
    pub fn from_embedded() -> Self {
        let mut store = Self::default();
        for raw in [EMBEDDED_2026, EMBEDDED_2027] {
            if let Ok((year, entries)) = sync::parse_holiday_cn_json(raw) {
                store.merge_year(year, entries);
            }
        }
        store
    }

    pub fn load_or_default(path: &Path) -> Self {
        let mut store = Self::from_embedded();
        if let Ok(raw) = std::fs::read_to_string(path)
            && let Ok(persisted) = serde_json::from_str::<PersistedHolidays>(&raw)
        {
            for (year, entries) in persisted.years {
                store.merge_year(year, entries);
            }
        }
        store
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let persisted = PersistedHolidays {
            years: self.years.clone(),
        };
        let json = serde_json::to_string_pretty(&persisted)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(path, json)
    }

    pub fn merge_year(&mut self, year: i32, entries: Vec<HolidayEntry>) {
        if entries.is_empty() {
            return;
        }
        self.years.insert(year, entries);
        self.rebuild_index();
    }

    fn rebuild_index(&mut self) {
        self.by_date.clear();
        for entries in self.years.values() {
            for entry in entries {
                if let Ok(date) = NaiveDate::parse_from_str(&entry.date, "%Y-%m-%d") {
                    self.by_date.insert(date, entry.clone());
                }
            }
        }
    }

    pub fn badge_for(&self, date: NaiveDate) -> Option<DayBadge> {
        self.by_date.get(&date).map(|entry| {
            if entry.is_off_day {
                DayBadge::Rest
            } else {
                DayBadge::Work
            }
        })
    }

    pub fn holiday_name_for(&self, date: NaiveDate) -> Option<&str> {
        self.by_date.get(&date).map(|entry| entry.name.as_str())
    }

    pub fn covered_years(&self) -> Vec<i32> {
        self.years.keys().copied().collect()
    }

    pub fn next_upcoming_holiday(&self, from_date: NaiveDate) -> Option<(String, i64)> {
        let current_off_name = self
            .by_date
            .get(&from_date)
            .filter(|e| e.is_off_day)
            .map(|e| e.name.as_str());

        let mut best: Option<(NaiveDate, &str)> = None;
        for (&date, entry) in &self.by_date {
            if !entry.is_off_day || date <= from_date {
                continue;
            }
            if let Some(cur_name) = current_off_name
                && entry.name == cur_name
                && (date - from_date).num_days() <= 14
            {
                continue;
            }
            if best.is_none_or(|(best_d, _)| date < best_d) {
                best = Some((date, entry.name.as_str()));
            }
        }
        best.map(|(date, name)| {
            (
                format!("{}年{name}", date.year()),
                (date - from_date).num_days(),
            )
        })
    }

    pub fn needs_auto_sync(last_sync_unix: Option<i64>, now_unix: i64) -> bool {
        match last_sync_unix {
            None => true,
            Some(last) => now_unix.saturating_sub(last) >= AUTO_SYNC_INTERVAL_SECS,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_store_covers_2026_and_2027_badges() {
        let store = HolidayStore::from_embedded();
        assert!(store.covered_years().contains(&2026));
        assert!(store.covered_years().contains(&2027));
        assert_eq!(
            store.badge_for(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()),
            Some(DayBadge::Rest)
        );
        assert_eq!(
            store.badge_for(NaiveDate::from_ymd_opt(2027, 1, 31).unwrap()),
            Some(DayBadge::Work)
        );
        assert_eq!(
            store.badge_for(NaiveDate::from_ymd_opt(2027, 2, 5).unwrap()),
            Some(DayBadge::Rest)
        );
        assert_eq!(
            store.badge_for(NaiveDate::from_ymd_opt(2027, 2, 14).unwrap()),
            Some(DayBadge::Work)
        );
    }

    #[test]
    fn next_upcoming_holiday_finds_2027_new_year_countdown() {
        let store = HolidayStore::from_embedded();
        let dec28 = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        assert_eq!(
            store.next_upcoming_holiday(dec28),
            Some(("2027年元旦".to_string(), 4))
        );
        // On a holiday itself, should look for the next different upcoming holiday (春节)
        let jan1 = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        let next = store.next_upcoming_holiday(jan1).expect("next holiday");
        assert!(next.0.contains("春节"), "got {next:?}");
        assert!(next.1 > 0);
    }

    #[test]
    fn merge_year_preserves_other_years_and_persists() {
        let dir = std::env::temp_dir().join("rust_calendar_holiday_persist");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("holidays.json");

        let mut store = HolidayStore::from_embedded();
        store.merge_year(
            2028,
            vec![HolidayEntry {
                date: "2028-01-01".into(),
                name: "元旦".into(),
                is_off_day: true,
            }],
        );
        store.save(&path).unwrap();

        let reloaded = HolidayStore::load_or_default(&path);
        assert_eq!(
            reloaded.badge_for(NaiveDate::from_ymd_opt(2028, 1, 1).unwrap()),
            Some(DayBadge::Rest)
        );
        assert_eq!(
            reloaded.badge_for(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()),
            Some(DayBadge::Rest)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn needs_auto_sync_checks_24h_threshold() {
        assert!(HolidayStore::needs_auto_sync(None, 100_000));
        assert!(!HolidayStore::needs_auto_sync(Some(100_000), 100_000 + 3600));
        assert!(HolidayStore::needs_auto_sync(Some(100_000), 100_000 + 86_401));
    }

    #[test]
    fn merge_empty_entries_does_not_wipe_embedded_year() {
        let mut store = HolidayStore::from_embedded();
        store.merge_year(2027, vec![]);
        assert_eq!(
            store.badge_for(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()),
            Some(DayBadge::Rest)
        );
    }
}
