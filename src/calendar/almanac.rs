use chrono::{Datelike, NaiveDate, Weekday};
use tyme4rs::tyme::solar::SolarDay;
use tyme4rs::tyme::{Culture, Tyme};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlmanacInfo {
    pub solar_label: String,
    pub lunar_month_day: String,
    pub lunar_year_ganzhi: String,
    pub zodiac: String,
    pub lunar_full_label: String,
    pub ganzhi_label: String,
    pub chong_sha: String,
    pub recommends: Vec<String>,
    pub avoids: Vec<String>,
    pub wealth_direction: String,
    pub mascot_direction: String,
    pub joy_direction: String,
}

impl AlmanacInfo {
    pub fn auspicious_directions_label(&self) -> String {
        format!(
            "财神{}，福神{}，喜神{}",
            self.wealth_direction, self.mascot_direction, self.joy_direction
        )
    }
}

fn full_weekday_zh(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Mon => "星期一",
        Weekday::Tue => "星期二",
        Weekday::Wed => "星期三",
        Weekday::Thu => "星期四",
        Weekday::Fri => "星期五",
        Weekday::Sat => "星期六",
        Weekday::Sun => "星期日",
    }
}

fn format_almanac_lunar_month(month: usize, is_leap: bool) -> String {
    let base = match month {
        1 => "正月",
        2 => "二月",
        3 => "三月",
        4 => "四月",
        5 => "五月",
        6 => "六月",
        7 => "七月",
        8 => "八月",
        9 => "九月",
        10 => "十月",
        11 => "十一月",
        12 => "十二月",
        _ => "",
    };
    if is_leap {
        format!("闰{base}")
    } else {
        base.to_string()
    }
}

fn normalize_direction(raw: &str) -> String {
    match raw {
        "东" => "正东".to_string(),
        "南" => "正南".to_string(),
        "西" => "正西".to_string(),
        "北" => "正北".to_string(),
        other => other.to_string(),
    }
}

pub fn almanac_for_date(date: NaiveDate) -> AlmanacInfo {
    let solar =
        SolarDay::from_ymd(date.year() as isize, date.month() as usize, date.day() as usize);
    let lunar = solar.get_lunar_day();
    let lunar_month = lunar.get_lunar_month();
    let lunar_year = lunar_month.get_lunar_year();

    let year_sc = lunar_year.get_sixty_cycle();
    let lunar_year_ganzhi = format!("{}年", year_sc.get_name());
    let zodiac = year_sc.get_earth_branch().get_zodiac().get_name();
    let lunar_month_day = format!(
        "{}{}",
        format_almanac_lunar_month(lunar_month.get_month(), lunar_month.is_leap()),
        lunar.get_name()
    );
    let lunar_full_label = format!("{lunar_year_ganzhi}（{zodiac}年）{lunar_month_day}");

    let solar_label = format!(
        "{}年{}月{}日 {}",
        date.year(),
        date.month(),
        date.day(),
        full_weekday_zh(date.weekday())
    );

    let sc_day = solar.get_sixty_cycle_day();
    let day_sc = sc_day.get_sixty_cycle();
    let month_sc = sc_day.get_month();
    let ganzhi_label = format!("{}月 {}日", month_sc.get_name(), day_sc.get_name());

    let day_stem = day_sc.get_heaven_stem();
    let day_branch = day_sc.get_earth_branch();
    let chong_branch = day_branch.get_opposite();
    let chong_zodiac = chong_branch.get_zodiac().get_name();
    let chong_sc = day_sc.next(54);
    let sha = day_branch.get_ominous().get_name();
    let chong_sha = format!("冲{chong_zodiac}（{}）煞{sha}", chong_sc.get_name());

    let recommends: Vec<String> = sc_day
        .get_recommends()
        .into_iter()
        .map(|t| t.get_name())
        .collect();
    let avoids: Vec<String> = sc_day
        .get_avoids()
        .into_iter()
        .map(|t| t.get_name())
        .collect();

    let wealth_direction = normalize_direction(&day_stem.get_wealth_direction().get_name());
    let mascot_direction = normalize_direction(&day_stem.get_mascot_direction().get_name());
    let joy_direction = normalize_direction(&day_stem.get_joy_direction().get_name());

    AlmanacInfo {
        solar_label,
        lunar_month_day,
        lunar_year_ganzhi,
        zodiac,
        lunar_full_label,
        ganzhi_label,
        chong_sha,
        recommends,
        avoids,
        wealth_direction,
        mascot_direction,
        joy_direction,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn almanac_2026_12_28_matches_reference_screenshot() {
        let date = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let info = almanac_for_date(date);

        assert_eq!(info.solar_label, "2026年12月28日 星期一");
        assert_eq!(info.lunar_month_day, "十一月二十");
        assert_eq!(info.lunar_year_ganzhi, "丙午年");
        assert_eq!(info.zodiac, "马");
        assert_eq!(info.lunar_full_label, "丙午年（马年）十一月二十");
        assert_eq!(info.ganzhi_label, "庚子月 丙子日");
        assert_eq!(info.chong_sha, "冲马（庚午）煞南");
        assert!(info.recommends.iter().any(|s| s == "造畜稠"));
        assert!(info.recommends.iter().any(|s| s == "教牛马"));
        assert!(info.avoids.iter().any(|s| s == "入宅"));
        assert!(info.avoids.iter().any(|s| s == "嫁娶"));
        assert_eq!(
            info.auspicious_directions_label(),
            "财神西南，福神正东，喜神西南"
        );
    }
}
