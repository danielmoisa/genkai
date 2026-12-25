use gpui::{Rgba, rgb};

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
