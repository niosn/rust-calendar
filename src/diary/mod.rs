use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiaryStore {
    #[serde(default)]
    entries: BTreeMap<String, String>,
}

fn date_key(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

impl DiaryStore {
    pub fn load_or_default(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut store: Self = serde_json::from_str(&raw).unwrap_or_default();
        store.entries.retain(|_, v| !v.trim().is_empty());
        store
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        use std::io::Write;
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

        // Atomic replace without truncating the existing file on failure; retry briefly for Windows AV locks.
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

    pub fn has_entry(&self, date: NaiveDate) -> bool {
        self.entries
            .get(&date_key(date))
            .is_some_and(|v| !v.trim().is_empty())
    }

    pub fn get(&self, date: NaiveDate) -> &str {
        self.entries
            .get(&date_key(date))
            .map(String::as_str)
            .unwrap_or("")
    }

    pub fn set(&mut self, date: NaiveDate, content: &str) -> bool {
        let key = date_key(date);
        if content.trim().is_empty() {
            self.entries.remove(&key).is_some()
        } else {
            match self.entries.get(&key) {
                Some(existing) if existing == content => false,
                _ => {
                    self.entries.insert(key, content.to_string());
                    true
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_missing_and_corrupt_files_fall_back_to_empty() {
        let dir = std::env::temp_dir().join("rust_calendar_diary_corrupt_test");
        let _ = std::fs::remove_dir_all(&dir);
        let missing = dir.join("diaries.json");
        assert!(!DiaryStore::load_or_default(&missing).has_entry(
            NaiveDate::from_ymd_opt(2026, 12, 28).unwrap()
        ));

        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&missing, "{not valid json").unwrap();
        let store = DiaryStore::load_or_default(&missing);
        assert_eq!(store.entries.len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn set_removes_whitespace_only_and_persists_roundtrip() {
        let dir = std::env::temp_dir().join("rust_calendar_diary_roundtrip_test");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("diaries.json");
        let d1 = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 12, 29).unwrap();

        let mut store = DiaryStore::default();
        assert!(store.set(d1, "今天完成了黄历与日记功能"));
        assert!(!store.set(d1, "今天完成了黄历与日记功能"));
        assert!(store.has_entry(d1));
        assert_eq!(store.get(d1), "今天完成了黄历与日记功能");

        // Whitespace-only content does not create a dot / removes existing entry
        assert!(!store.set(d2, "   \r\n\t "));
        assert!(!store.has_entry(d2));

        store.save(&path).expect("save must succeed");
        let reloaded = DiaryStore::load_or_default(&path);
        assert_eq!(reloaded, store);
        assert!(reloaded.has_entry(d1));
        assert!(!reloaded.has_entry(d2));

        // Clearing an existing entry removes it and clears has_entry
        assert!(store.set(d1, "   "));
        assert!(!store.has_entry(d1));
        assert_eq!(store.get(d1), "");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
