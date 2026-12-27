//! The modes, which change many things at once, and the guards, which do things by themselves.

use camgrove_core::{Action, Guard, HomeInfo, Request, Step, Target};
use eframe::egui::{self, Ui};

use crate::app::{SWITCHES, action_text, seen_text};
use crate::text::t;
use crate::theme::{self, card, hint, icon, row, switch};

const SEEN: [&str; 8] = ["visitor", "face", "people", "package", "cry", "vehicle", "dog_cat", "motion"];
const NIGHT: (u16, u16) = (23 * 60, 7 * 60);

struct Mode {
    name: String,
    to: Target,
    steps: Vec<(Action, Option<bool>)>,
}

/// What is being changed.
#[derive(Default)]
pub struct Rules {
    mode: Option<Mode>,
    guard: Option<Guard>,
}

impl Rules {
    /// Gives what has to be asked for.
    pub fn show(&mut self, ui: &mut Ui, info: &HomeInfo, hub: bool) -> Vec<Request> {
        let mut requests = Vec::new();
        card(ui, |ui| self.modes(ui, info, &mut requests));
        card(ui, |ui| self.guards(ui, info, hub, &mut requests));
        requests
    }

    fn modes(&mut self, ui: &mut Ui, info: &HomeInfo, requests: &mut Vec<Request>) {
        ui.heading(t("modes"));
        hint(ui, t("modes_detail"));
        let edit = |name: &str, steps: &[Step]| Mode {
            name: name.to_owned(),
            to: steps.first().map_or(Target::All, |s| s.to.clone()),
            steps: SWITCHES
                .into_iter()
                .chain([Action::Push])
                .map(|a| (a, steps.iter().find(|s| s.action == a).map(|s| s.on)))
                .collect(),
        };
        for (name, steps) in &info.modes {
            let what: Vec<_> = steps
                .iter()
                .map(|s| format!("{}: {}", action_text(s.action), t(if s.on { "turn_on" } else { "turn_off" })))
                .collect();
            row(ui, name, &what.join(" · "), |ui| {
                if theme::small(ui, icon::TRASH, t("remove")).clicked() {
                    requests.push(Request::SetMode(name.clone(), Vec::new()));
                }
                if theme::small(ui, icon::PENCIL_SIMPLE, t("change")).clicked() {
                    self.mode = Some(edit(name, steps));
                }
            });
        }
        let Some(mode) = &mut self.mode else {
            if ui.button(t("new_mode")).clicked() {
                self.mode = Some(edit("", &[]));
            }
            return;
        };
        let mut close = false;
        ui.separator();
        ui.scope(|ui| {
            name_field(ui, &mut mode.name);
            target(ui, "mode", &mut mode.to, info);
            for (action, on) in &mut mode.steps {
                row(ui, action_text(*action), "", |ui| {
                    let all = [(None, "as_it_is"), (Some(true), "turn_on"), (Some(false), "turn_off")];
                    if let Some(new) = theme::tabs(ui, on, &all.map(|(v, text)| (v, t(text).to_owned()))) {
                        *on = new;
                    }
                });
            }
            let steps = || {
                let some = mode.steps.iter().filter_map(|(action, on)| Some((*action, (*on)?)));
                some.map(|(action, on)| Step { action, on, to: mode.to.clone() }).collect::<Vec<_>>()
            };
            let ready = !mode.name.trim().is_empty() && mode.steps.iter().any(|s| s.1.is_some());
            close = save(ui, ready, || requests.push(Request::SetMode(mode.name.trim().to_owned(), steps())));
        });
        if close {
            self.mode = None;
        }
    }

    fn guards(&mut self, ui: &mut Ui, info: &HomeInfo, hub: bool, requests: &mut Vec<Request>) {
        ui.heading(t("guards"));
        hint(ui, t("guards_detail"));
        for guard in &info.guards {
            let mut on = guard.on;
            let hours = guard.hours.map_or_else(String::new, |(a, b)| format!(" · {} – {}", clock(a), clock(b)));
            let does: Vec<_> = guard.actions.iter().map(|a| action_text(*a)).collect();
            let what = format!("{}{hours} → {}", seen_text(&guard.seen), does.join(", "));
            row(ui, &guard.name, &what, |ui| {
                if theme::toggle(ui, &mut on, &guard.name).changed() {
                    requests.push(Request::SetGuard(Guard { on, ..guard.clone() }));
                }
                if theme::small(ui, icon::TRASH, t("remove")).clicked() {
                    requests.push(Request::RemoveGuard(guard.name.clone()));
                }
                if theme::small(ui, icon::PENCIL_SIMPLE, t("change")).clicked() {
                    self.guard = Some(guard.clone());
                }
            });
        }
        let Some(guard) = &mut self.guard else {
            if ui.button(t("new_guard")).clicked() {
                self.guard = Some(Guard {
                    name: String::new(),
                    on: true,
                    cameras: Target::All,
                    seen: vec!["people".into()],
                    hours: Some(NIGHT),
                    actions: vec![Action::Siren],
                    to: Target::All,
                });
            }
            return;
        };
        let mut close = false;
        ui.separator();
        ui.scope(|ui| {
            name_field(ui, &mut guard.name);
            ui.label(theme::strong(t("guard_when")));
            ui.horizontal_wrapped(|ui| {
                for s in SEEN {
                    toggle(ui, &mut guard.seen, s.to_owned(), &seen_text(&[s.to_owned()]));
                }
            });
            target(ui, "seen", &mut guard.cameras, info);
            ui.label(theme::strong(t("guard_hours")));
            let mut always = guard.hours.is_none();
            if switch(ui, &mut always, t("always"), "") {
                guard.hours = (!always).then_some(NIGHT);
            }
            ui.horizontal(|ui| {
                if let Some((from, until)) = &mut guard.hours {
                    for (text, minute) in [("from", from), ("until", until)] {
                        ui.label(t(text));
                        let time = egui::DragValue::new(minute).range(0..=24 * 60 - 1).speed(5);
                        ui.add(time.custom_formatter(|n, _| clock(n as u16)).custom_parser(minutes));
                    }
                }
            });
            ui.label(theme::strong(t("guard_then")));
            ui.horizontal_wrapped(|ui| {
                for a in [Action::Siren, Action::Spotlight, Action::Recording] {
                    toggle(ui, &mut guard.actions, a, action_text(a));
                }
            });
            target(ui, "then", &mut guard.to, info);
            hint(ui, t(if hub { "guard_hub" } else { "guard_computer" }));
            let ready = !guard.name.trim().is_empty() && !guard.seen.is_empty() && !guard.actions.is_empty();
            close = save(ui, ready, || {
                requests.push(Request::SetGuard(Guard { name: guard.name.trim().to_owned(), ..guard.clone() }));
            });
        });
        if close {
            self.guard = None;
        }
    }
}

fn name_field(ui: &mut Ui, name: &mut String) {
    ui.add(egui::TextEdit::singleline(name).hint_text(t("name")).desired_width(260.0).margin(egui::vec2(10.0, 7.0)));
}

/// Gives whether it is finished with, saved or not.
fn save(ui: &mut Ui, ready: bool, keep: impl FnOnce()) -> bool {
    ui.horizontal(|ui| {
        let saved = ui.add_enabled(ready, theme::primary(ui, t("save"))).clicked();
        if saved {
            keep();
        }
        ui.button(t("cancel")).clicked() || saved
    })
    .inner
}

fn toggle<T: PartialEq>(ui: &mut Ui, all: &mut Vec<T>, one: T, text: &str) {
    let on = all.contains(&one);
    if ui.add(egui::Button::selectable(on, text).frame_when_inactive(true)).clicked() {
        if on {
            all.retain(|x| *x != one);
        } else {
            all.push(one);
        }
    }
}

/// All, a group, or one by one.
fn target(ui: &mut Ui, id: &str, to: &mut Target, info: &HomeInfo) {
    ui.push_id(id, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(to, Target::All, t("all"));
            for d in info.devices.iter().filter(|d| d.recorder && info.devices.len() > 1) {
                ui.selectable_value(to, Target::Device(d.id.clone()), &d.name);
            }
            for g in info.groups.keys() {
                ui.selectable_value(to, Target::Group(g.clone()), g);
            }
            for c in &info.cameras {
                let mut these = if let Target::These(t) = to { t.clone() } else { Vec::new() };
                toggle(ui, &mut these, c.id.clone(), &c.name);
                if these.is_empty() {
                    if matches!(to, Target::These(_)) {
                        *to = Target::All;
                    }
                } else {
                    *to = Target::These(these);
                }
            }
        });
    });
}

fn clock(minute: u16) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

/// The minute of the day of an hour written by hand: `7`, `7:30`.
fn minutes(text: &str) -> Option<f64> {
    let (hours, minutes) = text.trim().split_once(':').unwrap_or((text.trim(), "0"));
    let (hours, minutes): (u16, u16) = (hours.parse().ok()?, minutes.parse().ok()?);
    (hours < 24 && minutes < 60).then(|| f64::from(hours * 60 + minutes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_are_read_as_they_are_written() {
        for minute in [0, 7 * 60 + 5, 24 * 60 - 1] {
            assert_eq!(minutes(&clock(minute)), Some(f64::from(minute)));
        }
        assert_eq!(minutes(" 7"), Some(420.0));
        assert!(["24:00", "7:60", "x", ""].iter().all(|t| minutes(t).is_none()));
    }
}
