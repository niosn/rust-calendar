pub mod lunar;

use crate::holiday::{DayBadge, HolidayStore};
use chrono::{Datelike, NaiveDate, Weekday};

pub use lunar::format_header_date;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubtitleKind {
    Festival,
    SolarTerm,
    ShuJiuOrSanFu,
    Lunar,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayCell {
    pub date: NaiveDate,
    pub day: u32,
    pub is_weekend: bool,
    pub is_today: bool,
    pub is_selected: bool,
    pub badge: Option<DayBadge>,
    pub subtitle: String,
    pub subtitle_kind: SubtitleKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthGrid {
    pub year: i32,
    pub month: u32,
    pub leading_blanks: usize,
    pub days: Vec<DayCell>,
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    let (next_y, next_m) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    NaiveDate::from_ymd_opt(next_y, next_m, 1)
        .and_then(|d| d.pred_opt())
        .map(|d| d.day())
        .unwrap_or(30)
}

pub fn build_month_grid(
    year: i32,
    month: u32,
    today: NaiveDate,
    selected: NaiveDate,
    holidays: &HolidayStore,
) -> MonthGrid {
    let first = NaiveDate::from_ymd_opt(year, month, 1).expect("valid year/month");
    let leading_blanks = first.weekday().num_days_from_monday() as usize;
    let total_days = days_in_month(year, month);

    let mut days = Vec::with_capacity(total_days as usize);
    for day in 1..=total_days {
        let date = NaiveDate::from_ymd_opt(year, month, day).expect("valid day");
        let weekday = date.weekday();
        let is_weekend = matches!(weekday, Weekday::Sat | Weekday::Sun);
        let info = lunar::day_lunar_info(date);

        let (subtitle, subtitle_kind) = if let Some(fest) = info.festival {
            (fest, SubtitleKind::Festival)
        } else if let Some(term) = info.solar_term {
            (term, SubtitleKind::SolarTerm)
        } else if let Some(sf) = info.shujiu_or_sanfu {
            (sf, SubtitleKind::ShuJiuOrSanFu)
        } else if info.is_first_day_of_month {
            (info.lunar_month_name, SubtitleKind::Lunar)
        } else {
            (info.lunar_day_name, SubtitleKind::Lunar)
        };

        days.push(DayCell {
            date,
            day,
            is_weekend,
            is_today: date == today,
            is_selected: date == selected,
            badge: holidays.badge_for(date),
            subtitle,
            subtitle_kind,
        });
    }

    MonthGrid {
        year,
        month,
        leading_blanks,
        days,
    }
}

pub const MIN_SUPPORTED_YEAR: i32 = 1901;
pub const MAX_SUPPORTED_YEAR: i32 = 2099;

pub fn shift_month(year: i32, month: u32, selected_day: u32, delta_months: i32) -> (i32, u32, u32) {
    let min_total = i64::from(MIN_SUPPORTED_YEAR) * 12;
    let max_total = i64::from(MAX_SUPPORTED_YEAR) * 12 + 11;
    let total = (i64::from(year) * 12 + i64::from(month as i32 - 1) + i64::from(delta_months))
        .clamp(min_total, max_total);
    let new_year = total.div_euclid(12) as i32;
    let new_month = (total.rem_euclid(12) + 1) as u32;
    let max_day = days_in_month(new_year, new_month);
    let clamped_day = selected_day.clamp(1, max_day);
    (new_year, new_month, clamped_day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_date_matches_reference_screenshot() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        assert_eq!(format_header_date(d), "12月28日 周一 · 冬月二十");
    }

    #[test]
    fn dec_2026_grid_matches_screenshot_details() {
        let store = HolidayStore::from_embedded();
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let grid = build_month_grid(2026, 12, today, today, &store);
        assert_eq!(grid.leading_blanks, 1);
        assert_eq!(grid.days.len(), 31);
        assert_eq!(grid.days[6].subtitle, "大雪");
        assert_eq!(grid.days[6].subtitle_kind, SubtitleKind::SolarTerm);
        assert_eq!(grid.days[8].subtitle, "冬月");
        assert_eq!(grid.days[8].subtitle_kind, SubtitleKind::Lunar);
        assert_eq!(grid.days[21].subtitle, "冬至");
        assert_eq!(grid.days[24].subtitle, "圣诞节");
        assert_eq!(grid.days[24].subtitle_kind, SubtitleKind::Festival);
        assert_eq!(grid.days[27].subtitle, "二十");
        assert!(grid.days[27].is_today && grid.days[27].is_selected);
        assert_eq!(grid.days[30].subtitle, "冬二九");
        assert_eq!(grid.days[30].subtitle_kind, SubtitleKind::ShuJiuOrSanFu);
    }

    #[test]
    fn jan_and_feb_2027_grids_have_festivals_and_badges() {
        let store = HolidayStore::from_embedded();
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();

        let jan = build_month_grid(
            2027,
            1,
            today,
            NaiveDate::from_ymd_opt(2027, 1, 28).unwrap(),
            &store,
        );
        assert_eq!(jan.leading_blanks, 4);
        assert_eq!(jan.days[0].subtitle, "元旦");
        assert_eq!(jan.days[0].badge, Some(DayBadge::Rest));
        assert_eq!(jan.days[7].subtitle, "腊月");
        assert_eq!(jan.days[14].subtitle, "腊八节");
        assert_eq!(jan.days[29].subtitle, "北方小年");
        assert_eq!(jan.days[30].subtitle, "南方小年");
        assert_eq!(jan.days[30].badge, Some(DayBadge::Work));

        let feb = build_month_grid(
            2027,
            2,
            today,
            NaiveDate::from_ymd_opt(2027, 2, 28).unwrap(),
            &store,
        );
        assert_eq!(feb.leading_blanks, 0);
        assert_eq!(feb.days[3].subtitle, "立春");
        assert_eq!(feb.days[4].subtitle, "除夕");
        assert_eq!(feb.days[4].badge, Some(DayBadge::Rest));
        assert_eq!(feb.days[5].subtitle, "春节");
        assert_eq!(feb.days[5].badge, Some(DayBadge::Rest));
        assert_eq!(feb.days[13].subtitle, "情人节");
        assert_eq!(feb.days[13].badge, Some(DayBadge::Work));
        assert_eq!(feb.days[19].subtitle, "元宵节");
    }

    #[test]
    fn shift_month_clamps_month_end_and_handles_leap_and_year_boundaries() {
        assert_eq!(shift_month(2027, 1, 31, 1), (2027, 2, 28));
        assert_eq!(shift_month(2028, 1, 31, 1), (2028, 2, 29));
        assert_eq!(shift_month(2026, 12, 28, 1), (2027, 1, 28));
        assert_eq!(shift_month(2027, 1, 15, -1), (2026, 12, 15));
    }

    #[test]
    fn shift_month_clamps_to_supported_year_bounds() {
        assert_eq!(shift_month(1901, 1, 15, -1), (1901, 1, 15));
        assert_eq!(shift_month(2099, 12, 15, 1), (2099, 12, 15));
    }
}
