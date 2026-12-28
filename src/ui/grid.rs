use crate::calendar::{MonthGrid, SubtitleKind};
use crate::holiday::DayBadge;
use crate::ui::theme;
use chrono::NaiveDate;
use cpui::{Align, Style, Ui};

const WEEKDAYS: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];

pub fn render_calendar_grid(ui: &mut Ui<'_>, grid: &MonthGrid) -> Option<NaiveDate> {
    let mut clicked_date = None;

    let total_cells = grid.leading_blanks + grid.days.len();
    let rows = total_cells.div_ceil(7);
    let cell_h: f32 = if rows <= 5 { 56.0 } else { 49.0 };
    let circle_d: f32 = if rows <= 5 { 48.0 } else { 44.0 };

    ui.container(Style::column().w_fill().px(14).pb(12))
        .children(|ui| {
            // Weekday header row
            ui.container(Style::grid_cols(7).w_fill().pt(4).pb(8))
                .children(|ui| {
                    for label in WEEKDAYS {
                        ui.container(Style::row().w_fill().justify_center().items_center())
                            .children(|ui| {
                                ui.text(label)
                                    .text_size(13)
                                    .text_color(theme::TEXT_MUTED)
                                    .text_align(Align::Center);
                            });
                    }
                });

            // Day cells grid
            ui.container(Style::grid_cols(7).w_fill().gap(0))
                .children(|ui| {
                    for blank_idx in 0..grid.leading_blanks {
                        ui.key(("blank", blank_idx), |ui| {
                            ui.container(Style::column().w_fill().h(cell_h))
                                .children(|_| {});
                        });
                    }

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
                                        .gap(1);

                                    if cell.is_selected {
                                        circle_style = circle_style.bg(theme::ACCENT_BLUE);
                                    } else if cell.is_today {
                                        circle_style =
                                            circle_style.border(1.5, theme::TODAY_RING);
                                    }

                                    let day_color = if cell.is_selected {
                                        theme::BG_CARD
                                    } else if cell.is_weekend {
                                        theme::WEEKEND_RED
                                    } else {
                                        theme::TEXT_PRIMARY
                                    };

                                    let sub_color = if cell.is_selected {
                                        theme::BG_CARD
                                    } else {
                                        match cell.subtitle_kind {
                                            SubtitleKind::Festival | SubtitleKind::SolarTerm => {
                                                theme::FESTIVAL_BLUE
                                            }
                                            SubtitleKind::ShuJiuOrSanFu => theme::SHUJIU_TEAL,
                                            SubtitleKind::Lunar => theme::TEXT_MUTED,
                                        }
                                    };

                                    ui.container(circle_style).children(|ui| {
                                        ui.text(cell.day)
                                            .text_size(17)
                                            .line_height(20)
                                            .font_semibold()
                                            .text_color(day_color)
                                            .text_align(Align::Center);
                                        ui.text(&cell.subtitle)
                                            .text_size(10.5)
                                            .line_height(13)
                                            .text_color(sub_color)
                                            .text_align(Align::Center);
                                    });

                                    if let Some(badge) = cell.badge {
                                        let (label, bg, fg) = match badge {
                                            DayBadge::Rest => {
                                                ("休", theme::BADGE_REST_BG, theme::BADGE_REST_FG)
                                            }
                                            DayBadge::Work => {
                                                ("班", theme::BADGE_WORK_BG, theme::BADGE_WORK_FG)
                                            }
                                        };
                                        let mut badge_style = Style::row()
                                            .absolute()
                                            .top(1)
                                            .right(0)
                                            .size(16, 16)
                                            .rounded(8)
                                            .bg(bg)
                                            .items_center()
                                            .justify_center();
                                        if cell.is_selected {
                                            badge_style =
                                                badge_style.border(1, theme::BG_CARD);
                                        }
                                        ui.container(badge_style).children(|ui| {
                                            ui.text(label)
                                                .text_size(9.5)
                                                .line_height(11)
                                                .font_semibold()
                                                .text_color(fg)
                                                .text_align(Align::Center);
                                        });
                                    }
                                });

                            if resp.clicked() {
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
    }

    impl App for GridHarness {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            render_calendar_grid(ui, &self.grid);
        }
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
            let mut app = GridHarness { grid };
            ctx.frame(&mut target, &mut app);
            assert!(target.snapshot().pixels.iter().any(|&px| px != 0));
        }
    }
}
