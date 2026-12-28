use crate::ui::theme;
use cpui::{IconName, Style, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarAction {
    None,
    ToggleMonthPicker,
    GoToday,
    PrevMonth,
    NextMonth,
    ToggleSettings,
}

pub fn render_toolbar(
    ui: &mut Ui<'_>,
    view_year: i32,
    view_month: u32,
    is_current_month: bool,
    settings_open: bool,
    picker_open: bool,
) -> ToolbarAction {
    let mut action = ToolbarAction::None;

    ui.container(
        Style::row()
            .w_fill()
            .items_center()
            .justify_between()
            .px(18)
            .pt(10)
            .pb(6),
    )
    .children(|ui| {
        let ym_label = format!("{view_year}年{view_month}月");
        let chevron = if picker_open {
            IconName::ChevronUp
        } else {
            IconName::ChevronDown
        };
        if ui
            .button(&ym_label)
            .ghost()
            .small()
            .icon_end(chevron)
            .clicked()
        {
            action = ToolbarAction::ToggleMonthPicker;
        }

        ui.container(Style::row().items_center().gap(2)).children(|ui| {
            if !is_current_month && !settings_open && ui.button("今天").ghost().small().clicked() {
                action = ToolbarAction::GoToday;
            }
            if !settings_open {
                if ui
                    .button("上一月")
                    .ghost()
                    .small()
                    .icon(IconName::ChevronLeft)
                    .icon_only()
                    .tooltip("上一月")
                    .clicked()
                {
                    action = ToolbarAction::PrevMonth;
                }
                if ui
                    .button("下一月")
                    .ghost()
                    .small()
                    .icon(IconName::ChevronRight)
                    .icon_only()
                    .tooltip("下一月")
                    .clicked()
                {
                    action = ToolbarAction::NextMonth;
                }
            }
            let settings_btn = ui
                .button("设置")
                .icon(IconName::Settings)
                .icon_only()
                .tooltip("设置")
                .small();
            let settings_resp = if settings_open {
                settings_btn.primary()
            } else {
                settings_btn.ghost()
            };
            if settings_resp.clicked() {
                action = ToolbarAction::ToggleSettings;
            }
        });
    });

    action
}

pub fn render_month_picker(
    ui: &mut Ui<'_>,
    picker_year: &mut i32,
    current_year: i32,
    current_month: u32,
) -> Option<(i32, u32)> {
    let mut picked = None;

    ui.container(Style::column().w_fill().px(20).py(12).gap(14))
        .children(|ui| {
            ui.container(Style::row().w_fill().items_center().justify_between())
                .children(|ui| {
                    if ui
                        .button("上一年")
                        .ghost()
                        .small()
                        .icon(IconName::ChevronLeft)
                        .icon_only()
                        .tooltip("上一年")
                        .clicked()
                    {
                        *picker_year = (*picker_year - 1).max(1901);
                    }
                    ui.text(format!("{}年", *picker_year))
                        .text_size(16)
                        .font_semibold()
                        .text_color(theme::TEXT_PRIMARY);
                    if ui
                        .button("下一年")
                        .ghost()
                        .small()
                        .icon(IconName::ChevronRight)
                        .icon_only()
                        .tooltip("下一年")
                        .clicked()
                    {
                        *picker_year = (*picker_year + 1).min(2099);
                    }
                });

            ui.container(Style::grid_cols(4).w_fill().gap(8))
                .children(|ui| {
                    for m in 1..=12u32 {
                        let is_selected = *picker_year == current_year && m == current_month;
                        let label = format!("{m}月");
                        let btn = ui.button(&label).w_fill();
                        let resp = if is_selected {
                            btn.primary()
                        } else {
                            btn.ghost()
                        };
                        if resp.clicked() {
                            picked = Some((*picker_year, m));
                        }
                    }
                });
        });

    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme;
    use cpui::{App, Context, Offscreen};

    struct ToolbarHarness {
        is_current: bool,
    }

    impl App for ToolbarHarness {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            render_toolbar(ui, 2027, 1, self.is_current, false, false);
        }
    }

    #[test]
    fn toolbar_renders_current_and_other_month_states() {
        let mut target_curr = Offscreen::new(theme::CARD_WIDTH, 48.0, 1.0).unwrap();
        let mut ctx_curr = Context::new(theme::build_theme());
        let mut app_curr = ToolbarHarness { is_current: true };
        ctx_curr.frame(&mut target_curr, &mut app_curr);

        let mut target_other = Offscreen::new(theme::CARD_WIDTH, 48.0, 1.0).unwrap();
        let mut ctx_other = Context::new(theme::build_theme());
        let mut app_other = ToolbarHarness { is_current: false };
        ctx_other.frame(&mut target_other, &mut app_other);

        assert_ne!(
            target_curr.snapshot().pixels,
            target_other.snapshot().pixels
        );
    }
}
