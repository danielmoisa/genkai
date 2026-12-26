use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, EntityId, IntoElement, RenderOnce, Window, div, point, prelude::*,
    px,
};
use gpui_kit::component::{
    Sizable, VirtualListScrollHandle,
    button::{Button, ButtonVariants},
    scroll::{Scrollbar, ScrollbarMode},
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
    columns: Option<AnyElement>,
    scroll: VirtualListScrollHandle,
    view_id: EntityId,
    on_switch_workspace: Option<SwitchListener>,
    on_new_session: Option<ClickListener>,
}

impl WorkspaceView {
    pub fn new(
        workspaces: Vec<WorkspaceTab>,
        columns: Option<AnyElement>,
        scroll: VirtualListScrollHandle,
        view_id: EntityId,
    ) -> Self {
        Self {
            workspaces,
            columns,
            scroll,
            view_id,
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
        let empty = self.columns.is_none();
        let scroll = self.scroll.clone();
        let on_scroll = self.scroll.clone();
        let view_id = self.view_id;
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
                    .on_scroll(move |event, _window, cx| {
                        if !event.modifiers.control {
                            return;
                        }
                        let delta = event.delta.pixel_delta(px(20.));
                        let delta = if delta.x != px(0.) { delta.x } else { delta.y };
                        let current = on_scroll.offset();
                        let max = on_scroll.max_offset();
                        let next_x = (current.x + delta).clamp(-max.x, px(0.));
                        if next_x != current.x {
                            on_scroll.set_offset(point(next_x, current.y));
                            cx.notify(view_id);
                        }
                        cx.stop_propagation();
                    })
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
                                    Button::new("empty-new-session")
                                        .label("+ New agent")
                                        .small()
                                        .primary()
                                        .when_some(listener, |this, listener| {
                                            this.on_click(move |event, window, cx| {
                                                listener(event, window, cx)
                                            })
                                        }),
                                ),
                        )
                    })
                    .when_some(self.columns, |this, columns| this.child(columns)),
            )
            .when(!empty, |this| {
                this.child(
                    div()
                        .id("workspace-scrollbar")
                        .relative()
                        .flex_none()
                        .w_full()
                        .h(Scrollbar::width())
                        .bg(color(theme::SIDEBAR_BG))
                        .child(
                            Scrollbar::horizontal(&scroll)
                                .id("workspace-horizontal-scrollbar")
                                .viewport_from_layout()
                                .mode(ScrollbarMode::Always)
                                .max_fps(60),
                        ),
                )
            })
    }
}
