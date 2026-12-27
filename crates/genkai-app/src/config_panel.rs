use std::{collections::HashSet, fs, path::PathBuf};

use cli::config::{provider_key_env_name};
use genkai::domain::{
    config::{Config, ProviderConfig},
    provider::ProviderPreset,
};
use gpui::{
    App, Context, Entity, EventEmitter, Render, Window, div, prelude::*, px, uniform_list,
};
use gpui_kit::component::{
    Sizable,
    button::{Button, ButtonVariants},
    input::{Input, InputState},
};
use uuid::Uuid;

use crate::{
    provider_config::{ProviderForm, non_empty},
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
    env_var: Option<String>,
}

pub struct ConfigPanel {
    config_draft: Config,
    config_path: PathBuf,
    selected_provider: Option<usize>,
    preset_selection: Option<PresetRow>,
    preset_rows: Vec<PresetRow>,
    config_error: Option<String>,
    config_status: Option<String>,
    provider_id: String,
    name: Entity<InputState>,
    base_url: Entity<InputState>,
    api_key_env: Entity<InputState>,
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
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("OpenRouter"));
        let base_url = cx.new(|cx| {
            InputState::new(window, cx).placeholder("filled from provider preset when empty")
        });
        let api_key_env = cx.new(|cx| {
            InputState::new(window, cx).placeholder("GENKAI_API_KEY")
        });
        let mut preset_rows: Vec<PresetRow> = ProviderPreset::ALL
            .into_iter()
            .map(|preset| {
                let spec = preset.spec();
                PresetRow {
                    id: spec.id.to_string(),
                    name: spec.name.to_string(),
                    base_url: spec.base_url.to_string(),
                    env_var: spec.env_var.map(str::to_string),
                }
            })
            .collect();
        preset_rows.push(PresetRow {
            id: String::new(),
            name: "Custom provider".to_string(),
            base_url: String::new(),
            env_var: None,
        });
        let mut panel = Self {
            config_draft: Config::default(),
            config_path,
            selected_provider: None,
            preset_selection: None,
            preset_rows,
            config_error: None,
            config_status: None,
            provider_id: String::new(),
            name,
            base_url,
            api_key_env,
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
        self.config_draft = config.clone();
        self.config_error = None;
        self.config_status = None;
        self.selected_provider = (!self.config_draft.providers.is_empty()).then_some(0);
        self.preset_selection = None;
        self.load_provider_form(window, cx);
        self.name.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn new_provider_id() -> String {
        Uuid::new_v4().to_string()
    }

    fn env_name_for(provider_id: &str, api_key_env: Option<&str>) -> String {
        if let Some(name) = api_key_env.map(str::trim).filter(|name| !name.is_empty()) {
            return name.to_string();
        }
        if Uuid::parse_str(provider_id.trim()).is_ok() {
            return "GENKAI_API_KEY".to_string();
        }
        provider_key_env_name(provider_id, None)
    }

    fn read_provider_form(&self, cx: &App) -> ProviderForm {
        ProviderForm {
            provider_id: self.provider_id.clone(),
            name: self.name.read(cx).value().to_string(),
            base_url: self.base_url.read(cx).value().to_string(),
            api_key_env: self.api_key_env.read(cx).value().to_string(),
        }
    }

    fn write_provider_form(
        &mut self,
        form: &ProviderForm,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.provider_id = form.provider_id.clone();
        self.name.update(cx, |state, cx| {
            state.set_value(form.name.clone(), window, cx)
        });
        self.base_url.update(cx, |state, cx| {
            state.set_value(form.base_url.clone(), window, cx)
        });
        self.api_key_env.update(cx, |state, cx| {
            state.set_value(form.api_key_env.clone(), window, cx)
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
        self.load_provider_form(window, cx);
        self.config_error = None;
        self.config_status = None;
        self.name.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn select_preset(&mut self, row: PresetRow, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_provider_form(cx);
        self.config_error = None;
        self.config_status = None;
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
            let custom = row.id.is_empty();
            let form = ProviderForm {
                provider_id: Self::new_provider_id(),
                name: if custom {
                    String::new()
                } else {
                    row.name
                },
                base_url: row.base_url,
                api_key_env: row.env_var.unwrap_or_default(),
            };
            self.write_provider_form(&form, window, cx);
        }
        self.name.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn add_selected_preset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.preset_selection.clone() else {
            return;
        };
        let form = self.read_provider_form(cx);
        let provider_id = if form.provider_id.trim().is_empty() {
            Self::new_provider_id()
        } else {
            form.provider_id.trim().to_string()
        };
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
            id: provider_id.clone(),
            name: non_empty(&row.name),
            api_key_env: row.env_var.clone(),
            base_url: non_empty(&row.base_url),
            models: Vec::new(),
        };
        form.apply_to(&mut provider);
        let label = non_empty(&form.name).unwrap_or_else(|| {
            if row.id.is_empty() {
                "custom provider".to_string()
            } else {
                row.name.clone()
            }
        });
        let ix = self.config_draft.providers.len();
        self.config_draft.providers.push(provider);
        self.selected_provider = Some(ix);
        self.preset_selection = None;
        self.load_provider_form(window, cx);
        self.config_error = None;
        self.config_status = Some(format!("Added {label}. Then Save."));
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
        self.load_provider_form(window, cx);
        self.name.update(cx, |state, cx| state.focus(window, cx));
        self.config_error = None;
        self.config_status = None;
        cx.notify();
    }

    fn save_providers(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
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
            "custom base URL and key".to_string()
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
        let provider_id_value = self.provider_id.clone();
        let api_key_env_value = self.api_key_env.read(cx).value().to_string();
        let env_name = Self::env_name_for(&provider_id_value, Some(&api_key_env_value));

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
                                            let detail_label = provider
                                                .base_url
                                                .clone()
                                                .filter(|url| !url.trim().is_empty())
                                                .unwrap_or_else(|| "no base URL".to_string());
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
                                                                .child(detail_label),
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
                                    self.render_config_field("Name", &self.name),
                                )
                                .child(
                                    self.render_config_field("Base URL (optional)", &self.base_url),
                                )
                                .child(self.render_config_field(
                                    "API key env var (optional)",
                                    &self.api_key_env,
                                ))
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
                                                .child(format!(
                                                    "Set {env_name} in .env or your environment."
                                                )),
                                        ),
                                )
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
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.save_providers(window, cx);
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
