use std::{collections::HashSet, fs, path::PathBuf, sync::Arc};

use genkai::{
    catalog::ModelCatalog,
    domain::config::{Config, ProviderConfig},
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
    provider_config::{ProviderForm, non_empty},
    theme::{self, color},
};

pub enum ConfigPanelEvent {
    Closed,
    ConfigSaved(Config),
    CatalogChanged(Arc<ModelCatalog>),
}

#[derive(Debug, Clone)]
struct CatalogRow {
    id: String,
    name: String,
    api: Option<String>,
    models: usize,
}

pub struct ConfigPanel {
    config_draft: Config,
    config_path: PathBuf,
    selected_provider: Option<usize>,
    catalog_selection: Option<CatalogRow>,
    config_error: Option<String>,
    config_status: Option<String>,
    catalog_search: Entity<InputState>,
    _catalog_search_subscription: Subscription,
    catalog: Option<Arc<ModelCatalog>>,
    catalog_rows: Vec<CatalogRow>,
    catalog_task: Option<Task<()>>,
    provider_id: Entity<InputState>,
    name: Entity<InputState>,
    base_url: Entity<InputState>,
    api_key: Entity<InputState>,
    models: Entity<InputState>,
    model_count: usize,
}

impl EventEmitter<ConfigPanelEvent> for ConfigPanel {}

impl ConfigPanel {
    pub fn new(
        config: Config,
        config_path: PathBuf,
        catalog_path: PathBuf,
        catalog: Option<Arc<ModelCatalog>>,
        model_count: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let catalog_search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search providers..."));
        let catalog_search_subscription = cx.subscribe_in(
            &catalog_search,
            window,
            |panel: &mut Self, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    panel.rebuild_catalog_rows(cx);
                    cx.notify();
                }
            },
        );
        let provider_id = cx.new(|cx| {
            InputState::new(window, cx).placeholder("openrouter, ollama, or a custom id")
        });
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("OpenRouter"));
        let base_url = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("filled from models.dev catalog or provider default")
        });
        let api_key = cx.new(|cx| InputState::new(window, cx).placeholder("sk-..."));
        let models = cx.new(|cx| {
            InputState::new(window, cx).placeholder("anthropic/claude-sonnet-4, openai/gpt-4.1")
        });
        let mut panel = Self {
            config_draft: Config::default(),
            config_path,
            selected_provider: None,
            catalog_selection: None,
            config_error: None,
            config_status: None,
            catalog_search,
            _catalog_search_subscription: catalog_search_subscription,
            catalog,
            catalog_rows: Vec::new(),
            catalog_task: None,
            provider_id,
            name,
            base_url,
            api_key,
            models,
            model_count,
        };
        panel.rebuild_catalog_rows(cx);
        let initial_config = config;
        panel.config_draft = initial_config;
        panel.catalog_task = Some(cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_spawn(async move {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .ok()?;
                    let catalog = runtime.block_on(async { ModelCatalog::fetch().await.ok() })?;
                    let _ = catalog.save_cache(&catalog_path);
                    Some(Arc::new(catalog))
                })
                .await;
            if let Some(catalog) = loaded {
                this.update(cx, |panel, cx| {
                    panel.catalog = Some(catalog.clone());
                    panel.rebuild_catalog_rows(cx);
                    cx.emit(ConfigPanelEvent::CatalogChanged(catalog));
                    cx.notify();
                })
                .ok();
            }
        }));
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
        self.catalog_selection = None;
        self.catalog_search
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.rebuild_catalog_rows(cx);
        self.load_provider_form(window, cx);
        self.provider_id
            .update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn rebuild_catalog_rows(&mut self, cx: &App) {
        let search = self.catalog_search.read(cx).value();
        let search = search.trim().to_ascii_lowercase();
        let mut rows: Vec<CatalogRow> = self
            .catalog
            .as_ref()
            .map(|catalog| {
                catalog
                    .providers
                    .values()
                    .filter(|provider| {
                        search.is_empty()
                            || provider.id.to_ascii_lowercase().contains(&search)
                            || provider.name.to_ascii_lowercase().contains(&search)
                    })
                    .map(|provider| CatalogRow {
                        id: provider.id.clone(),
                        name: provider.name.clone(),
                        api: provider.api.clone(),
                        models: provider.models.len(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        rows.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        });
        self.catalog_rows = rows;
    }

    fn read_provider_form(&self, cx: &App) -> ProviderForm {
        ProviderForm {
            provider_id: self.provider_id.read(cx).value().to_string(),
            name: self.name.read(cx).value().to_string(),
            base_url: self.base_url.read(cx).value().to_string(),
            api_key: self.api_key.read(cx).value().to_string(),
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
        self.api_key.update(cx, |state, cx| {
            state.set_value(form.api_key.clone(), window, cx)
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
        self.catalog_selection = None;
        self.load_provider_form(window, cx);
        self.config_error = None;
        self.config_status = None;
        self.provider_id
            .update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn select_catalog_provider(
        &mut self,
        row: CatalogRow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit_provider_form(cx);
        self.config_error = None;
        self.config_status = None;
        if let Some(ix) = self
            .config_draft
            .providers
            .iter()
            .position(|provider| provider.id == row.id)
        {
            self.selected_provider = Some(ix);
            self.catalog_selection = None;
            self.load_provider_form(window, cx);
        } else {
            self.selected_provider = None;
            self.catalog_selection = Some(row.clone());
            let form = ProviderForm {
                provider_id: row.id,
                name: row.name,
                base_url: row.api.unwrap_or_default(),
                api_key: String::new(),
                models: String::new(),
            };
            self.write_provider_form(&form, window, cx);
        }
        self.api_key.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn add_selected_catalog_provider(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.catalog_selection.clone() else {
            return;
        };
        if self
            .config_draft
            .providers
            .iter()
            .any(|provider| provider.id == row.id)
        {
            self.catalog_selection = None;
            cx.notify();
            return;
        }
        let mut provider = ProviderConfig {
            id: row.id,
            name: non_empty(&row.name),
            api_key: String::new(),
            base_url: row.api.and_then(|url| non_empty(&url)),
            models: Vec::new(),
        };
        let form = self.read_provider_form(cx);
        form.apply_to(&mut provider);
        let ix = self.config_draft.providers.len();
        self.config_draft.providers.push(provider);
        self.selected_provider = Some(ix);
        self.catalog_selection = None;
        self.load_provider_form(window, cx);
        self.api_key.update(cx, |state, cx| state.focus(window, cx));
        self.config_error = None;
        self.config_status = Some(format!(
            "Added {}. Enter API key or use its env var, then Save.",
            row.name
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
        self.catalog_selection = None;
        self.load_provider_form(window, cx);
        self.provider_id
            .update(cx, |state, cx| state.focus(window, cx));
        self.config_error = None;
        self.config_status = None;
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

    fn render_catalog_row(row: CatalogRow, cx: &mut Context<Self>) -> gpui::AnyElement {
        let row_id = row.id.clone();
        let row_name = row.name.clone();
        let row_models = row.models;
        div()
            .id(format!("catalog-provider-{row_id}"))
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
                this.select_catalog_provider(row.clone(), window, cx);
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
                            .child(row_name),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(color(theme::MUTED))
                            .text_ellipsis()
                            .child(format!("{} · {} models", row_id, row_models)),
                    ),
            )
            .into_any_element()
    }
}

impl Render for ConfigPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected_provider;
        let catalog_selection = self.catalog_selection.clone();
        let has_selection = selected.is_some() || catalog_selection.is_some();
        let error = self.config_error.clone();
        let status = self.config_status.clone();
        let config_path = self.config_path.display().to_string();
        let model_count = self.model_count;
        let has_catalog = self.catalog.is_some();
        let catalog_count = self.catalog_rows.len();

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
                                    .child("Providers & models"),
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
                            .w(px(270.))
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
                                    .mt_1()
                                    .pt_2()
                                    .border_t_1()
                                    .border_color(color(theme::BORDER))
                                    .text_xs()
                                    .text_color(color(theme::MUTED))
                                    .child("FROM MODELS.DEV"),
                            )
                            .child(Input::new(&self.catalog_search).small().w_full())
                            .child(if !has_catalog {
                                div()
                                    .flex_1()
                                    .min_h(px(100.))
                                    .text_xs()
                                    .text_color(color(theme::MUTED))
                                    .child("Catalog not loaded yet")
                                    .into_any_element()
                            } else if catalog_count == 0 {
                                div()
                                    .flex_1()
                                    .min_h(px(100.))
                                    .text_xs()
                                    .text_color(color(theme::MUTED))
                                    .child("No catalog providers match")
                                    .into_any_element()
                            } else {
                                uniform_list(
                                    "catalog-list",
                                    catalog_count,
                                    cx.processor(
                                        |panel, range: std::ops::Range<usize>, _window, cx| {
                                            range
                                                .filter_map(|ix| {
                                                    let row = panel.catalog_rows.get(ix)?.clone();
                                                    Some(Self::render_catalog_row(row, cx))
                                                })
                                                .collect::<Vec<_>>()
                                        },
                                    ),
                                )
                                .flex_1()
                                .min_h(px(100.))
                                .into_any_element()
                            })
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
                                        "Select a provider from the catalog to configure it.",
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
                                .child(self.render_config_field(
                                    "API key (optional if env var is set)",
                                    &self.api_key,
                                ))
                                .child(self.render_config_field(
                                    "Models (comma separated, empty uses catalog)",
                                    &self.models,
                                ))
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
                                        .when(catalog_selection.is_some(), |this| {
                                            this.child(
                                                Button::new("add-provider")
                                                    .label("Add provider")
                                                    .small()
                                                    .outline()
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            this.add_selected_catalog_provider(
                                                                window, cx,
                                                            );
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
