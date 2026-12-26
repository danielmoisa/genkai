use gpui::{App, Hsla, Rgba, rgb};
use gpui_kit::component::{Theme, ThemeMode};

pub const WINDOW_BG: &str = "#3a3532";
pub const SIDEBAR_BG: &str = "#2f2b28";
pub const PANEL_BG: &str = "#443e39";
pub const INPUT_BG: &str = "#34302c";
pub const BORDER: &str = "#5a514a";
pub const TEXT: &str = "#f2ebe2";
pub const MUTED: &str = "#b3a89c";
pub const ACCENT: &str = "#d98a55";
pub const ACCENT_HOVER: &str = "#e39a66";
pub const SELECTED_BG: &str = "#514840";
pub const ERROR: &str = "#e07055";
pub const HOVER_BG: &str = "#4c443e";
pub const ERROR_BG: &str = "#5c3428";
pub const WINDOW_RADIUS: f32 = 8.0;

pub fn color(hex: &str) -> Rgba {
    rgb(u32::from_str_radix(hex.trim_start_matches('#'), 16).expect("invalid hex color"))
}

fn hsla(hex: &str) -> Hsla {
    color(hex).into()
}

/// Apply the warm palette to gpui-kit's dark theme.
pub fn install(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        let background = hsla(WINDOW_BG);
        let sidebar = hsla(SIDEBAR_BG);
        let panel = hsla(PANEL_BG);
        let input = hsla(INPUT_BG);
        let border = hsla(BORDER);
        let foreground = hsla(TEXT);
        let muted_foreground = hsla(MUTED);
        let accent = hsla(ACCENT);
        let accent_hover = hsla(ACCENT_HOVER);
        let selected = hsla(SELECTED_BG);
        let hover = hsla(HOVER_BG);
        let error = hsla(ERROR);
        let error_bg = hsla(ERROR_BG);

        theme.background = background;
        theme.foreground = foreground;
        theme.border = border;
        theme.input = border;
        theme.ring = accent;
        theme.caret = accent;
        theme.selection = selected;
        theme.muted = panel;
        theme.muted_foreground = muted_foreground;
        theme.accent = hover;
        theme.accent_foreground = foreground;
        theme.popover = panel;
        theme.popover_foreground = foreground;

        theme.primary = accent;
        theme.primary_hover = accent_hover;
        theme.primary_active = accent_hover;
        theme.primary_foreground = sidebar;
        theme.secondary = selected;
        theme.secondary_hover = hover;
        theme.secondary_active = selected;
        theme.secondary_foreground = foreground;

        theme.danger = error;
        theme.danger_hover = error_bg;
        theme.danger_active = error_bg;
        theme.danger_foreground = foreground;

        theme.button = input;
        theme.button_hover = hover;
        theme.button_active = selected;
        theme.button_foreground = foreground;
        theme.button_primary = accent;
        theme.button_primary_hover = accent_hover;
        theme.button_primary_active = accent_hover;
        theme.button_primary_foreground = sidebar;
        theme.button_secondary = selected;
        theme.button_secondary_hover = hover;
        theme.button_secondary_active = selected;
        theme.button_secondary_foreground = foreground;
        theme.button_danger = error;
        theme.button_danger_hover = error;
        theme.button_danger_active = error_bg;
        theme.button_danger_foreground = sidebar;

        theme.sidebar = sidebar;
        theme.sidebar_foreground = foreground;
        theme.sidebar_border = border;
        theme.sidebar_accent = selected;
        theme.sidebar_accent_foreground = accent;
        theme.colors.list = sidebar;
        theme.list_hover = hover;
        theme.list_active = selected;
        theme.list_active_border = accent;
        theme.list_head = panel;
        theme.list_even = sidebar;
        theme.list_highlight_foreground = accent;

        theme.scrollbar = sidebar;
        theme.scrollbar_thumb = selected;
        theme.scrollbar_thumb_hover = border;
        theme.title_bar = sidebar;
        theme.title_bar_border = border;
        theme.window_border = border;
    });
}
