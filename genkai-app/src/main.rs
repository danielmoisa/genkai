extern crate gpui_kit as gpui;

mod app;
mod components;
mod config_panel;
mod input;
mod perf;
mod provider_config;
mod theme;
mod workspace;

use clap::Parser;
use cli::args::GlobalArgs;
use gpui::{
    App, Bounds, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, prelude::*, px,
    size,
};

use crate::app::AppView;
use crate::perf::PerfConfig;
use std::time::Duration;

#[derive(Debug, Parser)]
#[command(
    name = "genkai-ui",
    version,
    about = "Simple GPUI for the Genkai coding agent"
)]
struct UiArgs {
    #[command(flatten)]
    global: GlobalArgs,
    #[arg(long)]
    perf_test: bool,
    #[arg(long, default_value_t = perf::DEFAULT_AGENTS)]
    perf_agents: usize,
    #[arg(long, default_value_t = perf::DEFAULT_RESPONSE_DELAY_MS)]
    perf_delay_ms: u64,
    #[arg(long, default_value_t = perf::DEFAULT_REFRESH_INTERVAL_MS)]
    perf_refresh_ms: u64,
    #[arg(long, default_value_t = perf::DEFAULT_TIMEOUT_SECS)]
    perf_timeout_secs: u64,
}

fn run_perf_test(args: &UiArgs) {
    if args.perf_refresh_ms == 0 {
        eprintln!("error: --perf-refresh-ms must be greater than zero");
        std::process::exit(1);
    }
    let config = PerfConfig {
        agents: args.perf_agents,
        response_delay: Duration::from_millis(args.perf_delay_ms),
        refresh_interval: Duration::from_millis(args.perf_refresh_ms),
        timeout: Duration::from_secs(args.perf_timeout_secs),
    };
    match perf::run(config) {
        Ok(report) => {
            println!("{}", report.summary());
            if let Err(err) = report.within_budget() {
                eprintln!("performance budget failed: {err}");
                std::process::exit(1);
            }
        }
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(1);
        }
    }
}

fn main() {
    unsafe {
        std::env::set_var("XCURSOR_SIZE", "24");
    }

    let args = UiArgs::parse();
    if args.perf_test {
        run_perf_test(&args);
        return;
    }
    let global = args.global;

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            theme::install(cx);

            let bounds = Bounds::centered(None, size(px(1100.0), px(760.0)), cx);
            let opened = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Maximized(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Genkai".into()),
                        ..Default::default()
                    }),
                    window_decorations: Some(WindowDecorations::Client),
                    window_min_size: Some(size(px(720.), px(480.))),
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    cx.new(|cx| {
                        AppView::new(global, window, cx).unwrap_or_else(|err| {
                            eprintln!("error: {err}");
                            std::process::exit(1);
                        })
                    })
                },
            );
            opened.detach_and_log_err(cx);
            cx.activate(true);
        });
}
