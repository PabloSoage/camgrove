//! What a camera keeps that has no place of its own: its documents, and what only some cameras have.

use std::collections::BTreeMap;

use camgrove_core::{CameraId, Chime, Field, Request, User, UserChange};
use eframe::egui::{self, Color32, Rect, RichText, Sense, Ui, pos2, vec2};

use crate::text::{t, word};
use crate::theme::{self, card, hint, icon, row, switch};

/// What is known of it.
#[derive(Default)]
pub struct Extras {
    /// The names, or nothing yet.
    pub documents: Option<Vec<String>>,
    /// The one that is open.
    pub open: Option<(String, Vec<Field>)>,
    /// As it was before the changes that are not saved.
    pub before: Vec<Field>,
    pub chimes: Vec<Chime>,
    pub watch: Option<(bool, u32)>,
    pub scenes: Option<Scenes>,
    pub users: Option<Vec<User>>,
    /// Whoever is being let in, or whose password is being changed.
    new: Newcomer,
}

#[derive(Default)]
struct Newcomer {
    name: String,
    password: String,
    admin: bool,
}

/// The one that is on, and all of them.
type Scenes = (Option<u32>, Vec<(u32, String)>);

/// What has to be done after drawing.
#[derive(Default)]
pub struct Orders {
    pub requests: Vec<Request>,
    pub look: bool,
    pub open: Option<String>,
}

fn last(path: &str) -> (&str, &str) {
    path.rsplit_once('/').map_or(("", path), |(parent, name)| (parent, name))
}

/// How many columns has a table of zeros and ones: hours of a week, or a zone of the picture.
fn columns(field: &Field, sizes: &BTreeMap<String, usize>) -> Option<usize> {
    let len = field.value.len();
    if len < 48 || field.value.bytes().any(|b| b != b'0' && b != b'1') {
        return None;
    }
    if len == 7 * 24 {
        return Some(24);
    }
    sizes.get(last(&field.path).0).copied().filter(|c| (8..=256).contains(c) && len.is_multiple_of(*c))
}

fn grid(ui: &mut Ui, field: &mut Field, columns: usize, can: bool) {
    if let Some((_, name)) = field.path.split_once('/') {
        ui.label(name);
    }
    let rows = field.value.len() / columns;
    let height = if rows == 7 { 154.0 } else { 288.0 };
    let (r, painter) = ui.allocate_painter(vec2(512.0, height), if can { Sense::drag() } else { Sense::hover() });
    // The names of the days go before.
    let area = Rect::from_min_max(r.rect.min + vec2(if rows == 7 { 36.0 } else { 0.0 }, 0.0), r.rect.max);
    let mut cells = std::mem::take(&mut field.value).into_bytes();
    let cell = vec2(area.width() / columns as f32, height / rows as f32);
    let at = |p: egui::Pos2| {
        let p = p - area.min;
        let within = |v: f32, max: usize| (v.max(0.0) as usize).min(max - 1);
        within(p.y / cell.y, rows) * columns + within(p.x / cell.x, columns)
    };
    let id = ui.scope_id().with(&field.path);
    if let Some(p) = r.interact_pointer_pos().filter(|_| can) {
        // The first square says whether to mark or to clear the others.
        let first = || if cells[at(p)] == b'0' { b'1' } else { b'0' };
        let before = ui.data(|d| d.get_temp(id));
        let mark = before.unwrap_or_else(first);
        ui.data_mut(|d| d.insert_temp(id, mark));
        // A fast mouse skips squares.
        let moved = if before.is_some() { r.drag_delta() } else { egui::Vec2::ZERO };
        let steps = (moved.x / cell.x).abs().max((moved.y / cell.y).abs()).ceil() as usize;
        (0..=steps).for_each(|i| cells[at(p - moved * (i as f32 / steps.max(1) as f32))] = mark);
    } else {
        ui.data_mut(|d| d.remove::<u8>(id));
    }
    let on = theme::look(ui).accent;
    painter.rect_filled(area, 0.0, ui.visuals().extreme_bg_color);
    // One for each run of marked squares, and not one for each square.
    for row in 0..rows {
        let mut x = 0;
        while x < columns {
            let run = cells[row * columns + x..(row + 1) * columns].iter().take_while(|c| **c == b'1').count();
            if run > 0 {
                let min = area.min + vec2(x as f32 * cell.x, row as f32 * cell.y);
                painter.rect_filled(Rect::from_min_size(min, vec2(run as f32 * cell.x, cell.y)), 0.0, on);
            }
            x += run.max(1);
        }
    }
    let line = egui::Stroke::new(1.0, theme::look(ui).line);
    let (across, down) = if rows == 7 { (24, 7) } else { (16, 9) };
    for i in 0..=across {
        let x = area.min.x + area.width() * i as f32 / across as f32;
        painter.line_segment([pos2(x, area.min.y), pos2(x, area.max.y)], line);
    }
    for i in 0..=down {
        let y = area.min.y + height * i as f32 / down as f32;
        painter.line_segment([pos2(area.min.x, y), pos2(area.max.x, y)], line);
    }
    if rows == 7 {
        for (day, name) in t("days_short").split(' ').enumerate() {
            let p = pos2(r.rect.min.x, area.min.y + cell.y * (day as f32 + 0.5));
            painter.text(
                p,
                egui::Align2::LEFT_CENTER,
                name,
                egui::FontId::proportional(13.0),
                ui.visuals().text_color(),
            );
        }
        for hour in [0, 6, 12, 18] {
            let p = area.min + vec2(cell.x * hour as f32 + 3.0, 2.0);
            painter.text(
                p,
                egui::Align2::LEFT_TOP,
                format!("{hour} h"),
                egui::FontId::proportional(12.0),
                Color32::WHITE,
            );
        }
    }
    // It was only zeros and ones.
    field.value = String::from_utf8(cells).unwrap_or_default();
}

/// The hours of a week, `1` or `0`.
pub fn hours(ui: &mut Ui, name: &str, hours: &mut String) {
    let mut field = Field { path: name.to_owned(), value: std::mem::take(hours) };
    grid(ui, &mut field, 24, true);
    *hours = field.value;
}

/// Everything, with its own names.
pub fn documents(ui: &mut Ui, id: &CameraId, about: &mut Extras, orders: &mut Orders) {
    let shown = egui::CollapsingHeader::new(RichText::new(t("advanced")).heading()).show(ui, |ui| {
        hint(ui, t("advanced_about"));
        let Some(names) = &about.documents else {
            ui.spinner();
            return;
        };
        let now = about.open.as_ref().map(|(n, _)| n.clone()).unwrap_or_default();
        let title = |n: &str| word("doc", n.trim_end_matches('*'));
        let chosen = if now.is_empty() { String::new() } else { title(&now) };
        egui::ComboBox::from_id_salt("document").selected_text(chosen).width(360.0).height(400.0).show_ui(ui, |ui| {
            for n in names {
                if ui.selectable_label(*n == now, title(n)).clicked() {
                    orders.open = Some(n.clone());
                }
            }
        });
        let Some((name, fields)) = &mut about.open else { return };
        let can = !name.ends_with('*');
        if !can {
            hint(ui, t("only_read"));
        }
        let size = |f: &Field| Some((last(&f.path).0.to_owned(), f.value.parse().ok()?));
        let sizes = fields.iter().filter(|f| last(&f.path).1 == "columns").filter_map(size).collect();
        egui::Grid::new("fields").num_columns(2).striped(true).show(ui, |ui| {
            for f in fields.iter_mut().filter(|f| last(&f.path).1 != "channelId" && columns(f, &sizes).is_none()) {
                let name = last(&f.path).1.to_owned();
                ui.label(&name).on_hover_text(&f.path);
                let secret = name.to_lowercase().contains("password") || name == "key";
                if name.to_lowercase().contains("enable") && ["0", "1"].contains(&f.value.as_str()) {
                    let mut on = f.value == "1";
                    if ui.add_enabled_ui(can, |ui| theme::toggle(ui, &mut on, &name).changed()).inner {
                        f.value = u8::from(on).to_string();
                    }
                } else {
                    let edit = egui::TextEdit::singleline(&mut f.value).password(secret).desired_width(320.0);
                    ui.add_enabled(can, edit);
                }
                ui.end_row();
            }
        });
        for f in fields.iter_mut() {
            if let Some(c) = columns(f, &sizes) {
                grid(ui, f, c, can);
            }
        }
        let changed: Vec<Field> = fields.iter().filter(|f| !about.before.contains(f)).cloned().collect();
        if can {
            // These can leave the camera where nobody finds it: they are asked twice.
            let delicate = ["wifi", "network"].contains(&name.as_str());
            let mut save = false;
            ui.add_enabled_ui(!changed.is_empty(), |ui| {
                if delicate {
                    ui.menu_button(t("save"), |ui| {
                        ui.label(t("may_be_lost"));
                        save = ui.button(t("save")).clicked();
                    });
                } else {
                    save = ui.button(t("save")).clicked();
                }
            });
            if save {
                orders.requests.push(Request::SetDocument(id.clone(), name.clone(), changed));
                orders.open = Some(name.clone());
            }
        }
    });
    orders.look |= shown.fully_open() && about.documents.is_none();
}

fn field(text: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).desired_width(150.0).margin(vec2(10.0, 7.0))
}

/// Who can enter the device with its password.
pub fn users(ui: &mut Ui, id: &CameraId, about: &mut Extras, orders: &mut Orders) {
    let Some(users) = &about.users else { return };
    let mut change = |c| orders.requests.push(Request::ChangeUser(id.device.clone(), c));
    let new = &mut about.new;
    card(ui, |ui| {
        ui.heading(t("users"));
        for u in users {
            row(ui, &u.name, t(if u.admin { "user_admin" } else { "user_looks" }), |ui| {
                ui.menu_button(icon::TRASH, |ui| {
                    if ui.add(theme::danger(ui, &format!("{}: {}", t("remove"), u.name), true)).clicked() {
                        change(UserChange::Remove(u.name.clone()));
                        ui.close();
                    }
                })
                .response
                .on_hover_text(t("remove"));
                ui.menu_button(t("new_password"), |ui| {
                    ui.add(field(&mut new.password).password(true));
                    if ui.add_enabled(!new.password.is_empty(), theme::primary(ui, t("save"))).clicked() {
                        change(UserChange::Password(u.name.clone(), std::mem::take(&mut new.password)));
                        ui.close();
                    }
                });
            });
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.add(field(&mut new.name).hint_text(t("user")));
            ui.add(field(&mut new.password).password(true).hint_text(t("password")));
            let ready = !new.name.trim().is_empty() && !new.password.is_empty();
            if ui.add_enabled(ready, egui::Button::new(t("new_user"))).clicked() {
                let Newcomer { name, password, admin } = std::mem::take(new);
                change(UserChange::Add(User { name: name.trim().to_owned(), admin }, password));
            }
        });
        switch(ui, &mut new.admin, t("user_admin"), "");
    });
}

/// Chimes, and a place to go back to.
pub fn extras(ui: &mut Ui, id: &CameraId, about: &mut Extras, orders: &mut Orders) {
    if let Some((on, seconds)) = &mut about.watch {
        card(ui, |ui| {
            let set = |on, seconds, here| Request::SetWatchPoint { camera: id.clone(), on, seconds, here };
            if switch(ui, on, t("watch_point"), "") {
                orders.requests.push(set(*on, *seconds, false));
            }
            let mut value = *seconds as i32;
            let slider = row(ui, t("watch_point_seconds"), "", |ui| theme::slider(ui, &mut value, 10..=300));
            *seconds = value as u32;
            if slider.drag_stopped() || slider.lost_focus() {
                orders.requests.push(set(*on, *seconds, false));
            }
            if ui.button(t("watch_point_here")).clicked() {
                orders.requests.push(set(*on, *seconds, true));
            }
        });
    }
    for c in &mut about.chimes {
        card(ui, |ui| {
            ui.heading(format!("{}: {}", t("chimes"), c.name));
            let mut value = c.volume as i32;
            let volume = row(ui, t("chime_volume"), "", |ui| theme::slider(ui, &mut value, 0..=4));
            c.volume = value as _;
            let mut changed = volume.drag_stopped() || volume.lost_focus();
            changed |= switch(ui, &mut c.led, t("chime_led"), "");
            for (what, on, _) in &mut c.sounds {
                changed |= switch(ui, on, &word("seen", if what == "md" { "motion" } else { what }), "");
            }
            if changed {
                orders.requests.push(Request::SetChime(id.clone(), c.clone()));
            }
            ui.horizontal(|ui| {
                if ui.button(t("chime_ring")).clicked() {
                    orders.requests.push(Request::Ring(id.clone(), c.id, 1));
                }
                if ui.button(t("chime_silence")).clicked() {
                    orders.requests.push(Request::SilenceChime(id.clone(), c.id, 3600));
                }
            });
        });
    }
}

/// The scenes of a hub.
pub fn scenes(ui: &mut Ui, device: &str, about: &mut Extras, orders: &mut Orders) {
    if let Some((now, all)) = &mut about.scenes {
        card(ui, |ui| {
            ui.heading(t("scenes"));
            let none = (None, t("no_scene").to_owned());
            let all: Vec<_> =
                std::iter::once(none).chain(all.iter().map(|(n, name)| (Some(*n), name.clone()))).collect();
            if let Some(n) = theme::tabs(ui, now, &all) {
                *now = n;
                orders.requests.push(Request::SetScene(device.to_owned(), n));
            }
        });
    }
}
