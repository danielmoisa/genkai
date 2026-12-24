use std::path::PathBuf;

use cli::{
    config::{ResolvedConfig, open_store, resolve_db_path},
    messages::{render_message, title_from_prompt},
};
use genkai::{Agent, domain::project::ProjectConfig};
use gpui::{
    Context, CursorStyle, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, Render,
    ScrollHandle, Task, Window, div, prelude::*, px, rgb,
};
use memory::{SessionStore, chat::ChatMessage, session::Session};
use uuid::Uuid;

use crate::input::{backspace, insert_char, is_paste_shortcut, should_submit, visible_messages};

const WINDOW_BG: &str = "#23201d";
const SIDEBAR_BG: &str = "#1a1714";
const PANEL_BG: &str = "#2b2722";
const INPUT_BG: &str = "#1f1c18";
const BORDER: &str = "#3b3530";
const TEXT: &str = "#eee6db";
const MUTED: &str = "#9e968a";
const ACCENT: &str = "#d98a55";
const SELECTED_BG: &str = "#332d26";
const ERROR: &str = "#e07055";
const HOVER_BG: &str = "#2f2a24";
const WINDOW_RADIUS: f32 = 8.0;

fn color(hex: &str) -> gpui::Rgba {
    rgb(u32::from_str_radix(hex.trim_start_matches('#'), 16).expect("invalid hex color"))
}

pub struct AppView {
    resolved: ResolvedConfig,
    db_path: PathBuf,
    store: SessionStore,
    sessions: Vec<Session>,
    selected: Option<Uuid>,
    messages: Vec<ChatMessage>,
    prompt: String,
    rename: String,
    busy: bool,
    status: Option<String>,
    pub prompt_focus: FocusHandle,
    rename_focus: FocusHandle,
    messages_scroll: ScrollHandle,
    task: Option<Task<()>>,
}

impl AppView {
    pub fn new(global: cli::args::GlobalArgs, cx: &mut Context<Self>) -> Result<Self, String> {
        let config =
            cli::config::load_config(global.config.as_deref()).map_err(|err| err.to_string())?;
        let resolved =
            cli::config::resolve_config(&config, &global).map_err(|err| err.to_string())?;
        let db_path = resolve_db_path(&global);
        let store = open_store(&global).map_err(|err| err.to_string())?;

        let mut app = Self {
            resolved,
            db_path,
            store,
            sessions: Vec::new(),
            selected: None,
            messages: Vec::new(),
            prompt: String::new(),
            rename: String::new(),
            busy: false,
            status: None,
            prompt_focus: cx.focus_handle(),
            rename_focus: cx.focus_handle(),
            messages_scroll: ScrollHandle::new(),
            task: None,
        };
        app.refresh_sessions();
        Ok(app)
    }

    fn refresh_sessions(&mut self) {
        match self.store.list_sessions() {
            Ok(sessions) => {
                self.sessions = sessions;
                if let Some(id) = self.selected
                    && !self.sessions.iter().any(|session| session.id == id)
                {
                    self.selected = None;
                    self.messages.clear();
                    self.rename.clear();
                }
            }
            Err(err) => self.set_status(format!("failed to list sessions: {err}")),
        }
    }

    fn reload_messages(&mut self) {
        let Some(id) = self.selected else {
            self.messages.clear();
            return;
        };
        match self.store.load_messages(id) {
            Ok(messages) => self.messages = messages,
            Err(err) => self.set_status(format!("failed to load messages: {err}")),
        }
    }

    fn set_status(&mut self, message: String) {
        self.status = Some(message);
    }

    fn select_session(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.selected = Some(id);
        self.rename = self
            .sessions
            .iter()
            .find(|session| session.id == id)
            .and_then(|session| session.title.clone())
            .unwrap_or_default();
        self.status = None;
        self.reload_messages();
        self.messages_scroll.scroll_to_bottom();
        window.focus(&self.prompt_focus, cx);
        cx.notify();
    }

    fn new_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.selected = None;
        self.messages.clear();
        self.rename.clear();
        self.prompt.clear();
        self.status = None;
        window.focus(&self.prompt_focus, cx);
        cx.notify();
    }

    fn delete_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(id) = self.selected else {
            return;
        };
        match self.store.delete_session(id) {
            Ok(_) => {
                self.selected = None;
                self.messages.clear();
                self.rename.clear();
                self.status = None;
                self.refresh_sessions();
                window.focus(&self.prompt_focus, cx);
            }
            Err(err) => self.set_status(format!("failed to delete session: {err}")),
        }
        cx.notify();
    }

    fn rename_selected(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(id) = self.selected else {
            return;
        };
        let title = self.rename.trim();
        if title.is_empty() {
            self.set_status("title cannot be empty".to_string());
            cx.notify();
            return;
        }
        match self.store.rename_session(id, Some(title)) {
            Ok(true) => {
                self.status = None;
                self.refresh_sessions();
            }
            Ok(false) => self.set_status(format!("session not found: {id}")),
            Err(err) => self.set_status(format!("failed to rename session: {err}")),
        }
        cx.notify();
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let prompt = self.prompt.trim().to_string();
        if prompt.is_empty() {
            return;
        }

        let session_id = match self.selected {
            Some(id) => id,
            None => {
                let title = title_from_prompt(&prompt);
                match self.store.create_session(title.as_deref()) {
                    Ok(session) => {
                        self.selected = Some(session.id);
                        session.id
                    }
                    Err(err) => {
                        self.set_status(format!("failed to create session: {err}"));
                        cx.notify();
                        return;
                    }
                }
            }
        };

        self.prompt.clear();
        self.rename = self
            .sessions
            .iter()
            .find(|session| session.id == session_id)
            .and_then(|session| session.title.clone())
            .or_else(|| title_from_prompt(&prompt))
            .unwrap_or_default();
        self.status = None;
        self.busy = true;
        self.refresh_sessions();
        self.reload_messages();
        self.messages_scroll.scroll_to_bottom();

        let api_key = self.resolved.api_key.clone();
        let base_url = self.resolved.base_url.clone();
        let model = self.resolved.model.clone();
        let working_dir = self.resolved.working_dir.clone();
        let project = self.resolved.project.clone();
        let db_path = self.db_path.clone();

        self.task = Some(cx.spawn_in(window, async move |this, cx| {
            let outcome = cx
                .background_spawn(async move {
                    run_turn(
                        api_key,
                        base_url,
                        model,
                        working_dir,
                        project,
                        db_path,
                        session_id,
                        prompt,
                    )
                })
                .await;

            this.update_in(cx, |app, window, cx| {
                app.busy = false;
                app.task = None;
                app.status = outcome.err();
                app.refresh_sessions();
                app.reload_messages();
                app.messages_scroll.scroll_to_bottom();
                window.focus(&app.prompt_focus, cx);
                cx.notify();
            })
            .ok();
        }));

        cx.notify();
    }

    fn focus_prompt(&mut self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.prompt_focus, cx);
        cx.notify();
    }

    fn focus_rename(&mut self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.rename_focus, cx);
        cx.notify();
    }

    fn on_prompt_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if should_submit(&keystroke.key, keystroke.modifiers.shift) {
            self.send(window, cx);
            return;
        }
        if is_paste_shortcut(
            &keystroke.key,
            keystroke.modifiers.control,
            keystroke.modifiers.platform,
        ) {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                self.prompt.push_str(&text);
            }
            cx.notify();
            return;
        }
        if keystroke.key == "enter" {
            self.prompt.push('\n');
            cx.notify();
            return;
        }
        if keystroke.key == "backspace" {
            backspace(&mut self.prompt);
            cx.notify();
            return;
        }
        if keystroke.modifiers.control || keystroke.modifiers.platform || keystroke.modifiers.alt {
            return;
        }
        if let Some(text) = keystroke.key_char.as_deref() {
            insert_char(&mut self.prompt, text);
            cx.notify();
        }
    }

    fn on_rename_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if should_submit(&keystroke.key, keystroke.modifiers.shift) {
            self.rename_selected(cx);
            window.focus(&self.prompt_focus, cx);
            return;
        }
        if is_paste_shortcut(
            &keystroke.key,
            keystroke.modifiers.control,
            keystroke.modifiers.platform,
        ) {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                self.rename.push_str(&text.replace('\n', " "));
            }
            cx.notify();
            return;
        }
        if keystroke.key == "backspace" {
            backspace(&mut self.rename);
            cx.notify();
            return;
        }
        if keystroke.modifiers.control || keystroke.modifiers.platform || keystroke.modifiers.alt {
            return;
        }
        if let Some(text) = keystroke.key_char.as_deref() {
            insert_char(&mut self.rename, text);
            cx.notify();
        }
    }

    fn render_titlebar(&self) -> impl IntoElement {
        let control = |id: &'static str, glyph: &'static str, hover_bg: &str, danger: bool| {
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .w(px(42.))
                .h_full()
                .cursor_pointer()
                .text_color(color(if danger { TEXT } else { MUTED }))
                .hover(move |style| style.bg(color(hover_bg)).text_color(color(TEXT)))
                .child(glyph)
        };

        div()
            .flex()
            .items_center()
            .h(px(38.))
            .flex_none()
            .bg(color(SIDEBAR_BG))
            .border_b_1()
            .border_color(color(BORDER))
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
                            .text_color(color(ACCENT))
                            .child("GENKAI"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(MUTED))
                            .child("·"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(MUTED))
                            .child(self.resolved.model.clone()),
                    ),
            )
            .child(
                control("window-minimize", "–", HOVER_BG, false)
                    .on_click(|_, window, _| window.minimize_window()),
            )
            .child(
                control("window-maximize", "□", HOVER_BG, false)
                    .on_click(|_, window, _| window.zoom_window()),
            )
            .child(
                control("window-close", "✕", "#4a2a1e", true).on_click(|_, window, cx| {
                    window.remove_window();
                    cx.quit();
                }),
            )
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected;
        let sessions = self.sessions.clone();

        div()
            .flex()
            .flex_col()
            .w(gpui::px(244.))
            .h_full()
            .flex_none()
            .bg(color(SIDEBAR_BG))
            .border_r_1()
            .border_color(color(BORDER))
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
                                    .text_color(color(TEXT))
                                    .child("chat"),
                            )
                            .child(div().text_xs().text_color(color(MUTED)).child("⌄")),
                    )
                    .child(
                        div()
                            .id("new-session")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(color(SELECTED_BG))
                            .text_color(color(ACCENT))
                            .text_xs()
                            .cursor_pointer()
                            .hover(|style| style.bg(color(HOVER_BG)))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.new_session(window, cx)),
                            )
                            .child("+ Thread"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .text_color(color(MUTED))
                    .child(
                        div()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .border_1()
                            .border_color(color(BORDER))
                            .child("Project"),
                    )
                    .child(div().child(format!("{} sessions", sessions.len()))),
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
                    .when(sessions.is_empty(), |this| {
                        this.child(
                            div()
                                .text_sm()
                                .text_color(color(MUTED))
                                .child("No sessions yet"),
                        )
                    })
                    .children(sessions.iter().enumerate().map(|(ix, session)| {
                        let id = session.id;
                        let is_selected = selected == Some(id);
                        let title = session
                            .title
                            .clone()
                            .unwrap_or_else(|| "(untitled)".to_string());
                        let short_id = id.to_string();
                        let short_id = &short_id[..8.min(short_id.len())];

                        div()
                            .id(("session", ix))
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_2()
                            .rounded_md()
                            .cursor_pointer()
                            .bg(color(if is_selected { SELECTED_BG } else { SIDEBAR_BG }))
                            .hover(|style| style.bg(color(HOVER_BG)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_session(id, window, cx);
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(color(if is_selected { ACCENT } else { MUTED }))
                                    .child("◆"),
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
                                            .text_color(color(if is_selected { TEXT } else { MUTED }))
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(color(MUTED))
                                            .child(short_id.to_string()),
                                    ),
                            )
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .pt_2()
                    .border_t_1()
                    .border_color(color(BORDER))
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(MUTED))
                            .child(self.resolved.base_url.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(MUTED))
                            .text_ellipsis()
                            .child(self.db_path.display().to_string()),
                    ),
            )
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected;
        let title = selected
            .and_then(|id| self.sessions.iter().find(|session| session.id == id))
            .and_then(|session| session.title.clone())
            .unwrap_or_else(|| "New chat".to_string());

        div()
            .flex()
            .items_center()
            .gap_2()
            .px_4()
            .py_2()
            .border_b_1()
            .border_color(color(BORDER))
            .bg(color(PANEL_BG))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .bg(color(SELECTED_BG))
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(color(TEXT))
                                    .text_ellipsis()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(color(MUTED))
                                    .child(match selected {
                                        Some(id) => format!("· {id}"),
                                        None => "· prompt starts a session".to_string(),
                                    }),
                            ),
                    ),
            )
            .when(selected.is_some(), |this| {
                this.child(
                    div()
                        .id("rename-input")
                        .w(gpui::px(200.))
                        .min_w(px(0.))
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(color(INPUT_BG))
                        .border_1()
                        .border_color(color(BORDER))
                        .text_sm()
                        .cursor(CursorStyle::IBeam)
                        .track_focus(&self.rename_focus)
                        .on_mouse_down(MouseButton::Left, cx.listener(Self::focus_rename))
                        .on_key_down(cx.listener(Self::on_rename_key))
                        .child(if self.rename.is_empty() {
                            div().text_color(color(MUTED)).child("Rename...")
                        } else {
                            div().text_color(color(TEXT)).child(self.rename.clone())
                        }),
                )
                .child(
                    div()
                        .id("rename-session")
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(color(SELECTED_BG))
                        .text_color(color(TEXT))
                        .text_xs()
                        .cursor_pointer()
                        .hover(|style| style.bg(color(HOVER_BG)))
                        .on_click(cx.listener(|this, _, _, cx| this.rename_selected(cx)))
                        .child("Rename"),
                )
                .child(
                    div()
                        .id("delete-session")
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .text_color(color(ERROR))
                        .text_xs()
                        .cursor_pointer()
                        .hover(|style| style.bg(color("#4a2a1e")))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.delete_selected(window, cx)),
                        )
                        .child("Delete"),
                )
            })
    }

    fn render_messages(&self) -> impl IntoElement {
        let items = self.messages.clone();

        div()
            .id("messages")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .track_scroll(&self.messages_scroll)
            .flex()
            .flex_col()
            .gap_4()
            .p_5()
            .when(items.is_empty(), |this| {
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
                                .text_color(color(TEXT))
                                .child("Start a conversation with the agent"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(color(MUTED))
                                .child("Prompts appear here as a running transcript."),
                        ),
                )
            })
            .children(visible_messages(&items).map(render_message_bubble))
    }

    fn render_composer(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.prompt_focus.is_focused(window);

        div()
            .flex()
            .flex_col()
            .gap_2()
            .px_4()
            .pt_3()
            .pb_2()
            .border_t_1()
            .border_color(color(BORDER))
            .bg(color(PANEL_BG))
            .when_some(self.status.clone(), |this, status| {
                this.child(
                    div()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(color("#4a2a1e"))
                        .text_color(color(ERROR))
                        .text_sm()
                        .child(status),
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
                    .bg(color(INPUT_BG))
                    .border_1()
                    .border_color(color(if focused { ACCENT } else { BORDER }))
                    .child(
                        div()
                            .id("prompt-input")
                            .flex_1()
                            .min_w(px(0.))
                            .min_h(px(24.))
                            .max_h(px(200.))
                            .overflow_y_scroll()
                            .cursor(CursorStyle::IBeam)
                            .track_focus(&self.prompt_focus)
                            .on_mouse_down(MouseButton::Left, cx.listener(Self::focus_prompt))
                            .on_key_down(cx.listener(Self::on_prompt_key))
                            .child(if self.prompt.is_empty() {
                                div()
                                    .text_color(color(MUTED))
                                    .child("Send a prompt to the agent...")
                            } else {
                                div().text_color(color(TEXT)).child(format!(
                                    "{}{}",
                                    self.prompt,
                                    if focused { "▌" } else { "" }
                                ))
                            }),
                    )
                    .child(
                        div()
                            .id("send-prompt")
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .flex_none()
                            .bg(color(if self.busy { "#3a342d" } else { ACCENT }))
                            .text_color(color(if self.busy { MUTED } else { "#1a1714" }))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_xs()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| this.send(window, cx)))
                            .child(if self.busy { "Running..." } else { "Send" }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .text_xs()
                    .text_color(color(MUTED))
                    .child("Choose model · Accounts · Enter to send")
                    .child(
                        div()
                            .min_w(px(0.))
                            .text_ellipsis()
                            .child(self.resolved.working_dir.display().to_string()),
                    ),
            )
    }

    fn render_context_panel(&self) -> impl IntoElement {
        let info = |label: &'static str, value: String| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_xs().text_color(color(MUTED)).child(label))
                .child(
                    div()
                        .text_sm()
                        .text_color(color(TEXT))
                        .text_ellipsis()
                        .child(value),
                )
        };

        div()
            .flex()
            .flex_col()
            .w(px(252.))
            .h_full()
            .flex_none()
            .bg(color(SIDEBAR_BG))
            .border_l_1()
            .border_color(color(BORDER))
            .rounded_br(px(WINDOW_RADIUS))
            .p_4()
            .gap_4()
            .child(
                div()
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(color(ACCENT))
                    .child("CONTEXT"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(info(
                        "Session",
                        self.selected
                            .map(|id| id.to_string())
                            .unwrap_or_else(|| "New session".to_string()),
                    ))
                    .child(info("Messages", self.messages.len().to_string()))
                    .child(info(
                        "Model",
                        self.resolved.model.clone(),
                    ))
                    .child(info(
                        "Endpoint",
                        self.resolved.base_url.clone(),
                    ))
                    .child(info(
                        "Workspace",
                        self.resolved.working_dir.display().to_string(),
                    )),
            )
            .child(div().h(px(1.)).w_full().bg(color(BORDER)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(color(MUTED))
                            .child("SHORTCUTS"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(MUTED))
                            .child("Enter — send prompt"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(MUTED))
                            .child("Shift+Enter — newline"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(MUTED))
                            .child("Ctrl/Cmd+V — paste"),
                    ),
            )
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_client_corner_radii(gpui::Corners::all(px(WINDOW_RADIUS)));

        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(WINDOW_RADIUS))
            .bg(color(WINDOW_BG))
            .text_color(color(TEXT))
            .text_sm()
            .child(self.render_titlebar())
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .overflow_hidden()
                    .child(self.render_sidebar(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .h_full()
                            .flex()
                            .flex_col()
                            .child(self.render_header(cx))
                            .child(self.render_messages())
                            .child(self.render_composer(window, cx)),
                    )
                    .child(self.render_context_panel()),
            )
    }
}

fn render_message_bubble(message: &ChatMessage) -> impl IntoElement {
    let text = render_message(message);

    match message {
        ChatMessage::User { .. } => div()
            .flex()
            .justify_end()
            .child(
                div()
                    .max_w(gpui::relative(0.86))
                    .px_4()
                    .py_3()
                    .rounded_md()
                    .bg(color(SELECTED_BG))
                    .text_color(color("#d5ccc0"))
                    .child(text),
            ),
        ChatMessage::Tool { .. } => div()
            .flex()
            .flex_col()
            .gap_1()
            .px_4()
            .py_3()
            .rounded_md()
            .bg(color("#2e2822"))
            .border_1()
            .border_color(color("#5c4632"))
            .child(
                div()
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(color(ACCENT))
                    .child("tool"),
            )
            .child(div().text_color(color("#e2d4bd")).child(text)),
        _ => div()
            .px_1()
            .child(div().text_color(color(TEXT)).child(text)),
    }
}

#[allow(clippy::too_many_arguments)]
fn run_turn(
    api_key: String,
    base_url: String,
    model: String,
    working_dir: PathBuf,
    project: Option<ProjectConfig>,
    db_path: PathBuf,
    session_id: Uuid,
    prompt: String,
) -> Result<String, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| format!("failed to start runtime: {err}"))?;

    runtime.block_on(async move {
        let store =
            SessionStore::open(&db_path).map_err(|err| format!("failed to open store: {err}"))?;
        let mut agent = Agent::new(api_key, base_url, model, working_dir);
        if let Some(project) = project.as_ref() {
            agent = agent.with_project(project);
        }
        let mut agent = agent
            .with_session(store, session_id)
            .map_err(|err| format!("failed to bind session: {err}"))?;
        agent
            .run(prompt)
            .await
            .map_err(|err| format!("agent error: {err}"))
    })
}
