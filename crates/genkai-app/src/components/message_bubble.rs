use std::rc::Rc;

use cli::messages::render_message;
use gpui::{App, ElementId, IntoElement, RenderOnce, ScrollHandle, Window, div, prelude::*};
use gpui_kit::component::text::TextView;
use memory::chat::ChatMessage;

use crate::{
    input::visible_messages,
    theme::{self, color},
};

#[derive(IntoElement)]
pub struct MessageList {
    ix: usize,
    messages: Rc<Vec<ChatMessage>>,
    scroll: ScrollHandle,
}

impl MessageList {
    pub fn new(ix: usize, messages: Rc<Vec<ChatMessage>>, scroll: ScrollHandle) -> Self {
        Self {
            ix,
            messages,
            scroll,
        }
    }
}

impl RenderOnce for MessageList {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div()
            .id(("messages", self.ix))
            .flex_1()
            .min_h(gpui::px(0.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .gap_4()
            .p_4()
            .when(self.messages.is_empty(), |this| {
                this.child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .text_color(color(theme::TEXT))
                                .child("Start a conversation with the agent"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(color(theme::MUTED))
                                .child("Prompts appear here as a running transcript."),
                        ),
                )
            })
            .children(
                visible_messages(&self.messages)
                    .enumerate()
                    .map(|(ix, message)| render_bubble(self.ix, ix, message)),
            )
    }
}

fn message_text(column: usize, ix: usize, message: &ChatMessage) -> TextView {
    let id = ElementId::from(("message", column));
    TextView::markdown((id, ix.to_string()), render_message(message)).selectable(true)
}

fn render_bubble(column: usize, ix: usize, message: &ChatMessage) -> impl IntoElement {
    match message {
        ChatMessage::User { .. } => div().flex().justify_end().child(
            div()
                .max_w(gpui::relative(0.86))
                .px_4()
                .py_3()
                .rounded_md()
                .bg(color(theme::SELECTED_BG))
                .text_color(color(theme::TEXT))
                .child(message_text(column, ix, message)),
        ),
        ChatMessage::Tool { .. } => div()
            .flex()
            .flex_col()
            .gap_1()
            .px_4()
            .py_3()
            .rounded_md()
            .bg(color(theme::PANEL_BG))
            .border_1()
            .border_color(color(theme::BORDER))
            .child(
                div()
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(color(theme::ACCENT))
                    .child("tool"),
            )
            .child(message_text(column, ix, message)),
        _ => div().px_1().child(message_text(column, ix, message)),
    }
}
