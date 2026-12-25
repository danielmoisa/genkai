use gpui::{Rgba, rgb};

pub const WINDOW_BG: &str = "#23201d";
pub const SIDEBAR_BG: &str = "#1a1714";
pub const PANEL_BG: &str = "#2b2722";
pub const INPUT_BG: &str = "#1f1c18";
pub const BORDER: &str = "#3b3530";
pub const TEXT: &str = "#eee6db";
pub const MUTED: &str = "#9e968a";
pub const ACCENT: &str = "#d98a55";
pub const SELECTED_BG: &str = "#332d26";
pub const ERROR: &str = "#e07055";
pub const HOVER_BG: &str = "#2f2a24";
pub const ERROR_BG: &str = "#4a2a1e";
pub const WINDOW_RADIUS: f32 = 8.0;

pub fn color(hex: &str) -> Rgba {
    rgb(u32::from_str_radix(hex.trim_start_matches('#'), 16).expect("invalid hex color"))
}
