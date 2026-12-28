use crate::calendar::format_header_date;
use crate::ui::theme;
use crate::weather::{WeatherData, WeatherKind};
use chrono::{DateTime, Local};
use cpui::{Color, ColorStop, CursorIcon, GradientShape, Painter, Rect, Style, Ui};
use std::f32::consts::TAU;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderAction {
    None,
    ToggleWeatherPopup,
}

fn fill_circle(p: &mut Painter<'_>, cx: f32, cy: f32, r: f32, color: Color) {
    p.rounded(Rect::new(cx - r, cy - r, r * 2.0, r * 2.0), r, color);
}

fn paint_sun(p: &mut Painter<'_>, cx: f32, cy: f32, core_r: f32, with_rays: bool, s: f32) {
    fill_circle(
        p,
        cx,
        cy,
        core_r + 3.0 * s,
        Color::hex(0xFFB833).alpha(0.18),
    );

    if with_rays {
        let ray_color = Color::hex(0xFFAF1A);
        let inner = core_r + 3.2 * s;
        let outer = core_r + 6.8 * s;
        for i in 0..8 {
            let angle = (i as f32) * (TAU / 8.0);
            let dx = angle.cos();
            let dy = angle.sin();
            p.line(
                (cx + dx * inner, cy + dy * inner),
                (cx + dx * outer, cy + dy * outer),
                (2.6 * s).max(1.2),
                ray_color,
            );
        }
    }

    let rect = Rect::new(cx - core_r, cy - core_r, core_r * 2.0, core_r * 2.0);
    p.fill_gradient(
        rect,
        core_r,
        GradientShape::Radial,
        &[
            ColorStop::new(Color::hex(0xFFE66D), 0.0),
            ColorStop::new(Color::hex(0xFFB121), 0.6),
            ColorStop::new(Color::hex(0xF58400), 1.0),
        ],
    );
}

fn paint_cloud(p: &mut Painter<'_>, x: f32, y: f32, scale: f32, fill: Color, border: Color) {
    let base_w = 28.0 * scale;
    let base_h = 11.0 * scale;
    let pad = 0.8 * scale;
    p.rounded(
        Rect::new(x - pad, y + 6.2 * scale, base_w + pad * 2.0, base_h + pad * 2.0),
        base_h * 0.55,
        border,
    );
    fill_circle(p, x + 8.5 * scale, y + 7.0 * scale, 6.8 * scale, border);
    fill_circle(p, x + 17.5 * scale, y + 5.2 * scale, 8.6 * scale, border);

    p.rounded(
        Rect::new(x, y + 7.0 * scale, base_w, base_h),
        base_h * 0.5,
        fill,
    );
    fill_circle(p, x + 8.5 * scale, y + 7.2 * scale, 6.0 * scale, fill);
    fill_circle(p, x + 17.5 * scale, y + 5.4 * scale, 7.8 * scale, fill);
}

pub fn paint_weather_icon(p: &mut Painter<'_>, kind: WeatherKind) {
    let (w, h) = p.size();
    let cx = w * 0.5;
    let cy = h * 0.5;
    let s = (w / 50.0).min(h / 44.0).max(0.35);

    match kind {
        WeatherKind::Clear => {
            paint_sun(p, cx, cy, 11.5 * s, true, s);
        }
        WeatherKind::PartlyCloudy => {
            paint_sun(p, cx + 6.5 * s, cy - 5.5 * s, 8.5 * s, true, s);
            paint_cloud(
                p,
                cx - 16.0 * s,
                cy - 3.5 * s,
                s,
                Color::hex(0xF0F5FB),
                Color::hex(0xCBD7E6),
            );
        }
        WeatherKind::Cloudy => {
            paint_cloud(
                p,
                cx - 10.0 * s,
                cy - 11.0 * s,
                0.85 * s,
                Color::hex(0xDCE5F0),
                Color::hex(0xB8C7D9),
            );
            paint_cloud(
                p,
                cx - 15.5 * s,
                cy - 3.0 * s,
                1.02 * s,
                Color::hex(0xEFF4FA),
                Color::hex(0xC3D1E2),
            );
        }
        WeatherKind::Fog => {
            paint_cloud(
                p,
                cx - 14.0 * s,
                cy - 13.0 * s,
                0.95 * s,
                Color::hex(0xE8EEF5),
                Color::hex(0xC0CDD9),
            );
            let mist = Color::hex(0x94A3B8);
            p.rounded(
                Rect::new(cx - 13.0 * s, cy + 7.0 * s, 26.0 * s, (2.4 * s).max(1.2)),
                1.2 * s,
                mist,
            );
            p.rounded(
                Rect::new(cx - 10.0 * s, cy + 12.0 * s, 20.0 * s, (2.4 * s).max(1.2)),
                1.2 * s,
                mist.alpha(0.75),
            );
        }
        WeatherKind::Rain => {
            paint_cloud(
                p,
                cx - 14.5 * s,
                cy - 14.0 * s,
                s,
                Color::hex(0xE5EDF7),
                Color::hex(0xB7C7DA),
            );
            let drop = Color::hex(0x3B82F6);
            for dx in [-8.0, 0.0, 8.0] {
                p.line(
                    (cx + dx * s, cy + 7.0 * s),
                    (cx + (dx - 2.2) * s, cy + 14.0 * s),
                    (2.2 * s).max(1.2),
                    drop,
                );
            }
        }
        WeatherKind::Snow => {
            paint_cloud(
                p,
                cx - 14.5 * s,
                cy - 14.0 * s,
                s,
                Color::hex(0xEAF2FC),
                Color::hex(0xBDCEE2),
            );
            let flake = Color::hex(0x60A5FA);
            fill_circle(p, cx - 8.5 * s, cy + 9.5 * s, 2.2 * s, flake);
            fill_circle(p, cx, cy + 12.5 * s, 2.2 * s, flake);
            fill_circle(p, cx + 8.5 * s, cy + 9.5 * s, 2.2 * s, flake);
        }
        WeatherKind::Thunder => {
            paint_cloud(
                p,
                cx - 14.5 * s,
                cy - 14.0 * s,
                s,
                Color::hex(0xCBD5E1),
                Color::hex(0x94A3B8),
            );
            let bolt = Color::hex(0xF59E0B);
            let lw = (2.4 * s).max(1.2);
            p.line(
                (cx + 1.5 * s, cy + 4.5 * s),
                (cx - 3.5 * s, cy + 10.5 * s),
                lw,
                bolt,
            );
            p.line(
                (cx - 3.5 * s, cy + 10.5 * s),
                (cx + 1.5 * s, cy + 10.5 * s),
                lw,
                bolt,
            );
            p.line(
                (cx + 1.5 * s, cy + 10.5 * s),
                (cx - 2.0 * s, cy + 17.0 * s),
                lw,
                bolt,
            );
        }
    }
}

pub fn render_header(
    ui: &mut Ui<'_>,
    now: DateTime<Local>,
    weather: Option<&WeatherData>,
    scale: f32,
) -> HeaderAction {
    let mut action = HeaderAction::None;
    let time_str = now.format("%H:%M:%S").to_string();
    let date_sub = format_header_date(now.date_naive());

    ui.container(
        Style::row()
            .w_fill()
            .justify_between()
            .items_center()
            .pl(22.0 * scale)
            .pr(38.0 * scale)
            .pt(18.0 * scale)
            .pb(14.0 * scale),
    )
    .children(|ui| {
        ui.container(Style::column().gap(4.0 * scale)).children(|ui| {
            ui.text(&time_str)
                .text_size(40.0 * scale)
                .line_height(44.0 * scale)
                .font_bold()
                .tabular_nums(true)
                .text_color(theme::TEXT_PRIMARY);
            ui.text(&date_sub)
                .text_size(13.5 * scale)
                .text_color(theme::TEXT_SECONDARY);
        });

        let kind = weather.map(|w| w.kind).unwrap_or(WeatherKind::Clear);
        let temp_str = weather
            .map(|w| format!("{}°C", w.temp_c))
            .unwrap_or_else(|| "--°C".to_string());

        let (_, resp) = ui
            .container(
                Style::column()
                    .items_center()
                    .justify_center()
                    .gap(2.0 * scale)
                    .px(10.0 * scale)
                    .py(4.0 * scale)
                    .rounded(10.0 * scale),
            )
            .children_with_response(|ui| {
                ui.canvas(50.0 * scale, 44.0 * scale)
                    .pointer_events_none()
                    .paint(|p| {
                        paint_weather_icon(p, kind);
                    });
                ui.text(&temp_str)
                    .text_size(14.0 * scale)
                    .font_medium()
                    .text_color(theme::TEXT_SECONDARY);
            });

        if resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if resp.clicked() {
            action = HeaderAction::ToggleWeatherPopup;
        }
    });

    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme;
    use crate::weather::WeatherKind;
    use chrono::TimeZone;
    use cpui::{App, Context, Offscreen};

    struct HeaderHarness {
        weather: Option<WeatherData>,
        scale: f32,
        toggle_clicks: usize,
    }

    impl App for HeaderHarness {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let now = Local.with_ymd_and_hms(2026, 12, 28, 16, 29, 51).unwrap();
            if render_header(ui, now, self.weather.as_ref(), self.scale)
                == HeaderAction::ToggleWeatherPopup
            {
                self.toggle_clicks += 1;
            }
        }
    }

    #[test]
    fn weather_icon_and_temp_text_both_trigger_popup_with_pointer_cursor() {
        let weather = Some(WeatherData {
            city_name: "北京".into(),
            temp_c: 2,
            kind: WeatherKind::Clear,
            condition_zh: "晴".into(),
            updated_at_unix: 0,
            feels_like_c: None,
            humidity_pct: None,
            wind_kmh: None,
            daily: Vec::new(),
        });

        // Click on the sun icon center (~x=303, y=42) AND on the "2°C" text (~x=303, y=76)
        for (px, py) in [(303.0_f32, 42.0_f32), (303.0_f32, 76.0_f32)] {
            let mut target = Offscreen::new(theme::CARD_WIDTH, 110.0, 1.0).unwrap();
            let mut ctx = Context::new(theme::build_theme());
            let mut app = HeaderHarness {
                weather: weather.clone(),
                scale: 1.0,
                toggle_clicks: 0,
            };
            ctx.frame(&mut target, &mut app);

            ctx.input.pointer = Some((px, py));
            ctx.input.pressed = true;
            let out_hover = ctx.frame(&mut target, &mut app);
            assert_eq!(out_hover.cursor, CursorIcon::Pointer);

            ctx.input.released = true;
            ctx.frame(&mut target, &mut app);
            assert_eq!(
                app.toggle_clicks, 1,
                "click at ({px}, {py}) should toggle weather popup"
            );
        }
    }

    #[test]
    fn header_renders_all_weather_kinds_offscreen() {
        let kinds = [
            WeatherKind::Clear,
            WeatherKind::PartlyCloudy,
            WeatherKind::Cloudy,
            WeatherKind::Fog,
            WeatherKind::Rain,
            WeatherKind::Snow,
            WeatherKind::Thunder,
        ];
        for kind in kinds {
            let mut target = Offscreen::new(theme::CARD_WIDTH, 110.0, 1.0).unwrap();
            let mut ctx = Context::new(theme::build_theme());
            let mut app = HeaderHarness {
                weather: Some(WeatherData {
                    city_name: "北京".into(),
                    temp_c: 2,
                    kind,
                    condition_zh: "晴".into(),
                    updated_at_unix: 0,
                    feels_like_c: None,
                    humidity_pct: None,
                    wind_kmh: None,
                    daily: Vec::new(),
                }),
                scale: 1.0,
                toggle_clicks: 0,
            };
            ctx.frame(&mut target, &mut app);
            let snap = target.snapshot();
            assert!(snap.pixels.iter().any(|&px| px != 0));
        }
    }
}
