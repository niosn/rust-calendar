use cpui::{BoxShadow, Color, Theme};

pub const CARD_WIDTH: f32 = 376.0;
pub const CARD_HEIGHT: f32 = 468.0;
pub const WINDOW_MARGIN: f32 = 16.0;

pub const SETTINGS_WIDTH: f32 = 640.0;
pub const SETTINGS_HEIGHT: f32 = 480.0;

pub const WEATHER_POPUP_WIDTH: f32 = 324.0;
pub const WEATHER_POPUP_HEIGHT: f32 = 378.0;

pub const DAY_DETAIL_WIDTH: f32 = 344.0;
pub const DAY_DETAIL_HEIGHT: f32 = 468.0;

pub const REMINDER_POPUP_WIDTH: f32 = 356.0;
pub const REMINDER_POPUP_HEIGHT: f32 = 304.0;

pub const BG_CARD: Color = Color::hex(0xFFFFFF);
pub const BORDER_CARD: Color = Color::hex(0xDCE2EC);
pub const DIVIDER: Color = Color::hex(0xEFF2F6);

pub const SETTINGS_BG: Color = Color::hex(0xF2F4F8);
pub const SETTINGS_SIDEBAR_ACTIVE: Color = Color::hex(0xE3E7EE);
pub const SETTINGS_SECTION_BG: Color = Color::hex(0xFAFBFD);
pub const SETTINGS_SECTION_BORDER: Color = Color::hex(0xEAEEF4);

pub const TEXT_PRIMARY: Color = Color::hex(0x1E2633);
pub const TEXT_SECONDARY: Color = Color::hex(0x4E5969);
pub const TEXT_MUTED: Color = Color::hex(0x7B8594);
pub const ICON_SUBTLE: Color = Color::hex(0xA6B0BF);

pub const WEEKEND_RED: Color = Color::hex(0xE5484D);
pub const ACCENT_BLUE: Color = Color::hex(0x3385FF);
pub const ACCENT_BLUE_HOVER: Color = Color::hex(0x2574EE);
pub const FESTIVAL_BLUE: Color = Color::hex(0x1D7DFA);
pub const SHUJIU_TEAL: Color = Color::hex(0x0D7A7A);

pub const BADGE_REST_BG: Color = Color::hex(0xE6F1FF);
pub const BADGE_REST_FG: Color = Color::hex(0x2B7FFF);
pub const BADGE_WORK_BG: Color = Color::hex(0xFFECEB);
pub const BADGE_WORK_FG: Color = Color::hex(0xE5484D);

pub const ALMANAC_YI_BG: Color = Color::hex(0xE5484D);
pub const ALMANAC_JI_BG: Color = Color::hex(0x374151);

pub const CELL_HOVER_BG: Color = Color::hex(0xF3F6FA);
pub const TODAY_RING: Color = Color::hex(0x88B8FF);
pub const SURFACE_SOFT: Color = Color::hex(0xF5F7FA);

pub fn build_theme() -> Theme {
    Theme {
        background: Color::hex(0x000000).alpha(0.0),
        surface: BG_CARD,
        foreground: TEXT_PRIMARY,
        muted: SURFACE_SOFT,
        muted_foreground: TEXT_MUTED,
        border: BORDER_CARD,
        accent: ACCENT_BLUE,
        accent_hover: ACCENT_BLUE_HOVER,
        accent_foreground: BG_CARD,
        switch_thumb_off: BG_CARD,
        radius: 10.0,
        ..Theme::light().with_accent(ACCENT_BLUE)
    }
}

pub fn build_settings_theme() -> Theme {
    Theme {
        background: SETTINGS_BG,
        ..build_theme()
    }
}

pub fn pointer(ui: &mut cpui::Ui<'_>, resp: cpui::Response) -> cpui::Response {
    if resp.hovered() {
        ui.set_cursor(cpui::CursorIcon::Pointer);
    }
    resp
}

/// Soft ambient elevation halo for floating popup cards (fits cleanly inside `WINDOW_MARGIN = 16.0`).
pub fn popup_ambient_shadow() -> BoxShadow {
    BoxShadow::new(14.0, Color::hex(0x0B1220).alpha(0.32))
        .offset(0.0, 3.0)
        .spread(-1.0)
}

/// Tight near-edge contact shadow layered over the ambient shadow for crisp separation on light desktops.
pub fn popup_key_shadow() -> BoxShadow {
    BoxShadow::new(6.0, Color::hex(0x0B1220).alpha(0.26)).offset(0.0, 1.5)
}
