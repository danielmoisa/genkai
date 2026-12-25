mod app;
mod components;
mod config_panel;
mod input;
mod provider_config;
mod theme;
mod workspace;

use clap::Parser;
use cli::args::GlobalArgs;
use gpui::{
    App, Bounds, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, prelude::*, px,
    size,
};
use gpui_platform::application;

use crate::app::AppView;

#[derive(Debug, Parser)]
#[command(
    name = "genkai-ui",
    version,
    about = "Simple GPUI for the Genkai coding agent"
)]
struct UiArgs {
    #[command(flatten)]
    global: GlobalArgs,
}

fn main() {
    unsafe {
        std::env::set_var("XCURSOR_SIZE", "24");
    }

    let args = UiArgs::parse();
    let global = args.global;

    application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1100.0), px(760.0)), cx);
        let global = global.clone();
        let opened = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Genkai".into()),
                    ..Default::default()
                }),
                window_decorations: Some(WindowDecorations::Client),
                window_min_size: Some(size(px(720.), px(480.))),
                ..Default::default()
            },
            move |window, cx| {
                let view = cx.new(|cx| {
                    AppView::new(global, cx).unwrap_or_else(|err| {
                        eprintln!("error: {err}");
                        std::process::exit(1);
                    })
                });
                let focus = view.read(cx).prompt_focus.clone();
                window.focus(&focus, cx);
                view
            },
        );
        opened.detach_and_log_err(cx);
        cx.activate(true);
    });
}
