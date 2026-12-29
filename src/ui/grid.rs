use crate::calendar::{MonthGrid, SubtitleKind};
use crate::diary::DiaryStore;
use crate::holiday::DayBadge;
use crate::reminder::ReminderStore;
use crate::ui::theme;
use chrono::NaiveDate;
use cpui::{Align, IconName, Style, Ui};

const WEEKDAYS: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];

pub(crate) fn subtitle_font_size(text: &str, scale: f32) -> f32 {
    let base = match text.chars().count() {
        0..=2 => 10.5,
        3 => 10.0,
        4 => 8.8,
        5 => 7.8,
        _ => 7.0,
    };
    base * scale
}

pub fn render_calendar_grid(
    ui: &mut Ui<'_>,
    grid: &MonthGrid,
    diaries: &DiaryStore,
    reminders: &ReminderStore,
    scale: f32,
) -> Option<NaiveDate> {
    let mut clicked_date = None;

    let cell_h: f32 = 47.0 * scale;
    let circle_d: f32 = 43.5 * scale;
    let badge_d: f32 = 16.0 * scale;

    ui.container(Style::column().w_fill().px(14.0 * scale).pb(9.0 * scale))
        .children(|ui| {
            ui.container(
                Style::grid_cols(7)
                    .w_fill()
                    .pt(4.0 * scale)
                    .pb(8.0 * scale),
            )
            .children(|ui| {
                for label in WEEKDAYS {
                    ui.container(Style::row().w_fill().justify_center().items_center())
                        .children(|ui| {
                            ui.text(label)
                                .text_size(13.0 * scale)
                                .text_color(theme::TEXT_MUTED)
                                .text_align(Align::Center);
                        });
                }
            });

            ui.container(Style::grid_cols(7).w_fill().gap(0))
                .children(|ui| {
                    for cell in &grid.days {
                        ui.key(cell.date, |ui| {
                            let (_, resp) = ui
                                .container(
                                    Style::stack()
                                        .w_fill()
                                        .h(cell_h)
                                        .items_center()
                                        .justify_center(),
                                )
                                .children_with_response(|ui| {
                                    let mut circle_style = Style::column()
                                        .size(circle_d, circle_d)
                                        .rounded(circle_d * 0.5)
                                        .items_center()
                                        .justify_center()
                                        .pb(2.5 * scale)
                                        .gap(0.5 * scale);

                                    if cell.is_selected && cell.is_current_month {
                                        circle_style = circle_style.bg(theme::ACCENT_BLUE);
                                    } else if cell.is_today {
                                        let ring_color = if cell.is_current_month {
                                            theme::TODAY_RING
                                        } else {
                                            theme::TODAY_RING.alpha(0.55)
                                        };
                                        circle_style =
                                            circle_style.border(1.5 * scale, ring_color);
                                    }

                                    let is_highlight = cell.is_selected && cell.is_current_month;
                                    let day_color = if is_highlight {
                                        theme::BG_CARD
                                    } else if !cell.is_current_month {
                                        if cell.is_weekend {
                                            theme::WEEKEND_RED.alpha(0.42)
                                        } else {
                                            theme::TEXT_MUTED.alpha(0.52)
                                        }
                                    } else if cell.is_weekend {
                                        theme::WEEKEND_RED
                                    } else {
                                        theme::TEXT_PRIMARY
                                    };

                                    let sub_color = if is_highlight {
                                        theme::BG_CARD
                                    } else {
                                        let base = match cell.subtitle_kind {
                                            SubtitleKind::Festival | SubtitleKind::SolarTerm => {
                                                theme::FESTIVAL_BLUE
                                            }
                                            SubtitleKind::ShuJiuOrSanFu => theme::SHUJIU_TEAL,
                                            SubtitleKind::Lunar => theme::TEXT_MUTED,
                                        };
                                        if cell.is_current_month {
                                            base
                                        } else {
                                            base.alpha(0.45)
                                        }
                                    };

                                    let sub_size = subtitle_font_size(&cell.subtitle, scale);
                                    ui.container(circle_style).children(|ui| {
                                        ui.text(cell.day)
                                            .text_size(17.0 * scale)
                                            .line_height(19.0 * scale)
                                            .font_semibold()
                                            .text_color(day_color)
                                            .text_align(Align::Center);
                                        ui.text(&cell.subtitle)
                                            .text_size(sub_size)
                                            .line_height(12.5 * scale)
                                            .text_color(sub_color)
                                            .text_align(Align::Center)
                                            .truncate();
                                    });

                                    if diaries.has_entry(cell.date) {
                                        let dot_d = 4.0 * scale;
                                        let dot_color = if is_highlight {
                                            theme::BG_CARD
                                        } else if cell.is_current_month {
                                            theme::WEEKEND_RED
                                        } else {
                                            theme::WEEKEND_RED.alpha(0.45)
                                        };
                                        ui.container(
                                            Style::row()
                                                .absolute()
                                                .left(0)
                                                .right(0)
                                                .bottom(4.0 * scale)
                                                .justify_center(),
                                        )
                                        .children(|ui| {
                                            ui.container(
                                                Style::row()
                                                    .size(dot_d, dot_d)
                                                    .rounded(dot_d * 0.5)
                                                    .bg(dot_color),
                                            )
                                            .children(|_| {});
                                        });
                                    }

                                    if reminders.has_any_for_date(cell.date) {
                                        let has_active = reminders.has_active_for_date(cell.date);
                                        let base = if has_active {
                                            theme::ACCENT_BLUE
                                        } else {
                                            theme::TEXT_MUTED
                                        };
                                        let bell_color = if cell.is_current_month {
                                            base
                                        } else {
                                            base.alpha(0.45)
                                        };
                                        let bell_box_d = 15.0 * scale;
                                        let mut bell_box = Style::row()
                                            .absolute()
                                            .top(1.0 * scale)
                                            .left(0.5 * scale)
                                            .size(bell_box_d, bell_box_d)
                                            .rounded(bell_box_d * 0.5)
                                            .items_center()
                                            .justify_center();
                                        if is_highlight || cell.is_today {
                                            bell_box = bell_box.bg(theme::BG_CARD);
                                        }
                                        ui.container(bell_box).children(|ui| {
                                            ui.icon(IconName::Bell)
                                                .size(10.5 * scale)
                                                .text_color(bell_color);
                                        });
                                    }

                                    if let Some(badge) = cell.badge {
                                        let (label, bg, fg) = match badge {
                                            DayBadge::Rest => {
                                                ("休", theme::BADGE_REST_BG, theme::BADGE_REST_FG)
                                            }
                                            DayBadge::Work => {
                                                ("班", theme::BADGE_WORK_BG, theme::BADGE_WORK_FG)
                                            }
                                        };
                                        let (bg, fg) = if cell.is_current_month {
                                            (bg, fg)
                                        } else {
                                            (bg.alpha(0.5), fg.alpha(0.5))
                                        };
                                        let mut badge_style = Style::row()
                                            .absolute()
                                            .top(1.0 * scale)
                                            .right(0)
                                            .size(badge_d, badge_d)
                                            .rounded(badge_d * 0.5)
                                            .bg(bg)
                                            .items_center()
                                            .justify_center();
                                        if is_highlight {
                                            badge_style =
                                                badge_style.border(1.0 * scale, theme::BG_CARD);
                                        }
                                        ui.container(badge_style).children(|ui| {
                                            ui.text(label)
                                                .text_size(9.5 * scale)
                                                .line_height(11.0 * scale)
                                                .font_semibold()
                                                .text_color(fg)
                                                .text_align(Align::Center);
                                        });
                                    }
                                });

                            if theme::pointer(ui, resp).clicked() {
                                clicked_date = Some(cell.date);
                            }
                        });
                    }
                });
        });

    clicked_date
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::build_month_grid;
    use crate::holiday::HolidayStore;
    use crate::ui::theme;
    use cpui::{App, Context, Offscreen};

    struct GridHarness {
        grid: MonthGrid,
        diaries: DiaryStore,
        reminders: ReminderStore,
        scale: f32,
    }

    impl App for GridHarness {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            render_calendar_grid(ui, &self.grid, &self.diaries, &self.reminders, self.scale);
        }
    }

    #[test]
    fn subtitle_font_size_shrinks_for_longer_labels() {
        let s2 = subtitle_font_size("冬至", 1.0);
        let s3 = subtitle_font_size("平安夜", 1.0);
        let s4 = subtitle_font_size("艾滋病日", 1.0);
        let s5 = subtitle_font_size("世界地球日", 1.0);
        assert!(s2 > s3);
        assert!(s3 > s4);
        assert!(s4 > s5);
        assert!((subtitle_font_size("艾滋病日", 1.5) - s4 * 1.5).abs() < 0.01);
    }

    #[test]
    fn grid_renders_dec_2026_jan_2027_feb_2027_offscreen() {
        let store = HolidayStore::from_embedded();
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();

        for (y, m, sel_day) in [(2026, 12, 28), (2027, 1, 28), (2027, 2, 28)] {
            let selected = NaiveDate::from_ymd_opt(y, m, sel_day).unwrap();
            let grid = build_month_grid(y, m, today, selected, &store);
            let mut target = Offscreen::new(theme::CARD_WIDTH, 340.0, 1.0).unwrap();
            let mut ctx = Context::new(theme::build_theme());
            let mut app = GridHarness {
                grid,
                diaries: DiaryStore::default(),
                reminders: ReminderStore::default(),
                scale: 1.0,
            };
            ctx.frame(&mut target, &mut app);
            assert!(target.snapshot().pixels.iter().any(|&px| px != 0));
        }
    }

    #[test]
    fn grid_renders_red_dot_when_diary_entry_exists() {
        let store = HolidayStore::from_embedded();
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let grid = build_month_grid(2026, 12, today, today, &store);

        let mut target_empty = Offscreen::new(theme::CARD_WIDTH, 340.0, 1.0).unwrap();
        let mut ctx_empty = Context::new(theme::build_theme());
        let mut app_empty = GridHarness {
            grid: grid.clone(),
            diaries: DiaryStore::default(),
            reminders: ReminderStore::default(),
            scale: 1.0,
        };
        ctx_empty.frame(&mut target_empty, &mut app_empty);

        let mut diaries = DiaryStore::default();
        diaries.set(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap(), "圣诞快乐");
        diaries.set(today, "今天记一条日记");

        let mut target_dots = Offscreen::new(theme::CARD_WIDTH, 340.0, 1.0).unwrap();
        let mut ctx_dots = Context::new(theme::build_theme());
        let mut app_dots = GridHarness {
            grid: grid.clone(),
            diaries,
            reminders: ReminderStore::default(),
            scale: 1.0,
        };
        ctx_dots.frame(&mut target_dots, &mut app_dots);

        assert_ne!(
            target_empty.snapshot().pixels,
            target_dots.snapshot().pixels
        );

        // Specifically verify the selected blue cell (Dec 28 = col 0, row 4) has white dot pixels
        // horizontally centered inside the circle (not left-aligned outside the circle).
        let snap_empty = target_empty.snapshot();
        let snap_dots = target_dots.snapshot();
        let col0_center_x = 14usize + 25usize; // px(14) + half of ~49.7px column
        let mut center_band_diffs = 0usize;
        for y in 0..snap_dots.height as usize {
            for x in (col0_center_x - 4)..=(col0_center_x + 4) {
                let idx = y * snap_dots.width as usize + x;
                if snap_empty.pixels[idx] != snap_dots.pixels[idx] {
                    center_band_diffs += 1;
                }
            }
        }
        assert!(
            center_band_diffs >= 4,
            "expected centered diary dot inside selected blue circle, got {center_band_diffs} changed pixels"
        );
    }

    #[test]
    fn grid_renders_top_left_bell_icon_when_reminder_exists() {
        use chrono::TimeZone;
        let store = HolidayStore::from_embedded();
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let grid = build_month_grid(2026, 12, today, today, &store);

        let mut target_empty = Offscreen::new(theme::CARD_WIDTH, 340.0, 1.0).unwrap();
        let mut ctx_empty = Context::new(theme::build_theme());
        let mut app_empty = GridHarness {
            grid: grid.clone(),
            diaries: DiaryStore::default(),
            reminders: ReminderStore::default(),
            scale: 1.0,
        };
        ctx_empty.frame(&mut target_empty, &mut app_empty);

        let mut reminders = ReminderStore::default();
        let now = chrono::Local.with_ymd_and_hms(2026, 12, 28, 9, 0, 0).unwrap();
        reminders
            .add(NaiveDate::from_ymd_opt(2026, 12, 29).unwrap(), 10, 0, "开会", now)
            .unwrap();

        let mut target_bell = Offscreen::new(theme::CARD_WIDTH, 340.0, 1.0).unwrap();
        let mut ctx_bell = Context::new(theme::build_theme());
        let mut app_bell = GridHarness {
            grid,
            diaries: DiaryStore::default(),
            reminders,
            scale: 1.0,
        };
        ctx_bell.frame(&mut target_bell, &mut app_bell);

        assert_ne!(
            target_empty.snapshot().pixels,
            target_bell.snapshot().pixels
        );
    }
}
