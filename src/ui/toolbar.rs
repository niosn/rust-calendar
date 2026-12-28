use crate::ui::theme;
use cpui::{IconName, Style, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarAction {
    None,
    ToggleMonthPicker,
    GoToday,
    PrevMonth,
    NextMonth,
    OpenSettings,
}

pub fn render_toolbar(
    ui: &mut Ui<'_>,
    view_year: i32,
    view_month: u32,
    is_current_month: bool,
    picker_open: bool,
    scale: f32,
) -> ToolbarAction {
    let mut action = ToolbarAction::None;

    ui.container(
        Style::row()
            .w_fill()
            .items_center()
            .justify_between()
            .px(18.0 * scale)
            .pt(10.0 * scale)
            .pb(6.0 * scale),
    )
    .children(|ui| {
        let ym_label = format!("{view_year}年{view_month}月");
        let chevron = if picker_open {
            IconName::ChevronUp
        } else {
            IconName::ChevronDown
        };
        let ym_btn = ui.button(&ym_label).ghost().icon_end(chevron);
        let ym_resp = if scale < 1.25 { ym_btn.small() } else { ym_btn };
        if ym_resp.clicked() {
            action = ToolbarAction::ToggleMonthPicker;
        }

        ui.container(Style::row().items_center().gap(2.0 * scale))
            .children(|ui| {
                if !is_current_month {
                    let today_btn = ui.button("今天").ghost();
                    let today_resp = if scale < 1.25 {
                        today_btn.small()
                    } else {
                        today_btn
                    };
                    if today_resp.clicked() {
                        action = ToolbarAction::GoToday;
                    }
                }
                let prev_btn = ui
                    .button("上一月")
                    .ghost()
                    .icon(IconName::ChevronLeft)
                    .icon_only()
                    .tooltip("上一月");
                if (if scale < 1.25 { prev_btn.small() } else { prev_btn }).clicked() {
                    action = ToolbarAction::PrevMonth;
                }

                let next_btn = ui
                    .button("下一月")
                    .ghost()
                    .icon(IconName::ChevronRight)
                    .icon_only()
                    .tooltip("下一月");
                if (if scale < 1.25 { next_btn.small() } else { next_btn }).clicked() {
                    action = ToolbarAction::NextMonth;
                }

                let set_btn = ui
                    .button("设置")
                    .ghost()
                    .icon(IconName::Settings)
                    .icon_only()
                    .tooltip("软件设置");
                if (if scale < 1.25 { set_btn.small() } else { set_btn }).clicked() {
                    action = ToolbarAction::OpenSettings;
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
    scale: f32,
) -> Option<(i32, u32)> {
    let mut picked = None;

    ui.container(
        Style::column()
            .w_fill()
            .px(20.0 * scale)
            .py(12.0 * scale)
            .gap(14.0 * scale),
    )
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
                    .text_size(16.0 * scale)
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

        ui.container(Style::grid_cols(4).w_fill().gap(8.0 * scale))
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
            render_toolbar(ui, 2027, 1, self.is_current, false, 1.0);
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
