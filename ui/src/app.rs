use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
    time::Duration,
};

use cli::{
    config::{
        ModelChoice, config_write_path, db_catalog_path, open_store, resolve_db_path,
        resolve_model_choices,
    },
    messages::{render_message, title_from_prompt},
};
use genkai::{
    Agent,
    catalog::ModelCatalog,
    domain::{
        config::{Config, ProviderConfig},
        project::ProjectConfig,
    },
};
use gpui::{
    Context, CursorStyle, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, Render,
    ScrollHandle, Task, Window, div, prelude::*, px, rgb,
};
use memory::{SessionStore, chat::ChatMessage, session::Session};
use uuid::Uuid;

use crate::{
    input::{backspace, insert_char, is_paste_shortcut, should_submit, visible_messages},
    workspace::{Workspace, build_workspaces},
};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConfigField {
    ProviderId,
    Name,
    BaseUrl,
    ApiKey,
    Models,
}

impl ConfigField {
    fn id(self) -> &'static str {
        match self {
            Self::ProviderId => "config-provider-id",
            Self::Name => "config-name",
            Self::BaseUrl => "config-base-url",
            Self::ApiKey => "config-api-key",
            Self::Models => "config-models",
        }
    }
}

#[derive(Debug, Clone, Default)]
struct ProviderForm {
    provider_id: String,
    name: String,
    base_url: String,
    api_key: String,
    models: String,
}

impl ProviderForm {
    fn from_provider(provider: &ProviderConfig) -> Self {
        Self {
            provider_id: provider.id.clone(),
            name: provider.name.clone().unwrap_or_default(),
            base_url: provider.base_url.clone().unwrap_or_default(),
            api_key: provider.api_key.clone(),
            models: provider.models.join(", "),
        }
    }

    fn apply_to(&self, provider: &mut ProviderConfig) {
        provider.id = self.provider_id.trim().to_string();
        provider.name = non_empty(&self.name);
        provider.base_url = non_empty(&self.base_url);
        provider.api_key = self.api_key.trim().to_string();
        provider.models = self
            .models
            .split(',')
            .map(str::trim)
            .filter(|model| !model.is_empty())
            .map(str::to_string)
            .collect();
    }

    fn field_mut(&mut self, field: ConfigField) -> &mut String {
        match field {
            ConfigField::ProviderId => &mut self.provider_id,
            ConfigField::Name => &mut self.name,
            ConfigField::BaseUrl => &mut self.base_url,
            ConfigField::ApiKey => &mut self.api_key,
            ConfigField::Models => &mut self.models,
        }
    }
}

fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

pub struct AppView {
    config: Config,
    global_args: cli::args::GlobalArgs,
    workspaces: Vec<Workspace>,
    active_workspace: usize,
    db_path: PathBuf,
    config_path: PathBuf,
    show_config: bool,
    config_draft: Config,
    selected_provider: Option<usize>,
    provider_form: ProviderForm,
    config_error: Option<String>,
    config_status: Option<String>,
    config_provider_id_focus: FocusHandle,
    config_name_focus: FocusHandle,
    config_base_url_focus: FocusHandle,
    config_api_key_focus: FocusHandle,
    config_models_focus: FocusHandle,
    catalog: Option<ModelCatalog>,
    catalog_task: Option<Task<()>>,
    model_choices: Vec<ModelChoice>,
    model_selections: HashMap<Uuid, (String, String)>,
    open_model_menu: Option<Uuid>,
    store: SessionStore,
    sessions: Vec<Session>,
    known_sessions: HashSet<Uuid>,
    selected: Option<Uuid>,
    messages: HashMap<Uuid, Vec<ChatMessage>>,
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
        let catalog = ModelCatalog::load_cache(&catalog_path, Duration::from_secs(24 * 60 * 60));
        let model_choices = resolve_model_choices(&config, catalog.as_ref(), &global)
            .map_err(|err| err.to_string())?;

        let mut app = Self {
            config,
            global_args: global,
            workspaces,
            active_workspace,
            db_path,
            config_path,
            show_config: false,
            config_draft: Config::default(),
            selected_provider: None,
            provider_form: ProviderForm::default(),
            config_error: None,
            config_status: None,
            config_provider_id_focus: cx.focus_handle(),
            config_name_focus: cx.focus_handle(),
            config_base_url_focus: cx.focus_handle(),
            config_api_key_focus: cx.focus_handle(),
            config_models_focus: cx.focus_handle(),
            catalog,
            catalog_task: None,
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
        app.catalog_task = Some(cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_spawn(async move {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .ok()?;
                    let catalog = runtime.block_on(async { ModelCatalog::fetch().await.ok() })?;
                    let _ = catalog.save_cache(&catalog_path);
                    Some(catalog)
                })
                .await;
            if let Some(catalog) = loaded {
                this.update(cx, |app, cx| {
                    app.catalog = Some(catalog);
                    app.refresh_model_choices();
                    cx.notify();
                })
                .ok();
            }
        }));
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
                self.messages.insert(id, messages);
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

    fn refresh_model_choices(&mut self) {
        match resolve_model_choices(&self.config, self.catalog.as_ref(), &self.global_args) {
            Ok(choices) => self.model_choices = choices,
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

    fn provider_focus_ref(&self, field: ConfigField) -> &FocusHandle {
        match field {
            ConfigField::ProviderId => &self.config_provider_id_focus,
            ConfigField::Name => &self.config_name_focus,
            ConfigField::BaseUrl => &self.config_base_url_focus,
            ConfigField::ApiKey => &self.config_api_key_focus,
            ConfigField::Models => &self.config_models_focus,
        }
    }

    fn focus_config_field(
        &mut self,
        field: ConfigField,
        _: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let handle = self.provider_focus_ref(field).clone();
        window.focus(&handle, cx);
        cx.notify();
    }

    fn on_config_field_key(
        &mut self,
        field: ConfigField,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) {
        let keystroke = &event.keystroke;
        if is_paste_shortcut(
            &keystroke.key,
            keystroke.modifiers.control,
            keystroke.modifiers.platform,
        ) {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                self.provider_form
                    .field_mut(field)
                    .push_str(&text.replace(['\n', '\r'], " "));
            }
            cx.notify();
            return;
        }
        if keystroke.key == "backspace" {
            backspace(self.provider_form.field_mut(field));
            cx.notify();
            return;
        }
        if keystroke.modifiers.control || keystroke.modifiers.platform || keystroke.modifiers.alt {
            return;
        }
        if let Some(text) = keystroke.key_char.as_deref() {
            insert_char(self.provider_form.field_mut(field), text);
            cx.notify();
        }
    }

    fn load_provider_form(&mut self) {
        let form = self
            .selected_provider
            .and_then(|ix| self.config_draft.providers.get(ix))
            .map(ProviderForm::from_provider)
            .unwrap_or_default();
        self.provider_form = form;
    }

    fn commit_provider_form(&mut self) {
        let Some(ix) = self.selected_provider else {
            return;
        };
        let form = self.provider_form.clone();
        if let Some(provider) = self.config_draft.providers.get_mut(ix) {
            form.apply_to(provider);
        }
    }

    fn open_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_config = true;
        self.config_draft = self.config.clone();
        self.config_error = None;
        self.config_status = None;
        self.selected_provider = (!self.config_draft.providers.is_empty()).then_some(0);
        self.load_provider_form();
        let handle = self.provider_focus_ref(ConfigField::ProviderId).clone();
        window.focus(&handle, cx);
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

    fn select_provider_editor(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_provider_form();
        if ix >= self.config_draft.providers.len() {
            return;
        }
        self.selected_provider = Some(ix);
        self.load_provider_form();
        self.config_error = None;
        self.config_status = None;
        let handle = self.provider_focus_ref(ConfigField::ProviderId).clone();
        window.focus(&handle, cx);
        cx.notify();
    }

    fn add_provider(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_provider_form();
        let ix = self.config_draft.providers.len();
        self.config_draft.providers.push(ProviderConfig {
            id: String::new(),
            name: None,
            api_key: String::new(),
            base_url: None,
            models: Vec::new(),
        });
        self.selected_provider = Some(ix);
        self.provider_form = ProviderForm::default();
        self.config_error = None;
        self.config_status = None;
        let handle = self.provider_focus_ref(ConfigField::ProviderId).clone();
        window.focus(&handle, cx);
        cx.notify();
    }

    fn delete_provider(&mut self, cx: &mut Context<Self>) {
        let Some(ix) = self.selected_provider else {
            return;
        };
        if ix >= self.config_draft.providers.len() {
            return;
        }
        self.config_draft.providers.remove(ix);
        self.selected_provider = if self.config_draft.providers.is_empty() {
            None
        } else {
            Some(ix.min(self.config_draft.providers.len() - 1))
        };
        self.load_provider_form();
        self.config_error = None;
        self.config_status = None;
        cx.notify();
    }

    fn save_providers(&mut self, cx: &mut Context<Self>) {
        self.commit_provider_form();
        if let Some(ix) = self
            .config_draft
            .providers
            .iter()
            .position(|provider| provider.id.trim().is_empty())
        {
            self.config_error = Some(format!("Provider {} needs an id", ix + 1));
            self.config_status = None;
            cx.notify();
            return;
        }
        let mut seen = HashSet::new();
        if let Some(duplicate) = self
            .config_draft
            .providers
            .iter()
            .map(|provider| provider.id.trim().to_string())
            .find(|id| !seen.insert(id.clone()))
        {
            self.config_error = Some(format!("Duplicate provider id: {duplicate}"));
            self.config_status = None;
            cx.notify();
            return;
        }
        let json = match serde_json::to_string_pretty(&self.config_draft) {
            Ok(json) => json,
            Err(err) => {
                self.config_error = Some(format!("failed to serialize config: {err}"));
                self.config_status = None;
                cx.notify();
                return;
            }
        };
        let write = (|| -> Result<(), String> {
            if let Some(parent) = self
                .config_path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
            {
                fs::create_dir_all(parent)
                    .map_err(|err| format!("failed to create {}: {err}", parent.display()))?;
            }
            fs::write(&self.config_path, format!("{json}\n"))
                .map_err(|err| format!("failed to write {}: {err}", self.config_path.display()))
        })();
        if let Err(err) = write {
            self.config_error = Some(err);
            self.config_status = None;
            cx.notify();
            return;
        }
        self.config = self.config_draft.clone();
        self.refresh_model_choices();
        self.config_error = None;
        self.config_status = Some(format!("Saved providers to {}", self.config_path.display()));
        cx.notify();
    }

    fn render_config_field(
        &self,
        label: &str,
        hint: &str,
        value: &str,
        field: ConfigField,
        focus: &FocusHandle,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let focused = focus.is_focused(window);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .text_color(color(MUTED))
                    .child(label.to_string()),
            )
            .child(
                div()
                    .id(field.id())
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(color(INPUT_BG))
                    .border_1()
                    .border_color(color(if focused { ACCENT } else { BORDER }))
                    .cursor(CursorStyle::IBeam)
                    .track_focus(focus)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event, window, cx| {
                            this.focus_config_field(field, event, window, cx)
                        }),
                    )
                    .on_key_down(cx.listener(move |this, event, _, cx| {
                        this.on_config_field_key(field, event, cx)
                    }))
                    .child(if value.is_empty() {
                        div()
                            .text_xs()
                            .text_color(color(MUTED))
                            .child(hint.to_string())
                    } else {
                        div().text_xs().text_color(color(TEXT)).child(format!(
                            "{}{}",
                            value,
                            if focused { "▌" } else { "" }
                        ))
                    }),
            )
            .into_any_element()
    }

    fn render_config_panel(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let providers = self.config_draft.providers.clone();
        let selected = self.selected_provider;
        let form = self.provider_form.clone();
        let error = self.config_error.clone();
        let status = self.config_status.clone();
        let config_path = self.config_path.display().to_string();
        let model_count = self.model_choices.len();

        div()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(38.))
                    .flex_none()
                    .px_4()
                    .bg(color(SIDEBAR_BG))
                    .border_b_1()
                    .border_color(color(BORDER))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(color(TEXT))
                                    .child("Providers & models"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(color(MUTED))
                                    .child(format!("{model_count} models available")),
                            ),
                    )
                    .child(
                        div()
                            .id("close-config")
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .bg(color(SELECTED_BG))
                            .text_xs()
                            .text_color(color(TEXT))
                            .cursor_pointer()
                            .hover(|style| style.bg(color(HOVER_BG)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_config = false;
                                cx.notify();
                            }))
                            .child("Done"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .child(
                        div()
                            .w(px(240.))
                            .h_full()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .p_3()
                            .border_r_1()
                            .border_color(color(BORDER))
                            .child(
                                div()
                                    .id("provider-list")
                                    .flex_1()
                                    .min_h(px(0.))
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .overflow_y_scroll()
                                    .when(providers.is_empty(), |this| {
                                        this.child(
                                            div()
                                                .text_xs()
                                                .text_color(color(MUTED))
                                                .child("No providers configured"),
                                        )
                                    })
                                    .children(providers.iter().enumerate().map(
                                        |(ix, provider)| {
                                            let active = selected == Some(ix);
                                            let id_label = if provider.id.trim().is_empty() {
                                                "(new provider)".to_string()
                                            } else {
                                                provider.id.clone()
                                            };
                                            let label = provider
                                                .name
                                                .clone()
                                                .filter(|name| !name.trim().is_empty())
                                                .unwrap_or(id_label);
                                            let model_label = if provider.models.is_empty() {
                                                "catalog models".to_string()
                                            } else {
                                                format!("{} models", provider.models.len())
                                            };
                                            div()
                                                .id(("provider-item", ix))
                                                .px_2()
                                                .py_2()
                                                .rounded_md()
                                                .cursor_pointer()
                                                .bg(color(if active {
                                                    SELECTED_BG
                                                } else {
                                                    SIDEBAR_BG
                                                }))
                                                .hover(|style| style.bg(color(HOVER_BG)))
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.select_provider_editor(ix, window, cx)
                                                    },
                                                ))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_col()
                                                        .gap_1()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(color(if active {
                                                                    TEXT
                                                                } else {
                                                                    MUTED
                                                                }))
                                                                .text_ellipsis()
                                                                .child(label),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(color(MUTED))
                                                                .text_ellipsis()
                                                                .child(model_label),
                                                        ),
                                                )
                                        },
                                    )),
                            )
                            .child(
                                div()
                                    .id("add-provider")
                                    .px_2()
                                    .py_2()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(color(BORDER))
                                    .text_xs()
                                    .text_color(color(ACCENT))
                                    .cursor_pointer()
                                    .hover(|style| style.bg(color(HOVER_BG)))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.add_provider(window, cx);
                                    }))
                                    .child("+ Add provider"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(color(MUTED))
                                    .text_ellipsis()
                                    .child(config_path),
                            ),
                    )
                    .child(
                        div()
                            .id("config-form")
                            .flex_1()
                            .min_w(px(0.))
                            .h_full()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .p_4()
                            .overflow_y_scroll()
                            .when_some(error, |this, error| {
                                this.child(
                                    div()
                                        .px_3()
                                        .py_2()
                                        .rounded_md()
                                        .bg(color("#4a2a1e"))
                                        .text_color(color(ERROR))
                                        .text_xs()
                                        .child(error),
                                )
                            })
                            .when_some(status, |this, status| {
                                this.child(
                                    div()
                                        .px_3()
                                        .py_2()
                                        .rounded_md()
                                        .bg(color(SELECTED_BG))
                                        .text_color(color(ACCENT))
                                        .text_xs()
                                        .child(status),
                                )
                            })
                            .when(selected.is_none(), |this| {
                                this.child(
                                    div()
                                        .text_sm()
                                        .text_color(color(MUTED))
                                        .child("Add a provider to configure models."),
                                )
                            })
                            .when(selected.is_some(), |this| {
                                this.child(self.render_config_field(
                                    "Provider ID",
                                    "openrouter, ollama, or a custom id",
                                    &form.provider_id,
                                    ConfigField::ProviderId,
                                    &self.config_provider_id_focus,
                                    window,
                                    cx,
                                ))
                                .child(self.render_config_field(
                                    "Display name (optional)",
                                    "OpenRouter",
                                    &form.name,
                                    ConfigField::Name,
                                    &self.config_name_focus,
                                    window,
                                    cx,
                                ))
                                .child(self.render_config_field(
                                    "Base URL (optional)",
                                    "filled from models.dev catalog or provider default",
                                    &form.base_url,
                                    ConfigField::BaseUrl,
                                    &self.config_base_url_focus,
                                    window,
                                    cx,
                                ))
                                .child(self.render_config_field(
                                    "API key (optional if env var is set)",
                                    "sk-...",
                                    &form.api_key,
                                    ConfigField::ApiKey,
                                    &self.config_api_key_focus,
                                    window,
                                    cx,
                                ))
                                .child(self.render_config_field(
                                    "Models (comma separated, empty uses catalog)",
                                    "anthropic/claude-sonnet-4, openai/gpt-4.1",
                                    &form.models,
                                    ConfigField::Models,
                                    &self.config_models_focus,
                                    window,
                                    cx,
                                ))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .pt_2()
                                        .child(
                                            div()
                                                .id("save-providers")
                                                .px_3()
                                                .py_2()
                                                .rounded_md()
                                                .bg(color(ACCENT))
                                                .text_color(color("#1a1714"))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_xs()
                                                .cursor_pointer()
                                                .hover(|style| style.bg(color("#e39a66")))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.save_providers(cx);
                                                }))
                                                .child("Save"),
                                        )
                                        .child(
                                            div()
                                                .id("delete-provider")
                                                .px_3()
                                                .py_2()
                                                .rounded_md()
                                                .border_1()
                                                .border_color(color(BORDER))
                                                .text_xs()
                                                .text_color(color(ERROR))
                                                .cursor_pointer()
                                                .hover(|style| style.bg(color("#4a2a1e")))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.delete_provider(cx);
                                                }))
                                                .child("Delete provider"),
                                        ),
                                )
                            }),
                    ),
            )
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
                    .child(div().text_xs().text_color(color(MUTED)).child("·"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(MUTED))
                            .text_ellipsis()
                            .child(
                                self.current_workspace()
                                    .map(|workspace| workspace.working_dir.display().to_string())
                                    .unwrap_or_default(),
                            ),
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
        let active_workspace = self.current_workspace();
        let workspace_id = active_workspace.and_then(|workspace| workspace.id.clone());
        let workspace_name = active_workspace
            .map(|workspace| workspace.name.clone())
            .unwrap_or_else(|| "local".to_string());
        let sessions: Vec<Session> = self
            .sessions
            .iter()
            .filter(|session| session.workspace_id == workspace_id)
            .cloned()
            .collect();
        let running: Vec<Uuid> = self.running.keys().copied().collect();
        let errored: Vec<Uuid> = self.errors.keys().copied().collect();
        let running_count = running.len();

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
                            .text_ellipsis()
                            .child(workspace_name),
                    )
                    .child(div().child(if running_count > 0 {
                        format!("{} sessions · {running_count} running", sessions.len())
                    } else {
                        format!("{} sessions", sessions.len())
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
                        let is_running = running.contains(&id);
                        let has_error = errored.contains(&id);
                        let marker_color = if is_running || is_selected {
                            ACCENT
                        } else if has_error {
                            ERROR
                        } else {
                            MUTED
                        };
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
                                                TEXT
                                            } else {
                                                MUTED
                                            }))
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(color(if has_error {
                                                ERROR
                                            } else {
                                                MUTED
                                            }))
                                            .child(if is_running {
                                                format!("{short_id} · running")
                                            } else if has_error {
                                                format!("{short_id} · failed")
                                            } else {
                                                short_id.to_string()
                                            }),
                                    ),
                            )
                    })),
            )
            .when(self.selected.is_some(), |this| {
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .pt_2()
                        .border_t_1()
                        .border_color(color(BORDER))
                        .child(
                            div()
                                .id("rename-input")
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .bg(color(INPUT_BG))
                                .border_1()
                                .border_color(color(BORDER))
                                .text_xs()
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
                                .flex()
                                .items_center()
                                .gap_2()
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
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.rename_selected(cx)),
                                        )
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
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.delete_selected(window, cx)
                                        }))
                                        .child("Delete"),
                                ),
                        ),
                )
            })
            .when_some(self.status.clone(), |this, status| {
                this.child(
                    div()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(color("#4a2a1e"))
                        .text_color(color(ERROR))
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
                    .border_color(color(BORDER))
                    .child(
                        div()
                            .id("open-config")
                            .px_2()
                            .py_2()
                            .rounded_md()
                            .border_1()
                            .border_color(color(BORDER))
                            .text_xs()
                            .text_color(color(if self.show_config { ACCENT } else { TEXT }))
                            .cursor_pointer()
                            .hover(|style| style.bg(color(HOVER_BG)))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_config(window, cx);
                            }))
                            .child("⚙ Providers & models"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(MUTED))
                            .text_ellipsis()
                            .child(format!("{} models configured", self.model_choices.len())),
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

    fn render_workspace(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let columns = self
            .current_workspace()
            .map(|workspace| workspace.columns.clone())
            .unwrap_or_default();
        let sessions: Vec<Session> = columns
            .iter()
            .filter_map(|id| {
                self.sessions
                    .iter()
                    .find(|session| session.id == *id)
                    .cloned()
            })
            .collect();
        let workspaces: Vec<(usize, String, bool)> = self
            .workspaces
            .iter()
            .enumerate()
            .map(|(ix, workspace)| (ix, workspace.name.clone(), ix == self.active_workspace))
            .collect();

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
                    .bg(color(SIDEBAR_BG))
                    .border_b_1()
                    .border_color(color(BORDER))
                    .children(workspaces.into_iter().map(|(ix, name, active)| {
                        div()
                            .id(("workspace-tab", ix))
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .text_xs()
                            .cursor_pointer()
                            .bg(color(if active { SELECTED_BG } else { INPUT_BG }))
                            .border_1()
                            .border_color(color(if active { ACCENT } else { BORDER }))
                            .text_color(color(if active { TEXT } else { MUTED }))
                            .hover(|style| style.bg(color(HOVER_BG)).text_color(color(TEXT)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.switch_workspace(ix, window, cx);
                            }))
                            .child(name)
                    }))
                    .when(self.workspaces.len() == 1, |this| {
                        this.child(div().ml_2().text_xs().text_color(color(MUTED)))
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
                    .track_scroll(&self.columns_scroll)
                    .when(sessions.is_empty(), |this| {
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
                                        .text_color(color(TEXT))
                                        .child("No open agents"),
                                )
                                .child(
                                    div().text_xs().text_color(color(MUTED)).child(
                                        "Open a session from the sidebar or start a new agent.",
                                    ),
                                )
                                .child(
                                    div()
                                        .id("empty-new-session")
                                        .px_3()
                                        .py_2()
                                        .rounded_md()
                                        .bg(color(ACCENT))
                                        .text_color(color("#1a1714"))
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .cursor_pointer()
                                        .hover(|style| style.bg(color("#e39a66")))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.new_session(window, cx)
                                        }))
                                        .child("+ New agent"),
                                ),
                        )
                    })
                    .children(
                        sessions.iter().enumerate().map(|(ix, session)| {
                            self.render_session_column(ix, session, window, cx)
                        }),
                    ),
            )
    }

    fn render_session_column(
        &self,
        ix: usize,
        session: &Session,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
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
            ACCENT
        } else if error.is_some() {
            ERROR
        } else {
            MUTED
        };
        div()
            .id(("column", ix))
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(500.))
            .h_full()
            .border_r_1()
            .border_color(color(BORDER))
            .when(is_selected, |this| this.bg(color("#26221f")))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.activate_column(id, window, cx);
                }),
            )
            .child(
                div()
                    .id(("column-header", ix))
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_3()
                    .py_2()
                    .bg(color(PANEL_BG))
                    .border_b_1()
                    .border_color(color(BORDER))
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
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_session(id, window, cx);
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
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
                                    .flex_none()
                                    .text_xs()
                                    .text_color(color(MUTED))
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
                            .text_color(color(MUTED))
                            .cursor_pointer()
                            .hover(|style| style.bg(color(SELECTED_BG)).text_color(color(TEXT)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.move_column(id, -1, cx);
                            }))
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
                            .text_color(color(MUTED))
                            .cursor_pointer()
                            .hover(|style| style.bg(color(SELECTED_BG)).text_color(color(TEXT)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.move_column(id, 1, cx);
                            }))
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
                            .text_color(color(MUTED))
                            .cursor_pointer()
                            .hover(|style| style.bg(color("#4a2a1e")).text_color(color(ERROR)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_column(id, window, cx);
                            }))
                            .child("✕"),
                    ),
            )
            .child(
                div()
                    .id(("messages", ix))
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .flex()
                    .flex_col()
                    .gap_4()
                    .p_4()
                    .when(messages.is_empty(), |this| {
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
                    .children(visible_messages(&messages).map(render_message_bubble)),
            )
            .child(
                self.render_column_composer(
                    ix, id, &prompt, &focus, focused, error, is_running, cx,
                ),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_column_composer(
        &self,
        ix: usize,
        id: Uuid,
        prompt: &str,
        focus: &FocusHandle,
        focused: bool,
        error: Option<String>,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let current_model = self.selected_model(id).cloned();
        let model_label = current_model
            .as_ref()
            .map(ModelChoice::label)
            .unwrap_or_else(|| "No model configured".to_string());
        let menu_open = self.open_model_menu == Some(id);
        let model_choices = self.model_choices.clone();

        div()
            .flex()
            .flex_col()
            .gap_2()
            .px_3()
            .pt_3()
            .pb_2()
            .border_t_1()
            .border_color(color(BORDER))
            .bg(color(PANEL_BG))
            .when(menu_open, |this| {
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
                        .bg(color(INPUT_BG))
                        .border_1()
                        .border_color(color(BORDER))
                        .when(model_choices.is_empty(), |this| {
                            this.child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .text_xs()
                                    .text_color(color(MUTED))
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
                            div()
                                .id(("model-option", mi))
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .cursor_pointer()
                                .when(is_current, |style| style.bg(color(SELECTED_BG)))
                                .hover(|style| style.bg(color(HOVER_BG)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.select_model(id, &provider_id, &model, cx);
                                }))
                                .child(
                                    div()
                                        .flex_none()
                                        .text_xs()
                                        .text_color(color(if is_current { ACCENT } else { MUTED }))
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
                                                .text_color(color(TEXT))
                                                .text_ellipsis()
                                                .child(choice.label()),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(color(MUTED))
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
                    .bg(color(INPUT_BG))
                    .border_1()
                    .border_color(color(BORDER))
                    .cursor_pointer()
                    .hover(|style| style.bg(color(HOVER_BG)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_model_menu(id, cx);
                    }))
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(color(MUTED))
                            .child("model"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_xs()
                            .text_ellipsis()
                            .text_color(color(if current_model.is_some() { TEXT } else { ERROR }))
                            .child(model_label),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(color(MUTED))
                            .child(if menu_open { "▴" } else { "▾" }),
                    ),
            )
            .when_some(error, |this, error| {
                this.child(
                    div()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(color("#4a2a1e"))
                        .text_color(color(ERROR))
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
                    .bg(color(INPUT_BG))
                    .border_1()
                    .border_color(color(if focused { ACCENT } else { BORDER }))
                    .child(
                        div()
                            .id(("prompt-input", ix))
                            .flex_1()
                            .min_w(px(0.))
                            .min_h(px(24.))
                            .max_h(px(160.))
                            .overflow_y_scroll()
                            .cursor(CursorStyle::IBeam)
                            .track_focus(focus)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event, window, cx| {
                                    this.focus_prompt_for(id, event, window, cx)
                                }),
                            )
                            .on_key_down(cx.listener(move |this, event, window, cx| {
                                this.on_prompt_key_for(id, event, window, cx)
                            }))
                            .child(if prompt.is_empty() {
                                div()
                                    .text_color(color(MUTED))
                                    .child("Send a prompt to this agent...")
                            } else {
                                div().text_color(color(TEXT)).child(format!(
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
                            .bg(color(if busy { "#3a342d" } else { ACCENT }))
                            .text_color(color(if busy { MUTED } else { "#1a1714" }))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_xs()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.send_session(id, window, cx)
                            }))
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
                    .text_color(color(MUTED))
                    .child("Enter to send · Shift+Enter newline"),
            )
            .into_any_element()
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
                    .child(if self.show_config {
                        self.render_config_panel(window, cx).into_any_element()
                    } else {
                        self.render_workspace(window, cx).into_any_element()
                    }),
            )
    }
}

fn render_message_bubble(message: &ChatMessage) -> impl IntoElement {
    let text = render_message(message);

    match message {
        ChatMessage::User { .. } => div().flex().justify_end().child(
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_form_round_trips_provider() {
        let provider = ProviderConfig {
            id: "openrouter".to_string(),
            name: Some("OpenRouter".to_string()),
            api_key: "key".to_string(),
            base_url: Some("https://example.test/v1".to_string()),
            models: vec!["model-a".to_string(), "model-b".to_string()],
        };
        let form = ProviderForm::from_provider(&provider);
        let mut updated = provider.clone();
        form.apply_to(&mut updated);
        assert_eq!(updated, provider);
    }

    #[test]
    fn provider_form_trims_and_splits_models() {
        let form = ProviderForm {
            provider_id: "  ollama  ".to_string(),
            name: "  ".to_string(),
            base_url: " http://localhost:11434/v1 ".to_string(),
            api_key: " key ".to_string(),
            models: " qwen2.5-coder:7b, , llama3 ".to_string(),
        };
        let mut provider = ProviderConfig {
            id: String::new(),
            name: None,
            api_key: String::new(),
            base_url: None,
            models: Vec::new(),
        };
        form.apply_to(&mut provider);
        assert_eq!(provider.id, "ollama");
        assert_eq!(provider.name, None);
        assert_eq!(
            provider.base_url.as_deref(),
            Some("http://localhost:11434/v1")
        );
        assert_eq!(provider.api_key, "key");
        assert_eq!(provider.models, vec!["qwen2.5-coder:7b", "llama3"]);
    }
}
