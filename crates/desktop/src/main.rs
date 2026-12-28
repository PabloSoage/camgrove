//! The cameras in a window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod advanced;
mod app;
mod decode;
mod keep;
mod live;
mod paint;
#[cfg(debug_assertions)]
mod pictures;
mod rules;
mod sound;
#[cfg(test)]
mod tests;
mod text;
mod theme;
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
    let open = |window: &egui::Context| {
        let app = app::App::new(window, keep::store()?, sound::microphone)?;
        // Without a word if it cannot be: not every home has internet.
        if app.looks_for_updates() {
            app.look_for_updates(false);
        }
        #[cfg(debug_assertions)]
        let app = match pictures::Pictures::wanted(app) {
            Ok(p) => return Ok(Box::new(p) as Box<dyn eframe::App>),
            Err(app) => app,
        };
        Ok(Box::new(app) as Box<dyn eframe::App>)
    };
    eframe::run_native("Camgrove", options, Box::new(move |c| open(&c.egui_ctx)))
}
