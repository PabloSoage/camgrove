//! The videos: all of them, and one.

use std::time::{Duration, Instant};

use camgrove_core::{Action, CameraId, Quality, Request, Response, Target, Turn};
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Frame, Layout, Popup, PopupCloseBehavior, Sense, Ui, Vec2, vec2,
};

use super::{App, Page, file, problem_text};
use crate::live::{Source, View};
use crate::paint::Canvas;
use crate::text::t;
use crate::theme::{self, icon, look, tool};

/// How long a camera records when it is told to.
const RECORD: Duration = Duration::from_secs(60);
const ROUND: u8 = 12;

/// Words over a video.
fn over(ui: &Ui, at: egui::Pos2, align: Align2, text: &str) {
    let text = ui.painter().layout(text.to_owned(), FontId::proportional(12.5), Color32::WHITE, 420.0);
    let place = align.anchor_size(at, text.size() + vec2(16.0, 9.0));
    ui.painter().rect_filled(place, 7.0, Color32::from_black_alpha(150));
    ui.painter().galley(place.min + vec2(8.0, 4.5), text, Color32::WHITE);
}

impl App {
    /// A view, with its problem over it. Gives whether it was clicked.
    pub(super) fn view(ui: &mut Ui, view: &View, size: Vec2, name: &str, alone: bool) -> bool {
        let state = view.state();
        let (rect, touched) = ui.allocate_exact_size(size, Sense::click());
        ui.painter().rect_filled(rect, ROUND, Color32::BLACK);
        let m = state.measured;
        let ratio = if m.height > 0 { m.width as f32 / m.height as f32 } else { 16.0 / 9.0 };
        let fit = Vec2::new(rect.width().min(rect.height() * ratio), rect.height().min(rect.width() / ratio));
        let inside = egui::Rect::from_center_size(rect.center(), fit);
        if state.playing || state.over || state.at > Duration::ZERO {
            Canvas::show(&view.canvas, ui, inside);
            theme::round(ui, rect, ROUND, look(ui).back);
        } else if state.problem.is_none() {
            let place = egui::Rect::from_center_size(rect.center(), Vec2::splat(28.0));
            // Only painted: as a widget, the buttons after it would be others when it goes, and lose a click.
            egui::Spinner::new().color(Color32::from_gray(150)).paint_at(ui, place);
        }
        if !alone {
            over(ui, rect.left_bottom() + vec2(10.0, -10.0), Align2::LEFT_BOTTOM, name);
        }
        if state.playing && (alone || touched.hovered()) {
            let codec = m.codec.map_or_else(String::new, |c| format!("{c:?}"));
            let mbps = f64::from(m.kbps) / 1000.0;
            let real = format!("{}×{} · {codec} · {:.0} fps · {mbps:.1} Mbit/s", m.width, m.height, m.fps);
            over(ui, rect.right_top() + vec2(-10.0, 10.0), Align2::RIGHT_TOP, &real);
        }
        let wrong = if state.undecodable { Some(t("undecodable").to_owned()) } else { state.problem.map(problem_text) };
        if let Some(w) = wrong {
            over(ui, rect.center(), Align2::CENTER_CENTER, &w);
        }
        if !alone && touched.hovered() {
            let line = egui::Stroke::new(2.0, look(ui).accent);
            ui.painter().rect_stroke(rect, ROUND, line, egui::StrokeKind::Inside);
        }
        touched
            .on_hover_cursor(if alone { egui::CursorIcon::Default } else { egui::CursorIcon::PointingHand })
            .clicked()
    }

    pub(super) fn all(&mut self, ui: &mut Ui) {
        let online = |c: &CameraId| self.info.cameras.iter().any(|x| x.id == *c && x.online);
        let cameras = self.shown();
        let source = |c: &CameraId| Source { camera: c.clone(), quality: Quality::Sub, when: None };
        self.see(&cameras.iter().filter(|c| online(c)).map(source).collect::<Vec<_>>());
        if cameras.is_empty() {
            if self.known && self.info.cameras.is_empty() {
                self.enter(ui);
            }
            return;
        }
        self.everyday(ui);
        // As many columns as make them biggest.
        let (space, room) = (12.0, ui.available_size());
        let width = |columns: usize| {
            let rows = cameras.len().div_ceil(columns) as f32;
            let across = (room.x - space * (columns as f32 - 1.0)) / columns as f32;
            across.min((room.y - space * (rows - 1.0)) / rows * 16.0 / 9.0)
        };
        let columns = (1..=cameras.len()).max_by(|a, b| width(*a).total_cmp(&width(*b))).unwrap_or(1);
        let size = Vec2::new(width(columns), width(columns) * 9.0 / 16.0).max(Vec2::new(64.0, 36.0));
        let (used, mut go) = (size.x * columns as f32 + space * (columns as f32 - 1.0), None);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(((room.x - used) / 2.0).max(0.0));
            egui::Grid::new("all").spacing(Vec2::splat(space)).min_col_width(0.0).show(ui, |ui| {
                for (i, c) in cameras.iter().enumerate() {
                    let name = self.name(c);
                    let clicked = match self.views.iter().find(|v| v.source.camera == *c) {
                        Some(v) => Self::view(ui, v, size, &name, false),
                        None => {
                            let (rect, r) = ui.allocate_exact_size(size, Sense::click());
                            let look = look(ui);
                            ui.painter().rect_filled(rect, ROUND, look.card);
                            let (middle, center) = (rect.center(), Align2::CENTER_CENTER);
                            let write = |down, text, size| {
                                let font = FontId::proportional(size);
                                ui.painter().text(middle + vec2(0.0, down), center, text, font, look.weak);
                            };
                            write(-14.0, icon::VIDEO_CAMERA_SLASH, 28.0);
                            write(14.0, t("offline"), 13.0);
                            over(ui, rect.left_bottom() + vec2(10.0, -10.0), Align2::LEFT_BOTTOM, &name);
                            r.clicked()
                        }
                    };
                    if clicked {
                        go = Some(Page::Live(c.clone()));
                    }
                    if (i + 1) % columns == 0 {
                        ui.end_row();
                    }
                }
            });
        });
        if let Some(to) = go {
            self.go(to);
        }
    }

    pub(super) fn live(&mut self, ui: &mut Ui, id: &CameraId) {
        let device = self.info.devices.iter().find(|d| d.id == id.device);
        // From afar the best one hardly ever arrives in time.
        let mut best = self.about.best.unwrap_or_else(|| !device.is_some_and(|d| camgrove_core::is_uid(&d.host)));
        let was = best;
        let quality = match (self.about.lenses.1, best) {
            (false, true) => Quality::Main,
            (false, false) => Quality::Sub,
            (true, true) => Quality::Second,
            (true, false) => Quality::SecondSub,
        };
        self.see(&[Source { camera: id.clone(), quality, when: None }]);
        let name = self.name(id);
        let Some(view) = self.views.first() else { return };
        // The bar goes under the video, in as many lines as it needs.
        let tools = 9 + usize::from(self.about.lenses.0) + usize::from(!self.about.replies.is_empty());
        let (one, room) = (88.0, ui.available_width() - 20.0);
        let across = ((room / one) as usize).clamp(1, tools);
        let bar = tools.div_ceil(across) as f32 * 66.0 + 28.0;
        let size = Vec2::new(ui.available_width(), (ui.available_height() - bar).max(120.0));
        let _ = Self::view(ui, view, size, &name, true);
        let mut said = None;
        let mut orders = Vec::new();
        let mut talk = false;
        let mut record = self.about.recording.is_some_and(|r| r.elapsed() < RECORD);
        let mut told = false;
        let mut lens = self.about.lenses.1;
        let mut patrols = std::mem::take(&mut self.about.patrols);
        let look = look(ui);
        ui.add_space(4.0);
        let frame = Frame::new().fill(look.card).stroke((1.0, look.line)).corner_radius(14).inner_margin(6);
        ui.with_layout(Layout::top_down(Align::Center), |ui| {
            ui.set_max_width((across as f32 * one + 14.0).min(ui.available_width()));
            frame.show(ui, |ui| {
                ui.with_layout(Layout::left_to_right(Align::Min).with_main_wrap(true), |ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(4.0);
                    let mut sound = view.sound();
                    if tool(ui, if sound { icon::SPEAKER_HIGH } else { icon::SPEAKER_SLASH }, t("sound"), sound)
                        .clicked()
                    {
                        sound = !sound;
                        view.set_sound(sound);
                    }
                    let talking = self.voice.is_some();
                    talk = tool(ui, icon::MICROPHONE, t(if talking { "talking" } else { "talk" }), talking).clicked();
                    if tool(ui, icon::CAMERA, t("photo"), false).clicked() {
                        let to = file(&name, "jpg");
                        let whole = if self.about.lenses.1 { Quality::Second } else { Quality::Main };
                        self.ask(Request::Photo(id.clone(), whole), move |app, r| {
                            app.heard(&r);
                            if let Response::Photo(p) = r {
                                let saved = std::fs::write(&to, p)
                                    .map_or_else(|e| e.to_string(), |()| to.display().to_string());
                                app.tell(saved);
                            }
                        });
                    }
                    let saving = view.saving();
                    if tool(ui, icon::RECORD, t("record_here"), saving).clicked() {
                        let to = file(&name, "mp4");
                        let done = view.save((!saving).then(|| to.clone()));
                        said = Some(done.map_or_else(
                            |e| e.to_string(),
                            |()| if saving { t("done").into() } else { to.display().to_string() },
                        ));
                    }
                    told = tool(ui, icon::HARD_DRIVES, t("record_there"), record).clicked();
                    record ^= told;
                    for (action, drawing, text) in
                        [(Action::Siren, icon::SIREN, "siren"), (Action::Spotlight, icon::LIGHTBULB, "light")]
                    {
                        let button = tool(ui, drawing, t(text), false);
                        Popup::menu(&button).gap(8.0).show(|ui| {
                            for (on, text) in [(true, "turn_on"), (false, "turn_off")] {
                                if ui.button(t(text)).clicked() {
                                    orders.push(Request::Do { action, on, to: Target::These(vec![id.clone()]) });
                                }
                            }
                        });
                    }
                    let button = tool(ui, icon::ARROWS_OUT_CARDINAL, t("move"), false);
                    Popup::menu(&button).gap(8.0).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                        turning(ui, id, &mut orders);
                        ui.set_max_width(260.0);
                        if !self.about.presets.is_empty() {
                            ui.separator();
                        }
                        ui.horizontal_wrapped(|ui| {
                            for p in &self.about.presets {
                                if ui.button(format!("{}  {}", icon::MAP_PIN, p.name)).clicked() {
                                    orders.push(Request::GoTo(id.clone(), p.id));
                                }
                            }
                        });
                        if !patrols.is_empty() {
                            ui.separator();
                            theme::hint(ui, t("patrols"));
                        }
                        for p in &mut patrols {
                            if theme::switch(ui, &mut p.going, &p.name, "") {
                                orders.push(Request::Patrol(id.clone(), p.id, p.going));
                            }
                        }
                    });
                    best ^= tool(ui, icon::HIGH_DEFINITION, t("best"), best).clicked();
                    // The last ones: they come late, and would move the others under the finger.
                    if self.about.lenses.0 {
                        lens ^= tool(ui, icon::APERTURE, t("other_lens"), lens).clicked();
                    }
                    if !self.about.replies.is_empty() {
                        let button = tool(ui, icon::CHAT_CIRCLE_TEXT, t("replies"), false);
                        Popup::menu(&button).gap(8.0).show(|ui| {
                            for (n, text) in &self.about.replies {
                                if ui.button(text).clicked() {
                                    orders.push(Request::Reply(id.clone(), *n));
                                }
                            }
                        });
                    }
                });
            });
        });
        self.about.patrols = patrols;
        for request in orders {
            self.ask(request, |app, r| app.heard(&r));
        }
        if let Some(s) = said {
            self.tell(s);
        }
        self.about.lenses.1 = lens;
        if best != was {
            self.about.best = Some(best);
        }
        if told {
            self.about.recording = record.then(Instant::now);
            let seconds = if record { RECORD.as_secs() as u32 } else { 0 };
            self.ask(Request::RecordNow(id.clone(), seconds), move |app, r| {
                if let Response::Problem(_) = r {
                    app.about.recording = None;
                    app.heard(&r);
                } else {
                    app.tell(t(if record { "record_there_detail" } else { "done" }).to_owned());
                }
            });
        }
        if talk {
            self.talk(id);
        }
    }
}

/// The arrows. The camera moves while they are pressed.
fn turning(ui: &mut Ui, id: &CameraId, orders: &mut Vec<Request>) {
    let mut arrow = |ui: &mut Ui, drawing: &str, name: &str, turn: Turn| {
        let button = egui::Button::new(egui::RichText::new(drawing).size(18.0)).sense(Sense::drag());
        let r = ui.add_sized([44.0, 40.0], button);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t(name)));
        if r.drag_started() {
            orders.push(Request::Turn(id.clone(), turn, 32));
        }
        if r.drag_stopped() {
            orders.push(Request::Turn(id.clone(), Turn::Stop, 1));
        }
        r.on_hover_text(t(name));
    };
    egui::Grid::new("turn").spacing(Vec2::splat(6.0)).show(ui, |ui| {
        arrow(ui, icon::MAGNIFYING_GLASS_MINUS, "turn_zoom_out", Turn::ZoomOut);
        arrow(ui, icon::CARET_UP, "turn_up", Turn::Up);
        arrow(ui, icon::MAGNIFYING_GLASS_PLUS, "turn_zoom_in", Turn::ZoomIn);
        ui.end_row();
        arrow(ui, icon::CARET_LEFT, "turn_left", Turn::Left);
        arrow(ui, icon::CARET_DOWN, "turn_down", Turn::Down);
        arrow(ui, icon::CARET_RIGHT, "turn_right", Turn::Right);
        ui.end_row();
    });
}
