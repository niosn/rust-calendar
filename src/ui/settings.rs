use crate::config::{MAX_CALENDAR_SCALE, MIN_CALENDAR_SCALE};
use crate::ui::theme;
use crate::weather::CityResult;
use cpui::{Align, Bitmap, IconName, Key, Style, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Holiday,
    Weather,
    About,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 4] = [
        SettingsTab::General,
        SettingsTab::Holiday,
        SettingsTab::Weather,
        SettingsTab::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SettingsTab::General => "软件设置",
            SettingsTab::Holiday => "节日同步",
            SettingsTab::Weather => "天气设置",
            SettingsTab::About => "关于软件",
        }
    }
}

pub struct SettingsViewState<'a> {
    pub active_tab: SettingsTab,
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
    pub data_dir_label: &'a str,
    pub autostart_enabled: bool,
    pub show_tray_icon: bool,
    pub auto_hide_on_blur: bool,
    pub takeover_enabled: bool,
    pub calendar_scale: f32,
    pub app_icon: Option<&'a Bitmap>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SettingsAction {
    None,
    SelectTab(SettingsTab),
    SyncHolidays,
    SearchCity,
    SelectCity(usize),
    RefreshWeather,
    ToggleAutostart(bool),
    ToggleTrayIcon(bool),
    ToggleAutoHide(bool),
    ToggleTakeover(bool),
    SetCalendarScale(f32),
    QuitApp,
}

fn render_switch_row(
    ui: &mut Ui<'_>,
    label: &str,
    value: bool,
    disabled: bool,
) -> Option<bool> {
    let mut changed_to = None;
    ui.container(Style::row().w_fill().items_center().justify_between().py(2))
        .children(|ui| {
            ui.text(label)
                .text_size(14)
                .text_color(if disabled {
                    theme::TEXT_MUTED
                } else {
                    theme::TEXT_PRIMARY
                });
            let mut v = value;
            let resp = ui.switch(&mut v, "").disabled(disabled).response();
            if !disabled {
                theme::pointer(ui, resp);
            }
            if resp.changed() {
                changed_to = Some(v);
            }
        });
    changed_to
}

fn render_section(ui: &mut Ui<'_>, title: &str, body: impl FnOnce(&mut Ui<'_>)) {
    ui.container(
        Style::column()
            .w_fill()
            .bg(theme::SETTINGS_SECTION_BG)
            .border(1, theme::SETTINGS_SECTION_BORDER)
            .rounded(10)
            .px(16)
            .py(12)
            .gap(10),
    )
    .children(|ui| {
        ui.text(title)
            .text_size(12)
            .text_color(theme::TEXT_MUTED);
        body(ui);
    });
}

pub fn render_settings_window(ui: &mut Ui<'_>, state: SettingsViewState<'_>) -> SettingsAction {
    let mut action = SettingsAction::None;

    ui.container(
        Style::row()
            .fill()
            .bg(theme::SETTINGS_BG)
            .p(12)
            .gap(12),
    )
    .children(|ui| {
        // Left navigation sidebar
        ui.container(Style::column().w(124).h_fill().justify_between().py(2))
            .children(|ui| {
                ui.container(Style::column().w_fill().gap(4))
                    .children(|ui| {
                        for tab in SettingsTab::ALL {
                            let is_active = tab == state.active_tab;
                            let mut item_style = Style::row()
                                .w_fill()
                                .h(38)
                                .rounded(8)
                                .items_center()
                                .justify_center();
                            if is_active {
                                item_style = item_style.bg(theme::SETTINGS_SIDEBAR_ACTIVE);
                            }
                            let (_, resp) =
                                ui.container(item_style).children_with_response(|ui| {
                                    let mut txt = ui
                                        .text(tab.label())
                                        .text_size(14)
                                        .text_color(theme::TEXT_PRIMARY)
                                        .text_align(Align::Center);
                                    if is_active {
                                        txt = txt.font_medium();
                                    }
                                    let _ = txt;
                                });
                            if theme::pointer(ui, resp).clicked() {
                                action = SettingsAction::SelectTab(tab);
                            }
                        }
                    });

                let quit_resp = ui.button("退出软件").ghost().small().w_fill().response();
                if theme::pointer(ui, quit_resp).clicked() {
                    action = SettingsAction::QuitApp;
                }
            });

        // Right white rounded content panel
        ui.container(
            Style::column()
                .w_fill()
                .h_fill()
                .bg(theme::BG_CARD)
                .rounded(12)
                .border(1, theme::SETTINGS_SECTION_BORDER)
                .overflow_hidden(),
        )
        .children(|ui| {
            ui.scroll().w_fill().h_fill().children(|ui| {
                ui.container(Style::column().w_fill().p(16).gap(12))
                    .children(|ui| match state.active_tab {
                        SettingsTab::General => {
                            let tray_locked = !state.takeover_enabled;
                            let effective_tray = state.show_tray_icon || tray_locked;

                            render_section(ui, "启动与常驻", |ui| {
                                if let Some(v) = render_switch_row(
                                    ui,
                                    "随系统自动运行",
                                    state.autostart_enabled,
                                    false,
                                ) {
                                    action = SettingsAction::ToggleAutostart(v);
                                }
                                if let Some(v) = render_switch_row(
                                    ui,
                                    "在系统托盘显示图标",
                                    effective_tray,
                                    tray_locked,
                                ) {
                                    action = SettingsAction::ToggleTrayIcon(v);
                                }
                                if tray_locked {
                                    ui.text("已关闭任务栏时钟接管，托盘图标将保持开启以保留软件入口。")
                                        .text_size(11.5)
                                        .text_color(theme::FESTIVAL_BLUE);
                                }
                            });

                            render_section(ui, "窗口行为与日历大小", |ui| {
                                if let Some(v) = render_switch_row(
                                    ui,
                                    "失去焦点自动关闭日历窗口",
                                    state.auto_hide_on_blur,
                                    false,
                                ) {
                                    action = SettingsAction::ToggleAutoHide(v);
                                }

                                // Continuous stepless calendar size slider (current size = minimum 100%)
                                ui.container(Style::column().w_fill().gap(6).pt(2))
                                    .children(|ui| {
                                        let pct = (state.calendar_scale * 100.0).round() as u32;
                                        let cur_w =
                                            (theme::CARD_WIDTH * state.calendar_scale).round() as u32;
                                        let cur_h =
                                            (theme::CARD_HEIGHT * state.calendar_scale).round() as u32;

                                        ui.container(
                                            Style::row()
                                                .w_fill()
                                                .items_center()
                                                .justify_between(),
                                        )
                                        .children(|ui| {
                                            ui.text("日历窗口大小")
                                                .text_size(14)
                                                .text_color(theme::TEXT_PRIMARY);
                                            ui.container(Style::row().items_center().gap(8))
                                                .children(|ui| {
                                                    ui.text(format!("{pct}% ({cur_w}×{cur_h})"))
                                                        .text_size(12.5)
                                                        .tabular_nums(true)
                                                        .text_color(theme::TEXT_SECONDARY);
                                                    if state.calendar_scale
                                                        > MIN_CALENDAR_SCALE + 0.005
                                                    {
                                                        let reset_resp = ui
                                                            .button("恢复默认")
                                                            .ghost()
                                                            .small()
                                                            .response();
                                                        if theme::pointer(ui, reset_resp).clicked()
                                                        {
                                                            action =
                                                                SettingsAction::SetCalendarScale(
                                                                    MIN_CALENDAR_SCALE,
                                                                );
                                                        }
                                                    }
                                                });
                                        });

                                        let mut scale = state.calendar_scale;
                                        let slider_resp = ui
                                            .slider(
                                                &mut scale,
                                                MIN_CALENDAR_SCALE..=MAX_CALENDAR_SCALE,
                                            )
                                            .response();
                                        if theme::pointer(ui, slider_resp).changed() {
                                            action = SettingsAction::SetCalendarScale(scale);
                                        }

                                        ui.container(
                                            Style::row()
                                                .w_fill()
                                                .items_center()
                                                .justify_between(),
                                        )
                                        .children(|ui| {
                                            ui.text("最小（默认 100%）")
                                                .text_size(11)
                                                .text_color(theme::TEXT_MUTED);
                                            ui.text("最大（180%）")
                                                .text_size(11)
                                                .text_color(theme::TEXT_MUTED);
                                        });
                                    });
                            });

                            render_section(ui, "任务栏时钟接管", |ui| {
                                if let Some(v) = render_switch_row(
                                    ui,
                                    "接管任务栏系统时钟点击",
                                    state.takeover_enabled,
                                    false,
                                ) {
                                    action = SettingsAction::ToggleTakeover(v);
                                }
                                ui.text(
                                    "按住 Shift 点击系统时钟可打开原生界面；如同时运行优效日历请先关闭其时钟接管。",
                                )
                                .text_size(11.5)
                                .text_color(theme::TEXT_MUTED);
                            });

                            if !state.system_status.is_empty() {
                                ui.text(state.system_status)
                                    .text_size(12)
                                    .text_color(theme::WEEKEND_RED);
                            }
                        }
                        SettingsTab::Holiday => {
                            render_section(ui, "中国法定节假日与调休", |ui| {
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

                                ui.container(
                                    Style::row().w_fill().items_center().justify_between(),
                                )
                                .children(|ui| {
                                    ui.text("已覆盖年份")
                                        .text_size(14)
                                        .text_color(theme::TEXT_PRIMARY);
                                    ui.text(&years_text)
                                        .text_size(13)
                                        .text_color(theme::TEXT_SECONDARY);
                                });

                                ui.container(
                                    Style::row().w_fill().items_center().justify_between(),
                                )
                                .children(|ui| {
                                    ui.text("上次同步时间")
                                        .text_size(14)
                                        .text_color(theme::TEXT_PRIMARY);
                                    ui.text(state.last_sync_label)
                                        .text_size(13)
                                        .text_color(theme::TEXT_SECONDARY);
                                });

                                ui.container(
                                    Style::row().w_fill().items_center().justify_between(),
                                )
                                .children(|ui| {
                                    ui.text("数据源")
                                        .text_size(14)
                                        .text_color(theme::TEXT_PRIMARY);
                                    ui.text("国务院放假安排 (holiday-cn)")
                                        .text_size(13)
                                        .text_color(theme::TEXT_MUTED);
                                });

                                ui.container(
                                    Style::row().w_fill().items_center().justify_between().pt(4),
                                )
                                .children(|ui| {
                                    ui.text("启动时若超过 24 小时将自动在后台静默同步")
                                        .text_size(12)
                                        .text_color(theme::TEXT_MUTED);
                                    let sync_resp = ui
                                        .button("立即同步")
                                        .primary()
                                        .small()
                                        .loading(state.syncing_holidays)
                                        .response();
                                    if theme::pointer(ui, sync_resp).clicked() {
                                        action = SettingsAction::SyncHolidays;
                                    }
                                });

                                if !state.sync_status.is_empty() {
                                    ui.text(state.sync_status)
                                        .text_size(12)
                                        .text_color(theme::FESTIVAL_BLUE);
                                }
                            });
                        }
                        SettingsTab::Weather => {
                            render_section(ui, "实时天气与城市切换", |ui| {
                                ui.container(
                                    Style::row().w_fill().items_center().justify_between(),
                                )
                                .children(|ui| {
                                    ui.text(format!("当前城市：{}", state.city_name))
                                        .text_size(14)
                                        .font_medium()
                                        .text_color(theme::TEXT_PRIMARY);
                                    let ref_resp = ui
                                        .button("刷新天气")
                                        .outline()
                                        .small()
                                        .icon(IconName::Refresh)
                                        .response();
                                    if theme::pointer(ui, ref_resp).clicked() {
                                        action = SettingsAction::RefreshWeather;
                                    }
                                });

                                ui.container(Style::row().w_fill().items_center().gap(8))
                                    .children(|ui| {
                                        let input_resp = ui
                                            .text_input(state.city_query)
                                            .placeholder("输入中文或英文城市名（如 上海、深圳）")
                                            .small()
                                            .w_fill()
                                            .response();
                                        if ui.key_pressed_on(&input_resp, Key::Enter) {
                                            action = SettingsAction::SearchCity;
                                        }
                                        let search_resp = ui
                                            .button("搜索")
                                            .primary()
                                            .small()
                                            .loading(state.searching_city)
                                            .response();
                                        if theme::pointer(ui, search_resp).clicked() {
                                            action = SettingsAction::SearchCity;
                                        }
                                    });

                                if !state.city_results.is_empty() {
                                    ui.container(Style::column().w_fill().gap(4).pt(2))
                                        .children(|ui| {
                                            for (idx, city) in
                                                state.city_results.iter().take(6).enumerate()
                                            {
                                                ui.key(("city_res", idx), |ui| {
                                                    let city_resp = ui
                                                        .button(city.display_label())
                                                        .ghost()
                                                        .small()
                                                        .w_fill()
                                                        .response();
                                                    if theme::pointer(ui, city_resp).clicked() {
                                                        action = SettingsAction::SelectCity(idx);
                                                    }
                                                });
                                            }
                                        });
                                }

                                if !state.weather_status.is_empty() {
                                    ui.text(state.weather_status)
                                        .text_size(12)
                                        .text_color(theme::TEXT_MUTED);
                                }
                            });
                        }
                        SettingsTab::About => {
                            render_section(ui, "软件信息", |ui| {
                                ui.container(Style::row().w_fill().items_center().gap(14))
                                    .children(|ui| {
                                        if let Some(bmp) = state.app_icon {
                                            ui.image(bmp).size(48, 48).alt("Rust 日历图标");
                                        }
                                        ui.container(Style::column().gap(4)).children(|ui| {
                                            ui.text("Rust 日历")
                                                .text_size(16)
                                                .font_semibold()
                                                .text_color(theme::TEXT_PRIMARY);
                                            ui.text(
                                                "版本 v0.2.0 · Rust + CPUI 纯 CPU 渲染轻量桌面日历",
                                            )
                                            .text_size(12)
                                            .text_color(theme::TEXT_MUTED);
                                        });
                                    });
                                ui.text(format!("数据目录：{}", state.data_dir_label))
                                    .text_size(12)
                                    .text_color(theme::TEXT_SECONDARY);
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
    use crate::ui::theme;
    use cpui::{App, Context, Offscreen};

    struct SettingsWindowHarness {
        tab: SettingsTab,
        query: String,
        takeover: bool,
    }

    impl App for SettingsWindowHarness {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let cities = [CityResult {
                name: "上海".into(),
                admin1: "上海市".into(),
                country: "中国".into(),
                latitude: 31.23,
                longitude: 121.47,
            }];
            render_settings_window(
                ui,
                SettingsViewState {
                    active_tab: self.tab,
                    covered_years: &[2026, 2027],
                    last_sync_label: "2026-12-28 17:41",
                    sync_status: "同步成功（2026年、2027年）",
                    syncing_holidays: false,
                    city_name: "北京",
                    city_query: &mut self.query,
                    city_results: &cities,
                    searching_city: false,
                    weather_status: "",
                    system_status: "",
                    data_dir_label: "C:\\Users\\Demo\\AppData\\Roaming\\rust-calendar",
                    autostart_enabled: true,
                    show_tray_icon: true,
                    auto_hide_on_blur: true,
                    takeover_enabled: self.takeover,
                    calendar_scale: 1.25,
                    app_icon: None,
                },
            );
        }
    }

    #[test]
    fn settings_window_renders_all_tabs_and_locked_tray_offscreen() {
        for (tab, takeover) in [
            (SettingsTab::General, true),
            (SettingsTab::General, false),
            (SettingsTab::Holiday, true),
            (SettingsTab::Weather, true),
            (SettingsTab::About, true),
        ] {
            let mut target =
                Offscreen::new(theme::SETTINGS_WIDTH, theme::SETTINGS_HEIGHT, 1.0).unwrap();
            let mut ctx = Context::new(theme::build_settings_theme());
            let mut app = SettingsWindowHarness {
                tab,
                query: "上海".into(),
                takeover,
            };
            ctx.frame(&mut target, &mut app);
            assert!(target.snapshot().pixels.iter().any(|&px| px != 0));
        }
    }
}
