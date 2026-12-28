use crate::ui::theme;
use crate::weather::CityResult;
use cpui::{IconName, Key, Style, Ui};

pub struct SettingsViewState<'a> {
    pub covered_years: &'a [i32],
    pub last_sync_label: &'a str,
    pub sync_status: &'a str,
    pub syncing_holidays: bool,
    pub city_name: &'a str,
    pub city_query: &'a mut String,
    pub city_results: &'a [CityResult],
    pub searching_city: bool,
    pub weather_status: &'a str,
    pub system_status: &'a str,
    pub takeover_enabled: bool,
    pub autostart_enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsAction {
    None,
    Back,
    SyncHolidays,
    SearchCity,
    SelectCity(usize),
    RefreshWeather,
    ToggleTakeover(bool),
    ToggleAutostart(bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsOutput {
    pub action: SettingsAction,
    pub input_focused: bool,
}

pub fn render_settings(ui: &mut Ui<'_>, state: SettingsViewState<'_>) -> SettingsOutput {
    let mut action = SettingsAction::None;
    let mut input_focused = false;

    ui.scroll()
        .w_fill()
        .h_fill()
        .children(|ui| {
            ui.container(Style::column().w_fill().px(18).pt(4).pb(14).gap(10))
                .children(|ui| {
                    // Back bar
                    ui.container(Style::row().w_fill().items_center().justify_between())
                        .children(|ui| {
                            if ui
                                .button("返回日历")
                                .ghost()
                                .small()
                                .icon(IconName::ArrowLeft)
                                .clicked()
                            {
                                action = SettingsAction::Back;
                            }
                            ui.text("设置")
                                .text_size(14)
                                .font_semibold()
                                .text_color(theme::TEXT_PRIMARY);
                        });

                    // 1. China statutory holidays section
                    ui.container(
                        Style::column()
                            .w_fill()
                            .bg(theme::SURFACE_SOFT)
                            .rounded(12)
                            .p(11)
                            .gap(6),
                    )
                    .children(|ui| {
                        ui.container(Style::row().w_fill().items_center().justify_between())
                            .children(|ui| {
                                ui.text("中国法定节假日")
                                    .text_size(13)
                                    .font_semibold()
                                    .text_color(theme::TEXT_PRIMARY);
                                if ui
                                    .button("立即同步")
                                    .primary()
                                    .small()
                                    .loading(state.syncing_holidays)
                                    .clicked()
                                {
                                    action = SettingsAction::SyncHolidays;
                                }
                            });

                        let years_text = if state.covered_years.is_empty() {
                            "无".to_string()
                        } else {
                            state
                                .covered_years
                                .iter()
                                .map(|y| format!("{y}年"))
                                .collect::<Vec<_>>()
                                .join(" / ")
                        };
                        ui.text(format!(
                            "已覆盖：{years_text} · 上次同步：{}",
                            state.last_sync_label
                        ))
                        .text_size(11.5)
                        .text_color(theme::TEXT_MUTED);

                        if !state.sync_status.is_empty() {
                            ui.text(state.sync_status)
                                .text_size(11.5)
                                .text_color(theme::FESTIVAL_BLUE);
                        }
                    });

                    // 2. Weather city section
                    ui.container(
                        Style::column()
                            .w_fill()
                            .bg(theme::SURFACE_SOFT)
                            .rounded(12)
                            .p(11)
                            .gap(6),
                    )
                    .children(|ui| {
                        ui.container(Style::row().w_fill().items_center().justify_between())
                            .children(|ui| {
                                ui.text(format!("天气城市 · {}", state.city_name))
                                    .text_size(13)
                                    .font_semibold()
                                    .text_color(theme::TEXT_PRIMARY);
                                if ui
                                    .button("刷新")
                                    .ghost()
                                    .small()
                                    .icon(IconName::Refresh)
                                    .clicked()
                                {
                                    action = SettingsAction::RefreshWeather;
                                }
                            });

                        ui.container(Style::row().w_fill().items_center().gap(6))
                            .children(|ui| {
                                let input_resp = ui
                                    .text_input(state.city_query)
                                    .placeholder("输入城市名（如 上海）")
                                    .small()
                                    .w_fill()
                                    .response();
                                input_focused = input_resp.focused();
                                if ui.key_pressed_on(&input_resp, Key::Enter) {
                                    action = SettingsAction::SearchCity;
                                }
                                if ui
                                    .button("搜索")
                                    .outline()
                                    .small()
                                    .loading(state.searching_city)
                                    .clicked()
                                {
                                    action = SettingsAction::SearchCity;
                                }
                            });

                        if !state.city_results.is_empty() {
                            ui.container(Style::column().w_fill().gap(2))
                                .children(|ui| {
                                    for (idx, city) in state.city_results.iter().take(4).enumerate()
                                    {
                                        ui.key(("city_res", idx), |ui| {
                                            if ui
                                                .button(city.display_label())
                                                .ghost()
                                                .small()
                                                .w_fill()
                                                .clicked()
                                            {
                                                action = SettingsAction::SelectCity(idx);
                                            }
                                        });
                                    }
                                });
                        }

                        if !state.weather_status.is_empty() {
                            ui.text(state.weather_status)
                                .text_size(11.5)
                                .text_color(theme::TEXT_MUTED);
                        }
                    });

                    // 3. System integration section
                    ui.container(
                        Style::column()
                            .w_fill()
                            .bg(theme::SURFACE_SOFT)
                            .rounded(12)
                            .p(11)
                            .gap(8),
                    )
                    .children(|ui| {
                        let mut takeover = state.takeover_enabled;
                        if ui.switch(&mut takeover, "接管任务栏系统时钟点击").changed() {
                            action = SettingsAction::ToggleTakeover(takeover);
                        }
                        let mut autostart = state.autostart_enabled;
                        if ui.switch(&mut autostart, "开机自动启动").changed() {
                            action = SettingsAction::ToggleAutostart(autostart);
                        }
                        if !state.system_status.is_empty() {
                            ui.text(state.system_status)
                                .text_size(11.5)
                                .text_color(theme::WEEKEND_RED);
                        }
                        ui.text(
                            "按住 Shift 点击系统时钟可打开原生界面；如同时运行优效日历请先关闭其时钟接管。",
                        )
                        .text_size(11)
                        .text_color(theme::TEXT_MUTED);
                    });
                });
        });

    SettingsOutput {
        action,
        input_focused,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme;
    use cpui::{App, Context, Offscreen};

    struct SettingsHarness {
        query: String,
    }

    impl App for SettingsHarness {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let cities = [
                CityResult {
                    name: "上海".into(),
                    admin1: "上海市".into(),
                    country: "中国".into(),
                    latitude: 31.23,
                    longitude: 121.47,
                },
                CityResult {
                    name: "深圳".into(),
                    admin1: "广东省".into(),
                    country: "中国".into(),
                    latitude: 22.54,
                    longitude: 114.05,
                },
                CityResult {
                    name: "杭州".into(),
                    admin1: "浙江省".into(),
                    country: "中国".into(),
                    latitude: 30.27,
                    longitude: 120.15,
                },
            ];
            render_settings(
                ui,
                SettingsViewState {
                    covered_years: &[2026, 2027],
                    last_sync_label: "2026-12-28 16:30",
                    sync_status: "同步成功（2026年、2027年）",
                    syncing_holidays: false,
                    city_name: "北京",
                    city_query: &mut self.query,
                    city_results: &cities,
                    searching_city: false,
                    weather_status: "找到 3 个城市，点击选择",
                    system_status: "开机自启写入失败示例",
                    takeover_enabled: true,
                    autostart_enabled: false,
                },
            );
        }
    }

    #[test]
    fn settings_renders_offscreen_without_panic() {
        let mut target = Offscreen::new(theme::CARD_WIDTH, theme::CARD_HEIGHT, 1.0).unwrap();
        let mut ctx = Context::new(theme::build_theme());
        let mut app = SettingsHarness {
            query: "上海".into(),
        };
        ctx.frame(&mut target, &mut app);
        assert!(target.snapshot().pixels.iter().any(|&px| px != 0));
    }
}
