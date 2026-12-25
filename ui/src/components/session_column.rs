use std::rc::Rc;

use cli::config::ModelChoice;
use gpui::{
    App, ClickEvent, CursorStyle, FocusHandle, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, RenderOnce, ScrollHandle, Window, div, prelude::*, px,
};
use memory::chat::ChatMessage;

use crate::{
    components::MessageList,
    theme::{self, color},
};

type ClickListener = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MouseDownListener = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;
type KeyDownListener = Rc<dyn Fn(&KeyDownEvent, &mut Window, &mut App)>;
type SelectModelListener = Rc<dyn Fn(String, String, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct SessionColumn {
    ix: usize,
    title: String,
    short_id: String,
    state: &'static str,
    marker_color: &'static str,
    is_selected: bool,
    is_running: bool,
    error: Option<String>,
    messages: Rc<Vec<ChatMessage>>,
    prompt: String,
    focus: FocusHandle,
    focused: bool,
    scroll: ScrollHandle,
    model_choices: Rc<Vec<ModelChoice>>,
    current_model: Option<ModelChoice>,
    menu_open: bool,
    on_activate: Option<MouseDownListener>,
    on_select_title: Option<ClickListener>,
    on_move_left: Option<ClickListener>,
    on_move_right: Option<ClickListener>,
    on_close: Option<ClickListener>,
    on_prompt_mouse_down: Option<MouseDownListener>,
    on_prompt_key: Option<KeyDownListener>,
    on_send: Option<ClickListener>,
    on_toggle_model_menu: Option<ClickListener>,
    on_select_model: Option<SelectModelListener>,
}

impl SessionColumn {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        ix: usize,
        title: String,
        short_id: String,
        state: &'static str,
        marker_color: &'static str,
        is_selected: bool,
        is_running: bool,
        error: Option<String>,
        messages: Rc<Vec<ChatMessage>>,
        prompt: String,
        focus: FocusHandle,
        focused: bool,
        scroll: ScrollHandle,
        model_choices: Rc<Vec<ModelChoice>>,
        current_model: Option<ModelChoice>,
        menu_open: bool,
    ) -> Self {
        Self {
            ix,
            title,
            short_id,
            state,
            marker_color,
            is_selected,
            is_running,
            error,
            messages,
            prompt,
            focus,
            focused,
            scroll,
            model_choices,
            current_model,
            menu_open,
            on_activate: None,
            on_select_title: None,
            on_move_left: None,
            on_move_right: None,
            on_close: None,
            on_prompt_mouse_down: None,
            on_prompt_key: None,
            on_send: None,
            on_toggle_model_menu: None,
            on_select_model: None,
        }
    }

    pub fn on_activate(
        mut self,
        listener: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_activate = Some(Rc::new(listener));
        self
    }

    pub fn on_select_title(
        mut self,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_select_title = Some(Rc::new(listener));
        self
    }

    pub fn on_move_left(
        mut self,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_move_left = Some(Rc::new(listener));
        self
    }

    pub fn on_move_right(
        mut self,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_move_right = Some(Rc::new(listener));
        self
    }

    pub fn on_close(
        mut self,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_close = Some(Rc::new(listener));
        self
    }

    pub fn on_prompt_mouse_down(
        mut self,
        listener: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_prompt_mouse_down = Some(Rc::new(listener));
        self
    }

    pub fn on_prompt_key(
        mut self,
        listener: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_prompt_key = Some(Rc::new(listener));
        self
    }

    pub fn on_send(
        mut self,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_send = Some(Rc::new(listener));
        self
    }

    pub fn on_toggle_model_menu(
        mut self,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_toggle_model_menu = Some(Rc::new(listener));
        self
    }

    pub fn on_select_model(
        mut self,
        listener: impl Fn(String, String, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_select_model = Some(Rc::new(listener));
        self
    }

    fn render_composer(&self) -> impl IntoElement {
        let model_label = self
            .current_model
            .as_ref()
            .map(ModelChoice::label)
            .unwrap_or_else(|| "No model configured".to_string());
        let has_model = self.current_model.is_some();
        let menu_open = self.menu_open;
        let busy = self.is_running;
        let error = self.error.clone();
        let focused = self.focused;
        let prompt = self.prompt.clone();
        let focus = self.focus.clone();
        let ix = self.ix;
        let current_model = self.current_model.clone();
        let model_choices = self.model_choices.clone();

        div()
            .flex()
            .flex_col()
            .gap_2()
            .px_3()
            .pt_3()
            .pb_2()
            .border_t_1()
            .border_color(color(theme::BORDER))
            .bg(color(theme::PANEL_BG))
            .when(menu_open, |this| {
                let select_listener = self.on_select_model.clone();
                this.child(
                    div()
                        .id(("model-menu", ix))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .max_h(px(220.))
                        .overflow_y_scroll()
                        .p_2()
                        .rounded_md()
                        .bg(color(theme::INPUT_BG))
                        .border_1()
                        .border_color(color(theme::BORDER))
                        .when(model_choices.is_empty(), |this| {
                            this.child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .text_xs()
                                    .text_color(color(theme::MUTED))
                                    .child("No models configured"),
                            )
                        })
                        .children(model_choices.iter().enumerate().map(|(mi, choice)| {
                            let provider_id = choice.provider_id.clone();
                            let model = choice.model.clone();
                            let is_current = current_model.as_ref().is_some_and(|current| {
                                current.provider_id == choice.provider_id
                                    && current.model == choice.model
                            });
                            let listener = select_listener.clone();
                            div()
                                .id(("model-option", mi))
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .cursor_pointer()
                                .when(is_current, |style| style.bg(color(theme::SELECTED_BG)))
                                .hover(|style| style.bg(color(theme::HOVER_BG)))
                                .when_some(listener, |this, listener| {
                                    this.on_click(move |_, window, cx| {
                                        listener(provider_id.clone(), model.clone(), window, cx)
                                    })
                                })
                                .child(
                                    div()
                                        .flex_none()
                                        .text_xs()
                                        .text_color(color(if is_current {
                                            theme::ACCENT
                                        } else {
                                            theme::MUTED
                                        }))
                                        .child(if is_current { "●" } else { "○" }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(color(theme::TEXT))
                                                .text_ellipsis()
                                                .child(choice.label()),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(color(theme::MUTED))
                                                .text_ellipsis()
                                                .child(choice.sublabel()),
                                        ),
                                )
                        })),
                )
            })
            .child(
                div()
                    .id(("model-selector", ix))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(color(theme::INPUT_BG))
                    .border_1()
                    .border_color(color(theme::BORDER))
                    .cursor_pointer()
                    .hover(|style| style.bg(color(theme::HOVER_BG)))
                    .when_some(self.on_toggle_model_menu.clone(), |this, listener| {
                        this.on_click(move |event, window, cx| listener(event, window, cx))
                    })
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(color(theme::MUTED))
                            .child("model"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_xs()
                            .text_ellipsis()
                            .text_color(color(if has_model { theme::TEXT } else { theme::ERROR }))
                            .child(model_label),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(color(theme::MUTED))
                            .child(if menu_open { "▴" } else { "▾" }),
                    ),
            )
            .when_some(error, |this, error| {
                this.child(
                    div()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(color(theme::ERROR_BG))
                        .text_color(color(theme::ERROR))
                        .text_xs()
                        .child(error),
                )
            })
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(color(theme::INPUT_BG))
                    .border_1()
                    .border_color(color(if focused {
                        theme::ACCENT
                    } else {
                        theme::BORDER
                    }))
                    .child(
                        div()
                            .id(("prompt-input", ix))
                            .flex_1()
                            .min_w(px(0.))
                            .min_h(px(24.))
                            .max_h(px(160.))
                            .overflow_y_scroll()
                            .cursor(CursorStyle::IBeam)
                            .track_focus(&focus)
                            .when_some(self.on_prompt_mouse_down.clone(), |this, listener| {
                                this.on_mouse_down(MouseButton::Left, move |event, window, cx| {
                                    listener(event, window, cx)
                                })
                            })
                            .when_some(self.on_prompt_key.clone(), |this, listener| {
                                this.on_key_down(move |event, window, cx| {
                                    listener(event, window, cx)
                                })
                            })
                            .child(if prompt.is_empty() {
                                div()
                                    .text_color(color(theme::MUTED))
                                    .child("Send a prompt to this agent...")
                            } else {
                                div().text_color(color(theme::TEXT)).child(format!(
                                    "{}{}",
                                    prompt,
                                    if focused { "▌" } else { "" }
                                ))
                            }),
                    )
                    .child(
                        div()
                            .id(("send-prompt", ix))
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .flex_none()
                            .bg(color(if busy {
                                theme::SELECTED_BG
                            } else {
                                theme::ACCENT
                            }))
                            .text_color(color(if busy {
                                theme::MUTED
                            } else {
                                theme::SIDEBAR_BG
                            }))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_xs()
                            .cursor_pointer()
                            .when_some(self.on_send.clone(), |this, listener| {
                                this.on_click(move |event, window, cx| listener(event, window, cx))
                            })
                            .child(if busy { "Running..." } else { "Send" }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .text_xs()
                    .text_color(color(theme::MUTED))
                    .child("Enter to send · Shift+Enter newline"),
            )
    }
}

impl RenderOnce for SessionColumn {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let ix = self.ix;
        let is_selected = self.is_selected;
        let is_running = self.is_running;
        let marker_color = self.marker_color;
        let title = self.title.clone();
        let short_id = self.short_id.clone();
        let state = self.state;
        let messages = self.messages.clone();
        let scroll = self.scroll.clone();

        div()
            .id(("column", ix))
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(500.))
            .h_full()
            .border_r_1()
            .border_color(color(theme::BORDER))
            .when(is_selected, |this| this.bg(color(theme::SELECTED_BG)))
            .when_some(self.on_activate.clone(), |this, listener| {
                this.on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    listener(event, window, cx)
                })
            })
            .child(
                div()
                    .id(("column-header", ix))
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_3()
                    .py_2()
                    .bg(color(theme::PANEL_BG))
                    .border_b_1()
                    .border_color(color(theme::BORDER))
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(marker_color))
                            .child(if is_running { "●" } else { "◆" }),
                    )
                    .child(
                        div()
                            .id(("column-title", ix))
                            .flex()
                            .flex_1()
                            .min_w(px(0.))
                            .items_center()
                            .gap_2()
                            .px_1()
                            .cursor_pointer()
                            .when_some(self.on_select_title.clone(), |this, listener| {
                                this.on_click(move |event, window, cx| listener(event, window, cx))
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .bg(color(theme::SELECTED_BG))
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(color(theme::TEXT))
                                    .text_ellipsis()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_xs()
                                    .text_color(color(theme::MUTED))
                                    .child(format!("· {short_id}")),
                            ),
                    )
                    .child(
                        div()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .border_1()
                            .border_color(color(marker_color))
                            .text_xs()
                            .text_color(color(marker_color))
                            .child(state),
                    )
                    .child(
                        div()
                            .id(("move-left", ix))
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(22.))
                            .h(px(22.))
                            .rounded_md()
                            .text_xs()
                            .text_color(color(theme::MUTED))
                            .cursor_pointer()
                            .hover(|style| {
                                style
                                    .bg(color(theme::SELECTED_BG))
                                    .text_color(color(theme::TEXT))
                            })
                            .when_some(self.on_move_left.clone(), |this, listener| {
                                this.on_click(move |event, window, cx| listener(event, window, cx))
                            })
                            .child("‹"),
                    )
                    .child(
                        div()
                            .id(("move-right", ix))
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(22.))
                            .h(px(22.))
                            .rounded_md()
                            .text_xs()
                            .text_color(color(theme::MUTED))
                            .cursor_pointer()
                            .hover(|style| {
                                style
                                    .bg(color(theme::SELECTED_BG))
                                    .text_color(color(theme::TEXT))
                            })
                            .when_some(self.on_move_right.clone(), |this, listener| {
                                this.on_click(move |event, window, cx| listener(event, window, cx))
                            })
                            .child("›"),
                    )
                    .child(
                        div()
                            .id(("close-column", ix))
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(22.))
                            .h(px(22.))
                            .rounded_md()
                            .text_xs()
                            .text_color(color(theme::MUTED))
                            .cursor_pointer()
                            .hover(|style| {
                                style
                                    .bg(color(theme::ERROR_BG))
                                    .text_color(color(theme::ERROR))
                            })
                            .when_some(self.on_close.clone(), |this, listener| {
                                this.on_click(move |event, window, cx| listener(event, window, cx))
                            })
                            .child("✕"),
                    ),
            )
            .child(MessageList::new(ix, messages, scroll))
            .child(self.render_composer())
    }
}
