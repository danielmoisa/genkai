use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, IntoElement, RenderOnce, ScrollHandle, Window, div, prelude::*, px,
};

use crate::theme::{self, color};

#[derive(Debug, Clone)]
pub struct WorkspaceTab {
    pub ix: usize,
    pub name: String,
    pub active: bool,
}

type SwitchListener = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type ClickListener = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct WorkspaceView {
    workspaces: Vec<WorkspaceTab>,
    columns: Vec<AnyElement>,
    scroll: ScrollHandle,
    on_switch_workspace: Option<SwitchListener>,
    on_new_session: Option<ClickListener>,
}

impl WorkspaceView {
    pub fn new(
        workspaces: Vec<WorkspaceTab>,
        columns: Vec<AnyElement>,
        scroll: ScrollHandle,
    ) -> Self {
        Self {
            workspaces,
            columns,
            scroll,
            on_switch_workspace: None,
            on_new_session: None,
        }
    }

    pub fn on_switch_workspace(
        mut self,
        listener: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_switch_workspace = Some(Rc::new(listener));
        self
    }

    pub fn on_new_session(
        mut self,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_new_session = Some(Rc::new(listener));
        self
    }
}

impl RenderOnce for WorkspaceView {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let single_workspace = self.workspaces.len() == 1;
        let empty = self.columns.is_empty();
        div()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("workspace-tabs")
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(38.))
                    .flex_none()
                    .px_3()
                    .bg(color(theme::SIDEBAR_BG))
                    .border_b_1()
                    .border_color(color(theme::BORDER))
                    .children(self.workspaces.into_iter().map(|tab| {
                        let listener = self.on_switch_workspace.clone();
                        let ix = tab.ix;
                        div()
                            .id(("workspace-tab", ix))
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .text_xs()
                            .cursor_pointer()
                            .bg(color(if tab.active {
                                theme::SELECTED_BG
                            } else {
                                theme::INPUT_BG
                            }))
                            .border_1()
                            .border_color(color(if tab.active {
                                theme::ACCENT
                            } else {
                                theme::BORDER
                            }))
                            .text_color(color(if tab.active {
                                theme::TEXT
                            } else {
                                theme::MUTED
                            }))
                            .hover(|style| {
                                style
                                    .bg(color(theme::HOVER_BG))
                                    .text_color(color(theme::TEXT))
                            })
                            .when_some(listener, |this, listener| {
                                this.on_click(move |_, window, cx| listener(ix, window, cx))
                            })
                            .child(tab.name)
                    }))
                    .when(single_workspace, |this| {
                        this.child(div().ml_2().text_xs().text_color(color(theme::MUTED)))
                    }),
            )
            .child(
                div()
                    .id("workspace")
                    .flex_1()
                    .min_h(px(0.))
                    .min_w(px(0.))
                    .flex()
                    .flex_row()
                    .overflow_x_scroll()
                    .track_scroll(&self.scroll)
                    .when(empty, |this| {
                        let listener = self.on_new_session.clone();
                        this.child(
                            div()
                                .flex_1()
                                .h_full()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .gap_3()
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(color(theme::TEXT))
                                        .child("No open agents"),
                                )
                                .child(
                                    div().text_xs().text_color(color(theme::MUTED)).child(
                                        "Open a session from the sidebar or start a new agent.",
                                    ),
                                )
                                .child(
                                    div()
                                        .id("empty-new-session")
                                        .px_3()
                                        .py_2()
                                        .rounded_md()
                                        .bg(color(theme::ACCENT))
                                        .text_color(color(theme::SIDEBAR_BG))
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .cursor_pointer()
                                        .hover(|style| style.bg(color(theme::ACCENT_HOVER)))
                                        .when_some(listener, |this, listener| {
                                            this.on_click(move |event, window, cx| {
                                                listener(event, window, cx)
                                            })
                                        })
                                        .child("+ New agent"),
                                ),
                        )
                    })
                    .children(self.columns),
            )
    }
}
