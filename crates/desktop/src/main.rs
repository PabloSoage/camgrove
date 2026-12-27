//! The cameras in a window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod advanced;
mod app;
mod decode;
mod keep;
mod live;
mod paint;
mod rules;
mod sound;
mod text;
mod update;

use eframe::egui;

fn main() -> eframe::Result {
    let filter =
        tracing_subscriber::EnvFilter::try_from_env("CAMGROVE_LOG").unwrap_or_else(|_| "warn,camgrove=info".into());
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).init();
    let icon = include_bytes!("../../../assets/logo/camgrove-64.rgba").to_vec();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Camgrove")
            .with_app_id("camgrove")
            .with_icon(egui::IconData { rgba: icon, width: 64, height: 64 })
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([720.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native("Camgrove", options, Box::new(|c| Ok(Box::new(app::App::new(&c.egui_ctx)?))))
}
