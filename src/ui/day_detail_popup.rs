use crate::calendar::almanac::AlmanacInfo;
use crate::reminder::ReminderItem;
use crate::ui::theme;
use cpui::{Align, Color, Key, Style, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayDetailAction {
    None,
    Close,
    DiaryChanged,
    ClearDiary,
    StepReminderHour(i32),
    StepReminderMinute(i32),
    AddReminder,
    DeleteReminder(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayDetailOutcome {
    pub action: DayDetailAction,
    pub input_focused: bool,
}

pub struct DayDetailViewState<'a> {
    pub almanac: &'a AlmanacInfo,
    pub upcoming_holiday: Option<(&'a str, i64)>,
    pub diary_draft: &'a mut String,
    pub diary_saved_hint: &'a str,
    pub can_add_reminder: bool,
    pub reminders: &'a [&'a ReminderItem],
    pub reminder_hour_input: &'a mut String,
    pub reminder_minute_input: &'a mut String,
    pub reminder_content_draft: &'a mut String,
    pub reminder_error: &'a str,
}

fn render_yiji_row(
    ui: &mut Ui<'_>,
    badge_text: &str,
    badge_bg: Color,
    items: &[String],
    empty_fallback: &str,
) {
    let joined = if items.is_empty() {
        empty_fallback.to_string()
    } else {
        items.join(" · ")
    };

    ui.container(Style::row().w_fill().items_start().gap(8))
        .children(|ui| {
            ui.container(
                Style::row()
                    .size(20, 20)
                    .rounded(5)
                    .bg(badge_bg)
                    .items_center()
                    .justify_center(),
            )
            .children(|ui| {
                ui.text(badge_text)
                    .text_size(11.5)
                    .line_height(14.0)
                    .font_semibold()
                    .text_color(theme::BG_CARD)
                    .text_align(Align::Center);
            });

            ui.container(Style::column().w_fill().pt(1))
                .children(|ui| {
                    ui.text(&joined)
                        .text_size(12.5)
                        .line_height(18.0)
                        .text_color(theme::TEXT_PRIMARY);
                });
        });
}

fn render_detail_row(ui: &mut Ui<'_>, label: &str, value: &str) {
    ui.container(Style::row().w_fill().items_start().gap(8))
        .children(|ui| {
            ui.text(label)
                .text_size(12)
                .font_medium()
                .text_color(theme::TEXT_MUTED)
                .w(32);
            ui.container(Style::column().w_fill()).children(|ui| {
                ui.text(value)
                    .text_size(12.5)
                    .line_height(17.5)
                    .text_color(theme::TEXT_PRIMARY);
            });
        });
}

pub fn render_day_detail_popup(
    ui: &mut Ui<'_>,
    state: DayDetailViewState<'_>,
) -> DayDetailOutcome {
    let mut action = DayDetailAction::None;
    let mut input_focused = false;
    let almanac = state.almanac;
    let has_diary = !state.diary_draft.trim().is_empty();

    ui.container(Style::column().fill().p(theme::WINDOW_MARGIN))
        .children(|ui| {
            ui.container(
                Style::column()
                    .fill()
                    .rounded(16)
                    .box_shadow(theme::popup_ambient_shadow()),
            )
            .children(|ui| {
                ui.container(
                    Style::column()
                        .fill()
                        .bg(theme::BG_CARD)
                        .rounded(16)
                        .border(1, theme::BORDER_CARD)
                        .box_shadow(theme::popup_key_shadow())
                        .overflow_hidden(),
                )
                .children(|ui| {
                    // Header: lunar date + zodiac + solar date + close button
                    ui.container(
                        Style::row()
                            .w_fill()
                            .justify_between()
                            .items_start()
                            .px(16)
                            .pt(12)
                            .pb(8),
                    )
                    .children(|ui| {
                        ui.container(Style::column().gap(3)).children(|ui| {
                            ui.container(Style::row().items_baseline().gap(8))
                                .children(|ui| {
                                    ui.text(&almanac.lunar_month_day)
                                        .text_size(20)
                                        .line_height(24.0)
                                        .font_bold()
                                        .text_color(theme::TEXT_PRIMARY);
                                    ui.text(format!(
                                        "{} · {}",
                                        almanac.lunar_year_ganzhi, almanac.zodiac
                                    ))
                                    .text_size(12.5)
                                    .font_medium()
                                    .text_color(theme::TEXT_SECONDARY);
                                });
                            ui.text(&almanac.solar_label)
                                .text_size(12)
                                .text_color(theme::TEXT_MUTED);
                        });

                        let close_resp = ui.button("×").ghost().small().response();
                        if theme::pointer(ui, close_resp).clicked() {
                            action = DayDetailAction::Close;
                        }
                    });

                    // Divider
                    ui.container(Style::row().w_fill().px(16)).children(|ui| {
                        ui.container(Style::row().w_fill().h(1).bg(theme::DIVIDER))
                            .children(|_| {});
                    });

                    // Scrollable almanac + diary + reminders body
                    ui.scroll().w_fill().h_fill().children(|ui| {
                        ui.container(Style::column().w_fill().px(14).py(10).gap(8))
                            .children(|ui| {
                                // Yi / Ji + holiday countdown card
                                ui.container(
                                    Style::column()
                                        .w_fill()
                                        .bg(theme::SETTINGS_SECTION_BG)
                                        .border(1, theme::SETTINGS_SECTION_BORDER)
                                        .rounded(10)
                                        .px(12)
                                        .py(8)
                                        .gap(6),
                                )
                                .children(|ui| {
                                    render_yiji_row(
                                        ui,
                                        "宜",
                                        theme::ALMANAC_YI_BG,
                                        &almanac.recommends,
                                        "诸事不宜",
                                    );
                                    render_yiji_row(
                                        ui,
                                        "忌",
                                        theme::ALMANAC_JI_BG,
                                        &almanac.avoids,
                                        "无",
                                    );

                                    if let Some((holiday_name, days)) = state.upcoming_holiday {
                                        ui.container(
                                            Style::row().w_fill().h(1).bg(theme::DIVIDER),
                                        )
                                        .children(|_| {});
                                        ui.container(Style::row().w_fill().items_center().gap(4))
                                            .children(|ui| {
                                                ui.text(format!("距离 {holiday_name} 还有"))
                                                    .text_size(12)
                                                    .text_color(theme::TEXT_SECONDARY);
                                                ui.text(format!("{days} 天"))
                                                    .text_size(12)
                                                    .font_semibold()
                                                    .tabular_nums(true)
                                                    .text_color(theme::ACCENT_BLUE);
                                            });
                                    }
                                });

                                // Detailed almanac card
                                ui.container(
                                    Style::column()
                                        .w_fill()
                                        .bg(theme::SETTINGS_SECTION_BG)
                                        .border(1, theme::SETTINGS_SECTION_BORDER)
                                        .rounded(10)
                                        .px(12)
                                        .py(8)
                                        .gap(4),
                                )
                                .children(|ui| {
                                    ui.text("今日黄历详情")
                                        .text_size(11.5)
                                        .font_medium()
                                        .text_color(theme::TEXT_MUTED);
                                    render_detail_row(ui, "农历", &almanac.lunar_full_label);
                                    render_detail_row(ui, "干支", &almanac.ganzhi_label);
                                    render_detail_row(ui, "冲煞", &almanac.chong_sha);
                                    let dirs = almanac.auspicious_directions_label();
                                    render_detail_row(ui, "吉神", &dirs);
                                });

                                // Simple daily diary card
                                ui.container(
                                    Style::column()
                                        .w_fill()
                                        .bg(theme::SETTINGS_SECTION_BG)
                                        .border(1, theme::SETTINGS_SECTION_BORDER)
                                        .rounded(10)
                                        .px(12)
                                        .py(8)
                                        .gap(6),
                                )
                                .children(|ui| {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .items_center()
                                            .justify_between(),
                                    )
                                    .children(|ui| {
                                        ui.container(Style::row().items_center().gap(6))
                                            .children(|ui| {
                                                ui.text("今日日记")
                                                    .text_size(12.5)
                                                    .font_semibold()
                                                    .text_color(theme::TEXT_PRIMARY);
                                                if has_diary {
                                                    ui.container(
                                                        Style::row()
                                                            .size(6, 6)
                                                            .rounded(3)
                                                            .bg(theme::WEEKEND_RED),
                                                    )
                                                    .children(|_| {});
                                                }
                                            });

                                        ui.container(Style::row().items_center().gap(6))
                                            .children(|ui| {
                                                if !state.diary_saved_hint.is_empty() {
                                                    ui.text(state.diary_saved_hint)
                                                        .text_size(11)
                                                        .text_color(theme::TEXT_MUTED);
                                                }
                                                if !state.diary_draft.is_empty() {
                                                    let clear_resp = ui
                                                        .button("清空")
                                                        .ghost()
                                                        .small()
                                                        .response();
                                                    if theme::pointer(ui, clear_resp).clicked() {
                                                        action = DayDetailAction::ClearDiary;
                                                    }
                                                }
                                            });
                                    });

                                    let input_resp = ui
                                        .text_input(state.diary_draft)
                                        .multiline(3)
                                        .w_fill()
                                        .placeholder("记下今天的事项或心情，自动保存到本地...")
                                        .response();
                                    input_focused = input_focused || input_resp.focused();
                                    if input_resp.changed() && action == DayDetailAction::None {
                                        action = DayDetailAction::DiaryChanged;
                                    }
                                });

                                // Scheduled reminders card (below diary)
                                ui.container(
                                    Style::column()
                                        .w_fill()
                                        .bg(theme::SETTINGS_SECTION_BG)
                                        .border(1, theme::SETTINGS_SECTION_BORDER)
                                        .rounded(10)
                                        .px(12)
                                        .py(8)
                                        .gap(8),
                                )
                                .children(|ui| {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .items_center()
                                            .justify_between(),
                                    )
                                    .children(|ui| {
                                        ui.text("日程提醒")
                                            .text_size(12.5)
                                            .font_semibold()
                                            .text_color(theme::TEXT_PRIMARY);
                                        if !state.reminders.is_empty() {
                                            ui.text(format!("{} 条", state.reminders.len()))
                                                .text_size(11.5)
                                                .text_color(theme::ACCENT_BLUE);
                                        }
                                    });

                                    if !state.reminders.is_empty() {
                                        ui.container(Style::column().w_fill().gap(6))
                                            .children(|ui| {
                                                for item in state.reminders {
                                                    ui.key(("rem_item", item.id), |ui| {
                                                        ui.container(
                                                            Style::row()
                                                                .w_fill()
                                                                .items_center()
                                                                .justify_between()
                                                                .gap(6)
                                                                .bg(theme::BG_CARD)
                                                                .border(
                                                                    1,
                                                                    theme::SETTINGS_SECTION_BORDER,
                                                                )
                                                                .rounded(8)
                                                                .px(8)
                                                                .py(6),
                                                        )
                                                        .children(|ui| {
                                                            ui.container(
                                                                Style::row()
                                                                    .w_fill()
                                                                    .items_center()
                                                                    .gap(6),
                                                            )
                                                            .children(|ui| {
                                                                ui.container(
                                                                    Style::row()
                                                                        .bg(if item.dismissed {
                                                                            theme::SURFACE_SOFT
                                                                        } else {
                                                                            theme::BADGE_REST_BG
                                                                        })
                                                                        .rounded(5)
                                                                        .px(6)
                                                                        .py(2),
                                                                )
                                                                .children(|ui| {
                                                                    ui.text(item.time_label())
                                                                        .text_size(11.5)
                                                                        .font_semibold()
                                                                        .tabular_nums(true)
                                                                        .text_color(
                                                                            if item.dismissed {
                                                                                theme::TEXT_MUTED
                                                                            } else {
                                                                                theme::ACCENT_BLUE
                                                                            },
                                                                        );
                                                                });

                                                                ui.container(
                                                                    Style::column()
                                                                        .w_fill()
                                                                        .gap(1),
                                                                )
                                                                .children(|ui| {
                                                                    ui.text(&item.content)
                                                                        .text_size(12)
                                                                        .text_color(
                                                                            if item.dismissed {
                                                                                theme::TEXT_MUTED
                                                                            } else {
                                                                                theme::TEXT_PRIMARY
                                                                            },
                                                                        );
                                                                    ui.text(item.status_label())
                                                                        .text_size(10.5)
                                                                        .text_color(
                                                                            if item.dismissed {
                                                                                theme::TEXT_MUTED
                                                                            } else {
                                                                                theme::FESTIVAL_BLUE
                                                                            },
                                                                        );
                                                                });
                                                            });

                                                            let del_resp = ui
                                                                .button("×")
                                                                .ghost()
                                                                .small()
                                                                .response();
                                                            if theme::pointer(ui, del_resp)
                                                                .clicked()
                                                            {
                                                                action =
                                                                    DayDetailAction::DeleteReminder(
                                                                        item.id,
                                                                    );
                                                            }
                                                        });
                                                    });
                                                }
                                            });
                                    }

                                    if state.can_add_reminder {
                                        // Time picker row
                                        ui.container(
                                            Style::row().w_fill().items_center().gap(4),
                                        )
                                        .children(|ui| {
                                            ui.text("时间")
                                                .text_size(12)
                                                .text_color(theme::TEXT_SECONDARY)
                                                .w(28);
                                            let h_dec = ui.button("-").ghost().small().response();
                                            if theme::pointer(ui, h_dec).clicked() {
                                                action = DayDetailAction::StepReminderHour(-1);
                                            }
                                            let h_in = ui
                                                .text_input(state.reminder_hour_input)
                                                .small()
                                                .w(36)
                                                .placeholder("09")
                                                .response();
                                            input_focused = input_focused || h_in.focused();
                                            let h_inc = ui.button("+").ghost().small().response();
                                            if theme::pointer(ui, h_inc).clicked() {
                                                action = DayDetailAction::StepReminderHour(1);
                                            }

                                            ui.text(":")
                                                .text_size(13)
                                                .font_semibold()
                                                .text_color(theme::TEXT_PRIMARY);

                                            let m_dec = ui.button("-").ghost().small().response();
                                            if theme::pointer(ui, m_dec).clicked() {
                                                action = DayDetailAction::StepReminderMinute(-5);
                                            }
                                            let m_in = ui
                                                .text_input(state.reminder_minute_input)
                                                .small()
                                                .w(36)
                                                .placeholder("00")
                                                .response();
                                            input_focused = input_focused || m_in.focused();
                                            let m_inc = ui.button("+").ghost().small().response();
                                            if theme::pointer(ui, m_inc).clicked() {
                                                action = DayDetailAction::StepReminderMinute(5);
                                            }
                                        });

                                        // Content + Add button row
                                        ui.container(
                                            Style::row().w_fill().items_center().gap(6),
                                        )
                                        .children(|ui| {
                                            let c_in = ui
                                                .text_input(state.reminder_content_draft)
                                                .small()
                                                .w_fill()
                                                .placeholder("输入提醒内容...")
                                                .response();
                                            input_focused = input_focused || c_in.focused();
                                            if ui.key_pressed_on(&c_in, Key::Enter) {
                                                action = DayDetailAction::AddReminder;
                                            }
                                            let add_resp = ui
                                                .button("添加")
                                                .primary()
                                                .small()
                                                .response();
                                            if theme::pointer(ui, add_resp).clicked() {
                                                action = DayDetailAction::AddReminder;
                                            }
                                        });

                                        if !state.reminder_error.is_empty() {
                                            ui.text(state.reminder_error)
                                                .text_size(11.5)
                                                .text_color(theme::WEEKEND_RED);
                                        }
                                    } else {
                                        ui.text("当前日期早于今天，不可添加新提醒")
                                            .text_size(11.5)
                                            .text_color(theme::TEXT_MUTED);
                                    }
                                });
                            });
                    });
                });
            });
        });

    DayDetailOutcome {
        action,
        input_focused,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::almanac::almanac_for_date;
    use chrono::NaiveDate;
    use cpui::{App, Context, Offscreen};

    struct DayDetailHarness {
        almanac: AlmanacInfo,
        draft: String,
        can_add: bool,
        reminders: Vec<ReminderItem>,
        hour_in: String,
        min_in: String,
        content_in: String,
    }

    impl App for DayDetailHarness {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let refs: Vec<&ReminderItem> = self.reminders.iter().collect();
            render_day_detail_popup(
                ui,
                DayDetailViewState {
                    almanac: &self.almanac,
                    upcoming_holiday: Some(("2027年元旦", 4)),
                    diary_draft: &mut self.draft,
                    diary_saved_hint: "已保存",
                    can_add_reminder: self.can_add,
                    reminders: &refs,
                    reminder_hour_input: &mut self.hour_in,
                    reminder_minute_input: &mut self.min_in,
                    reminder_content_draft: &mut self.content_in,
                    reminder_error: "",
                },
            );
        }
    }

    #[test]
    fn day_detail_popup_renders_almanac_diary_and_reminders_offscreen() {
        let date = NaiveDate::from_ymd_opt(2026, 12, 29).unwrap();
        let almanac = almanac_for_date(date);
        let w = theme::DAY_DETAIL_WIDTH + theme::WINDOW_MARGIN * 2.0;
        let h = theme::DAY_DETAIL_HEIGHT + theme::WINDOW_MARGIN * 2.0;

        for can_add in [true, false] {
            let mut target = Offscreen::new(w, h, 2.0).unwrap();
            let mut ctx = Context::new(theme::build_theme());
            let mut app = DayDetailHarness {
                almanac: almanac.clone(),
                draft: "今天完成了日程提醒功能。".into(),
                can_add,
                reminders: vec![
                    ReminderItem {
                        id: 1,
                        date: "2026-12-29".into(),
                        hour: 10,
                        minute: 30,
                        content: "产品评审会议".into(),
                        snoozed_until_unix: None,
                        dismissed: false,
                    },
                    ReminderItem {
                        id: 2,
                        date: "2026-12-29".into(),
                        hour: 16,
                        minute: 0,
                        content: "提交周报".into(),
                        snoozed_until_unix: None,
                        dismissed: true,
                    },
                ],
                hour_in: "10".into(),
                min_in: "00".into(),
                content_in: String::new(),
            };
            ctx.frame(&mut target, &mut app);
            assert!(target.snapshot().pixels.iter().any(|&px| px != 0));
        }
    }
}
