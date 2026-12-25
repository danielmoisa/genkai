use gpui::{App, IntoElement, MouseButton, RenderOnce, Window, div, prelude::*, px};

use crate::theme::{self, WINDOW_RADIUS, color};

#[derive(IntoElement)]
pub struct Titlebar {
    working_dir: String,
}

impl Titlebar {
    pub fn new(working_dir: String) -> Self {
        Self { working_dir }
    }

    fn control(
        id: &'static str,
        glyph: &'static str,
        hover_bg: &'static str,
        danger: bool,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .w(px(42.))
            .h_full()
            .cursor_pointer()
            .text_color(color(if danger { theme::TEXT } else { theme::MUTED }))
            .hover(move |style| style.bg(color(hover_bg)).text_color(color(theme::TEXT)))
            .child(glyph)
    }
}

impl RenderOnce for Titlebar {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .h(px(38.))
            .flex_none()
            .bg(color(theme::SIDEBAR_BG))
            .border_b_1()
            .border_color(color(theme::BORDER))
            .rounded_tl(px(WINDOW_RADIUS))
            .rounded_tr(px(WINDOW_RADIUS))
            .child(
                div()
                    .id("titlebar-drag")
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_4()
                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                        window.start_window_move();
                    })
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(color(theme::ACCENT))
                            .child("GENKAI"),
                    )
                    .child(div().text_xs().text_color(color(theme::MUTED)).child("·"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(theme::MUTED))
                            .text_ellipsis()
                            .child(self.working_dir),
                    ),
            )
            .child(
                Self::control("window-minimize", "–", theme::HOVER_BG, false)
                    .on_click(|_, window, _| window.minimize_window()),
            )
            .child(
                Self::control("window-maximize", "□", theme::HOVER_BG, false)
                    .on_click(|_, window, _| window.zoom_window()),
            )
            .child(
                Self::control("window-close", "✕", theme::ERROR_BG, true).on_click(
                    |_, window, cx| {
                        window.remove_window();
                        cx.quit();
                    },
                ),
            )
    }
}
