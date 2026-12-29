use crate::reminder::ReminderItem;
use crate::ui::theme;
use cpui::{IconName, Key, Style, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustomSnoozeUnit {
    Minutes,
    Hours,
}

impl CustomSnoozeUnit {
    pub fn label(self) -> &'static str {
        match self {
            CustomSnoozeUnit::Minutes => "分钟",
            CustomSnoozeUnit::Hours => "小时",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            CustomSnoozeUnit::Minutes => CustomSnoozeUnit::Hours,
            CustomSnoozeUnit::Hours => CustomSnoozeUnit::Minutes,
        }
    }

    pub fn multiplier_secs(self) -> i64 {
        match self {
            CustomSnoozeUnit::Minutes => 60,
            CustomSnoozeUnit::Hours => 3600,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReminderPopupAction {
    None,
    Dismiss,
    SnoozeSecs(i64),
    ToggleCustomUnit,
    ApplyCustomSnooze,
}

pub struct ReminderPopupViewState<'a> {
    pub item: &'a ReminderItem,
    pub queue_total: usize,
    pub is_preview: bool,
    pub custom_value: &'a mut String,
    pub custom_unit: CustomSnoozeUnit,
    pub custom_error: &'a str,
}

pub fn render_reminder_popup(
    ui: &mut Ui<'_>,
    state: ReminderPopupViewState<'_>,
) -> ReminderPopupAction {
    let mut action = ReminderPopupAction::None;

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
                    // Header: accent icon + title + time pill + queue/preview badge
                    ui.container(
                        Style::row()
                            .w_fill()
                            .items_center()
                            .justify_between()
                            .px(16)
                            .pt(14)
                            .pb(10),
                    )
                    .children(|ui| {
                        ui.container(Style::row().items_center().gap(8))
                            .children(|ui| {
                                ui.container(
                                    Style::row()
                                        .size(26, 26)
                                        .rounded(13)
                                        .bg(theme::BADGE_REST_BG)
                                        .items_center()
                                        .justify_center(),
                                )
                                .children(|ui| {
                                    ui.icon(IconName::Bell)
                                        .size(14)
                                        .text_color(theme::ACCENT_BLUE);
                                });
                                ui.text("日程提醒")
                                    .text_size(15)
                                    .font_semibold()
                                    .text_color(theme::TEXT_PRIMARY);
                                ui.container(
                                    Style::row()
                                        .bg(theme::SURFACE_SOFT)
                                        .rounded(5)
                                        .px(6)
                                        .py(2),
                                )
                                .children(|ui| {
                                    ui.text(state.item.time_label())
                                        .text_size(11.5)
                                        .font_medium()
                                        .tabular_nums(true)
                                        .text_color(theme::TEXT_SECONDARY);
                                });
                            });

                        if state.is_preview {
                            ui.text("位置预览")
                                .text_size(11.5)
                                .text_color(theme::FESTIVAL_BLUE);
                        } else if state.queue_total > 1 {
                            ui.text(format!("1 / {}", state.queue_total))
                                .text_size(11.5)
                                .tabular_nums(true)
                                .text_color(theme::TEXT_MUTED);
                        }
                    });

                    // Thin divider
                    ui.container(Style::row().w_fill().px(16)).children(|ui| {
                        ui.container(Style::row().w_fill().h(1).bg(theme::DIVIDER))
                            .children(|_| {});
                    });

                    // Body: content box + snooze controls + dismiss primary action
                    ui.container(Style::column().w_fill().h_fill().px(16).py(12).gap(10))
                        .children(|ui| {
                            // Reminder message card (bounded scroll so long text never clips action buttons)
                            ui.container(
                                Style::column()
                                    .w_fill()
                                    .max_h(82)
                                    .bg(theme::SETTINGS_SECTION_BG)
                                    .border(1, theme::SETTINGS_SECTION_BORDER)
                                    .rounded(10)
                                    .overflow_hidden(),
                            )
                            .children(|ui| {
                                ui.scroll().w_fill().max_h(80).children(|ui| {
                                    ui.container(Style::column().w_fill().px(12).py(9))
                                        .children(|ui| {
                                            ui.text(&state.item.content)
                                                .text_size(14)
                                                .line_height(20.0)
                                                .font_medium()
                                                .text_color(theme::TEXT_PRIMARY);
                                        });
                                });
                            });

                            // Quick snooze presets row
                            ui.container(Style::column().w_fill().gap(6))
                                .children(|ui| {
                                    ui.text("稍后提醒")
                                        .text_size(11.5)
                                        .text_color(theme::TEXT_MUTED);
                                    ui.container(Style::row().w_fill().items_center().gap(6))
                                        .children(|ui| {
                                            for (label, secs) in [
                                                ("5分钟", 5 * 60),
                                                ("10分钟", 10 * 60),
                                                ("30分钟", 30 * 60),
                                                ("1小时", 60 * 60),
                                            ] {
                                                let resp =
                                                    ui.button(label).outline().small().response();
                                                if theme::pointer(ui, resp).clicked() {
                                                    action =
                                                        ReminderPopupAction::SnoozeSecs(secs);
                                                }
                                            }
                                        });

                                    // Custom snooze row
                                    ui.container(Style::row().w_fill().items_center().gap(6))
                                        .children(|ui| {
                                            ui.text("自定义")
                                                .text_size(12)
                                                .text_color(theme::TEXT_SECONDARY);
                                            let val_resp = ui
                                                .text_input(state.custom_value)
                                                .small()
                                                .w(54)
                                                .placeholder("15")
                                                .response();
                                            if ui.key_pressed_on(&val_resp, Key::Enter) {
                                                action = ReminderPopupAction::ApplyCustomSnooze;
                                            }
                                            let unit_resp = ui
                                                .button(state.custom_unit.label())
                                                .outline()
                                                .small()
                                                .response();
                                            if theme::pointer(ui, unit_resp).clicked() {
                                                action = ReminderPopupAction::ToggleCustomUnit;
                                            }
                                            let apply_resp =
                                                ui.button("推迟").outline().small().response();
                                            if theme::pointer(ui, apply_resp).clicked() {
                                                action = ReminderPopupAction::ApplyCustomSnooze;
                                            }
                                        });

                                    if !state.custom_error.is_empty() {
                                        ui.text(state.custom_error)
                                            .text_size(11)
                                            .text_color(theme::WEEKEND_RED);
                                    }
                                });

                            // Bottom primary action ("知道了")
                            ui.container(
                                Style::row()
                                    .w_fill()
                                    .items_center()
                                    .justify_end()
                                    .pt(2),
                            )
                            .children(|ui| {
                                let ok_resp = ui
                                    .button(if state.is_preview {
                                        "关闭预览"
                                    } else {
                                        "知道了"
                                    })
                                    .primary()
                                    .small()
                                    .response();
                                if theme::pointer(ui, ok_resp).clicked() {
                                    action = ReminderPopupAction::Dismiss;
                                }
                            });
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

    struct ReminderPopupHarness {
        item: ReminderItem,
        custom_val: String,
    }

    impl App for ReminderPopupHarness {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            render_reminder_popup(
                ui,
                ReminderPopupViewState {
                    item: &self.item,
                    queue_total: 2,
                    is_preview: false,
                    custom_value: &mut self.custom_val,
                    custom_unit: CustomSnoozeUnit::Minutes,
                    custom_error: "",
                },
            );
        }
    }

    #[test]
    fn reminder_popup_renders_offscreen() {
        let w = theme::REMINDER_POPUP_WIDTH + theme::WINDOW_MARGIN * 2.0;
        let h = theme::REMINDER_POPUP_HEIGHT + theme::WINDOW_MARGIN * 2.0;
        let mut target = Offscreen::new(w, h, 2.0).unwrap();
        let mut ctx = Context::new(theme::build_theme());
        let mut app = ReminderPopupHarness {
            item: ReminderItem {
                id: 1,
                date: "2026-12-29".into(),
                hour: 10,
                minute: 30,
                content: "参加项目例会，记得准备本周进度总结。".into(),
                snoozed_until_unix: None,
                dismissed: false,
            },
            custom_val: "15".into(),
        };
        ctx.frame(&mut target, &mut app);
        assert!(target.snapshot().pixels.iter().any(|&px| px != 0));
    }

    #[test]
    fn long_reminder_with_error_keeps_dismiss_button_unclipped() {
        struct LongReminderHarness {
            item: ReminderItem,
            custom_val: String,
        }
        impl App for LongReminderHarness {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                render_reminder_popup(
                    ui,
                    ReminderPopupViewState {
                        item: &self.item,
                        queue_total: 1,
                        is_preview: false,
                        custom_value: &mut self.custom_val,
                        custom_unit: CustomSnoozeUnit::Minutes,
                        custom_error: "请输入正整数时长",
                    },
                );
            }
        }
        let w = theme::REMINDER_POPUP_WIDTH + theme::WINDOW_MARGIN * 2.0;
        let h = theme::REMINDER_POPUP_HEIGHT + theme::WINDOW_MARGIN * 2.0;
        let mut target = Offscreen::new(w, h, 1.0).unwrap();
        let mut ctx = Context::new(theme::build_theme());
        let mut app = LongReminderHarness {
            item: ReminderItem {
                id: 9,
                date: "2026-12-29".into(),
                hour: 15,
                minute: 0,
                content: "这是一条非常长的日程提醒内容，包含很多行会议议程、需要提前准备的材料清单、参会人员名单、以及会后待办事项，确保弹窗内滚动而不把底部的知道了按钮挤出画面之外。".into(),
                snoozed_until_unix: None,
                dismissed: false,
            },
            custom_val: "abc".into(),
        };
        ctx.frame(&mut target, &mut app);
        let snap = target.snapshot();
        // Check bottom-right quadrant inside card still contains ACCENT_BLUE (#3385FF) primary button pixels
        let mut blue_pixels = 0usize;
        for y in (snap.height as usize / 2)..(snap.height as usize - 16) {
            for x in (snap.width as usize / 2)..(snap.width as usize - 16) {
                let px = snap.pixels[y * snap.width as usize + x];
                let r = (px >> 16) & 0xFF;
                let g = (px >> 8) & 0xFF;
                let b = px & 0xFF;
                if b > 220 && r < 90 && g > 100 && g < 170 {
                    blue_pixels += 1;
                }
            }
        }
        assert!(
            blue_pixels >= 200,
            "expected unclipped primary '知道了' button in bottom-right, found only {blue_pixels} blue pixels"
        );
    }
}
