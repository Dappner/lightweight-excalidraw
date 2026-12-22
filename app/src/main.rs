mod app;
mod autopilot;
mod canvas;
mod config;
mod context_menu;
mod cursors;
mod editor;
#[cfg(target_os = "macos")]
mod finder;
mod frame_name;
mod gallery;
mod gpu;
mod icons;
mod image_input;
mod link_popover;
mod memory;
#[cfg(target_os = "macos")]
mod menu;
mod overlay;
mod picker;
mod recents;
mod render;
mod settings;
mod style_bar;
mod tab_bar;
mod text_editor;
mod theme;
mod thumbs;
#[cfg(target_os = "macos")]
mod titlebar;
mod tool;
mod toolbar;
mod ui;
mod updates;
mod view;

use std::path::PathBuf;

use app::{APP_NAME, App};
use config::Config;
use recents::Recents;

fn main() -> eframe::Result {
    memory::setup();
    let config = Config::load();
    let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    #[cfg(target_os = "macos")]
    finder::install();
    let frame = config.window.filter(|_| config.settings.remember_window).and_then(config::WindowFrame::sanitized);
    let options = eframe::NativeOptions {
        viewport: app::window_builder(frame),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: egui_wgpu::WgpuConfiguration {
            // Two drawables instead of three: each is a full-window buffer, and frames here
            // are cheap to draw.
            desired_maximum_frame_latency: Some(1),
            ..Default::default()
        },
        ..Default::default()
    };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| {
            #[cfg(target_os = "macos")]
            {
                finder::set_context(&cc.egui_ctx);
                updates::install(&cc.egui_ctx);
                menu::install(&cc.egui_ctx);
                titlebar::install();
            }
            let gpu = cc.wgpu_render_state.as_ref().filter(|state| gpu::enabled(state));
            Ok(Box::new(App::new(&cc.egui_ctx, config, Recents::load(), files, gpu)))
        }),
    )
}
