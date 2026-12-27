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
#[cfg(test)]
mod tests;
mod text;
mod update;

use eframe::egui;

/// VA-API is linked in, and does not know where each system has the drivers of its graphics card.
#[cfg(target_os = "linux")]
fn find_drivers() {
    const PLACES: &str = "/usr/lib/x86_64-linux-gnu/dri:/usr/lib64/dri:/usr/lib/dri";
    if std::env::var_os("LIBVA_DRIVERS_PATH").is_none() {
        // SAFETY: it is the first thing done, when there is only one thread.
        unsafe { std::env::set_var("LIBVA_DRIVERS_PATH", PLACES) };
    }
}

fn main() -> eframe::Result {
    #[cfg(target_os = "linux")]
    find_drivers();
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
        app.look_for_updates(false);
        Ok(Box::new(app) as Box<dyn eframe::App>)
    };
    eframe::run_native("Camgrove", options, Box::new(move |c| open(&c.egui_ctx)))
}
