//! What is always there: the places at the left, and what is used every day.

use std::time::{Duration, Instant};

use camgrove_core::{Action, CameraId, Request, Target};
use eframe::egui::{
    self, Align, Color32, FontId, Frame, Layout, Popup, PopupCloseBehavior, RichText, Role, Sense, Stroke, StrokeKind,
    Ui, Vec2, WidgetInfo, vec2,
};

use super::{App, Page, SWITCHES, action_text};
use crate::text::{t, with};
use crate::theme::{self, icon, look};

/// How long the sirens sound by themselves.
const SIREN: Duration = Duration::from_secs(180);

/// How something is in the cameras that are seen.
struct Everyday {
    /// What each camera has.
    cameras: Vec<(CameraId, bool)>,
    /// What their recorders let them do.
    general: Vec<(String, bool)>,
}

impl App {
    fn lets(&self, device: &str, action: Action) -> bool {
        self.general.get(device).and_then(|g| g.get(&action)).copied().unwrap_or(true)
    }

    fn everyday_of(&self, action: Action) -> Everyday {
        let out = self.info.left_out.get(&action).cloned().unwrap_or_default();
        let shown = self.shown().into_iter().filter(|c| !out.contains(c));
        let cameras: Vec<_> = shown.filter_map(|c| Some((c.clone(), *self.switches.get(&c)?.get(&action)?))).collect();
        let theirs = self.general.iter().filter(|(d, _)| cameras.iter().any(|(c, _)| c.device == **d));
        let general = theirs.filter_map(|(d, g)| Some((d.clone(), *g.get(&action)?))).collect();
        Everyday { cameras, general }
    }

    /// Leaves it working, or not, in all that is seen.
    fn turn(&mut self, action: Action, on: bool) {
        self.wanted.insert(action, on);
        self.order(Request::Whole { action, on, to: self.target() });
    }

    pub(super) fn set_general(&mut self, device: &str, action: Action, on: bool) {
        if self.lets(device, action) == on {
            return;
        }
        // Seen at once: the answer says later if it was not so.
        self.general.entry(device.to_owned()).or_default().insert(action, on);
        self.order(Request::SetGeneral(device.to_owned(), action, on));
    }

    pub(super) fn set_cameras(&mut self, action: Action, on: bool, these: Vec<CameraId>) {
        for c in &these {
            self.switches.entry(c.clone()).or_default().insert(action, on);
        }
        self.order(Request::Do { action, on, to: Target::These(these) });
    }

    pub(super) fn side(&mut self, ui: &mut Ui) {
        let mut go = None;
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let logo = self.logo.get_or_insert_with(|| {
                let rgba = include_bytes!("../../../../assets/logo/camgrove-64.rgba");
                let picture = egui::ColorImage::from_rgba_unmultiplied([64, 64], rgba);
                ui.ctx().load_texture("logo", picture, egui::TextureOptions::LINEAR)
            });
            ui.add(egui::Image::new(&*logo).fit_to_exact_size(Vec2::splat(26.0)));
            ui.label(theme::strong("Camgrove").size(16.0));
        });
        ui.add_space(14.0);
        for (drawing, name, page) in [
            (icon::SQUARES_FOUR, "all_cameras", Page::All),
            (icon::BELL, "alerts", Page::Alerts),
            (icon::GEAR_SIX, "settings", Page::Settings),
        ] {
            if theme::place(ui, drawing, t(name), self.page == page, None) {
                go = Some(page);
            }
        }
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            theme::hint(ui, t("cameras"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::small(ui, icon::PLUS, t("add")).clicked() {
                    go = Some(Page::Enter);
                }
            });
        });
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for d in &self.info.devices {
                let cameras = self.info.cameras.iter().filter(|c| c.id.device == d.id).collect::<Vec<_>>();
                // One that has never been reached has no cameras yet, and it can be taken away.
                let whole = d.recorder || cameras.is_empty();
                if whole {
                    let here = matches!(&self.page, Page::Device(x) if *x == d.id);
                    if theme::place(ui, icon::HARD_DRIVES, &d.name, here, d.problem.map(|_| false)) {
                        go = Some(Page::Device(d.id.clone()));
                    }
                }
                let inside = egui::Margin { left: if whole { 14 } else { 0 }, ..egui::Margin::ZERO };
                Frame::new().inner_margin(inside).show(ui, |ui| {
                    for c in cameras {
                        let here = match &self.page {
                            Page::Live(x) | Page::Camera(x) | Page::Recordings(x) | Page::Detection(x) => *x == c.id,
                            _ => false,
                        };
                        let drawing = if c.online { icon::VIDEO_CAMERA } else { icon::VIDEO_CAMERA_SLASH };
                        if theme::place(ui, drawing, &c.name, here, Some(c.online)) {
                            go = Some(Page::Live(c.id.clone()));
                        }
                    }
                });
                ui.add_space(if whole { 8.0 } else { 0.0 });
            }
            if !self.info.devices.is_empty() && theme::place(ui, icon::PLUS, t("add_another"), false, None) {
                go = Some(Page::Enter);
            }
        });
        if let Some(to) = go {
            self.go(to);
        }
    }

    /// Where one is, and the sirens.
    pub(super) fn head(&mut self, ui: &mut Ui) {
        let (title, camera) = match &self.page {
            Page::All => (t("all_cameras").to_owned(), None),
            Page::Alerts => (t("alerts").to_owned(), None),
            Page::Settings => (t("settings").to_owned(), None),
            Page::Enter => (t("add_camera").to_owned(), None),
            Page::Device(d) => (self.target_name(&Target::Device(d.clone())), None),
            Page::Live(c) | Page::Recordings(c) | Page::Camera(c) | Page::Detection(c) => {
                (self.name(c), Some(c.clone()))
            }
        };
        let mut go = None;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !self.info.cameras.is_empty() {
                self.siren(ui);
            }
            if let Some(c) = camera {
                ui.add_space(4.0);
                let all = [
                    (Page::Live(c.clone()), t("live").to_owned()),
                    (Page::Recordings(c.clone()), t("recordings").to_owned()),
                    (Page::Detection(c.clone()), t("section_detection").to_owned()),
                    (Page::Camera(c), t("settings").to_owned()),
                ];
                go = theme::tabs(ui, &self.page, &all);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(theme::strong(title).size(20.0)).truncate());
            });
        });
        if let Some(to) = go {
            self.go(to);
        }
    }

    fn siren(&mut self, ui: &mut Ui) {
        let sounding = self.sirens.is_some_and(|s| s.elapsed() < SIREN);
        let text = match self.target() {
            _ if sounding => t("stop_sirens").to_owned(),
            Target::All => t("siren_all").to_owned(),
            some => with("siren_of", &[&self.target_name(&some)]),
        };
        let button = theme::danger(ui, &format!("{}  {text}", icon::SIREN), sounding);
        let button = ui.add(button.min_size(vec2(0.0, 36.0)));
        button.widget_info(|| WidgetInfo::labeled(Role::Button, true, &text));
        if button.clicked() {
            if sounding {
                self.sirens = None;
                self.order(Request::Do { action: Action::Siren, on: false, to: Target::All });
            } else {
                let out = self.info.left_out.get(&Action::Siren).cloned().unwrap_or_default();
                let all = self.shown().into_iter();
                self.asking = Some(all.map(|c| (c.clone(), self.name(&c), !out.contains(&c))).collect());
            }
        }
    }

    pub(super) fn which_sirens(&mut self, ui: &Ui) {
        let Some(mut cameras) = self.asking.take() else { return };
        let (mut leave, mut done) = (false, false);
        let modal = egui::Modal::new(egui::Id::unique("sirens")).frame(Frame::popup(ui.style()).inner_margin(20)).show(
            ui.ctx(),
            |ui| {
                ui.set_width(340.0);
                ui.heading(t("siren_which"));
                ui.add_space(4.0);
                for (_, name, on) in &mut cameras {
                    theme::switch(ui, on, name, "");
                }
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let any = cameras.iter().any(|c| c.2);
                    done = ui.add_enabled(any, theme::danger(ui, t("sound_siren"), true)).clicked();
                    leave = ui.button(t("cancel")).clicked();
                });
            },
        );
        if done {
            let these = cameras.into_iter().filter(|c| c.2).map(|c| c.0).collect();
            self.sirens = Some(Instant::now());
            self.order(Request::Do { action: Action::Siren, on: true, to: Target::These(these) });
        } else if !leave && !modal.should_close() {
            self.asking = Some(cameras);
        }
    }

    /// The switches of every day, the groups and the modes.
    pub(super) fn everyday(&mut self, ui: &mut Ui) {
        let all: Vec<_> = SWITCHES.into_iter().map(|a| (a, self.everyday_of(a))).collect();
        let all: Vec<_> = all.into_iter().filter(|(_, e)| !e.cameras.is_empty()).collect();
        if !all.is_empty() {
            let (space, room) = (10.0, ui.available_width());
            let columns = ((room / 250.0) as usize).clamp(1, all.len());
            let wide = (room - space * (columns - 1) as f32) / columns as f32;
            for line in all.chunks(columns) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space;
                    for (action, now) in line {
                        self.everyday_card(ui, *action, now, wide);
                    }
                });
            }
        }
        let modes: Vec<_> = self.info.modes.keys().cloned().collect();
        let targets = self.targets();
        if targets.len() > 1 || !modes.is_empty() {
            ui.horizontal(|ui| {
                if targets.len() > 1
                    && let Some(seen) = theme::tabs(ui, &self.target(), &targets)
                {
                    self.seen = seen;
                }
                for mode in modes {
                    if ui.button(&mode).clicked() {
                        self.order(Request::Mode(mode));
                    }
                }
            });
        }
        ui.add_space(4.0);
    }

    fn everyday_card(&mut self, ui: &mut Ui, action: Action, now: &Everyday, wide: f32) {
        let (count, len) = (now.cameras.iter().filter(|c| c.1).count(), now.cameras.len());
        let works = now.cameras.iter().any(|(c, own)| *own && self.lets(&c.device, action));
        let stopped = now.general.iter().any(|(_, on)| !on);
        let state = match count {
            _ if stopped && !works => t("general_off").to_owned(),
            0 => t("off_in_all").to_owned(),
            n if n == len => t("on_in_all").to_owned(),
            n => with("on_in_some", &[&n.to_string(), &len.to_string()]),
        };
        let look = look(ui);
        let (rect, whole) = ui.allocate_exact_size(vec2(wide, 64.0), Sense::click());
        let name = format!("{}: {state}, {}", action_text(action), t("by_camera"));
        whole.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
        let fill = if whole.hovered() || Popup::is_id_open(ui.ctx(), Popup::default_response_id(&whole)) {
            look.field
        } else {
            look.card
        };
        ui.painter().rect(rect, 12.0, fill, Stroke::new(1.0, look.line), StrokeKind::Inside);
        let drawing = match action {
            Action::Email => icon::ENVELOPE_SIMPLE,
            Action::SirenOnAlarm => icon::SIREN,
            _ => icon::RECORD,
        };
        let circle = rect.left_center() + vec2(32.0, 0.0);
        ui.painter().circle_filled(circle, 18.0, if works { look.soft } else { look.field });
        let color = if works { look.accent } else { look.weak };
        ui.painter().text(circle, egui::Align2::CENTER_CENTER, drawing, FontId::proportional(19.0), color);
        // Until it is done, as it was asked for.
        let wanted = self.wanted.get(&action).copied();
        let mut on = wanted.unwrap_or(works);
        let mut inside = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(action)
                .max_rect(rect.shrink2(vec2(14.0, 8.0)))
                .layout(Layout::right_to_left(Align::Center)),
        );
        if theme::toggle(&mut inside, &mut on, action_text(action)).changed() && wanted.is_none() {
            self.turn(action, on);
        }
        let color = if stopped && count > 0 { look.red } else { look.weak };
        for (text, size, color, down) in [(action_text(action), 14.0, look.text, -9.0), (&state, 12.0, color, 10.0)] {
            let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), FontId::proportional(size), color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(wide - 60.0 - 64.0);
            let words = ui.painter().layout_job(job);
            ui.painter().galley(rect.left_center() + vec2(60.0, down - words.size().y / 2.0), words, color);
        }
        Popup::menu(&whole)
            .gap(6.0)
            .width(wide.max(320.0))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(wide.max(320.0) - 20.0);
                self.camera_by_camera(ui, action, now);
            });
    }

    fn camera_by_camera(&mut self, ui: &mut Ui, action: Action, now: &Everyday) {
        // Menus stretch their words from side to side.
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            ui.set_width(ui.available_width());
            for (device, on) in &now.general {
                let name = self.info.devices.iter().find(|d| d.id == *device).map_or("", |d| d.name.as_str());
                let (mut new, title) = (*on, with("general_of", &[name]));
                if theme::switch(ui, &mut new, &title, t("general_detail")) {
                    self.set_general(device, action, new);
                }
                if !on {
                    ui.label(RichText::new(t("general_off_detail")).size(12.5).color(look(ui).red));
                }
                ui.separator();
            }
            for (camera, own) in &now.cameras {
                let mut new = *own;
                if theme::switch(ui, &mut new, &self.name(camera), "") {
                    self.set_cameras(action, new, vec![camera.clone()]);
                }
            }
        });
    }

    pub(super) fn message(&mut self, ui: &Ui) {
        let Some((text, since)) = &self.message else { return };
        if since.elapsed() > Duration::from_secs(6) {
            self.message = None;
            return;
        }
        ui.ctx().request_repaint_after(Duration::from_secs(1));
        let place = egui::Area::new(egui::Id::unique("message")).anchor(egui::Align2::RIGHT_TOP, [-20.0, 70.0]);
        place.show(ui.ctx(), |ui| {
            let back = if ui.visuals().dark_mode { look(ui).over } else { Color32::from_rgb(0x14, 0x20, 0x1b) };
            Frame::popup(ui.style())
                .fill(back)
                .stroke(Stroke::NONE)
                .inner_margin(egui::Margin::symmetric(18, 12))
                .show(ui, |ui| {
                    ui.set_max_width(560.0);
                    ui.label(RichText::new(text).color(Color32::WHITE))
                });
        });
    }
}
