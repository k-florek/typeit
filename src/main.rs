#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! TypeIt, a digital typewriter.
mod app;
mod doc;
mod export;
mod fonts;
mod noise;
mod presets;
mod render;
mod strike;

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("typeit")
            .with_inner_size([900.0, 1000.0])
            .with_min_inner_size([640.0, 480.0]),
        ..Default::default()
    };
    let file = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    eframe::run_native("TypeIt", options, Box::new(|cc| Ok(Box::new(app::App::new(&cc.egui_ctx, file, presets::Presets::default_path())))))
}
