//! The parts of the picture that a camera covers, drawn over it.

use camgrove_core::{Area, CameraId, Hidden, Request, Response};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, WidgetInfo, vec2};

use super::{App, problem_text};
use crate::text::{t, with};
use crate::theme::{self, card, hint, look, switch};

/// Something smaller is a click that moved a little.
const LEAST: u16 = 15;

/// What is known of it, and what has been changed here.
#[derive(Default)]
pub(super) struct Covered {
    now: Option<Hidden>,
    /// As the camera has it.
    sent: Hidden,
    /// As it was when the page was opened.
    first: Hidden,
    /// Where the one that is being drawn starts.
    from: Option<Pos2>,
    saving: bool,
}

impl App {
    pub(super) fn look_hidden(&self, c: &CameraId) {
        self.fetch(Request::Hidden(c.clone()), |app, r| {
            let Response::Hidden(hidden) = r else { return };
            let c = &mut app.about.covered;
            if c.now.is_none() {
                c.first.clone_from(&hidden);
            }
            c.sent.clone_from(&hidden);
            c.now = Some(hidden);
        });
    }

    pub(super) fn hidden(&mut self, ui: &mut Ui, id: &CameraId) {
        let c = &mut self.about.covered;
        let Some(now) = &mut c.now else { return };
        card(ui, |ui| {
            ui.heading(t("hidden_areas"));
            hint(ui, t("hidden_areas_about"));
            switch(ui, &mut now.on, t("set_privacy_mask"), "");
            if now.most == 0 {
                return hint(ui, t("hidden_areas_turn"));
            }
            draw(ui, now, self.about.detection.picture.as_ref(), &mut c.from);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!now.areas.is_empty(), egui::Button::new(t("remove_all"))).clicked() {
                    now.areas.clear();
                }
                if ui.add_enabled(*now != c.first, egui::Button::new(t("as_it_was"))).clicked() {
                    now.clone_from(&c.first);
                }
                hint(ui, &with("hidden_areas_count", &[&now.areas.len().to_string(), &now.most.to_string()]));
            });
        });
        // While the pointer is down it is not decided yet.
        if c.saving || *now == c.sent || ui.input(|i| i.pointer.any_down()) {
            return;
        }
        c.saving = true;
        c.sent.clone_from(now);
        let (request, id) = (Request::SetHidden(id.clone(), now.clone()), id.clone());
        self.fetch(request, move |app, r| {
            app.about.covered.saving = false;
            if let Response::Problem(p) = r {
                app.tell(problem_text(p));
                app.look_hidden(&id);
            }
        });
    }
}

/// The picture: what is dragged over is covered, and what is covered is in sight again with a click.
fn draw(ui: &mut Ui, hidden: &mut Hidden, picture: Option<&egui::TextureHandle>, from: &mut Option<Pos2>) {
    let ratio = picture.map_or(9.0 / 16.0, |p| p.resolution_vec2().y / p.resolution_vec2().x);
    let wide = ui.available_width();
    let (rect, r) = ui.allocate_exact_size(vec2(wide, wide * ratio), Sense::click_and_drag());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, t("hidden_areas")));
    match picture {
        Some(p) => egui::Image::new(p).paint_at(ui, rect),
        None => drop(ui.painter().rect_filled(rect, 0.0, look(ui).over)),
    }
    let pointer = r.interact_pointer_pos();
    if r.drag_started() {
        *from = ui.input(|i| i.pointer.press_origin());
    }
    let drawing = from.zip(pointer).map(|(a, b)| between(rect, a, b));
    if r.clicked()
        && let Some(p) = pointer
    {
        // The last one is above the others.
        if let Some(i) = hidden.areas.iter().rposition(|a| place(rect, a).contains(p)) {
            hidden.areas.remove(i);
        }
    }
    let room = hidden.areas.len() < hidden.most.into();
    if r.drag_stopped() {
        *from = None;
        if let Some(a) = drawing.filter(|a| room && a.width >= LEAST && a.height >= LEAST) {
            hidden.areas.push(a);
            hidden.on = true;
        }
    }
    let painter = ui.painter().with_clip_rect(rect);
    let over = r.hover_pos().filter(|_| from.is_none());
    for a in &hidden.areas {
        let at = place(rect, a);
        painter.rect_filled(at, 0.0, Color32::from_black_alpha(if hidden.on { 215 } else { 110 }));
        let line = if over.is_some_and(|p| at.contains(p)) { look(ui).accent } else { Color32::from_white_alpha(170) };
        painter.rect_stroke(at, 0.0, Stroke::new(1.5, line), StrokeKind::Inside);
    }
    if let Some(a) = drawing.filter(|_| r.dragged()) {
        let color = if room { look(ui).accent } else { ui.visuals().error_fg_color };
        painter.rect_filled(place(rect, &a), 0.0, color.gamma_multiply(0.3));
        painter.rect_stroke(place(rect, &a), 0.0, Stroke::new(2.0, color), StrokeKind::Inside);
    }
    theme::round(ui, rect, 10, look(ui).card);
}

fn between(rect: Rect, a: Pos2, b: Pos2) -> Area {
    let part = |p: Pos2| {
        let p = (rect.clamp(p) - rect.min) / rect.size() * 1000.0;
        (p.x.round() as u16, p.y.round() as u16)
    };
    let (a, b) = (part(a), part(b));
    Area { x: a.0.min(b.0), y: a.1.min(b.1), width: a.0.abs_diff(b.0), height: a.1.abs_diff(b.1) }
}

fn place(rect: Rect, a: &Area) -> Rect {
    let at = |x: u16, y: u16| rect.min + vec2(f32::from(x), f32::from(y)) / 1000.0 * rect.size();
    Rect::from_min_max(at(a.x, a.y), at(a.x + a.width, a.y + a.height))
}

#[cfg(test)]
mod tests {
    use eframe::egui::pos2;

    use super::*;

    #[test]
    fn an_area_is_drawn_in_any_direction() {
        let rect = Rect::from_min_size(pos2(100.0, 50.0), vec2(800.0, 450.0));
        let area = Area { x: 250, y: 200, width: 500, height: 800 };
        // Also out of the picture.
        for (a, b) in [((300.0, 140.0), (700.0, 900.0)), ((700.0, 140.0), (300.0, 900.0))] {
            assert_eq!(between(rect, a.into(), b.into()), area);
        }
        assert_eq!(between(rect, place(rect, &area).min, place(rect, &area).max), area);
    }
}
