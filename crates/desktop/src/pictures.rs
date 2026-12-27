//! Only for whoever works on the program: it uses its own window and keeps pictures of it.
//!
//! `CAMGROVE_PICTURES` says where, and `CAMGROVE_STEPS` what to do, separated by spaces: `120,40` presses there,
//! `120,40!` only goes there, `t:words` writes, `w:3` waits those seconds, `s:300` goes down
//! that much, `light` and `dark` change the colours,
//! and `p:name` keeps a picture.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Event, PointerButton, Pos2, ViewportCommand};

pub struct Pictures<A> {
    app: A,
    folder: PathBuf,
    steps: std::vec::IntoIter<String>,
    next: Instant,
    release: Option<Pos2>,
}

impl<A> Pictures<A> {
    pub fn wanted(app: A) -> Result<Self, A> {
        let Some(folder) = std::env::var_os("CAMGROVE_PICTURES") else { return Err(app) };
        let steps = std::env::var("CAMGROVE_STEPS").unwrap_or_default();
        let steps: Vec<_> = steps.split_whitespace().map(str::to_owned).collect();
        let next = Instant::now() + Duration::from_secs(2);
        Ok(Self { app, folder: folder.into(), steps: steps.into_iter(), next, release: None })
    }
}

impl<A: eframe::App> eframe::App for Pictures<A> {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.ui(ui, frame);
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    }

    fn raw_input_hook(&mut self, window: &egui::Context, input: &mut egui::RawInput) {
        // The mouse of the person is of no matter here.
        input.events.retain(|e| !matches!(e, Event::PointerMoved(_) | Event::PointerGone | Event::MouseMoved(_)));
        let press = |pos, pressed| {
            let modifiers = egui::Modifiers::NONE;
            Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers }
        };
        if let Some(pos) = self.release.take() {
            input.events.push(press(pos, false));
            return;
        }
        if Instant::now() < self.next {
            return;
        }
        let Some(step) = self.steps.next() else { return window.send_viewport_cmd(ViewportCommand::Close) };
        let mut wait = Duration::from_millis(300);
        match step.split_once(':') {
            Some(("t", words)) => input.events.push(Event::Text(words.to_owned())),
            Some(("s", down)) => input.events.push(Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -down.parse().unwrap_or(0.0)),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            }),
            Some(("w", seconds)) => wait = Duration::from_secs(seconds.parse().unwrap_or(1)),
            Some((_, name)) => {
                let file = self.folder.join(format!("{name}.png"));
                let keep = egui::ScreenshotCallback::new(move |image: Arc<egui::ColorImage>| {
                    let (w, h) = (image.width() as u32, image.height() as u32);
                    let rgb: Vec<u8> = image.pixels().iter().flat_map(|p| [p.r(), p.g(), p.b()]).collect();
                    if let Err(e) = image::save_buffer(&file, &rgb, w, h, image::ColorType::Rgb8) {
                        tracing::error!("{}: {e}", file.display());
                    }
                });
                window.send_viewport_cmd(ViewportCommand::Screenshot(keep));
            }
            None if step == "light" => window.set_theme(egui::Theme::Light),
            None if step == "dark" => window.set_theme(egui::Theme::Dark),
            None => {
                let only = step.ends_with('!');
                let mut at = step.trim_end_matches('!').split(',').filter_map(|n| n.parse().ok());
                let pos = Pos2::new(at.next().unwrap_or_default(), at.next().unwrap_or_default());
                input.events.push(Event::PointerMoved(pos));
                if !only {
                    input.events.push(press(pos, true));
                    self.release = Some(pos);
                }
            }
        }
        self.next = Instant::now() + wait;
    }
}
