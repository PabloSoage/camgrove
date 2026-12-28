//! What a camera looks for, where, and when it does something about it.

use camgrove_core::{Action, CameraId, Detector, MOTION, Plan, Quality, Request, Response, Target, Zone};
use eframe::egui::{
    self, Align, Color32, ComboBox, Layout, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use super::{App, problem_text};
use crate::advanced;
use crate::text::{t, word};
use crate::theme::{self, card, column, hint, look, row};

/// What is known of it, and what has been changed here.
#[derive(Default)]
pub(super) struct Detection {
    now: Option<Vec<Detector>>,
    /// As the camera has them.
    sent: Vec<Detector>,
    /// As they were when the page was opened.
    first: Vec<Detector>,
    plans: Vec<Plan>,
    plans_sent: Vec<Plan>,
    /// The plans whose hours are seen: what they do and about what.
    hours: Vec<(String, String)>,
    kind: String,
    /// Whether the pointer takes squares away.
    clearing: bool,
    saving: bool,
    pub(super) picture: Option<egui::TextureHandle>,
}

impl App {
    pub(super) fn look_detection(&mut self, c: &CameraId) {
        self.fetch(Request::Detectors(c.clone()), |app, r| {
            app.heard(&r);
            let all = if let Response::Detectors(d) = r { d } else { Vec::new() };
            let d = &mut app.about.detection;
            if !all.iter().any(|a| a.kind == d.kind) {
                d.kind = all.first().map(|a| a.kind.clone()).unwrap_or_default();
            }
            if d.first.is_empty() {
                // If it looks at everything, the only thing to do is to take some of it away.
                d.clearing = all.iter().flat_map(|a| &a.zone).all(|z| !z.cells.contains('0'));
                d.first.clone_from(&all);
            }
            d.sent.clone_from(&all);
            d.now = Some(all);
        });
        self.fetch(Request::Plans(c.clone()), |app, r| {
            if let Response::Plans(p) = r {
                app.about.detection.plans_sent.clone_from(&p);
                app.about.detection.plans = p;
            }
        });
    }

    pub(super) fn look_picture(&mut self, c: &CameraId) {
        self.fetch(Request::Photo(c.clone(), Quality::Sub), |app, r| {
            let Response::Photo(jpeg) = r else { return };
            let Ok(photo) = image::load_from_memory(&jpeg) else { return };
            let photo = photo.thumbnail(1280, 1280).to_rgb8();
            let photo = egui::ColorImage::from_rgb([photo.width() as usize, photo.height() as usize], &photo);
            let texture = app.window.load_texture("zone", photo, egui::TextureOptions::LINEAR);
            app.about.detection.picture = Some(texture);
        });
    }

    pub(super) fn detection(&mut self, ui: &mut Ui, id: &CameraId) {
        self.see(&[]);
        let mut detection = std::mem::take(&mut self.about.detection);
        let mut copy = None;
        column(ui, 760.0, |ui| {
            let Some(all) = &mut detection.now else {
                ui.vertical_centered(|ui| ui.spinner());
                return;
            };
            if all.is_empty() {
                card(ui, |ui| ui.label(t("no_detectors")));
                return;
            }
            card(ui, |ui| when(ui, all));
            ui.label(theme::strong(t("where_and_when")));
            ui.horizontal(|ui| {
                let kinds: Vec<_> = all.iter().map(|d| (d.kind.clone(), word("kind", &d.kind))).collect();
                if let Some(kind) = theme::tabs(ui, &detection.kind, &kinds) {
                    detection.kind = kind;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| copy = self.copy(ui, id));
            });
            ui.add_space(4.0);
            let Some(one) = all.iter_mut().find(|d| d.kind == detection.kind) else { return };
            let first = detection.first.iter().find(|d| d.kind == one.kind);
            if one.zone.is_some() {
                card(ui, |ui| place(ui, one, first, detection.picture.as_ref(), &mut detection.clearing));
            }
            if one.sizes.is_some() {
                card(ui, |ui| how(ui, one));
            }
            let kind = &detection.kind;
            let ours = |p: &Plan| p.kind == *kind || (kind == MOTION && p.kind == "always");
            if detection.plans.iter().any(ours) {
                card(ui, |ui| {
                    ui.heading(t("when_it_acts"));
                    for p in detection.plans.iter_mut().filter(|p| ours(p)) {
                        let action = match p.task.as_str() {
                            "recording" => Action::Recording,
                            "email" => Action::Email,
                            "push" => Action::Push,
                            "buzzer" => Action::Buzzer,
                            "ftp" => Action::Ftp,
                            _ => Action::SirenOnAlarm,
                        };
                        let on = self.switches.get(id).and_then(|s| s.get(&action)).copied().unwrap_or(true);
                        plan(ui, p, &mut detection.hours, on);
                    }
                });
            }
        });
        // While the pointer is down it is not decided yet.
        if !detection.saving && !ui.input(|i| i.pointer.any_down()) {
            self.save(&mut detection, id);
        }
        self.about.detection = detection;
        if let Some(to) = copy {
            self.ask(Request::CopyDetection(id.clone(), to), |app, r| {
                if matches!(&r, Response::Done(d) if d.values().all(Option::is_none)) {
                    app.tell(t("copied").to_owned());
                }
                app.heard(&r);
            });
        }
    }

    /// Sends the first thing that is not as the camera has it. The next one goes when that is done.
    fn save(&self, detection: &mut Detection, id: &CameraId) {
        let new = detection.now.iter().flatten().find(|d| !detection.sent.contains(d));
        let request = if let Some(d) = new {
            let d = d.clone();
            detection.sent.retain(|s| s.kind != d.kind);
            detection.sent.push(d.clone());
            Request::SetDetector(id.clone(), d)
        } else if let Some(p) = detection.plans.iter().find(|p| !detection.plans_sent.contains(p)) {
            let p = p.clone();
            detection.plans_sent.retain(|s| (&s.task, &s.kind) != (&p.task, &p.kind));
            detection.plans_sent.push(p.clone());
            Request::SetPlan(id.clone(), p)
        } else {
            return;
        };
        detection.saving = true;
        let id = id.clone();
        self.fetch(request, move |app, r| {
            app.about.detection.saving = false;
            if let Response::Problem(p) = r {
                app.tell(problem_text(p));
                app.look_detection(&id);
            }
        });
    }

    fn copy(&self, ui: &mut Ui, id: &CameraId) -> Option<Target> {
        let others: Vec<_> = self.info.cameras.iter().filter(|c| c.id != *id && c.online).collect();
        if others.is_empty() {
            return None;
        }
        let mut to = None;
        ui.menu_button(t("copy_detection"), |ui| {
            ui.set_max_width(320.0);
            hint(ui, t("copy_detection_detail"));
            for c in &others {
                if ui.button(&c.name).clicked() {
                    to = Some(Target::These(vec![c.id.clone()]));
                }
            }
            if others.len() > 1 {
                ui.separator();
                if ui.button(t("all_cameras")).clicked() {
                    to = Some(Target::These(others.iter().map(|c| c.id.clone()).collect()));
                }
            }
            if to.is_some() {
                ui.close();
            }
        });
        to
    }
}

/// The picture of the camera, with what does not count in the dark.
fn place(
    ui: &mut Ui,
    d: &mut Detector,
    first: Option<&Detector>,
    picture: Option<&egui::TextureHandle>,
    clearing: &mut bool,
) {
    let sizes = d.sizes;
    let Some(zone) = &mut d.zone else { return };
    ui.heading(t("where_it_looks"));
    let ratio = picture.map_or(9.0 / 16.0, |p| p.resolution_vec2().y / p.resolution_vec2().x);
    let wide = ui.available_width();
    let (rect, r) = ui.allocate_exact_size(vec2(wide, wide * ratio), Sense::click_and_drag());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, t("where_it_looks")));
    match picture {
        Some(p) => egui::Image::new(p).paint_at(ui, rect),
        None => drop(ui.painter().rect_filled(rect, 0.0, look(ui).over)),
    }
    let (columns, rows) = (zone.columns as usize, zone.rows as usize);
    let cell = vec2(rect.width() / columns as f32, rect.height() / rows as f32);
    let brush = rect.width() / 22.0;
    if let Some(p) = r.interact_pointer_pos() {
        let from = if r.drag_started() { p } else { p - r.drag_delta() };
        paint(zone, from - rect.min.to_vec2(), p - rect.min.to_vec2(), cell, brush, !*clearing);
    }
    // One shape for all: side by side, squares that let see through would have lines between them.
    let mut dark = egui::Mesh::default();
    for (y, line) in zone.cells.as_bytes().chunks(columns).enumerate() {
        let mut x = 0;
        while x < columns {
            let run = line[x..].iter().take_while(|c| **c == line[x]).count();
            if line[x] == b'0' {
                let min = rect.min + vec2(x as f32 * cell.x, y as f32 * cell.y);
                let run = Rect::from_min_size(min, vec2(run as f32 * cell.x, cell.y));
                dark.add_colored_rect(run, Color32::from_black_alpha(175));
            }
            x += run;
        }
    }
    let painter = ui.painter().with_clip_rect(rect);
    painter.add(dark);
    let accent = look(ui).accent;
    if let Some(s) = sizes {
        for ((w, h), color) in [(s.min, accent), (s.max, Color32::WHITE)] {
            if (w, h) != (0, 0) {
                // The one that is not said is any.
                let part = |n: u16| if n == 0 { 1.0 } else { f32::from(n) / 1000.0 };
                let size = vec2(rect.width() * part(w), rect.height() * part(h));
                let place = Rect::from_center_size(rect.center(), size);
                painter.rect_stroke(place, 2.0, Stroke::new(2.0, color), StrokeKind::Inside);
            }
        }
    }
    if let Some(p) = r.hover_pos() {
        painter.circle_stroke(p, brush, Stroke::new(1.5, if *clearing { Color32::WHITE } else { accent }));
    }
    theme::round(ui, rect, 10, look(ui).card);
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let tools = [(false, t("zone_mark").to_owned()), (true, t("zone_clear").to_owned())];
        if let Some(c) = theme::tabs(ui, clearing, &tools) {
            *clearing = c;
        }
        ui.add_space(8.0);
        for (text, cell) in [("mark_all", "1"), ("mark_none", "0")] {
            if ui.button(t(text)).clicked() {
                zone.cells = cell.repeat(columns * rows);
            }
        }
        let first = first.and_then(|f| f.zone.as_ref()).filter(|f| *f != zone);
        if ui.add_enabled(first.is_some(), egui::Button::new(t("as_it_was"))).clicked()
            && let Some(f) = first
        {
            zone.clone_from(f);
        }
    });
    hint(ui, t("zone_about"));
}

/// Marks the squares under a round brush that goes from one place to another.
fn paint(zone: &mut Zone, from: Pos2, to: Pos2, cell: Vec2, brush: f32, on: bool) {
    let columns = zone.columns as usize;
    let way = to - from;
    let mark = |(i, c): (usize, char)| {
        let middle = pos2(((i % columns) as f32 + 0.5) * cell.x, ((i / columns) as f32 + 0.5) * cell.y);
        // The nearest point of the way.
        let part = ((middle - from).dot(way) / way.length_sq().max(1e-6)).clamp(0.0, 1.0);
        if middle.distance(from + way * part) <= brush { if on { '1' } else { '0' } } else { c }
    };
    zone.cells = zone.cells.chars().enumerate().map(mark).collect();
}

/// How much it takes for each thing, and for how long: what is most changed, all together.
fn when(ui: &mut Ui, all: &mut [Detector]) {
    ui.heading(t("when_it_alerts"));
    hint(ui, &format!("{}: {}", t("sensitivity"), t("sensitivity_detail")));
    hint(ui, &format!("{}: {}", t("alarm_delay"), t("alarm_delay_detail")));
    for d in all {
        let kind = word("kind", &d.kind);
        ui.add_space(8.0);
        ui.label(theme::strong(&kind));
        let least = i32::from(d.kind == MOTION);
        named(ui, "sensitivity", &kind, &mut d.sensitivity, least..=d.most);
        match &mut d.seconds {
            Some(seconds) => {
                let mut value = i32::from(*seconds);
                named(ui, "alarm_delay", &kind, &mut value, 0..=8);
                *seconds = value as u8;
            }
            None => hint(ui, t("motion_no_delay")),
        }
    }
}

/// A slider that says of what it is to whoever does not see it.
fn named(ui: &mut Ui, title: &str, kind: &str, value: &mut i32, range: std::ops::RangeInclusive<i32>) {
    let r = row(ui, t(title), "", |ui| theme::slider(ui, value, range));
    let name = format!("{}: {kind}", t(title));
    ui.ctx().accesskit_node_builder(r.id, |node| node.set_label(name));
}

fn how(ui: &mut Ui, d: &mut Detector) {
    ui.heading(t("how_it_looks"));
    if let Some(sizes) = &mut d.sizes {
        for (title, (w, h)) in [("smallest", &mut sizes.min), ("largest", &mut sizes.max)] {
            for (side, n) in [("wide", w), ("high", h)] {
                let mut value = i32::from(*n) / 10;
                let name = format!("{}: {}", t(title), t(side).to_lowercase());
                if row(ui, &name, "", |ui| theme::slider(ui, &mut value, 0..=100)).changed() {
                    *n = value as u16 * 10;
                }
            }
        }
        hint(ui, t("size_detail"));
    }
}

fn plan(ui: &mut Ui, p: &mut Plan, open: &mut Vec<(String, String)>, on: bool) {
    let all = |c: char| p.hours.chars().all(|h| h == c);
    let key = (p.task.clone(), p.kind.clone());
    let own = open.contains(&key) || !(all('0') || all('1'));
    let now = if own {
        "own_hours"
    } else if all('1') {
        "always"
    } else {
        "never"
    };
    let title = if p.kind == "always" { t("plan_always").to_owned() } else { word("plan", &p.task) };
    let detail = if on { "" } else { t("plan_off") };
    row(ui, &title, detail, |ui| {
        let list = ComboBox::from_id_salt(&key).selected_text(t(now)).width(150.0);
        list.show_ui(ui, |ui| {
            for one in ["never", "always", "own_hours"] {
                if ui.selectable_label(one == now, t(one)).clicked() && one != now {
                    open.retain(|k| *k != key);
                    match one {
                        "never" => p.hours = "0".repeat(7 * 24),
                        "always" => p.hours = "1".repeat(7 * 24),
                        _ => open.push(key.clone()),
                    }
                }
            }
        });
    });
    if own {
        // The menu cannot close itself while the hours are drawn.
        if !open.contains(&key) {
            open.push(key);
        }
        advanced::hours(ui, &format!("{} {}", p.task, p.kind), &mut p.hours);
        ui.add_space(6.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_brush_marks_the_way() {
        let mut zone = Zone { columns: 10, rows: 10, cells: "0".repeat(100) };
        paint(&mut zone, pos2(5.0, 5.0), pos2(95.0, 5.0), Vec2::splat(10.0), 6.0, true);
        assert_eq!(zone.cells, format!("{}{}", "1".repeat(10), "0".repeat(90)));
        paint(&mut zone, pos2(5.0, 5.0), pos2(5.0, 5.0), Vec2::splat(10.0), 6.0, false);
        assert!(zone.cells.starts_with("011"));
    }
}
