//! What was seen: the recordings and the alerts.

use std::time::Duration;

use camgrove_core::{CameraId, Moment, Piece, Quality, Recordings, Request, Response};
use eframe::egui::{self, Align, Button, Color32, FontId, Layout, RichText, Sense, Ui, Vec2, vec2};

use super::{App, Page, after, between, file, problem_text, seen_text, time, when};
use crate::live::Source;
use crate::text::{t, word};
use crate::theme::{self, icon, look};

/// What is always offered, as it is what cameras tell apart. The rest, only if there is some.
const MAIN: [&str; 4] = ["motion", "people", "dog_cat", "vehicle"];

/// A line of a list, that can be pressed: with what was seen, and the hour or the drawings at the end.
fn piece(ui: &mut Ui, (drawing, color): (&str, Color32), name: &str, at: &str, seen: &[String], here: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    r.widget_info(|| {
        let all = if seen.is_empty() { name.to_owned() } else { format!("{name}: {}", seen_text(seen)) };
        egui::WidgetInfo::selected(egui::Role::Button, true, here, all)
    });
    if ui.is_rect_visible(rect) {
        let look = look(ui);
        if here || r.hovered() {
            ui.painter().rect_filled(rect, 8.0, if here { look.soft } else { look.field });
        }
        let write = |at: egui::Pos2, align, text: &str, size, color| {
            ui.painter().text(at, align, text, FontId::proportional(size), color)
        };
        write(rect.left_center() + vec2(16.0, 0.0), egui::Align2::CENTER_CENTER, drawing, 17.0, color);
        let hour = write(rect.right_center() - vec2(10.0, 0.0), egui::Align2::RIGHT_CENTER, at, 12.5, look.weak);
        for (i, kind) in seen.iter().rev().enumerate() {
            let (drawing, color) = theme::kind(kind, look.weak);
            let place = rect.right_center() - vec2(18.0 + 20.0 * i as f32, 0.0);
            write(place, egui::Align2::CENTER_CENTER, drawing, 16.0, color);
        }
        let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), FontId::proportional(13.5), look.text);
        job.wrap = egui::text::TextWrapping::truncate_at_width(hour.left() - rect.left() - 40.0);
        let words = ui.painter().layout_job(job);
        ui.painter().galley(rect.left_center() + vec2(32.0, -words.size().y / 2.0), words, look.text);
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// What to list: everything, or only what was made by something. With how many there are of each.
fn kinds(ui: &mut Ui, found: &Recordings, only: &mut Option<String>) {
    let many = |k: &str| found.events.iter().filter(|e| e.2.iter().any(|s| s == k)).count();
    let mut all: Vec<&str> = MAIN.to_vec();
    for k in found.events.iter().flat_map(|e| &e.2).chain(only.as_ref()) {
        if !all.contains(&k.as_str()) {
            all.push(k);
        }
    }
    let mut new = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(6.0);
        ui.spacing_mut().button_padding = vec2(9.0, 5.0);
        for k in std::iter::once(None).chain(all.into_iter().map(Some)) {
            let look = look(ui);
            let here = only.as_deref() == k;
            let many = k.map_or(found.events.len(), many);
            let name = k.map_or_else(|| t("all").to_owned(), |k| word("kind", k));
            let color = if many == 0 && !here { look.weak } else { look.text };
            let mut job = egui::text::LayoutJob::default();
            let mut write = |text: &str, size, color| {
                let format = egui::TextFormat {
                    valign: Align::Center,
                    ..egui::TextFormat::simple(FontId::proportional(size), color)
                };
                job.append(text, 0.0, format);
            };
            if let Some(k) = k {
                let (drawing, color) = theme::kind(k, look.weak);
                write(&format!("{drawing} "), 15.0, color);
            }
            write(&name, 12.5, color);
            write(&format!("  {many}"), 12.0, look.weak);
            let fill = if here { look.soft } else { look.field };
            // Whole, in the next line if it does not fit in this one.
            let chip = Button::new(job).fill(fill).corner_radius(14).min_size(vec2(0.0, 28.0));
            let r = ui.add(chip.wrap_mode(egui::TextWrapMode::Extend));
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, here, format!("{name}: {many}")));
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                new = Some(k.map(str::to_owned));
            }
        }
    });
    ui.add_space(8.0);
    if let Some(new) = new {
        *only = new;
    }
}

impl App {
    pub(super) fn look_month(&mut self) {
        let Page::Recordings(id) = self.page.clone() else { return };
        let (year, month) = self.calendar.month;
        self.calendar.days.clear();
        self.ask(Request::Days(id, year as u16, month as u8), move |app, r| match r {
            Response::Days(d) if app.calendar.month == (year, month) => app.calendar.days = d,
            other => app.heard(&other),
        });
        self.look_day();
    }

    fn look_day(&mut self) {
        let Page::Recordings(id) = self.page.clone() else { return };
        let ((year, month), day) = (self.calendar.month, self.calendar.day);
        self.calendar.found = None;
        self.see(&[]);
        self.ask(Request::Recordings(id, (year as u16, month as u8, day as u8), Quality::Main), move |app, r| {
            if (app.calendar.month, app.calendar.day) == ((year, month), day) {
                app.heard(&r);
                app.calendar.found = Some(if let Response::Recordings(f) = r { f } else { Recordings::default() });
            }
        });
    }

    /// The days of a month. Those with something recorded can be chosen.
    fn month(&mut self, ui: &mut Ui) {
        let (year, month) = self.calendar.month;
        let first = jiff::civil::date(year, month, 1);
        let (mut other, mut chosen) = (None, None);
        let look = look(ui);
        ui.horizontal(|ui| {
            let name = t("months").split(' ').nth(month as usize - 1).unwrap_or_default();
            ui.label(theme::strong(format!("{name} {year}")));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for (drawing, name, by) in [(icon::CARET_RIGHT, "next", 1), (icon::CARET_LEFT, "previous", -1)] {
                    if theme::small(ui, drawing, t(name)).clicked() {
                        other = first.checked_add(jiff::Span::new().months(by)).ok();
                    }
                }
            });
        });
        let cell = vec2(ui.available_width() / 7.0, 32.0);
        ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
        // Their names start on Sunday, and the weeks on Monday.
        let names: Vec<_> = t("days_short").split(' ').collect();
        ui.horizontal(|ui| {
            for name in names.iter().cycle().skip(1).take(7) {
                let small = RichText::new(*name).size(11.5).color(look.weak);
                ui.add_sized([cell.x, 18.0], egui::Label::new(small).selectable(false));
            }
        });
        let before = first.weekday().to_monday_zero_offset();
        let weeks = (before + first.days_in_month() + 6) / 7;
        for week in 0..weeks {
            ui.horizontal(|ui| {
                for place in 0..7 {
                    let d = week * 7 + place - before + 1;
                    if d < 1 || d > first.days_in_month() {
                        ui.allocate_exact_size(cell, Sense::hover());
                        continue;
                    }
                    let (there, here) = (self.calendar.days.contains(&(d as u8)), d == self.calendar.day);
                    let text = RichText::new(d.to_string()).size(13.0);
                    let (text, fill) = match (here, there) {
                        (true, _) => (text.color(look.on_accent), look.accent),
                        (false, true) => (text.color(look.text), look.field),
                        _ => (text.color(look.weak.gamma_multiply(0.6)), Color32::TRANSPARENT),
                    };
                    let day = Button::new(text)
                        .fill(fill)
                        .stroke(egui::Stroke::NONE)
                        .corner_radius(8)
                        .min_size(vec2(30.0, 30.0));
                    let day = day.sense(if there { Sense::click() } else { Sense::hover() });
                    ui.allocate_ui_with_layout(cell, Layout::centered_and_justified(egui::Direction::TopDown), |ui| {
                        ui.spacing_mut().button_padding = Vec2::ZERO;
                        if ui.add(day).clicked() {
                            chosen = Some(d);
                        }
                    });
                }
            });
        }
        if let Some(o) = other {
            (self.calendar.month, self.calendar.day) = ((o.year(), o.month()), 1);
            self.look_month();
        } else if let Some(d) = chosen.filter(|d| *d != self.calendar.day) {
            self.calendar.day = d;
            self.look_day();
        }
    }

    pub(super) fn recordings(&mut self, ui: &mut Ui, id: &CameraId) {
        let mut chosen = None;
        let playing = self.views.iter().find_map(|v| v.source.when);
        egui::Panel::left("pieces")
            .exact_size(300.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().outer_margin(egui::Margin { right: 16, ..Default::default() }))
            .show(ui, |ui| {
                theme::card(ui, |ui| ui.scope(|ui| self.month(ui)));
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let Some(found) = &self.calendar.found else {
                        ui.vertical_centered(|ui| ui.spinner());
                        return;
                    };
                    if found.files.is_empty() && found.events.is_empty() {
                        theme::hint(ui, t("nothing_recorded"));
                    }
                    let only = &mut self.calendar.only;
                    // Some cameras do not say what they saw.
                    if found.events.is_empty() {
                        *only = None;
                    } else {
                        kinds(ui, found, only);
                    }
                    let look = look(ui);
                    let wanted = |e: &&Piece| only.as_ref().is_none_or(|o| e.2.contains(o));
                    let (events, files): (Vec<_>, Vec<_>) = (
                        found.events.iter().rev().filter(wanted).collect(),
                        found.files.iter().rev().filter(wanted).collect(),
                    );
                    if only.is_some() && events.is_empty() {
                        theme::hint(ui, t("nothing_like_it"));
                    }
                    for (a, b, seen) in events {
                        let drawing = theme::kind(seen.first().map_or("motion", String::as_str), look.weak);
                        if piece(ui, drawing, &seen_text(seen), &time(*a), &[], playing == Some((*a, *b))) {
                            chosen = Some((*a, *b));
                        }
                    }
                    if !files.is_empty() {
                        ui.add_space(10.0);
                        theme::hint(ui, t("whole_files"));
                    }
                    for (a, b, seen) in files {
                        let name = format!("{} – {}", time(*a), time(*b));
                        let drawing = (icon::FILM_STRIP, look.weak);
                        if piece(ui, drawing, &name, "", seen, playing == Some((*a, *b))) {
                            chosen = Some((*a, *b));
                        }
                    }
                });
            });
        if let Some(when) = chosen {
            self.see(&[Source { camera: id.clone(), quality: self.watched(), when: Some(when) }]);
        }
        let name = self.name(id);
        let Some(view) = self.views.iter().find(|v| v.source.when.is_some()) else {
            let (look, middle) = (look(ui), ui.max_rect().center());
            let write = |down, text, size| {
                let (at, font) = (middle + vec2(0.0, down), FontId::proportional(size));
                ui.painter().text(at, egui::Align2::CENTER_CENTER, text, font, look.weak);
            };
            write(-20.0, icon::FILM_STRIP, 40.0);
            write(16.0, t("choose_recording"), 14.0);
            return;
        };
        let Some((start, end)) = view.source.when else { return };
        let size = Vec2::new(ui.available_width(), (ui.available_height() - 126.0).max(120.0));
        if Self::view(ui, view, size, &name, true) {
            view.pause(!view.paused());
        }
        let state = view.state();
        let (mut to, mut save) = (None, false);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let (drawing, text) = if view.paused() { (icon::PLAY, "play") } else { (icon::PAUSE, "pause") };
            if theme::small(ui, drawing, t(text)).clicked() {
                view.pause(!view.paused());
            }
            ui.label(time(after(start, state.at)));
            let mut at = state.at.as_secs_f32();
            let total = between(start, end).as_secs_f32().max(1.0);
            ui.spacing_mut().slider_width = (ui.available_width() - 84.0).max(60.0);
            let slider = ui.add(egui::Slider::new(&mut at, 0.0..=total).show_value(false));
            theme::rail(ui, &slider, at / total, look(ui).back);
            if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                to = Some((after(start, Duration::from_secs_f32(at)), end));
            }
            theme::hint(ui, &time(end));
        });
        ui.horizontal(|ui| {
            let ways = [(false, t("fluent").to_owned()), (true, t("best").to_owned())];
            if let Some(best) = theme::tabs(ui, &self.calendar.best, &ways) {
                self.calendar.best = best;
                to = Some((after(start, state.at), end));
            }
            ui.add_space(8.0);
            let speeds = [50, 100, 200, 400, 800].map(|s| (s, format!("{}×", s as f32 / 100.0)));
            if let Some(speed) = theme::tabs(ui, &view.speed(), &speeds) {
                view.set_speed(speed);
                view.set_sound(speed == 100);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let button = ui.button(format!("{}  {}", icon::DOWNLOAD_SIMPLE, t("save")));
                button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("save")));
                save = button.clicked();
            });
        });
        theme::hint(ui, t("quality_detail"));
        if save {
            self.save_clip(id, &name, (start, end));
        }
        if to.is_some() {
            self.see(&[Source { camera: id.clone(), quality: self.watched(), when: to }]);
        }
    }

    fn watched(&self) -> Quality {
        if self.calendar.best { Quality::Main } else { Quality::Sub }
    }

    fn save_clip(&mut self, id: &CameraId, name: &str, when: (Moment, Moment)) {
        let (home, id, to) = (self.home.clone(), id.clone(), file(name, "mp4"));
        let (say, window) = (self.say.clone(), self.window.clone());
        self.tell(t("saving").to_owned());
        self.runtime.spawn(async move {
            let saved: Result<(), String> = async {
                let mut pieces = home.play(&id, when, Quality::Main).await.map_err(problem_text)?;
                let file = std::fs::File::create(&to).map_err(|e| e.to_string())?;
                let mut clip = camgrove_core::Mp4::new(std::io::BufWriter::new(file));
                while let Some(piece) = pieces.recv().await {
                    clip.push(&piece).map_err(|e| e.to_string())?;
                }
                clip.finish().map(drop).map_err(|e| e.to_string())
            }
            .await;
            let text = saved.map_or_else(|e| e, |()| to.display().to_string());
            let _ = say.send(Box::new(move |app| app.tell(text)));
            window.request_repaint();
        });
    }

    pub(super) fn alerts(&mut self, ui: &mut Ui) {
        self.see(&[]);
        if self.alerts.is_empty() {
            ui.vertical_centered(|ui| {
                let look = look(ui);
                ui.add_space(ui.available_height() * 0.3);
                ui.label(RichText::new(icon::BELL).size(40.0).color(look.weak));
                ui.label(RichText::new(t("no_alerts")).color(look.weak));
            });
            return;
        }
        let mut go = None;
        let mut wanted = Vec::new();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let (space, room) = (14.0, ui.available_width());
            let columns = ((room + space) / (260.0 + space)).floor().max(1.0);
            let wide = (room - space * (columns - 1.0)) / columns;
            for line in self.alerts.chunks(columns as usize) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space;
                    for a in line {
                        let picture = vec2(wide, wide * 9.0 / 16.0);
                        let (rect, r) = ui.allocate_exact_size(picture + vec2(0.0, 58.0), Sense::click());
                        let (what, look) = (seen_text(&a.seen), look(ui));
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &what));
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
                        let fill = if r.hovered() { look.field } else { look.card };
                        ui.painter().rect_filled(rect, 12.0, fill);
                        let top = egui::Rect::from_min_size(rect.min, picture);
                        let round = egui::CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 };
                        ui.painter().rect_filled(top, round, look.field);
                        match self.photos.get(&a.id) {
                            Some(Some(photo)) => egui::Image::new(photo).corner_radius(round).paint_at(ui, top),
                            Some(None) => {}
                            None => wanted.push(a.id),
                        }
                        let write = |down, text: &str, font, color| {
                            let place = top.left_bottom() + vec2(14.0, down);
                            ui.painter().text(place, egui::Align2::LEFT_CENTER, text, font, color);
                        };
                        write(20.0, &what, FontId::proportional(14.0), look.text);
                        write(40.0, &format!("{} · {}", a.name, when(a.at)), FontId::proportional(12.0), look.weak);
                        let stroke = egui::Stroke::new(1.0, look.line);
                        ui.painter().rect_stroke(rect, 12.0, stroke, egui::StrokeKind::Inside);
                        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            go = Some(Page::Live(a.camera.clone()));
                        }
                    }
                });
                ui.add_space(space - 8.0);
            }
        });
        for id in wanted {
            self.photos.insert(id, None);
            self.ask(Request::AlertPhoto(id), move |app, r| {
                let Response::Photo(jpeg) = r else { return };
                let Ok(photo) = image::load_from_memory(&jpeg) else { return };
                let photo = photo.thumbnail(900, 900).to_rgb8();
                let size = [photo.width() as usize, photo.height() as usize];
                let photo = egui::ColorImage::from_rgb(size, &photo);
                let texture = app.window.load_texture("photo", photo, egui::TextureOptions::LINEAR);
                app.photos.insert(id, Some(texture));
            });
        }
        if let Some(to) = go {
            self.go(to);
        }
    }
}
