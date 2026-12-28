use chrono::{Datelike, NaiveDate, Weekday};
use tyme4rs::tyme::solar::SolarDay;
use tyme4rs::tyme::Culture;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LunarDayInfo {
    pub lunar_month_name: String,
    pub lunar_day_name: String,
    pub is_first_day_of_month: bool,
    pub festival: Option<String>,
    pub solar_term: Option<String>,
    pub shujiu_or_sanfu: Option<String>,
}

fn format_lunar_month(month: usize, is_leap: bool) -> String {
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
        11 => "冬月",
        12 => "腊月",
        _ => "",
    };
    if is_leap {
        format!("闰{base}")
    } else {
        base.to_string()
    }
}

fn extra_solar_festival(month: u32, day: u32) -> Option<&'static str> {
    match (month, day) {
        (1, 1) => Some("元旦"),
        (1, 10) => Some("警察节"),
        (2, 14) => Some("情人节"),
        (3, 8) => Some("妇女节"),
        (3, 12) => Some("植树节"),
        (3, 15) => Some("消费者日"),
        (4, 1) => Some("愚人节"),
        (5, 1) => Some("劳动节"),
        (5, 4) => Some("青年节"),
        (6, 1) => Some("儿童节"),
        (7, 1) => Some("建党节"),
        (8, 1) => Some("建军节"),
        (9, 10) => Some("教师节"),
        (10, 1) => Some("国庆节"),
        (10, 31) => Some("万圣夜"),
        (11, 11) => Some("光棍节"),
        (12, 1) => Some("艾滋病日"),
        (12, 13) => Some("公祭日"),
        (12, 20) => Some("澳门回归"),
        (12, 24) => Some("平安夜"),
        (12, 25) => Some("圣诞节"),
        _ => None,
    }
}

fn extra_lunar_festival(lunar_month: usize, is_leap: bool, lunar_day: usize) -> Option<&'static str> {
    if is_leap {
        return None;
    }
    match (lunar_month, lunar_day) {
        (1, 1) => Some("春节"),
        (1, 15) => Some("元宵节"),
        (2, 2) => Some("龙抬头"),
        (5, 5) => Some("端午节"),
        (7, 7) => Some("七夕节"),
        (7, 15) => Some("中元节"),
        (8, 15) => Some("中秋节"),
        (9, 9) => Some("重阳节"),
        (12, 8) => Some("腊八节"),
        (12, 23) => Some("北方小年"),
        (12, 24) => Some("南方小年"),
        _ => None,
    }
}

fn normalize_festival_name(name: &str) -> String {
    match name {
        "元旦节" => "元旦".to_string(),
        "冬至节" => "冬至".to_string(),
        other => other.to_string(),
    }
}

pub fn day_lunar_info(date: NaiveDate) -> LunarDayInfo {
    let solar = SolarDay::from_ymd(date.year() as isize, date.month() as usize, date.day() as usize);
    let lunar = solar.get_lunar_day();
    let lunar_month = lunar.get_lunar_month();
    let lunar_month_num = lunar_month.get_month();
    let is_leap = lunar_month.is_leap();
    let lunar_day_num = lunar.get_day();

    let lunar_month_name = format_lunar_month(lunar_month_num, is_leap);
    let lunar_day_name = lunar.get_name();

    // Check lunar festival first (春节/除夕/元宵节/腊八节/小年 etc.), then solar festival
    let lunar_fest = lunar
        .get_festival()
        .map(|f| normalize_festival_name(&f.get_name()))
        .or_else(|| {
            extra_lunar_festival(lunar_month_num, is_leap, lunar_day_num).map(str::to_string)
        });

    let solar_fest = extra_solar_festival(date.month(), date.day())
        .map(str::to_string)
        .or_else(|| solar.get_festival().map(|f| normalize_festival_name(&f.get_name())));

    let festival = lunar_fest.or(solar_fest);

    let term_day = solar.get_term_day();
    let solar_term = if term_day.get_day_index() == 0 {
        Some(term_day.get_solar_term().get_name())
    } else {
        None
    };

    let shujiu_or_sanfu = solar
        .get_nine_day()
        .and_then(|nd| {
            if nd.get_day_index() == 0 {
                let name = nd.get_nine().get_name();
                if name.starts_with('冬') {
                    Some(name)
                } else {
                    Some(format!("冬{name}"))
                }
            } else {
                None
            }
        })
        .or_else(|| {
            solar.get_dog_day().and_then(|dd| {
                if dd.get_day_index() == 0 {
                    Some(dd.get_dog().get_name())
                } else {
                    None
                }
            })
        });

    LunarDayInfo {
        lunar_month_name,
        lunar_day_name,
        is_first_day_of_month: lunar_day_num == 1,
        festival,
        solar_term,
        shujiu_or_sanfu,
    }
}

pub fn weekday_zh(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Mon => "周一",
        Weekday::Tue => "周二",
        Weekday::Wed => "周三",
        Weekday::Thu => "周四",
        Weekday::Fri => "周五",
        Weekday::Sat => "周六",
        Weekday::Sun => "周日",
    }
}

pub fn format_header_date(date: NaiveDate) -> String {
    let info = day_lunar_info(date);
    format!(
        "{}月{}日 {} · {}{}",
        date.month(),
        date.day(),
        weekday_zh(date.weekday()),
        info.lunar_month_name,
        info.lunar_day_name
    )
}
