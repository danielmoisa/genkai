use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use cli::{
    config::{
        ModelChoice, config_write_path, db_catalog_path, open_store, resolve_db_path,
        resolve_model_choices,
    },
    messages::title_from_prompt,
};
use genkai::{
    Agent,
    catalog::ModelCatalog,
    domain::{config::Config, project::ProjectConfig},
};
use gpui::{
    Context, Entity, FocusHandle, KeyDownEvent, MouseDownEvent, Render, ScrollHandle, Subscription,
    Task, Window, div, prelude::*, px,
};
use memory::{SessionStore, chat::ChatMessage, session::Session};
use uuid::Uuid;

use crate::{
    components::{SessionColumn, Sidebar, SidebarSession, Titlebar, WorkspaceTab, WorkspaceView},
    config_panel::{ConfigPanel, ConfigPanelEvent},
    input::{backspace, insert_char, is_paste_shortcut, should_submit},
    theme::{self, WINDOW_RADIUS, color},
    workspace::{Workspace, build_workspaces},
};

pub struct AppView {
    config: Config,
    global_args: cli::args::GlobalArgs,
    workspaces: Vec<Workspace>,
    active_workspace: usize,
    db_path: PathBuf,
    show_config: bool,
    sidebar_open: bool,
    config_panel: Entity<ConfigPanel>,
    _config_subscription: Subscription,
    catalog: Option<Arc<ModelCatalog>>,
    model_choices: Rc<Vec<ModelChoice>>,
    model_selections: HashMap<Uuid, (String, String)>,
    open_model_menu: Option<Uuid>,
    store: SessionStore,
    sessions: Vec<Session>,
    known_sessions: HashSet<Uuid>,
    selected: Option<Uuid>,
    messages: HashMap<Uuid, Rc<Vec<ChatMessage>>>,
    prompts: HashMap<Uuid, String>,
    prompt_focuses: HashMap<Uuid, FocusHandle>,
    scrolls: HashMap<Uuid, ScrollHandle>,
    rename: String,
    running: HashMap<Uuid, Task<()>>,
    errors: HashMap<Uuid, String>,
    status: Option<String>,
    pub prompt_focus: FocusHandle,
    rename_focus: FocusHandle,
    columns_scroll: ScrollHandle,
    refresh_task: Option<Task<()>>,
}

impl AppView {
    pub fn new(global: cli::args::GlobalArgs, cx: &mut Context<Self>) -> Result<Self, String> {
        let config =
            cli::config::load_config(global.config.as_deref()).map_err(|err| err.to_string())?;
        let current_dir = std::env::current_dir()
            .map_err(|err| format!("failed to read current directory: {err}"))?;
        let (workspaces, active_workspace) =
            build_workspaces(&config, global.project.as_deref(), current_dir)?;
        let db_path = resolve_db_path(&global);
        let config_path = config_write_path(global.config.as_deref());
        let store = open_store(&global).map_err(|err| err.to_string())?;
        let catalog_path = db_catalog_path(&global);
        let catalog = ModelCatalog::load_cache(&catalog_path, Duration::from_secs(24 * 60 * 60))
            .map(Arc::new);
        let model_choices = Rc::new(
            resolve_model_choices(&config, catalog.as_deref(), &global)
                .map_err(|err| err.to_string())?,
        );
        let model_count = model_choices.len();
        let config_panel = cx.new(|cx| {
            ConfigPanel::new(
                config.clone(),
                config_path,
                catalog_path,
                catalog.clone(),
                model_count,
                cx,
            )
        });
        let config_subscription = cx.subscribe(
            &config_panel,
            |app, _emitter, event: &ConfigPanelEvent, cx| {
                app.on_config_panel_event(event, cx);
            },
        );

        let mut app = Self {
            config,
            global_args: global,
            workspaces,
            active_workspace,
            db_path,
            show_config: false,
            sidebar_open: false,
            config_panel,
            _config_subscription: config_subscription,
            catalog,
            model_choices,
            model_selections: HashMap::new(),
            open_model_menu: None,
            store,
            sessions: Vec::new(),
            known_sessions: HashSet::new(),
            selected: None,
            messages: HashMap::new(),
            prompts: HashMap::new(),
            prompt_focuses: HashMap::new(),
            scrolls: HashMap::new(),
            rename: String::new(),
            running: HashMap::new(),
            errors: HashMap::new(),
            status: None,
            prompt_focus: cx.focus_handle(),
            rename_focus: cx.focus_handle(),
            columns_scroll: ScrollHandle::new(),
            refresh_task: None,
        };
        app.refresh_sessions();
        let selected = app
            .workspaces
            .get(app.active_workspace)
            .and_then(|workspace| workspace.selected);
        if let Some(id) = selected {
            app.selected = Some(id);
            app.rename = app
                .sessions
                .iter()
                .find(|session| session.id == id)
                .and_then(|session| session.title.clone())
                .unwrap_or_default();
        }
        let session_ids: Vec<Uuid> = app.sessions.iter().map(|session| session.id).collect();
        for id in session_ids {
            app.ensure_session_state(id, cx);
        }
        Ok(app)
    }

    fn refresh_sessions(&mut self) {
        match self.store.list_sessions() {
            Ok(mut sessions) => {
                for session in &sessions {
                    if let Some(workspace_id) = session.workspace_id.as_deref()
                        && !self
                            .workspaces
                            .iter()
                            .any(|workspace| workspace.id.as_deref() == Some(workspace_id))
                    {
                        let current_dir = self
                            .workspaces
                            .first()
                            .map(|workspace| workspace.working_dir.clone())
                            .unwrap_or_else(|| PathBuf::from("."));
                        self.workspaces.push(Workspace::new(
                            Some(workspace_id.to_string()),
                            workspace_id.to_string(),
                            current_dir,
                            None,
                        ));
                    }
                }

                let previous: HashMap<Uuid, usize> = self
                    .sessions
                    .iter()
                    .enumerate()
                    .map(|(ix, session)| (session.id, ix))
                    .collect();
                sessions.sort_by_key(|session| {
                    previous.get(&session.id).copied().unwrap_or(usize::MAX)
                });

                for session in &sessions {
                    if self.known_sessions.insert(session.id)
                        && let Some(workspace) = self
                            .workspaces
                            .iter_mut()
                            .find(|workspace| workspace.id == session.workspace_id)
                    {
                        workspace.columns.push(session.id);
                    }
                    if let (Some(provider_id), Some(model)) = (&session.provider_id, &session.model)
                    {
                        self.model_selections
                            .insert(session.id, (provider_id.clone(), model.clone()));
                    }
                }

                for workspace in &mut self.workspaces {
                    workspace.columns.retain(|id| {
                        sessions.iter().any(|session| {
                            session.id == *id && session.workspace_id == workspace.id
                        })
                    });
                    if workspace
                        .selected
                        .is_some_and(|selected| !workspace.columns.contains(&selected))
                    {
                        workspace.selected = workspace.columns.first().copied();
                    }
                    if workspace.selected.is_none() {
                        workspace.selected = workspace.columns.first().copied();
                    }
                }

                self.sessions = sessions;
                let active = self.workspaces.get(self.active_workspace);
                let active_columns = active
                    .map(|workspace| workspace.columns.clone())
                    .unwrap_or_default();
                if self
                    .selected
                    .is_some_and(|selected| active_columns.contains(&selected))
                {
                    if let Some(workspace) = self.workspaces.get_mut(self.active_workspace) {
                        workspace.selected = self.selected;
                    }
                } else {
                    self.selected = active.and_then(|workspace| workspace.selected);
                }
                if self.selected.is_none() {
                    self.rename.clear();
                }
            }
            Err(err) => self.set_status(format!("failed to list sessions: {err}")),
        }
    }

    fn set_selected(&mut self, id: Option<Uuid>) {
        self.selected = id;
        if let Some(workspace) = self.workspaces.get_mut(self.active_workspace) {
            workspace.selected = id;
        }
    }

    fn current_workspace(&self) -> Option<&Workspace> {
        self.workspaces.get(self.active_workspace)
    }

    fn workspace_for_session(&self, id: Uuid) -> Option<&Workspace> {
        let workspace_id = self
            .sessions
            .iter()
            .find(|session| session.id == id)
            .and_then(|session| session.workspace_id.as_deref());
        self.workspaces
            .iter()
            .find(|workspace| workspace.id.as_deref() == workspace_id)
            .or_else(|| self.workspaces.get(self.active_workspace))
    }

    fn ensure_session_state(&mut self, id: Uuid, cx: &mut Context<Self>) {
        self.prompts.entry(id).or_default();
        self.scrolls.entry(id).or_insert_with(ScrollHandle::new);
        if !self.prompt_focuses.contains_key(&id) {
            let handle = if self.prompt_focuses.is_empty() {
                self.prompt_focus.clone()
            } else {
                cx.focus_handle()
            };
            self.prompt_focuses.insert(id, handle);
        }
        if !self.messages.contains_key(&id) {
            self.reload_messages_for(id);
        }
    }

    fn reload_messages_for(&mut self, id: Uuid) {
        match self.store.load_messages(id) {
            Ok(messages) => {
                self.messages.insert(id, Rc::new(messages));
            }
            Err(err) => self.set_status(format!("failed to load messages: {err}")),
        }
    }

    fn set_status(&mut self, message: String) {
        self.status = Some(message);
    }

    fn switch_workspace(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.workspaces.len() {
            return;
        }
        if index == self.active_workspace {
            if let Some(id) = self.selected {
                self.ensure_session_state(id, cx);
                self.focus_session_prompt(id, window, cx);
                cx.notify();
            }
            return;
        }
        self.active_workspace = index;
        self.show_config = false;
        self.open_model_menu = None;
        self.status = None;
        self.rename.clear();
        let selected = self
            .workspaces
            .get(index)
            .and_then(|workspace| workspace.selected);
        self.set_selected(selected);
        if let Some(id) = selected {
            self.ensure_session_state(id, cx);
            self.reload_messages_for(id);
            self.rename = self
                .sessions
                .iter()
                .find(|session| session.id == id)
                .and_then(|session| session.title.clone())
                .unwrap_or_default();
            if let Some(scroll) = self.scrolls.get(&id) {
                scroll.scroll_to_bottom();
            }
            if let Some(ix) = self
                .workspaces
                .get(index)
                .and_then(|workspace| workspace.columns.iter().position(|column| *column == id))
            {
                self.columns_scroll.scroll_to_item(ix);
            }
            self.focus_session_prompt(id, window, cx);
        }
        cx.notify();
    }

    fn refresh_model_choices(&mut self, cx: &mut Context<Self>) {
        match resolve_model_choices(&self.config, self.catalog.as_deref(), &self.global_args) {
            Ok(choices) => {
                self.model_choices = Rc::new(choices);
                let count = self.model_choices.len();
                let panel = self.config_panel.clone();
                panel.update(cx, |panel, cx| panel.set_model_count(count, cx));
            }
            Err(err) => self.set_status(format!("failed to resolve models: {err}")),
        }
    }

    fn selected_model(&self, id: Uuid) -> Option<&ModelChoice> {
        if let Some((provider_id, model)) = self.model_selections.get(&id)
            && let Some(choice) = self
                .model_choices
                .iter()
                .find(|choice| choice.provider_id == *provider_id && choice.model == *model)
        {
            return Some(choice);
        }
        self.model_choices.first()
    }

    fn toggle_model_menu(&mut self, id: Uuid, cx: &mut Context<Self>) {
        self.open_model_menu = if self.open_model_menu == Some(id) {
            None
        } else {
            Some(id)
        };
        cx.notify();
    }

    fn select_model(&mut self, id: Uuid, provider_id: &str, model: &str, cx: &mut Context<Self>) {
        match self
            .store
            .set_session_model(id, Some(provider_id), Some(model))
        {
            Ok(true) => {
                self.model_selections
                    .insert(id, (provider_id.to_string(), model.to_string()));
                self.errors.remove(&id);
                self.status = None;
            }
            Ok(false) => self.set_status(format!("session not found: {id}")),
            Err(err) => self.set_status(format!("failed to save model: {err}")),
        }
        self.open_model_menu = None;
        cx.notify();
    }

    fn focus_session_prompt(&self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = self.prompt_focuses.get(&id).cloned() {
            window.focus(&handle, cx);
        }
    }

    fn activate_column(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_session_state(id, cx);
        if self.selected != Some(id) {
            self.set_selected(Some(id));
            self.rename = self
                .sessions
                .iter()
                .find(|session| session.id == id)
                .and_then(|session| session.title.clone())
                .unwrap_or_default();
            self.status = None;
        }
        self.focus_session_prompt(id, window, cx);
        cx.notify();
    }

    fn select_session(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(workspace) = self.workspaces.get_mut(self.active_workspace)
            && !workspace.columns.contains(&id)
        {
            workspace.columns.push(id);
        }
        self.show_config = false;
        self.ensure_session_state(id, cx);
        self.set_selected(Some(id));
        self.rename = self
            .sessions
            .iter()
            .find(|session| session.id == id)
            .and_then(|session| session.title.clone())
            .unwrap_or_default();
        self.status = None;
        self.reload_messages_for(id);
        if let Some(scroll) = self.scrolls.get(&id) {
            scroll.scroll_to_bottom();
        }
        if let Some(ix) = self
            .workspaces
            .get(self.active_workspace)
            .and_then(|workspace| workspace.columns.iter().position(|column| *column == id))
        {
            self.columns_scroll.scroll_to_item(ix);
        }
        self.focus_session_prompt(id, window, cx);
        cx.notify();
    }

    fn close_column(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        if self.running.contains_key(&id) {
            self.set_status("cannot close a running agent".to_string());
            cx.notify();
            return;
        }
        let Some(pos) = self
            .workspaces
            .get(self.active_workspace)
            .and_then(|workspace| workspace.columns.iter().position(|column| *column == id))
        else {
            return;
        };
        let next = {
            let Some(workspace) = self.workspaces.get_mut(self.active_workspace) else {
                return;
            };
            workspace.columns.retain(|column| *column != id);
            workspace
                .columns
                .get(pos)
                .or_else(|| workspace.columns.last())
                .copied()
        };
        if self.open_model_menu == Some(id) {
            self.open_model_menu = None;
        }
        if self.selected == Some(id) {
            self.set_selected(next);
            self.status = None;
            match next {
                Some(next) => {
                    self.ensure_session_state(next, cx);
                    self.rename = self
                        .sessions
                        .iter()
                        .find(|session| session.id == next)
                        .and_then(|session| session.title.clone())
                        .unwrap_or_default();
                    self.reload_messages_for(next);
                    self.focus_session_prompt(next, window, cx);
                }
                None => {
                    self.rename.clear();
                }
            }
        }
        cx.notify();
    }

    fn move_column(&mut self, id: Uuid, delta: isize, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspaces.get_mut(self.active_workspace) else {
            return;
        };
        let Some(pos) = workspace.columns.iter().position(|column| *column == id) else {
            return;
        };
        let target = pos as isize + delta;
        if target < 0 || target as usize >= workspace.columns.len() {
            return;
        }
        workspace.columns.swap(pos, target as usize);
        cx.notify();
    }

    fn new_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let workspace_id = self
            .current_workspace()
            .and_then(|workspace| workspace.id.clone());
        match self
            .store
            .create_session_in_workspace(None, workspace_id.as_deref())
        {
            Ok(session) => {
                self.show_config = false;
                self.rename.clear();
                self.status = None;
                self.errors.remove(&session.id);
                self.refresh_sessions();
                self.set_selected(Some(session.id));
                self.ensure_session_state(session.id, cx);
                if let Some(ix) = self
                    .workspaces
                    .get(self.active_workspace)
                    .and_then(|workspace| {
                        workspace
                            .columns
                            .iter()
                            .position(|column| *column == session.id)
                    })
                {
                    self.columns_scroll.scroll_to_item(ix);
                }
                self.focus_session_prompt(session.id, window, cx);
            }
            Err(err) => self.set_status(format!("failed to create session: {err}")),
        }
        cx.notify();
    }

    fn delete_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected else {
            return;
        };
        if self.running.contains_key(&id) {
            self.set_status("cannot delete a running session".to_string());
            cx.notify();
            return;
        }
        match self.store.delete_session(id) {
            Ok(_) => {
                self.messages.remove(&id);
                self.prompts.remove(&id);
                self.prompt_focuses.remove(&id);
                self.scrolls.remove(&id);
                self.errors.remove(&id);
                if self.open_model_menu == Some(id) {
                    self.open_model_menu = None;
                }
                self.model_selections.remove(&id);
                if let Some(workspace) = self.workspaces.get_mut(self.active_workspace) {
                    workspace.columns.retain(|column| *column != id);
                }
                self.known_sessions.remove(&id);
                self.rename.clear();
                self.status = None;
                self.refresh_sessions();
                let next = self
                    .current_workspace()
                    .and_then(|workspace| workspace.columns.first().copied());
                self.set_selected(next);
                if let Some(next) = next {
                    self.ensure_session_state(next, cx);
                    self.rename = self
                        .sessions
                        .iter()
                        .find(|session| session.id == next)
                        .and_then(|session| session.title.clone())
                        .unwrap_or_default();
                    self.columns_scroll.scroll_to_item(0);
                    self.focus_session_prompt(next, window, cx);
                }
            }
            Err(err) => self.set_status(format!("failed to delete session: {err}")),
        }
        cx.notify();
    }

    fn rename_selected(&mut self, cx: &mut Context<Self>) {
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

    fn send_session(&mut self, session_id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        if self.running.contains_key(&session_id) {
            self.errors
                .insert(session_id, "this agent is already running".to_string());
            cx.notify();
            return;
        }
        let prompt = self
            .prompts
            .get(&session_id)
            .map(|value| value.trim().to_string())
            .unwrap_or_default();
        if prompt.is_empty() {
            return;
        }
        let Some(choice) = self.selected_model(session_id).cloned() else {
            self.errors.insert(
                session_id,
                "no model configured; add providers and models to genkai.json".to_string(),
            );
            cx.notify();
            return;
        };
        if choice.api_key.trim().is_empty() {
            self.errors.insert(
                session_id,
                format!("API key not set for provider: {}", choice.provider_name),
            );
            cx.notify();
            return;
        }

        self.prompts.insert(session_id, String::new());
        let title = self
            .sessions
            .iter()
            .find(|session| session.id == session_id)
            .and_then(|session| session.title.clone());
        if title.is_none() {
            let generated = title_from_prompt(&prompt);
            let _ = self.store.rename_session(session_id, generated.as_deref());
        }
        if self.selected == Some(session_id) {
            self.rename = self
                .sessions
                .iter()
                .find(|session| session.id == session_id)
                .and_then(|session| session.title.clone())
                .or_else(|| title_from_prompt(&prompt))
                .unwrap_or_default();
        }
        self.errors.remove(&session_id);
        self.refresh_sessions();
        self.ensure_session_state(session_id, cx);
        self.reload_messages_for(session_id);
        if let Some(scroll) = self.scrolls.get(&session_id) {
            scroll.scroll_to_bottom();
        }
        self.ensure_refresh_loop(window, cx);

        let api_key = choice.api_key;
        let base_url = choice.base_url;
        let model = choice.model;
        let (working_dir, project) = self
            .workspace_for_session(session_id)
            .map(|workspace| (workspace.working_dir.clone(), workspace.project.clone()))
            .unwrap_or_else(|| (PathBuf::from("."), None));
        let db_path = self.db_path.clone();

        let task = cx.spawn_in(window, async move |this, cx| {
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

            this.update_in(cx, |app, _window, cx| {
                app.running.remove(&session_id);
                app.refresh_sessions();
                match outcome {
                    Ok(_) => {
                        app.errors.remove(&session_id);
                    }
                    Err(err) => {
                        app.errors.insert(session_id, err);
                    }
                }
                app.reload_messages_for(session_id);
                if let Some(scroll) = app.scrolls.get(&session_id) {
                    scroll.scroll_to_bottom();
                }
                cx.notify();
            })
            .ok();
        });
        self.running.insert(session_id, task);
        cx.notify();
    }

    fn ensure_refresh_loop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.refresh_task.is_some() {
            return;
        }
        self.refresh_task = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(350))
                    .await;
                let alive = this
                    .update_in(cx, |app, _window, cx| {
                        if app.running.is_empty() {
                            app.refresh_task = None;
                            return false;
                        }
                        app.refresh_sessions();
                        let running_ids: Vec<Uuid> = app.running.keys().copied().collect();
                        for id in running_ids {
                            app.reload_messages_for(id);
                            if let Some(scroll) = app.scrolls.get(&id) {
                                scroll.scroll_to_bottom();
                            }
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !alive {
                    break;
                }
            }
        }));
    }

    fn focus_prompt_for(
        &mut self,
        id: Uuid,
        _: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected = Some(id);
        self.rename = self
            .sessions
            .iter()
            .find(|session| session.id == id)
            .and_then(|session| session.title.clone())
            .unwrap_or_default();
        self.status = None;
        self.ensure_session_state(id, cx);
        self.focus_session_prompt(id, window, cx);
        cx.notify();
    }

    fn focus_rename(&mut self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.rename_focus, cx);
        cx.notify();
    }

    fn on_prompt_key_for(
        &mut self,
        id: Uuid,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let keystroke = &event.keystroke;
        if should_submit(&keystroke.key, keystroke.modifiers.shift) {
            self.send_session(id, window, cx);
            return;
        }
        if is_paste_shortcut(
            &keystroke.key,
            keystroke.modifiers.control,
            keystroke.modifiers.platform,
        ) {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                self.prompts.entry(id).or_default().push_str(&text);
            }
            cx.notify();
            return;
        }
        if keystroke.key == "enter" {
            self.prompts.entry(id).or_default().push('\n');
            cx.notify();
            return;
        }
        if keystroke.key == "backspace" {
            backspace(self.prompts.entry(id).or_default());
            cx.notify();
            return;
        }
        if keystroke.modifiers.control || keystroke.modifiers.platform || keystroke.modifiers.alt {
            return;
        }
        if let Some(text) = keystroke.key_char.as_deref() {
            insert_char(self.prompts.entry(id).or_default(), text);
            cx.notify();
        }
    }

    fn on_rename_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if should_submit(&keystroke.key, keystroke.modifiers.shift) {
            self.rename_selected(cx);
            if let Some(id) = self.selected {
                self.focus_session_prompt(id, window, cx);
            }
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

    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_open = !self.sidebar_open;
        cx.notify();
    }

    fn open_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_config = true;
        let config = self.config.clone();
        let panel = self.config_panel.clone();
        panel.update(cx, |panel, cx| panel.open(&config, window, cx));
        cx.notify();
    }

    fn toggle_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.show_config {
            self.show_config = false;
            cx.notify();
        } else {
            self.open_config(window, cx);
        }
    }

    fn on_config_panel_event(&mut self, event: &ConfigPanelEvent, cx: &mut Context<Self>) {
        match event {
            ConfigPanelEvent::Closed => {
                self.show_config = false;
                cx.notify();
            }
            ConfigPanelEvent::ConfigSaved(config) => {
                self.config = config.clone();
                self.refresh_model_choices(cx);
                cx.notify();
            }
            ConfigPanelEvent::CatalogChanged(catalog) => {
                self.catalog = Some(catalog.clone());
                self.refresh_model_choices(cx);
                cx.notify();
            }
        }
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> Sidebar {
        let selected = self.selected;
        let active_workspace = self.current_workspace();
        let workspace_id = active_workspace.and_then(|workspace| workspace.id.clone());
        let workspace_name = active_workspace
            .map(|workspace| workspace.name.clone())
            .unwrap_or_else(|| "local".to_string());
        let sessions: Vec<SidebarSession> = self
            .sessions
            .iter()
            .filter(|session| session.workspace_id == workspace_id)
            .map(|session| {
                let id = session.id;
                let raw_id = id.to_string();
                SidebarSession {
                    id,
                    title: session
                        .title
                        .clone()
                        .unwrap_or_else(|| "(untitled)".to_string()),
                    short_id: raw_id[..8.min(raw_id.len())].to_string(),
                    running: self.running.contains_key(&id),
                    error: self.errors.contains_key(&id),
                }
            })
            .collect();
        let weak = cx.weak_entity();
        Sidebar::new(
            selected,
            workspace_name,
            sessions,
            self.running.len(),
            self.rename.clone(),
            self.status.clone(),
            self.show_config,
            self.model_choices.len(),
            self.db_path.display().to_string(),
            self.rename_focus.clone(),
        )
        .on_new_session({
            let weak = weak.clone();
            move |_, window, cx| {
                let _ = weak.update(cx, |app, cx| app.new_session(window, cx));
            }
        })
        .on_select_session({
            let weak = weak.clone();
            move |id, window, cx| {
                let _ = weak.update(cx, |app, cx| app.select_session(id, window, cx));
            }
        })
        .on_rename({
            let weak = weak.clone();
            move |_, _, cx| {
                let _ = weak.update(cx, |app, cx| app.rename_selected(cx));
            }
        })
        .on_delete({
            let weak = weak.clone();
            move |_, window, cx| {
                let _ = weak.update(cx, |app, cx| app.delete_selected(window, cx));
            }
        })
        .on_toggle_config({
            let weak = weak.clone();
            move |_, window, cx| {
                let _ = weak.update(cx, |app, cx| app.toggle_config(window, cx));
            }
        })
        .on_close({
            let weak = weak.clone();
            move |_, _, cx| {
                let _ = weak.update(cx, |app, cx| app.toggle_sidebar(cx));
            }
        })
        .on_rename_focus({
            let weak = weak.clone();
            move |event, window, cx| {
                let _ = weak.update(cx, |app, cx| app.focus_rename(event, window, cx));
            }
        })
        .on_rename_key({
            let weak = weak.clone();
            move |event, window, cx| {
                let _ = weak.update(cx, |app, cx| app.on_rename_key(event, window, cx));
            }
        })
    }

    fn render_workspace(&self, window: &Window, cx: &mut Context<Self>) -> WorkspaceView {
        let columns = self
            .current_workspace()
            .map(|workspace| workspace.columns.clone())
            .unwrap_or_default();
        let columns: Vec<gpui::AnyElement> = columns
            .iter()
            .enumerate()
            .filter_map(|(ix, id)| {
                let session = self.sessions.iter().find(|session| session.id == *id)?;
                Some(
                    self.render_session_column(ix, session, window, cx)
                        .into_any_element(),
                )
            })
            .collect();
        let workspaces: Vec<WorkspaceTab> = self
            .workspaces
            .iter()
            .enumerate()
            .map(|(ix, workspace)| WorkspaceTab {
                ix,
                name: workspace.name.clone(),
                active: ix == self.active_workspace,
            })
            .collect();
        let weak = cx.weak_entity();
        WorkspaceView::new(workspaces, columns, self.columns_scroll.clone())
            .on_switch_workspace({
                let weak = weak.clone();
                move |ix, window, cx| {
                    let _ = weak.update(cx, |app, cx| app.switch_workspace(ix, window, cx));
                }
            })
            .on_new_session({
                let weak = weak.clone();
                move |_, window, cx| {
                    let _ = weak.update(cx, |app, cx| app.new_session(window, cx));
                }
            })
    }

    fn render_session_column(
        &self,
        ix: usize,
        session: &Session,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> SessionColumn {
        let id = session.id;
        let is_selected = self.selected == Some(id);
        let is_running = self.running.contains_key(&id);
        let error = self.errors.get(&id).cloned();
        let title = session
            .title
            .clone()
            .unwrap_or_else(|| "New agent".to_string());
        let short_id = id.to_string();
        let short_id = short_id[..8.min(short_id.len())].to_string();
        let messages = self.messages.get(&id).cloned().unwrap_or_default();
        let prompt = self.prompts.get(&id).cloned().unwrap_or_default();
        let focus = self
            .prompt_focuses
            .get(&id)
            .cloned()
            .unwrap_or_else(|| self.prompt_focus.clone());
        let focused = focus.is_focused(window);
        let scroll = self
            .scrolls
            .get(&id)
            .cloned()
            .unwrap_or_else(ScrollHandle::new);
        let state = if is_running {
            "running"
        } else if error.is_some() {
            "failed"
        } else if is_selected {
            "selected"
        } else {
            "idle"
        };
        let marker_color = if is_running || is_selected {
            theme::ACCENT
        } else if error.is_some() {
            theme::ERROR
        } else {
            theme::MUTED
        };
        let current_model = self.selected_model(id).cloned();
        let model_choices = self.model_choices.clone();
        let menu_open = self.open_model_menu == Some(id);
        let weak = cx.weak_entity();

        SessionColumn::new(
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
        )
        .on_activate({
            let weak = weak.clone();
            move |_, window, cx| {
                let _ = weak.update(cx, |app, cx| app.activate_column(id, window, cx));
            }
        })
        .on_select_title({
            let weak = weak.clone();
            move |_, window, cx| {
                let _ = weak.update(cx, |app, cx| app.select_session(id, window, cx));
            }
        })
        .on_move_left({
            let weak = weak.clone();
            move |_, _, cx| {
                let _ = weak.update(cx, |app, cx| app.move_column(id, -1, cx));
            }
        })
        .on_move_right({
            let weak = weak.clone();
            move |_, _, cx| {
                let _ = weak.update(cx, |app, cx| app.move_column(id, 1, cx));
            }
        })
        .on_close({
            let weak = weak.clone();
            move |_, window, cx| {
                let _ = weak.update(cx, |app, cx| app.close_column(id, window, cx));
            }
        })
        .on_prompt_mouse_down({
            let weak = weak.clone();
            move |event, window, cx| {
                let _ = weak.update(cx, |app, cx| app.focus_prompt_for(id, event, window, cx));
            }
        })
        .on_prompt_key({
            let weak = weak.clone();
            move |event, window, cx| {
                let _ = weak.update(cx, |app, cx| app.on_prompt_key_for(id, event, window, cx));
            }
        })
        .on_send({
            let weak = weak.clone();
            move |_, window, cx| {
                let _ = weak.update(cx, |app, cx| app.send_session(id, window, cx));
            }
        })
        .on_toggle_model_menu({
            let weak = weak.clone();
            move |_, _, cx| {
                let _ = weak.update(cx, |app, cx| app.toggle_model_menu(id, cx));
            }
        })
        .on_select_model({
            let weak = weak.clone();
            move |provider_id: String, model: String, _, cx| {
                let _ = weak.update(cx, |app, cx| app.select_model(id, &provider_id, &model, cx));
            }
        })
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_client_corner_radii(gpui::Corners::all(px(WINDOW_RADIUS)));
        let working_dir = self
            .current_workspace()
            .map(|workspace| workspace.working_dir.display().to_string())
            .unwrap_or_default();

        let weak = cx.weak_entity();
        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(WINDOW_RADIUS))
            .bg(color(theme::WINDOW_BG))
            .text_color(color(theme::TEXT))
            .text_sm()
            .child(
                Titlebar::new(working_dir)
                    .sidebar_open(self.sidebar_open)
                    .on_toggle_sidebar(move |_, _, cx| {
                        let _ = weak.update(cx, |app, cx| app.toggle_sidebar(cx));
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .overflow_hidden()
                    .when(self.sidebar_open, |this| {
                        this.child(self.render_sidebar(cx))
                    })
                    .child(if self.show_config {
                        self.config_panel.clone().into_any_element()
                    } else {
                        self.render_workspace(window, cx).into_any_element()
                    }),
            )
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_turn(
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
