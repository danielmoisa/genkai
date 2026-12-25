use std::rc::Rc;

use gpui::{
    App, ClickEvent, CursorStyle, FocusHandle, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, RenderOnce, Window, div, prelude::*, px,
};
use uuid::Uuid;

use crate::theme::{self, WINDOW_RADIUS, color};

#[derive(Debug, Clone)]
pub struct SidebarSession {
    pub id: Uuid,
    pub title: String,
    pub short_id: String,
    pub running: bool,
    pub error: bool,
}

type ClickListener = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type SessionClickListener = Rc<dyn Fn(Uuid, &mut Window, &mut App)>;
type MouseDownListener = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;
type KeyDownListener = Rc<dyn Fn(&KeyDownEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Sidebar {
    selected: Option<Uuid>,
    workspace_name: String,
    sessions: Vec<SidebarSession>,
    running_count: usize,
    rename: String,
    status: Option<String>,
    show_config: bool,
    model_count: usize,
    db_path: String,
    rename_focus: FocusHandle,
    on_new_session: Option<ClickListener>,
    on_select_session: Option<SessionClickListener>,
    on_rename: Option<ClickListener>,
    on_delete: Option<ClickListener>,
    on_toggle_config: Option<ClickListener>,
    on_close: Option<ClickListener>,
    on_rename_focus: Option<MouseDownListener>,
    on_rename_key: Option<KeyDownListener>,
}

impl Sidebar {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        selected: Option<Uuid>,
        workspace_name: String,
        sessions: Vec<SidebarSession>,
        running_count: usize,
        rename: String,
        status: Option<String>,
        show_config: bool,
        model_count: usize,
        db_path: String,
        rename_focus: FocusHandle,
    ) -> Self {
        Self {
            selected,
            workspace_name,
            sessions,
            running_count,
            rename,
            status,
            show_config,
            model_count,
            db_path,
            rename_focus,
            on_new_session: None,
            on_select_session: None,
            on_rename: None,
            on_delete: None,
            on_toggle_config: None,
            on_close: None,
            on_rename_focus: None,
            on_rename_key: None,
        }
    }

    pub fn on_new_session(
        mut self,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_new_session = Some(Rc::new(listener));
        self
    }

    pub fn on_select_session(
        mut self,
        listener: impl Fn(Uuid, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_select_session = Some(Rc::new(listener));
        self
    }

    pub fn on_rename(
        mut self,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_rename = Some(Rc::new(listener));
        self
    }

    pub fn on_delete(
        mut self,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_delete = Some(Rc::new(listener));
        self
    }

    pub fn on_toggle_config(
        mut self,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_toggle_config = Some(Rc::new(listener));
        self
    }

    pub fn on_close(
        mut self,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_close = Some(Rc::new(listener));
        self
    }

    pub fn on_rename_focus(
        mut self,
        listener: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_rename_focus = Some(Rc::new(listener));
        self
    }

    pub fn on_rename_key(
        mut self,
        listener: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_rename_key = Some(Rc::new(listener));
        self
    }
}

impl RenderOnce for Sidebar {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let selected = self.selected;
        let show_config = self.show_config;
        div()
            .flex()
            .flex_col()
            .w(px(244.))
            .h_full()
            .flex_none()
            .bg(color(theme::SIDEBAR_BG))
            .border_r_1()
            .border_color(color(theme::BORDER))
            .rounded_bl(px(WINDOW_RADIUS))
            .p_3()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(color(theme::TEXT))
                                    .child("chat"),
                            )
                            .child(div().text_xs().text_color(color(theme::MUTED)).child("⌄")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id("new-session")
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .bg(color(theme::SELECTED_BG))
                                    .text_color(color(theme::ACCENT))
                                    .text_xs()
                                    .cursor_pointer()
                                    .hover(|style| style.bg(color(theme::HOVER_BG)))
                                    .when_some(self.on_new_session.clone(), |this, listener| {
                                        this.on_click(move |event, window, cx| {
                                            listener(event, window, cx)
                                        })
                                    })
                                    .child("+ Thread"),
                            )
                            .child(
                                div()
                                    .id("close-sidebar")
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .text_xs()
                                    .text_color(color(theme::MUTED))
                                    .cursor_pointer()
                                    .hover(|style| {
                                        style
                                            .bg(color(theme::HOVER_BG))
                                            .text_color(color(theme::TEXT))
                                    })
                                    .when_some(self.on_close.clone(), |this, listener| {
                                        this.on_click(move |event, window, cx| {
                                            listener(event, window, cx)
                                        })
                                    })
                                    .child("✕"),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .text_color(color(theme::MUTED))
                    .child(
                        div()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .border_1()
                            .border_color(color(theme::BORDER))
                            .text_ellipsis()
                            .child(self.workspace_name),
                    )
                    .child(div().child(if self.running_count > 0 {
                        format!(
                            "{} sessions · {} running",
                            self.sessions.len(),
                            self.running_count
                        )
                    } else {
                        format!("{} sessions", self.sessions.len())
                    })),
            )
            .child(
                div()
                    .id("sessions")
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .when(self.sessions.is_empty(), |this| {
                        this.child(
                            div()
                                .text_sm()
                                .text_color(color(theme::MUTED))
                                .child("No sessions yet"),
                        )
                    })
                    .children(self.sessions.iter().enumerate().map(|(ix, session)| {
                        let id = session.id;
                        let is_selected = selected == Some(id);
                        let is_running = session.running;
                        let has_error = session.error;
                        let marker_color = if is_running || is_selected {
                            theme::ACCENT
                        } else if has_error {
                            theme::ERROR
                        } else {
                            theme::MUTED
                        };
                        let listener = self.on_select_session.clone();
                        div()
                            .id(("session", ix))
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_2()
                            .rounded_md()
                            .cursor_pointer()
                            .bg(color(if is_selected {
                                theme::SELECTED_BG
                            } else {
                                theme::SIDEBAR_BG
                            }))
                            .hover(|style| style.bg(color(theme::HOVER_BG)))
                            .when_some(listener, |this, listener| {
                                this.on_click(move |_, window, cx| listener(id, window, cx))
                            })
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(color(marker_color))
                                    .child(if is_running { "●" } else { "◆" }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_ellipsis()
                                            .text_color(color(if is_selected {
                                                theme::TEXT
                                            } else {
                                                theme::MUTED
                                            }))
                                            .child(session.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(color(if has_error {
                                                theme::ERROR
                                            } else {
                                                theme::MUTED
                                            }))
                                            .child(if is_running {
                                                format!("{} · running", session.short_id)
                                            } else if has_error {
                                                format!("{} · failed", session.short_id)
                                            } else {
                                                session.short_id.clone()
                                            }),
                                    ),
                            )
                    })),
            )
            .when(self.selected.is_some(), |this| {
                let rename_focus_listener = self.on_rename_focus.clone();
                let rename_key_listener = self.on_rename_key.clone();
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .pt_2()
                        .border_t_1()
                        .border_color(color(theme::BORDER))
                        .child(
                            div()
                                .id("rename-input")
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .bg(color(theme::INPUT_BG))
                                .border_1()
                                .border_color(color(theme::BORDER))
                                .text_xs()
                                .cursor(CursorStyle::IBeam)
                                .track_focus(&self.rename_focus)
                                .when_some(rename_focus_listener, |this, listener| {
                                    this.on_mouse_down(
                                        MouseButton::Left,
                                        move |event, window, cx| listener(event, window, cx),
                                    )
                                })
                                .when_some(rename_key_listener, |this, listener| {
                                    this.on_key_down(move |event, window, cx| {
                                        listener(event, window, cx)
                                    })
                                })
                                .child(if self.rename.is_empty() {
                                    div().text_color(color(theme::MUTED)).child("Rename...")
                                } else {
                                    div()
                                        .text_color(color(theme::TEXT))
                                        .child(self.rename.clone())
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .id("rename-session")
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .bg(color(theme::SELECTED_BG))
                                        .text_color(color(theme::TEXT))
                                        .text_xs()
                                        .cursor_pointer()
                                        .hover(|style| style.bg(color(theme::HOVER_BG)))
                                        .when_some(self.on_rename.clone(), |this, listener| {
                                            this.on_click(move |event, window, cx| {
                                                listener(event, window, cx)
                                            })
                                        })
                                        .child("Rename"),
                                )
                                .child(
                                    div()
                                        .id("delete-session")
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .text_color(color(theme::ERROR))
                                        .text_xs()
                                        .cursor_pointer()
                                        .hover(|style| style.bg(color(theme::ERROR_BG)))
                                        .when_some(self.on_delete.clone(), |this, listener| {
                                            this.on_click(move |event, window, cx| {
                                                listener(event, window, cx)
                                            })
                                        })
                                        .child("Delete"),
                                ),
                        ),
                )
            })
            .when_some(self.status, |this, status| {
                this.child(
                    div()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(color(theme::ERROR_BG))
                        .text_color(color(theme::ERROR))
                        .text_xs()
                        .child(status),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .pt_2()
                    .border_t_1()
                    .border_color(color(theme::BORDER))
                    .child(
                        div()
                            .id("open-config")
                            .px_2()
                            .py_2()
                            .rounded_md()
                            .border_1()
                            .border_color(color(theme::BORDER))
                            .text_xs()
                            .text_color(color(if show_config {
                                theme::ACCENT
                            } else {
                                theme::TEXT
                            }))
                            .cursor_pointer()
                            .hover(|style| style.bg(color(theme::HOVER_BG)))
                            .when_some(self.on_toggle_config, |this, listener| {
                                this.on_click(move |event, window, cx| listener(event, window, cx))
                            })
                            .child("⚙ Providers & models"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(theme::MUTED))
                            .text_ellipsis()
                            .child(format!("{} models configured", self.model_count)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(theme::MUTED))
                            .text_ellipsis()
                            .child(self.db_path),
                    ),
            )
    }
}
