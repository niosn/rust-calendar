use crate::calendar::lunar::weekday_zh;
use crate::ui::header::paint_weather_icon;
use crate::ui::theme;
use crate::weather::{DailyForecast, WeatherData, WeatherKind};
use chrono::{Datelike, NaiveDate};
use cpui::{Align, Color, ColorStop, GradientShape, Painter, Rect, Style, Ui};
use std::f32::consts::TAU;

pub const WEATHER_SPIN_TURN_MS: u64 = 700;

/// Computes the clockwise rotation angle (radians) for the weather refresh icon.
/// Guarantees at least `min_turns` full 360-degree revolutions and finishes cleanly at 0 rad.
pub fn refresh_spin_angle(
    elapsed_ms: u64,
    still_loading: bool,
    min_turns: u32,
) -> Option<f32> {
    let required_ms = u64::from(min_turns.max(1)).saturating_mul(WEATHER_SPIN_TURN_MS);
    if !still_loading && elapsed_ms >= required_ms {
        return None;
    }
    let frac = (elapsed_ms % WEATHER_SPIN_TURN_MS) as f32 / WEATHER_SPIN_TURN_MS as f32;
    Some(frac * TAU)
}

fn paint_refresh_icon(p: &mut Painter<'_>, angle_rad: f32, color: Color) {
    let (w, h) = p.size();
    let cx = w * 0.5;
    let cy = h * 0.5;
    let r = (w.min(h) * 0.36).max(3.5);
    let stroke = (w.min(h) * 0.115).max(1.25);

    // Draw a ~285° clockwise open circular arc rotated by `angle_rad`
    let start_a = angle_rad + 0.35;
    let sweep = 4.95_f32;
    let steps = 22usize;
    let mut prev = (cx + r * start_a.cos(), cy + r * start_a.sin());
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let a = start_a + sweep * t;
        let cur = (cx + r * a.cos(), cy + r * a.sin());
        p.line(prev, cur, stroke, color);
        prev = cur;
    }

    // Crisp arrowhead at the leading end of the clockwise arc
    let end_a = start_a + sweep;
    let tip = (cx + r * end_a.cos(), cy + r * end_a.sin());
    // Clockwise tangent direction at end_a is (-sin(end_a), cos(end_a))
    let tx = -end_a.sin();
    let ty = end_a.cos();
    let rx = end_a.cos();
    let ry = end_a.sin();
    let head = (r * 0.48).max(2.6);
    let wing1 = (
        tip.0 - tx * head + rx * (head * 0.72),
        tip.1 - ty * head + ry * (head * 0.72),
    );
    let wing2 = (
        tip.0 - tx * head - rx * (head * 0.58),
        tip.1 - ty * head - ry * (head * 0.58),
    );
    p.line(tip, wing1, stroke, color);
    p.line(tip, wing2, stroke, color);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherPopupAction {
    None,
    Refresh,
    Close,
}

fn format_day_label(date_str: &str, idx: usize, today: NaiveDate) -> (String, String) {
    if let Ok(parsed) = NaiveDate::parse_from_str(date_str, "%Y-%m-%d") {
        let md = format!("{:02}/{:02}", parsed.month(), parsed.day());
        let label = if parsed == today {
            "今天".to_string()
        } else if today.succ_opt() == Some(parsed) {
            "明天".to_string()
        } else {
            weekday_zh(parsed.weekday()).to_string()
        };
        (label, md)
    } else {
        let label = match idx {
            0 => "今天".to_string(),
            1 => "明天".to_string(),
            _ => format!("第{}天", idx + 1),
        };
        (label, date_str.to_string())
    }
}

fn render_temp_bar(
    ui: &mut Ui<'_>,
    min_c: i32,
    max_c: i32,
    week_min: i32,
    week_max: i32,
    scale: f32,
) {
    let span = (week_max - week_min).max(1) as f32;
    let start_frac = ((min_c - week_min) as f32 / span).clamp(0.0, 1.0);
    let end_frac = ((max_c - week_min) as f32 / span).clamp(start_frac, 1.0);

    ui.canvas(62.0 * scale, 10.0 * scale)
        .pointer_events_none()
        .paint(move |p| {
            let (w, h) = p.size();
            let bar_h = 5.0 * scale;
            let y = (h - bar_h) * 0.5;
            p.rounded(
                Rect::new(0.0, y, w, bar_h),
                bar_h * 0.5,
                Color::hex(0xEDF1F7),
            );

            let x0 = start_frac * w;
            let seg_w = ((end_frac - start_frac) * w)
                .max(8.0 * scale)
                .min(w - x0);
            p.fill_gradient(
                Rect::new(x0, y, seg_w, bar_h),
                bar_h * 0.5,
                GradientShape::Linear(90.0),
                &[
                    ColorStop::new(Color::hex(0x4EA1FF), 0.0),
                    ColorStop::new(Color::hex(0xFFB020), 1.0),
                ],
            );
        });
}

fn render_daily_row(
    ui: &mut Ui<'_>,
    day: &DailyForecast,
    idx: usize,
    today: NaiveDate,
    week_min: i32,
    week_max: i32,
    scale: f32,
) {
    let (label, md) = format_day_label(&day.date, idx, today);
    let is_today = label == "今天";

    let mut row_style = Style::row()
        .w_fill()
        .items_center()
        .justify_between()
        .px(10.0 * scale)
        .py(5.0 * scale)
        .rounded(8.0 * scale);
    if is_today {
        row_style = row_style.bg(theme::SURFACE_SOFT);
    }

    ui.container(row_style).children(|ui| {
        // Day + MM/DD
        ui.container(Style::row().w(68.0 * scale).items_center().gap(5.0 * scale))
            .children(|ui| {
                ui.text(&label)
                    .text_size(12.5 * scale)
                    .font_medium()
                    .text_color(if is_today {
                        theme::ACCENT_BLUE
                    } else {
                        theme::TEXT_PRIMARY
                    });
                ui.text(&md)
                    .text_size(11.0 * scale)
                    .text_color(theme::TEXT_MUTED);
            });

        // Icon + condition + rain prob
        ui.container(Style::row().w(98.0 * scale).items_center().gap(5.0 * scale))
            .children(|ui| {
                let kind = day.kind;
                ui.canvas(24.0 * scale, 22.0 * scale)
                    .pointer_events_none()
                    .paint(move |p| {
                        paint_weather_icon(p, kind);
                    });
                ui.text(&day.condition_zh)
                    .text_size(11.5 * scale)
                    .text_color(theme::TEXT_SECONDARY)
                    .truncate();
                if let Some(prob) = day.precip_prob_pct
                    && prob >= 10
                {
                    ui.text(format!("{prob}%"))
                        .text_size(10.5 * scale)
                        .text_color(theme::FESTIVAL_BLUE);
                }
            });

        // Min - Bar - Max
        ui.container(Style::row().items_center().gap(5.0 * scale))
            .children(|ui| {
                ui.text(format!("{}°", day.temp_min_c))
                    .text_size(12.0 * scale)
                    .tabular_nums(true)
                    .text_color(theme::TEXT_MUTED)
                    .text_align(Align::End)
                    .w(24.0 * scale);
                render_temp_bar(ui, day.temp_min_c, day.temp_max_c, week_min, week_max, scale);
                ui.text(format!("{}°", day.temp_max_c))
                    .text_size(12.0 * scale)
                    .font_medium()
                    .tabular_nums(true)
                    .text_color(theme::TEXT_PRIMARY)
                    .text_align(Align::End)
                    .w(24.0 * scale);
            });
    });
}

pub fn render_weather_popup(
    ui: &mut Ui<'_>,
    city_name: &str,
    weather: Option<&WeatherData>,
    today: NaiveDate,
    scale: f32,
    refresh_spin_rad: Option<f32>,
) -> WeatherPopupAction {
    let mut action = WeatherPopupAction::None;

    ui.container(Style::column().fill().p(theme::WINDOW_MARGIN))
        .children(|ui| {
            ui.container(
                Style::column()
                    .fill()
                    .rounded(16.0 * scale)
                    .box_shadow(theme::popup_ambient_shadow()),
            )
            .children(|ui| {
                ui.container(
                    Style::column()
                        .fill()
                        .bg(theme::BG_CARD)
                        .rounded(16.0 * scale)
                        .border(1, theme::BORDER_CARD)
                        .box_shadow(theme::popup_key_shadow())
                        .overflow_hidden(),
                )
                .children(|ui| {
                    // Header: city + live weather + refresh/close buttons
                    ui.container(
                        Style::row()
                            .w_fill()
                            .justify_between()
                            .items_start()
                            .px(16.0 * scale)
                            .pt(14.0 * scale)
                            .pb(10.0 * scale),
                    )
                    .children(|ui| {
                        let kind = weather.map(|w| w.kind).unwrap_or(WeatherKind::Clear);
                        ui.container(Style::row().items_center().gap(10.0 * scale))
                            .children(|ui| {
                                ui.canvas(42.0 * scale, 38.0 * scale)
                                    .pointer_events_none()
                                    .paint(move |p| {
                                        paint_weather_icon(p, kind);
                                    });
                                ui.container(Style::column().gap(2.0 * scale))
                                    .children(|ui| {
                                        ui.container(
                                            Style::row().items_baseline().gap(6.0 * scale),
                                        )
                                        .children(|ui| {
                                            ui.text(city_name)
                                                .text_size(15.0 * scale)
                                                .font_semibold()
                                                .text_color(theme::TEXT_PRIMARY);
                                            if let Some(w) = weather {
                                                ui.text(format!("{}°C", w.temp_c))
                                                    .text_size(18.0 * scale)
                                                    .font_bold()
                                                    .tabular_nums(true)
                                                    .text_color(theme::ACCENT_BLUE);
                                                ui.text(&w.condition_zh)
                                                    .text_size(12.0 * scale)
                                                    .text_color(theme::TEXT_SECONDARY);
                                            }
                                        });

                                        let mut details = Vec::new();
                                        if let Some(w) = weather {
                                            if let Some(fl) = w.feels_like_c {
                                                details.push(format!("体感 {fl}°C"));
                                            }
                                            if let Some(hum) = w.humidity_pct {
                                                details.push(format!("湿度 {hum}%"));
                                            }
                                            if let Some(wind) = w.wind_kmh {
                                                details.push(format!("风速 {:.0}km/h", wind));
                                            }
                                        }
                                        let detail_str = if details.is_empty() {
                                            "实时天气数据".to_string()
                                        } else {
                                            details.join(" · ")
                                        };
                                        ui.text(&detail_str)
                                            .text_size(11.0 * scale)
                                            .text_color(theme::TEXT_MUTED);
                                    });
                            });

                        ui.container(Style::row().items_center().gap(2.0 * scale))
                            .children(|ui| {
                                let btn_s = if scale < 1.25 {
                                    24.0 * scale
                                } else {
                                    28.0 * scale
                                };
                                let angle = refresh_spin_rad.unwrap_or(0.0);
                                let spin_color = if refresh_spin_rad.is_some() {
                                    theme::ACCENT_BLUE
                                } else {
                                    theme::TEXT_SECONDARY
                                };

                                let (_, ref_resp) = ui
                                    .container(
                                        Style::row()
                                            .size(btn_s, btn_s)
                                            .rounded(6.0 * scale)
                                            .items_center()
                                            .justify_center(),
                                    )
                                    .hover(|s| s.bg(theme::CELL_HOVER_BG))
                                    .children_with_response(|ui| {
                                        let icon_s = 16.0 * scale;
                                        ui.canvas(icon_s, icon_s)
                                            .pointer_events_none()
                                            .paint(move |p| {
                                                paint_refresh_icon(p, angle, spin_color);
                                            });
                                    });
                                if theme::pointer(ui, ref_resp).clicked() {
                                    action = WeatherPopupAction::Refresh;
                                }
                                let close_btn = ui.button("×").ghost();
                                let close_resp = if scale < 1.25 {
                                    close_btn.small().response()
                                } else {
                                    close_btn.response()
                                };
                                if theme::pointer(ui, close_resp).clicked() {
                                    action = WeatherPopupAction::Close;
                                }
                            });
                    });

                    // Thin divider
                    ui.container(Style::row().w_fill().px(16.0 * scale))
                        .children(|ui| {
                            ui.container(Style::row().w_fill().h(1).bg(theme::DIVIDER))
                                .children(|_| {});
                        });

                    // 7-day forecast section
                    ui.container(
                        Style::column()
                            .w_fill()
                            .px(12.0 * scale)
                            .pt(10.0 * scale)
                            .pb(12.0 * scale)
                            .gap(4.0 * scale),
                    )
                    .children(|ui| {
                        ui.container(Style::row().w_fill().px(6.0 * scale).pb(4.0 * scale))
                            .children(|ui| {
                                ui.text("未来 7 天天气预报（含今天）")
                                    .text_size(12.0 * scale)
                                    .font_medium()
                                    .text_color(theme::TEXT_MUTED);
                            });

                        if let Some(w) = weather
                            && !w.daily.is_empty()
                        {
                            let week_min = w
                                .daily
                                .iter()
                                .map(|d| d.temp_min_c)
                                .min()
                                .unwrap_or(0);
                            let week_max = w
                                .daily
                                .iter()
                                .map(|d| d.temp_max_c)
                                .max()
                                .unwrap_or(10);

                            for (idx, day) in w.daily.iter().take(7).enumerate() {
                                ui.key(("daily_row", idx), |ui| {
                                    render_daily_row(
                                        ui, day, idx, today, week_min, week_max, scale,
                                    );
                                });
                            }
                        } else {
                            ui.container(
                                Style::column()
                                    .w_fill()
                                    .py(48.0 * scale)
                                    .items_center()
                                    .justify_center()
                                    .gap(8.0 * scale),
                            )
                            .children(|ui| {
                                ui.text("正在获取 7 天天气预报...")
                                    .text_size(13.0 * scale)
                                    .text_color(theme::TEXT_MUTED);
                                let retry_btn = ui.button("立即刷新").outline();
                                let retry_resp = if scale < 1.25 {
                                    retry_btn.small().response()
                                } else {
                                    retry_btn.response()
                                };
                                if theme::pointer(ui, retry_resp).clicked() {
                                    action = WeatherPopupAction::Refresh;
                                }
                            });
                        }
                    });
                });
            });
        });

    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::{App, Context, Offscreen};

    struct WeatherPopupHarness {
        weather: WeatherData,
        scale: f32,
        spin: Option<f32>,
    }

    impl App for WeatherPopupHarness {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
            render_weather_popup(ui, "北京", Some(&self.weather), today, self.scale, self.spin);
        }
    }

    #[test]
    fn refresh_spin_completes_at_least_one_full_turn_and_lands_at_zero() {
        // Even if fetch finishes instantly (still_loading = false), spin continues for >= 1 full turn
        assert!(refresh_spin_angle(0, false, 1).is_some());
        let mid = refresh_spin_angle(WEATHER_SPIN_TURN_MS / 2, false, 1).unwrap();
        assert!((mid - std::f32::consts::PI).abs() < 0.05);
        assert!(refresh_spin_angle(WEATHER_SPIN_TURN_MS - 1, false, 1).is_some());
        assert!(refresh_spin_angle(WEATHER_SPIN_TURN_MS, false, 1).is_none());

        // While still loading past 1 turn, continues rotating smoothly
        assert!(refresh_spin_angle(WEATHER_SPIN_TURN_MS + 100, true, 1).is_some());
        // After loading finishes mid-second turn, finishes turn 2 cleanly
        assert!(refresh_spin_angle(WEATHER_SPIN_TURN_MS + 100, false, 2).is_some());
        assert!(refresh_spin_angle(WEATHER_SPIN_TURN_MS * 2, false, 2).is_none());
    }

    #[test]
    fn weather_popup_renders_7_days_offscreen() {
        let daily = vec![
            DailyForecast {
                date: "2026-12-28".into(),
                kind: WeatherKind::Clear,
                condition_zh: "晴".into(),
                temp_min_c: -4,
                temp_max_c: 5,
                precip_prob_pct: Some(0),
            },
            DailyForecast {
                date: "2026-12-29".into(),
                kind: WeatherKind::PartlyCloudy,
                condition_zh: "多云".into(),
                temp_min_c: -5,
                temp_max_c: 4,
                precip_prob_pct: Some(10),
            },
            DailyForecast {
                date: "2026-12-30".into(),
                kind: WeatherKind::Cloudy,
                condition_zh: "阴".into(),
                temp_min_c: -3,
                temp_max_c: 3,
                precip_prob_pct: Some(20),
            },
            DailyForecast {
                date: "2026-12-31".into(),
                kind: WeatherKind::Rain,
                condition_zh: "小雨".into(),
                temp_min_c: -1,
                temp_max_c: 4,
                precip_prob_pct: Some(75),
            },
            DailyForecast {
                date: "2027-01-01".into(),
                kind: WeatherKind::Snow,
                condition_zh: "小雪".into(),
                temp_min_c: -8,
                temp_max_c: -1,
                precip_prob_pct: Some(60),
            },
            DailyForecast {
                date: "2027-01-02".into(),
                kind: WeatherKind::Clear,
                condition_zh: "晴".into(),
                temp_min_c: -6,
                temp_max_c: 2,
                precip_prob_pct: Some(0),
            },
            DailyForecast {
                date: "2027-01-03".into(),
                kind: WeatherKind::Fog,
                condition_zh: "雾".into(),
                temp_min_c: -4,
                temp_max_c: 4,
                precip_prob_pct: Some(5),
            },
        ];

        let weather = WeatherData {
            city_name: "北京".into(),
            temp_c: 2,
            kind: WeatherKind::Clear,
            condition_zh: "晴".into(),
            updated_at_unix: 0,
            feels_like_c: Some(-1),
            humidity_pct: Some(42),
            wind_kmh: Some(11.0),
            daily,
        };

        for scale in [1.0_f32, 1.35_f32] {
            let w = theme::WEATHER_POPUP_WIDTH * scale + theme::WINDOW_MARGIN * 2.0;
            let h = theme::WEATHER_POPUP_HEIGHT * scale + theme::WINDOW_MARGIN * 2.0;
            let mut target = Offscreen::new(w, h, 2.0).unwrap();
            let mut ctx = Context::new(theme::build_theme());
            let mut app = WeatherPopupHarness {
                weather: weather.clone(),
                scale,
                spin: Some(1.2),
            };
            ctx.frame(&mut target, &mut app);
            assert!(target.snapshot().pixels.iter().any(|&px| px != 0));
        }
    }
}
