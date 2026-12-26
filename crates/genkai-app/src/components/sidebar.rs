use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, Entity, IntoElement, RenderOnce, Window, div, prelude::*, px,
};
use gpui_kit::component::{
    Selectable, Sizable,
    button::{Button, ButtonVariants},
    input::{Input, InputState},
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

#[derive(IntoElement)]
pub struct Sidebar {
    selected: Option<Uuid>,
    workspace_name: String,
    session_count: usize,
    session_list: Option<AnyElement>,
    running_count: usize,
    rename: Entity<InputState>,
    status: Option<String>,
    show_config: bool,
    model_count: usize,
    db_path: String,
    on_new_session: Option<ClickListener>,
    on_rename: Option<ClickListener>,
    on_delete: Option<ClickListener>,
    on_toggle_config: Option<ClickListener>,
    on_close: Option<ClickListener>,
}

impl Sidebar {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        selected: Option<Uuid>,
        workspace_name: String,
        session_count: usize,
        session_list: Option<AnyElement>,
        running_count: usize,
        rename: Entity<InputState>,
        status: Option<String>,
        show_config: bool,
        model_count: usize,
        db_path: String,
    ) -> Self {
        Self {
            selected,
            workspace_name,
            session_count,
            session_list,
            running_count,
            rename,
            status,
            show_config,
            model_count,
            db_path,
            on_new_session: None,
            on_rename: None,
            on_delete: None,
            on_toggle_config: None,
            on_close: None,
        }
    }

    pub fn on_new_session(
        mut self,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_new_session = Some(Rc::new(listener));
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
}

impl RenderOnce for Sidebar {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let show_config = self.show_config;
        div()
            .flex()
            .flex_col()
            .w(px(300.))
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
                                Button::new("new-session")
                                    .label("+ Thread")
                                    .small()
                                    .primary()
                                    .outline()
                                    .when_some(self.on_new_session.clone(), |this, listener| {
                                        this.on_click(move |event, window, cx| {
                                            listener(event, window, cx)
                                        })
                                    }),
                            )
                            .child(
                                Button::new("close-sidebar")
                                    .label("✕")
                                    .small()
                                    .ghost()
                                    .when_some(self.on_close.clone(), |this, listener| {
                                        this.on_click(move |event, window, cx| {
                                            listener(event, window, cx)
                                        })
                                    }),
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
                            self.session_count, self.running_count
                        )
                    } else {
                        format!("{} sessions", self.session_count)
                    })),
            )
            .child(
                div()
                    .id("sessions")
                    .flex_1()
                    .flex()
                    .flex_col()
                    .min_h(px(0.))
                    .when(self.session_count == 0, |this| {
                        this.child(
                            div()
                                .text_sm()
                                .text_color(color(theme::MUTED))
                                .child("No sessions yet"),
                        )
                    })
                    .when_some(self.session_list, |this, list| this.child(list)),
            )
            .when(self.selected.is_some(), |this| {
                let rename_input = self.rename.clone();
                let rename_listener = self.on_rename.clone();
                let delete_listener = self.on_delete.clone();
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .pt_2()
                        .border_t_1()
                        .border_color(color(theme::BORDER))
                        .child(Input::new(&rename_input).small().w_full())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    Button::new("rename-session")
                                        .label("Rename")
                                        .small()
                                        .secondary()
                                        .when_some(rename_listener, |this, listener| {
                                            this.on_click(move |event, window, cx| {
                                                listener(event, window, cx)
                                            })
                                        }),
                                )
                                .child(
                                    Button::new("delete-session")
                                        .label("Delete")
                                        .small()
                                        .danger()
                                        .outline()
                                        .when_some(delete_listener, |this, listener| {
                                            this.on_click(move |event, window, cx| {
                                                listener(event, window, cx)
                                            })
                                        }),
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
                        Button::new("open-config")
                            .label("⚙ Configure")
                            .small()
                            .outline()
                            .selected(show_config)
                            .w_full()
                            .when_some(self.on_toggle_config, |this, listener| {
                                this.on_click(move |event, window, cx| listener(event, window, cx))
                            }),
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
