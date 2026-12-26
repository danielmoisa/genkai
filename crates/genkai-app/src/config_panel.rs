use std::{collections::HashSet, fs, path::PathBuf};

use cli::config::{load_dotenv, provider_api_key, provider_key_env_name};
use genkai::{
    ChatClient,
    domain::{
        config::{Config, ProviderConfig},
        provider::{ProviderPreset, provider_base_url},
    },
};
use gpui::{
    App, Context, Entity, EventEmitter, Render, Subscription, Task, Window, div, prelude::*, px,
    uniform_list,
};
use gpui_kit::component::{
    Sizable,
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState},
};

use crate::{
    provider_config::{ProviderForm, non_empty, parse_models},
    theme::{self, color},
};

pub enum ConfigPanelEvent {
    Closed,
    ConfigSaved(Config),
}

#[derive(Debug, Clone)]
struct PresetRow {
    id: String,
    name: String,
    base_url: String,
}

pub struct ConfigPanel {
    config_draft: Config,
    config_path: PathBuf,
    selected_provider: Option<usize>,
    preset_selection: Option<PresetRow>,
    preset_rows: Vec<PresetRow>,
    config_error: Option<String>,
    config_status: Option<String>,
    provider_id: Entity<InputState>,
    name: Entity<InputState>,
    base_url: Entity<InputState>,
    models: Entity<InputState>,
    model_search: Entity<InputState>,
    _model_search_subscription: Subscription,
    fetched_models: Vec<String>,
    filtered_models: Vec<String>,
    models_loading: bool,
    models_error: Option<String>,
    models_status: Option<String>,
    models_task: Option<Task<()>>,
    model_count: usize,
}

impl EventEmitter<ConfigPanelEvent> for ConfigPanel {}

impl ConfigPanel {
    pub fn new(
        config: Config,
        config_path: PathBuf,
        model_count: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let provider_id = cx.new(|cx| {
            InputState::new(window, cx).placeholder("openrouter, ollama, or a custom id")
        });
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("OpenRouter"));
        let base_url = cx.new(|cx| {
            InputState::new(window, cx).placeholder("filled from provider preset when empty")
        });
        let models = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Fetch models or type ids, comma separated")
        });
        let model_search = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search models from /models...")
        });
        let model_search_subscription = cx.subscribe_in(
            &model_search,
            window,
            |panel: &mut Self, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    panel.rebuild_filtered_models(cx);
                    cx.notify();
                }
            },
        );
        let mut preset_rows: Vec<PresetRow> = ProviderPreset::ALL
            .into_iter()
            .map(|preset| {
                let spec = preset.spec();
                PresetRow {
                    id: spec.id.to_string(),
                    name: spec.name.to_string(),
                    base_url: spec.base_url.to_string(),
                }
            })
            .collect();
        preset_rows.push(PresetRow {
            id: String::new(),
            name: "Custom provider".to_string(),
            base_url: String::new(),
        });
        let mut panel = Self {
            config_draft: Config::default(),
            config_path,
            selected_provider: None,
            preset_selection: None,
            preset_rows,
            config_error: None,
            config_status: None,
            provider_id,
            name,
            base_url,
            models,
            model_search,
            _model_search_subscription: model_search_subscription,
            fetched_models: Vec::new(),
            filtered_models: Vec::new(),
            models_loading: false,
            models_error: None,
            models_status: None,
            models_task: None,
            model_count,
        };
        panel.config_draft = config;
        panel
    }

    pub fn set_model_count(&mut self, count: usize, cx: &mut Context<Self>) {
        if self.model_count != count {
            self.model_count = count;
            cx.notify();
        }
    }

    pub fn open(&mut self, config: &Config, window: &mut Window, cx: &mut Context<Self>) {
        load_dotenv();
        self.config_draft = config.clone();
        self.config_error = None;
        self.config_status = None;
        self.selected_provider = (!self.config_draft.providers.is_empty()).then_some(0);
        self.preset_selection = None;
        self.fetched_models.clear();
        self.filtered_models.clear();
        self.models_error = None;
        self.models_status = None;
        self.models_loading = false;
        self.model_search
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.load_provider_form(window, cx);
        self.provider_id
            .update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn rebuild_filtered_models(&mut self, cx: &App) {
        let search = self.model_search.read(cx).value().trim().to_ascii_lowercase();
        if search.is_empty() {
            self.filtered_models = self.fetched_models.clone();
        } else {
            self.filtered_models = self
                .fetched_models
                .iter()
                .filter(|model| model.to_ascii_lowercase().contains(&search))
                .cloned()
                .collect();
        }
    }

    fn read_provider_form(&self, cx: &App) -> ProviderForm {
        ProviderForm {
            provider_id: self.provider_id.read(cx).value().to_string(),
            name: self.name.read(cx).value().to_string(),
            base_url: self.base_url.read(cx).value().to_string(),
            models: self.models.read(cx).value().to_string(),
        }
    }

    fn write_provider_form(
        &self,
        form: &ProviderForm,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.provider_id.update(cx, |state, cx| {
            state.set_value(form.provider_id.clone(), window, cx)
        });
        self.name.update(cx, |state, cx| {
            state.set_value(form.name.clone(), window, cx)
        });
        self.base_url.update(cx, |state, cx| {
            state.set_value(form.base_url.clone(), window, cx)
        });
        self.models.update(cx, |state, cx| {
            state.set_value(form.models.clone(), window, cx)
        });
    }

    fn load_provider_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let form = self
            .selected_provider
            .and_then(|ix| self.config_draft.providers.get(ix))
            .map(ProviderForm::from_provider)
            .unwrap_or_default();
        self.write_provider_form(&form, window, cx);
    }

    fn commit_provider_form(&mut self, cx: &App) {
        let Some(ix) = self.selected_provider else {
            return;
        };
        let form = self.read_provider_form(cx);
        if let Some(provider) = self.config_draft.providers.get_mut(ix) {
            form.apply_to(provider);
        }
    }

    fn select_provider_editor(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_provider_form(cx);
        if ix >= self.config_draft.providers.len() {
            return;
        }
        self.selected_provider = Some(ix);
        self.preset_selection = None;
        self.fetched_models.clear();
        self.filtered_models.clear();
        self.models_error = None;
        self.models_status = None;
        self.load_provider_form(window, cx);
        self.config_error = None;
        self.config_status = None;
        self.provider_id
            .update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn select_preset(&mut self, row: PresetRow, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_provider_form(cx);
        self.config_error = None;
        self.config_status = None;
        self.fetched_models.clear();
        self.filtered_models.clear();
        self.models_error = None;
        self.models_status = None;
        if !row.id.is_empty()
            && let Some(ix) = self
                .config_draft
                .providers
                .iter()
                .position(|provider| provider.id == row.id)
        {
            self.selected_provider = Some(ix);
            self.preset_selection = None;
            self.load_provider_form(window, cx);
        } else {
            self.selected_provider = None;
            self.preset_selection = Some(row.clone());
            let form = ProviderForm {
                provider_id: row.id,
                name: row.name,
                base_url: row.base_url,
                models: String::new(),
            };
            self.write_provider_form(&form, window, cx);
        }
        self.provider_id
            .update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn add_selected_preset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.preset_selection.clone() else {
            return;
        };
        let form = self.read_provider_form(cx);
        let provider_id = form.provider_id.trim().to_string();
        if provider_id.is_empty() {
            self.config_error = Some("Provider ID is required".to_string());
            self.config_status = None;
            cx.notify();
            return;
        }
        if self
            .config_draft
            .providers
            .iter()
            .any(|provider| provider.id == provider_id)
        {
            self.config_error = Some(format!("Provider already exists: {provider_id}"));
            self.config_status = None;
            cx.notify();
            return;
        }
        let mut provider = ProviderConfig {
            id: row.id,
            name: non_empty(&row.name),
            api_key_env: None,
            base_url: non_empty(&row.base_url),
            models: Vec::new(),
        };
        form.apply_to(&mut provider);
        let env_name = provider_key_env_name(&provider.id, provider.api_key_env.as_deref());
        let ix = self.config_draft.providers.len();
        self.config_draft.providers.push(provider);
        self.selected_provider = Some(ix);
        self.preset_selection = None;
        self.fetched_models.clear();
        self.filtered_models.clear();
        self.models_error = None;
        self.models_status = None;
        self.load_provider_form(window, cx);
        self.config_error = None;
        self.config_status = Some(format!(
            "Added {provider_id}. Put its API key in .env as {env_name}, fetch models, then Save."
        ));
        cx.notify();
    }

    fn delete_provider(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        self.preset_selection = None;
        self.fetched_models.clear();
        self.filtered_models.clear();
        self.models_error = None;
        self.models_status = None;
        self.load_provider_form(window, cx);
        self.provider_id
            .update(cx, |state, cx| state.focus(window, cx));
        self.config_error = None;
        self.config_status = None;
        cx.notify();
    }

    fn fetch_models(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        load_dotenv();
        self.commit_provider_form(cx);
        let form = self.read_provider_form(cx);
        let provider_id = form.provider_id.trim().to_string();
        if provider_id.is_empty() {
            self.models_error = Some("Provider ID is required to fetch models".to_string());
            self.models_status = None;
            cx.notify();
            return;
        }
        let Some(base_url) = provider_base_url(&provider_id, Some(&form.base_url)) else {
            self.models_error = Some("Base URL is required to fetch models".to_string());
            self.models_status = None;
            cx.notify();
            return;
        };
        let api_key_env = self
            .selected_provider
            .and_then(|ix| self.config_draft.providers.get(ix))
            .and_then(|provider| provider.api_key_env.clone());
        let api_key = provider_api_key(&provider_id, api_key_env.as_deref(), &base_url);

        self.model_search
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.fetched_models.clear();
        self.filtered_models.clear();
        self.models_loading = true;
        self.models_error = None;
        self.models_status = None;
        cx.notify();

        self.models_task = Some(cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_spawn(async move {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|err| err.to_string())?;
                    runtime.block_on(async move {
                        ChatClient::new(api_key, base_url)
                            .list_models()
                            .await
                            .map_err(|err| err.to_string())
                    })
                })
                .await;
            this.update(cx, |panel, cx| {
                panel.models_loading = false;
                match loaded {
                    Ok(models) if models.is_empty() => {
                        panel.models_error = Some(
                            "Provider returned no models. Type model ids by hand.".to_string(),
                        );
                    }
                    Ok(models) => {
                        let count = models.len();
                        panel.fetched_models = models;
                        panel.rebuild_filtered_models(cx);
                        panel.models_status =
                            Some(format!("Loaded {count} models from /models. Click to add."));
                    }
                    Err(err) => {
                        panel.models_error = Some(format!("Fetch models failed: {err}"));
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn toggle_model(&mut self, model: &str, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.models.read(cx).value().to_string();
        let mut list = parse_models(&current);
        if let Some(pos) = list.iter().position(|candidate| candidate == model) {
            list.remove(pos);
        } else {
            list.push(model.to_string());
        }
        self.models.update(cx, |state, cx| {
            state.set_value(list.join(", "), window, cx)
        });
        cx.notify();
    }

    fn save_providers(&mut self, cx: &mut Context<Self>) {
        self.commit_provider_form(cx);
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
        self.config_error = None;
        self.config_status = Some(format!("Saved providers to {}", self.config_path.display()));
        cx.emit(ConfigPanelEvent::ConfigSaved(self.config_draft.clone()));
        cx.notify();
    }

    fn render_config_field(&self, label: &str, input: &Entity<InputState>) -> gpui::AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .text_color(color(theme::MUTED))
                    .child(label.to_string()),
            )
            .child(Input::new(input).small().w_full())
            .into_any_element()
    }

    fn render_preset_row(row: PresetRow, cx: &mut Context<Self>) -> gpui::AnyElement {
        let id_label = if row.id.is_empty() {
            "custom id and base URL".to_string()
        } else {
            row.id.clone()
        };
        let name = row.name.clone();
        div()
            .id(format!("preset-provider-{}", row.id))
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .h(px(40.))
            .w_full()
            .px_2()
            .rounded_md()
            .cursor_pointer()
            .hover(|style| style.bg(color(theme::HOVER_BG)))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.select_preset(row.clone(), window, cx);
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(theme::TEXT))
                            .text_ellipsis()
                            .child(name),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(theme::MUTED))
                            .text_ellipsis()
                            .child(id_label),
                    ),
            )
            .into_any_element()
    }

    fn render_model_row(
        model: String,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let label = model.clone();
        div()
            .id(format!("fetched-model-{model}"))
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .h(px(30.))
            .w_full()
            .px_2()
            .rounded_md()
            .cursor_pointer()
            .when(selected, |this| this.bg(color(theme::SELECTED_BG)))
            .hover(|style| style.bg(color(theme::HOVER_BG)))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.toggle_model(&model, window, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .text_xs()
                    .text_color(color(if selected {
                        theme::TEXT
                    } else {
                        theme::MUTED
                    }))
                    .text_ellipsis()
                    .child(label),
            )
            .when(selected, |this| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(color(theme::ACCENT))
                        .child("Added"),
                )
            })
            .into_any_element()
    }
}

impl Render for ConfigPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected_provider;
        let has_preset_selection = self.preset_selection.is_some();
        let has_selection = selected.is_some() || has_preset_selection;
        let error = self.config_error.clone();
        let status = self.config_status.clone();
        let config_path = self.config_path.display().to_string();
        let model_count = self.model_count;
        let preset_count = self.preset_rows.len();
        let filtered_count = self.filtered_models.len();
        let fetched_count = self.fetched_models.len();
        let models_loading = self.models_loading;
        let models_error = self.models_error.clone();
        let models_status = self.models_status.clone();
        let provider_id_value = self.provider_id.read(cx).value().to_string();
        let api_key_env = selected
            .and_then(|ix| self.config_draft.providers.get(ix))
            .and_then(|provider| provider.api_key_env.clone());
        let env_name = provider_key_env_name(&provider_id_value, api_key_env.as_deref());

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
                    .bg(color(theme::SIDEBAR_BG))
                    .border_b_1()
                    .border_color(color(theme::BORDER))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(color(theme::TEXT))
                                    .child("Providers"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(color(theme::MUTED))
                                    .child(format!("{model_count} models available")),
                            ),
                    )
                    .child(
                        Button::new("close-config")
                            .label("Done")
                            .small()
                            .secondary()
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.emit(ConfigPanelEvent::Closed);
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .child(
                        div()
                            .w(px(300.))
                            .h_full()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .p_3()
                            .border_r_1()
                            .border_color(color(theme::BORDER))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(color(theme::MUTED))
                                    .child("CONFIGURED"),
                            )
                            .child(
                                div()
                                    .id("provider-list")
                                    .flex_1()
                                    .min_h(px(80.))
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .overflow_y_scroll()
                                    .when(self.config_draft.providers.is_empty(), |this| {
                                        this.child(
                                            div()
                                                .text_xs()
                                                .text_color(color(theme::MUTED))
                                                .child("No providers configured"),
                                        )
                                    })
                                    .children(self.config_draft.providers.iter().enumerate().map(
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
                                                "no models yet".to_string()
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
                                                    theme::SELECTED_BG
                                                } else {
                                                    theme::SIDEBAR_BG
                                                }))
                                                .hover(|style| style.bg(color(theme::HOVER_BG)))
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
                                                                    theme::TEXT
                                                                } else {
                                                                    theme::MUTED
                                                                }))
                                                                .text_ellipsis()
                                                                .child(label),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(color(theme::MUTED))
                                                                .text_ellipsis()
                                                                .child(model_label),
                                                        ),
                                                )
                                        },
                                    )),
                            )
                            .child(
                                div()
                                    .pt_2()
                                    .border_t_1()
                                    .border_color(color(theme::BORDER))
                                    .text_xs()
                                    .text_color(color(theme::MUTED))
                                    .child("ADD PROVIDER"),
                            )
                            .child(
                                uniform_list(
                                    "preset-list",
                                    preset_count,
                                    cx.processor(
                                        |panel, range: std::ops::Range<usize>, _window, cx| {
                                            range
                                                .filter_map(|ix| {
                                                    let row = panel.preset_rows.get(ix)?.clone();
                                                    Some(Self::render_preset_row(row, cx))
                                                })
                                                .collect::<Vec<_>>()
                                        },
                                    ),
                                )
                                .flex_1()
                                .min_h(px(120.)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(color(theme::MUTED))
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
                                        .bg(color(theme::ERROR_BG))
                                        .text_color(color(theme::ERROR))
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
                                        .bg(color(theme::SELECTED_BG))
                                        .text_color(color(theme::ACCENT))
                                        .text_xs()
                                        .child(status),
                                )
                            })
                            .when(!has_selection, |this| {
                                this.child(
                                    div().text_sm().text_color(color(theme::MUTED)).child(
                                        "Select a provider preset or a configured provider.",
                                    ),
                                )
                            })
                            .when(has_selection, |this| {
                                this.child(
                                    self.render_config_field("Provider ID", &self.provider_id),
                                )
                                .child(
                                    self.render_config_field("Display name (optional)", &self.name),
                                )
                                .child(
                                    self.render_config_field("Base URL (optional)", &self.base_url),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(color(theme::MUTED))
                                                .child("API key (read from .env)"),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(color(theme::TEXT))
                                                .child(if provider_id_value.trim().is_empty() {
                                                    "Enter a Provider ID to see its env var name."
                                                        .to_string()
                                                } else {
                                                    format!(
                                                        "Set {env_name} in .env or your environment."
                                                    )
                                                }),
                                        ),
                                )
                                .child(self.render_config_field(
                                    "Selected models (comma separated)",
                                    &self.models,
                                ))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            Button::new("fetch-models")
                                                .label(if models_loading {
                                                    "Loading..."
                                                } else {
                                                    "Fetch models"
                                                })
                                                .small()
                                                .outline()
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.fetch_models(window, cx);
                                                })),
                                        )
                                        .when_some(models_status, |this, status| {
                                            this.child(
                                                div()
                                                    .text_xs()
                                                    .text_color(color(theme::ACCENT))
                                                    .child(status),
                                            )
                                        }),
                                )
                                .when_some(models_error, |this, error| {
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
                                .child(Input::new(&self.model_search).small().w_full())
                                .when(fetched_count > 0, |this| {
                                    this.child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .h(px(200.))
                                            .w_full()
                                            .rounded_md()
                                            .border_1()
                                            .border_color(color(theme::BORDER))
                                            .p_1()
                                            .when(filtered_count == 0, |this| {
                                                this.child(
                                                    div()
                                                        .p_2()
                                                        .text_xs()
                                                        .text_color(color(theme::MUTED))
                                                        .child("No models match search"),
                                                )
                                            })
                                            .when(filtered_count > 0, |this| {
                                                this.child(
                                                    uniform_list(
                                                        "fetched-models-list",
                                                        filtered_count,
                                                        cx.processor(
                                                            |panel,
                                                             range: std::ops::Range<usize>,
                                                             _window,
                                                             cx| {
                                                                let selected_models =
                                                                    parse_models(
                                                                        &panel
                                                                            .models
                                                                            .read(cx)
                                                                            .value(),
                                                                    );
                                                                range
                                                                    .filter_map(|ix| {
                                                                        let model = panel
                                                                            .filtered_models
                                                                            .get(ix)?
                                                                            .clone();
                                                                        let selected =
                                                                            selected_models
                                                                                .contains(&model);
                                                                        Some(
                                                                            Self::render_model_row(
                                                                                model,
                                                                                selected,
                                                                                cx,
                                                                            ),
                                                                        )
                                                                    })
                                                                    .collect::<Vec<_>>()
                                                            },
                                                        ),
                                                    )
                                                    .flex_1()
                                                    .min_h(px(0.)),
                                                )
                                            }),
                                    )
                                })
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .pt_2()
                                        .child(
                                            Button::new("save-providers")
                                                .label("Save")
                                                .small()
                                                .primary()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.save_providers(cx);
                                                })),
                                        )
                                        .when(has_preset_selection, |this| {
                                            this.child(
                                                Button::new("add-provider")
                                                    .label("Add provider")
                                                    .small()
                                                    .outline()
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            this.add_selected_preset(window, cx);
                                                        },
                                                    )),
                                            )
                                        })
                                        .when(selected.is_some(), |this| {
                                            this.child(
                                                Button::new("delete-provider")
                                                    .label("Delete provider")
                                                    .small()
                                                    .danger()
                                                    .outline()
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            this.delete_provider(window, cx);
                                                        },
                                                    )),
                                            )
                                        }),
                                )
                            }),
                    ),
            )
    }
}
