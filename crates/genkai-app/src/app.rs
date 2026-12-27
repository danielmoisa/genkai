use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use cli::{
    config::{
        ModelChoice, config_write_path, load_dotenv, open_store, provider_api_key,
        resolve_db_path, resolve_model_choices, resolve_model_choices_with,
    },
    messages::title_from_prompt,
};
use genkai::{
    Agent, ChatClient,
    domain::{config::Config, project::ProjectConfig, provider::provider_base_url},
};
use gpui::{
    Context, Entity, Render, ScrollHandle, ScrollStrategy, Subscription, Task, Window, div,
    prelude::*, px, size,
};
use gpui_kit::component::{
    VirtualListScrollHandle, h_virtual_list, v_virtual_list,
    input::{InputEvent, InputState, TextareaState},
};
use memory::{SessionStore, chat::ChatMessage, session::Session};
use uuid::Uuid;

use crate::{
    components::{SessionColumn, Sidebar, SidebarSession, Titlebar, WorkspaceTab, WorkspaceView},
    config_panel::{ConfigPanel, ConfigPanelEvent},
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
    model_choices: Rc<Vec<ModelChoice>>,
    model_selections: HashMap<Uuid, (String, String)>,
    open_model_menu: Option<Uuid>,
    store: SessionStore,
    sessions: Vec<Session>,
    known_sessions: HashSet<Uuid>,
    selected: Option<Uuid>,
    session_versions: HashMap<Uuid, (i64, u64)>,
    messages_versions: HashMap<Uuid, (i64, u64)>,
    visible_columns: HashSet<Uuid>,
    last_reloaded: Vec<Uuid>,
    messages: HashMap<Uuid, Rc<Vec<ChatMessage>>>,
    prompts: HashMap<Uuid, Entity<TextareaState>>,
    prompt_subscriptions: HashMap<Uuid, Subscription>,
    scrolls: HashMap<Uuid, ScrollHandle>,
    rename: Entity<InputState>,
    _rename_subscription: Subscription,
    running: HashMap<Uuid, Task<()>>,
    errors: HashMap<Uuid, String>,
    status: Option<String>,
    columns_scroll: VirtualListScrollHandle,
    refresh_task: Option<Task<()>>,
    models_request_id: u64,
    models_task: Option<Task<()>>,
}

impl AppView {
    pub fn new(
        global: cli::args::GlobalArgs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Self, String> {
        let config =
            cli::config::load_config(global.config.as_deref()).map_err(|err| err.to_string())?;
        let current_dir = std::env::current_dir()
            .map_err(|err| format!("failed to read current directory: {err}"))?;
        let (workspaces, active_workspace) =
            build_workspaces(&config, global.project.as_deref(), current_dir)?;
        let db_path = resolve_db_path(&global);
        let config_path = config_write_path(global.config.as_deref());
        let store = open_store(&global).map_err(|err| err.to_string())?;
        let model_choices = Rc::new(
            resolve_model_choices(&config, &global).map_err(|err| err.to_string())?,
        );
        let model_count = model_choices.len();
        let rename = cx.new(|cx| InputState::new(window, cx).placeholder("Rename..."));
        let rename_subscription =
            cx.subscribe_in(&rename, window, |app, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    app.rename_selected(window, cx);
                    if let Some(id) = app.selected {
                        app.focus_session_prompt(id, window, cx);
                    }
                }
            });
        let config_panel = cx.new(|cx| {
            ConfigPanel::new(
                config.clone(),
                config_path,
                model_count,
                window,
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
            model_choices,
            model_selections: HashMap::new(),
            open_model_menu: None,
            store,
            sessions: Vec::new(),
            known_sessions: HashSet::new(),
            selected: None,
            session_versions: HashMap::new(),
            messages_versions: HashMap::new(),
            visible_columns: HashSet::new(),
            last_reloaded: Vec::new(),
            messages: HashMap::new(),
            prompts: HashMap::new(),
            prompt_subscriptions: HashMap::new(),
            scrolls: HashMap::new(),
            rename,
            _rename_subscription: rename_subscription,
            running: HashMap::new(),
            errors: HashMap::new(),
            status: None,
            columns_scroll: VirtualListScrollHandle::new(),
            refresh_task: None,
            models_request_id: 0,
            models_task: None,
        };
        app.refresh_sessions(window, cx);
        app.refresh_model_choices(cx);
        let selected = app
            .workspaces
            .get(app.active_workspace)
            .and_then(|workspace| workspace.selected);
        if let Some(id) = selected {
            app.selected = Some(id);
            let title = app
                .sessions
                .iter()
                .find(|session| session.id == id)
                .and_then(|session| session.title.clone())
                .unwrap_or_default();
            app.set_rename(&title, window, cx);
            app.focus_session_prompt(id, window, cx);
        }
        Ok(app)
    }

    fn refresh_sessions(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.last_reloaded.clear();
        let mut sessions = match self.store.list_sessions() {
            Ok(sessions) => sessions,
            Err(err) => {
                self.set_status(format!("failed to list sessions: {err}"));
                return false;
            }
        };
        let counts = self.store.message_counts().unwrap_or_default();

        let known_workspaces: HashSet<String> = self
            .workspaces
            .iter()
            .filter_map(|workspace| workspace.id.clone())
            .collect();
        for session in &sessions {
            if let Some(workspace_id) = session.workspace_id.as_deref()
                && !known_workspaces.contains(workspace_id)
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
        sessions.sort_by_key(|session| previous.get(&session.id).copied().unwrap_or(usize::MAX));

        let workspace_ids: HashMap<Option<String>, usize> = self
            .workspaces
            .iter()
            .enumerate()
            .map(|(ix, workspace)| (workspace.id.clone(), ix))
            .collect();
        let session_workspaces: HashMap<Uuid, Option<String>> = sessions
            .iter()
            .map(|session| (session.id, session.workspace_id.clone()))
            .collect();

        let mut reloaded = false;
        for session in &sessions {
            if self.known_sessions.insert(session.id)
                && let Some(ix) = workspace_ids.get(&session.workspace_id)
            {
                self.workspaces[*ix].columns.push(session.id);
            }
            if let (Some(provider_id), Some(model)) = (&session.provider_id, &session.model) {
                self.model_selections
                    .insert(session.id, (provider_id.clone(), model.clone()));
            }
            let version = (session.updated_at, counts.get(&session.id).copied().unwrap_or(0));
            let changed = self
                .session_versions
                .get(&session.id)
                .is_some_and(|known| *known != version);
            self.session_versions.insert(session.id, version);
            let visible = self.visible_columns.contains(&session.id);
            if changed
                && (visible || self.selected == Some(session.id))
                && self.messages.contains_key(&session.id)
            {
                self.reload_messages_for(session.id);
                self.last_reloaded.push(session.id);
                reloaded = true;
            }
        }

        for workspace in &mut self.workspaces {
            workspace.columns.retain(|id| {
                session_workspaces.get(id).is_some_and(|workspace_id| *workspace_id == workspace.id)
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

        let changed = reloaded || self.sessions != sessions;
        self.sessions = sessions;
        let previous_selected = self.selected;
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
            self.set_rename("", window, cx);
        }
        if let Some(id) = self.selected {
            self.ensure_session_state(id, window, cx);
        }
        changed || previous_selected != self.selected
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

    fn ensure_session_state(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        self.scrolls.entry(id).or_insert_with(ScrollHandle::new);
        if !self.prompts.contains_key(&id) {
            let prompt = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .placeholder("Send a prompt to this agent...")
                    .auto_grow(1, 6)
                    .submit_on_enter(true)
            });
            let subscription = cx.subscribe_in(
                &prompt,
                window,
                move |app, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        app.send_session(id, window, cx);
                    }
                },
            );
            self.prompts.insert(id, prompt);
            self.prompt_subscriptions.insert(id, subscription);
        }
        if !self.messages.contains_key(&id) {
            self.reload_messages_for(id);
        }
    }

    fn set_rename(&self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        let rename = self.rename.clone();
        rename.update(cx, |state, cx| {
            state.set_value(value.to_string(), window, cx)
        });
    }

    fn reload_messages_for(&mut self, id: Uuid) {
        match self.store.load_messages(id) {
            Ok(messages) => {
                self.messages.insert(id, Rc::new(messages));
                if let Some(version) = self.session_versions.get(&id).copied() {
                    self.messages_versions.insert(id, version);
                }
            }
            Err(err) => self.set_status(format!("failed to load messages: {err}")),
        }
    }

    fn ensure_column_data(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_session_state(id, window, cx);
        let stale = self
            .session_versions
            .get(&id)
            .is_some_and(|version| self.messages_versions.get(&id) != Some(version));
        if stale {
            self.reload_messages_for(id);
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
                self.ensure_session_state(id, window, cx);
                self.focus_session_prompt(id, window, cx);
                cx.notify();
            }
            return;
        }
        self.active_workspace = index;
        self.show_config = false;
        self.open_model_menu = None;
        self.status = None;
        self.visible_columns.clear();
        self.set_rename("", window, cx);
        let selected = self
            .workspaces
            .get(index)
            .and_then(|workspace| workspace.selected);
        self.set_selected(selected);
        if let Some(id) = selected {
            self.ensure_session_state(id, window, cx);
            self.reload_messages_for(id);
            let title = self
                .sessions
                .iter()
                .find(|session| session.id == id)
                .and_then(|session| session.title.clone())
                .unwrap_or_default();
            self.set_rename(&title, window, cx);
            if let Some(scroll) = self.scrolls.get(&id) {
                scroll.scroll_to_bottom();
            }
            if let Some(ix) = self
                .workspaces
                .get(index)
                .and_then(|workspace| workspace.columns.iter().position(|column| *column == id))
            {
                self.columns_scroll
                    .scroll_to_item(ix, ScrollStrategy::Nearest);
            }
            self.focus_session_prompt(id, window, cx);
        }
        cx.notify();
    }

    fn refresh_model_choices(&mut self, cx: &mut Context<Self>) {
        self.models_request_id += 1;
        let request_id = self.models_request_id;
        load_dotenv();
        match resolve_model_choices(&self.config, &self.global_args) {
            Ok(choices) => {
                self.model_choices = Rc::new(choices);
                let count = self.model_choices.len();
                let panel = self.config_panel.clone();
                panel.update(cx, |panel, cx| panel.set_model_count(count, cx));
            }
            Err(err) => self.set_status(format!("failed to resolve models: {err}")),
        }

        let targets: Vec<(String, String, String)> = self
            .config
            .providers
            .iter()
            .filter_map(|provider| {
                let id = provider.id.trim().to_string();
                if id.is_empty() {
                    return None;
                }
                let base_url = provider_base_url(&id, provider.base_url.as_deref())?;
                let mut api_key =
                    provider_api_key(&id, provider.api_key_env.as_deref(), &base_url);
                if api_key.trim().is_empty() {
                    api_key = self.global_args.api_key.clone().unwrap_or_default();
                }
                if api_key.trim().is_empty() {
                    return None;
                }
                Some((id, base_url, api_key))
            })
            .collect();

        if targets.is_empty() {
            self.models_task = None;
            cx.notify();
            return;
        }

        self.models_task = Some(cx.spawn(async move |this, cx| {
            let fetched = cx
                .background_spawn(async move {
                    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    else {
                        return HashMap::new();
                    };
                    runtime.block_on(async move {
                        let mut fetched: HashMap<String, Vec<String>> = HashMap::new();
                        for (id, base_url, api_key) in targets {
                            if let Ok(models) =
                                ChatClient::new(api_key, base_url).list_models().await
                            {
                                fetched.insert(id, models);
                            }
                        }
                        fetched
                    })
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.models_request_id != request_id {
                    return;
                }
                match resolve_model_choices_with(&app.config, &app.global_args, &fetched) {
                    Ok(choices) => {
                        app.model_choices = Rc::new(choices);
                        let count = app.model_choices.len();
                        app.config_panel
                            .update(cx, |panel, cx| panel.set_model_count(count, cx));
                        cx.notify();
                    }
                    Err(err) => {
                        app.set_status(format!("failed to resolve models: {err}"))
                    }
                }
            });
        }));
        cx.notify();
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
        if let Some(prompt) = self.prompts.get(&id).cloned() {
            prompt.update(cx, |state, cx| state.focus(window, cx));
        }
    }

    fn activate_column(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_session_state(id, window, cx);
        if self.selected != Some(id) {
            self.set_selected(Some(id));
            let title = self
                .sessions
                .iter()
                .find(|session| session.id == id)
                .and_then(|session| session.title.clone())
                .unwrap_or_default();
            self.set_rename(&title, window, cx);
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
        self.ensure_session_state(id, window, cx);
        self.set_selected(Some(id));
        let title = self
            .sessions
            .iter()
            .find(|session| session.id == id)
            .and_then(|session| session.title.clone())
            .unwrap_or_default();
        self.set_rename(&title, window, cx);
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
            self.columns_scroll
                .scroll_to_item(ix, ScrollStrategy::Nearest);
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
                    self.ensure_session_state(next, window, cx);
                    let title = self
                        .sessions
                        .iter()
                        .find(|session| session.id == next)
                        .and_then(|session| session.title.clone())
                        .unwrap_or_default();
                    self.set_rename(&title, window, cx);
                    self.reload_messages_for(next);
                    self.focus_session_prompt(next, window, cx);
                }
                None => {
                    self.set_rename("", window, cx);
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
                self.set_rename("", window, cx);
                self.status = None;
                self.errors.remove(&session.id);
                self.refresh_sessions(window, cx);
                self.set_selected(Some(session.id));
                self.ensure_session_state(session.id, window, cx);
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
                    self.columns_scroll
                        .scroll_to_item(ix, ScrollStrategy::Nearest);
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
                self.prompt_subscriptions.remove(&id);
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
                self.set_rename("", window, cx);
                self.status = None;
                self.refresh_sessions(window, cx);
                let next = self
                    .current_workspace()
                    .and_then(|workspace| workspace.columns.first().copied());
                self.set_selected(next);
                if let Some(next) = next {
                    self.ensure_session_state(next, window, cx);
                    let title = self
                        .sessions
                        .iter()
                        .find(|session| session.id == next)
                        .and_then(|session| session.title.clone())
                        .unwrap_or_default();
                    self.set_rename(&title, window, cx);
                    self.columns_scroll
                        .scroll_to_item(0, ScrollStrategy::Nearest);
                    self.focus_session_prompt(next, window, cx);
                }
            }
            Err(err) => self.set_status(format!("failed to delete session: {err}")),
        }
        cx.notify();
    }

    fn rename_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected else {
            return;
        };
        let title = self.rename.read(cx).value().trim().to_string();
        if title.is_empty() {
            self.set_status("title cannot be empty".to_string());
            cx.notify();
            return;
        }
        match self.store.rename_session(id, Some(&title)) {
            Ok(true) => {
                self.status = None;
                self.refresh_sessions(window, cx);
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
            .map(|state| {
                let value = state.read(cx).value();
                value.trim().to_string()
            })
            .unwrap_or_default();
        if prompt.is_empty() {
            return;
        }
        let Some(choice) = self.selected_model(session_id).cloned() else {
            self.errors.insert(
                session_id,
                "no model available; pick a model in this session or check provider settings"
                    .to_string(),
            );
            cx.notify();
            return;
        };
        if choice.api_key.trim().is_empty() {
            self.errors.insert(
                session_id,
                format!(
                    "API key not set for provider: {}. Add its key to .env.",
                    choice.provider_name
                ),
            );
            cx.notify();
            return;
        }

        if let Some(prompt) = self.prompts.get(&session_id).cloned() {
            prompt.update(cx, |state, cx| {
                state.set_value("", window, cx);
                state.focus(window, cx);
            });
        }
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
            let title = self
                .sessions
                .iter()
                .find(|session| session.id == session_id)
                .and_then(|session| session.title.clone())
                .or_else(|| title_from_prompt(&prompt))
                .unwrap_or_default();
            self.set_rename(&title, window, cx);
        }
        self.errors.remove(&session_id);
        self.refresh_sessions(window, cx);
        self.ensure_session_state(session_id, window, cx);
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

            this.update_in(cx, |app, window, cx| {
                app.running.remove(&session_id);
                app.refresh_sessions(window, cx);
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
                    .update_in(cx, |app, window, cx| {
                        if app.running.is_empty() {
                            app.refresh_task = None;
                            return false;
                        }
                        let changed = app.refresh_sessions(window, cx);
                        let reloaded = std::mem::take(&mut app.last_reloaded);
                        for id in reloaded {
                            if let Some(scroll) = app.scrolls.get(&id) {
                                scroll.scroll_to_bottom();
                            }
                        }
                        if changed {
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !alive {
                    break;
                }
            }
        }));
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
        }
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> Sidebar {
        let selected = self.selected;
        let active_workspace = self.current_workspace();
        let workspace_id = active_workspace.and_then(|workspace| workspace.id.clone());
        let workspace_name = active_workspace
            .map(|workspace| workspace.name.clone())
            .unwrap_or_else(|| "local".to_string());
        let sessions: Rc<Vec<SidebarSession>> = Rc::new(
            self.sessions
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
                .collect(),
        );
        let session_count = sessions.len();
        let session_list = if sessions.is_empty() {
            None
        } else {
            let rows = sessions.clone();
            let item_sizes = Rc::new(vec![size(px(0.), px(58.)); session_count]);
            Some(
                v_virtual_list(
                    cx.entity(),
                    "sidebar-sessions",
                    item_sizes,
                    move |app, range: std::ops::Range<usize>, _window, cx| {
                        range
                            .filter_map(|ix| {
                                let session = rows.get(ix)?;
                                Some(app.render_sidebar_row(ix, session, selected, cx))
                            })
                            .collect::<Vec<_>>()
                    },
                )
                .into_any_element(),
            )
        };
        let weak = cx.weak_entity();
        Sidebar::new(
            selected,
            workspace_name,
            session_count,
            session_list,
            self.running.len(),
            self.rename.clone(),
            self.status.clone(),
            self.show_config,
            self.model_choices.len(),
            self.db_path.display().to_string(),
        )
        .on_new_session({
            let weak = weak.clone();
            move |_, window, cx| {
                let _ = weak.update(cx, |app, cx| app.new_session(window, cx));
            }
        })
        .on_rename({
            let weak = weak.clone();
            move |_, window, cx| {
                let _ = weak.update(cx, |app, cx| app.rename_selected(window, cx));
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
    }

    fn render_sidebar_row(
        &self,
        ix: usize,
        session: &SidebarSession,
        selected: Option<Uuid>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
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
        let weak = cx.weak_entity();
        div()
            .id(("session", ix))
            .w_full()
            .h_full()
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
            .on_click(move |_, window, cx| {
                let _ = weak.update(cx, |app, cx| app.select_session(id, window, cx));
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
            .into_any_element()
    }

    fn render_workspace(&self, window: &mut Window, cx: &mut Context<Self>) -> WorkspaceView {
        let column_ids = self
            .current_workspace()
            .map(|workspace| workspace.columns.clone())
            .unwrap_or_default();
        let columns = if column_ids.is_empty() {
            None
        } else {
            let sidebar = if self.sidebar_open { 350.0 } else { 0.0 };
            let available = (f32::from(window.viewport_size().width) - sidebar).max(500.0);
            let width = px((available / column_ids.len() as f32).max(500.0));
            let item_sizes = Rc::new(vec![size(width, px(0.)); column_ids.len()]);
            let ids = column_ids.clone();
            let view = h_virtual_list(
                cx.entity(),
                "workspace-columns",
                item_sizes,
                move |app, range: std::ops::Range<usize>, window, cx| {
                    app.visible_columns = range
                        .clone()
                        .filter_map(|ix| ids.get(ix).copied())
                        .collect();
                    range
                        .filter_map(|ix| {
                            let id = *ids.get(ix)?;
                            app.ensure_column_data(id, window, cx);
                            let session = app
                                .sessions
                                .iter()
                                .find(|session| session.id == id)?;
                            let prompt = app.prompts.get(&id).cloned()?;
                            Some(
                                app.render_session_column(ix, session, prompt, cx)
                                    .into_any_element(),
                            )
                        })
                        .collect::<Vec<_>>()
                },
            )
            .track_scroll(&self.columns_scroll);
            Some(view.into_any_element())
        };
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
        let view_id = cx.entity_id();
        WorkspaceView::new(workspaces, columns, self.columns_scroll.clone(), view_id)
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
        prompt: Entity<TextareaState>,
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
