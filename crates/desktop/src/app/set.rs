//! Where things are set: entering a device, those of the program, and those of a camera.

use camgrove_core::{
    Action, CameraId, Encoding, Home, Kind, Maintenance, Pairing, Quality, Request, Response, Setting, Target,
};
use eframe::egui::{self, Align, Button, Layout, RichText, Ui, Vec2};

use super::{App, Newer, Page, action_text, problem_text};
use crate::advanced;
use crate::text::{t, with, word};
use crate::theme::{self, card, column, hint, icon, look, row, switch};
use crate::update;

impl App {
    fn search(&mut self) {
        self.searching = true;
        self.ask(Request::Discover, |app, r| {
            app.searching = false;
            let known: Vec<_> = app.info.devices.iter().map(|d| d.host.as_str()).collect();
            let found = if let Response::Found(f) = r { f } else { Vec::new() };
            app.found = Some(found.into_iter().filter(|f| !known.contains(&f.as_str())).collect());
        });
    }

    /// A recorder or a camera: which one, and who enters.
    pub(super) fn enter(&mut self, ui: &mut Ui) {
        self.see(&[]);
        if self.found.is_none() && !self.searching {
            self.search();
        }
        let (mut enter, mut again) = (false, false);
        column(ui, 440.0, |ui| {
            ui.add_space(16.0);
            card(ui, |ui| {
                ui.label(theme::strong(t("add_camera")).size(18.0));
                ui.add_space(8.0);
                let field = |ui: &mut Ui, name: &str, text: &mut String, secret: bool| {
                    let label = ui.label(RichText::new(t(name)).size(12.5).color(look(ui).weak));
                    let edit = egui::TextEdit::singleline(text).password(secret).desired_width(f32::INFINITY);
                    let edit = ui.add(edit.margin(Vec2::new(12.0, 10.0))).labelled_by(label.id);
                    edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
                };
                enter |= field(ui, "address", &mut self.login.host, false);
                hint(ui, t("uid_where"));
                ui.add_space(8.0);
                enter |= field(ui, "user", &mut self.login.user, false);
                ui.add_space(8.0);
                enter |= field(ui, "password", &mut self.login.password, true);
                hint(ui, t("password_whose"));
                ui.add_space(12.0);
                let ready = !self.login.host.trim().is_empty() && !self.entering;
                let button = theme::primary(ui, t(if self.entering { "connecting" } else { "enter" }));
                let size = Vec2::new(ui.available_width(), 42.0);
                enter = (ui.add_enabled_ui(ready, |ui| ui.add_sized(size, button).clicked()).inner || enter) && ready;
                // What comes and goes is after the rest, not to move it.
                if let Some(p) = self.refused {
                    ui.colored_label(ui.visuals().error_fg_color, problem_text(p));
                }
            });
            card(ui, |ui| {
                row(ui, t("found_here"), "", |ui| {
                    again = ui
                        .add_enabled_ui(!self.searching, |ui| {
                            theme::small(ui, icon::ARROWS_CLOCKWISE, t("search_again")).clicked()
                        })
                        .inner;
                });
                if self.searching {
                    hint(ui, t("searching"));
                } else if self.found.as_ref().is_some_and(Vec::is_empty) {
                    hint(ui, t("none_found"));
                }
                for f in self.found.iter().flatten() {
                    if theme::place(ui, icon::HARD_DRIVES, f, self.login.host == *f, None) {
                        self.login.host.clone_from(f);
                    }
                }
            });
        });
        if again {
            self.search();
        }
        if enter {
            self.enter_now();
        }
    }

    fn enter_now(&mut self) {
        let mut login = self.login.clone();
        if let Some((host, port)) = self.login.host.rsplit_once(':')
            && let Ok(port) = port.trim().parse()
        {
            (login.host, login.port) = (host.to_owned(), port);
        }
        (self.entering, self.refused) = (true, None);
        self.ask(Request::AddDevice(login), |app, r| {
            app.entering = false;
            if let Response::Problem(p) = r {
                app.refused = Some(p);
                return;
            }
            app.login.host.clear();
            app.login.password.clear();
            app.found = None;
            app.go(Page::All);
            app.refresh();
        });
    }

    pub(super) fn settings(&mut self, ui: &mut Ui) {
        self.see(&[]);
        column(ui, 720.0, |ui| {
            card(ui, |ui| self.groups(ui));
            let hub = matches!(self.home, Home::Hub(_));
            for request in self.rules.show(ui, &self.info, hub) {
                self.order(request);
            }
            card(ui, |ui| self.hub(ui));
            card(ui, |ui| self.version(ui));
        });
    }

    fn groups(&mut self, ui: &mut Ui) {
        ui.heading(t("groups"));
        for (g, cameras) in self.info.groups.clone() {
            let names: Vec<_> = cameras.iter().map(|c| self.name(c)).collect();
            if row(ui, &g, &names.join(", "), |ui| theme::small(ui, icon::TRASH, t("remove")).clicked()) {
                self.order(Request::SetGroup(g, Vec::new()));
            }
        }
        ui.horizontal_wrapped(|ui| {
            for c in &self.info.cameras {
                let on = self.chosen.contains(&c.id);
                if ui.add(Button::selectable(on, &c.name).frame_when_inactive(true)).clicked() {
                    self.chosen.retain(|x| *x != c.id);
                    if !on {
                        self.chosen.push(c.id.clone());
                    }
                }
            }
        });
        ui.horizontal(|ui| {
            let name = egui::TextEdit::singleline(&mut self.naming).hint_text(t("name")).desired_width(220.0);
            ui.add(name.margin(Vec2::new(10.0, 7.0)));
            let ready = !self.naming.trim().is_empty() && !self.chosen.is_empty();
            if ui.add_enabled(ready, Button::new(t("new_group"))).clicked() {
                let cameras = std::mem::take(&mut self.chosen);
                let name = std::mem::take(&mut self.naming).trim().to_owned();
                self.order(Request::SetGroup(name, cameras));
            }
        });
    }

    fn hub(&mut self, ui: &mut Ui) {
        ui.heading(t("hub"));
        hint(ui, t("hub_detail"));
        if let Home::Hub(_) = self.home {
            if ui.button(t("hub_leave")).clicked() {
                self.use_hub(None);
            }
            return;
        }
        ui.horizontal(|ui| {
            let link = egui::TextEdit::singleline(&mut self.link).hint_text(t("hub_link")).password(true);
            ui.add(link.desired_width(320.0).margin(Vec2::new(10.0, 7.0)));
            if ui.add_enabled(!self.link.is_empty(), Button::new(t("use_a_hub"))).clicked() {
                match std::mem::take(&mut self.link).trim().parse::<Pairing>() {
                    Ok(link) => self.use_hub(Some(&link)),
                    Err(_) => self.tell(t("bad_link").to_owned()),
                }
            }
        });
    }

    fn version(&mut self, ui: &mut Ui) {
        ui.heading(with("version", &[env!("CARGO_PKG_VERSION")]));
        let (mut look, mut take) = (false, None);
        match &self.newer {
            Newer::Looking => drop(ui.spinner()),
            Newer::Nothing | Newer::UpToDate => {
                ui.horizontal(|ui| {
                    look = ui.button(t("check_updates")).clicked();
                    if matches!(self.newer, Newer::UpToDate) {
                        hint(ui, t("up_to_date"));
                    }
                });
            }
            Newer::There(new) => {
                ui.label(theme::strong(with("update_available", &[&new.version])));
                ui.label(&new.notes);
                ui.horizontal(|ui| {
                    if ui.add(theme::primary(ui, t("download"))).clicked() {
                        take = Some(new.clone());
                    }
                    if ui.button(t("open_github")).clicked() {
                        update::open(update::PAGE.as_ref());
                    }
                });
            }
            Newer::Coming(new, n) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!("{}  {} MB", new.package.name, n >> 20));
                });
            }
            Newer::Here(file) => {
                hint(ui, &file.display().to_string());
                if let (true, Some(folder)) = (ui.button(t("open_folder")).clicked(), file.parent()) {
                    update::open(folder.as_os_str());
                }
            }
        }
        if look {
            self.newer = Newer::Looking;
            self.look_for_updates(true);
        }
        if let Some(new) = take {
            self.download(new);
        }
    }

    pub(super) fn camera(&mut self, ui: &mut Ui, id: &CameraId) {
        self.see(&[]);
        let mut orders = Vec::new();
        let mut more = advanced::Orders::default();
        column(ui, 720.0, |ui| {
            let switches = self.switches.get(id).cloned().unwrap_or_default();
            if !switches.is_empty() {
                card(ui, |ui| self.alarms(ui, id, switches, &mut orders));
            }
            if let Some(e) = &self.about.encodings {
                card(ui, |ui| {
                    ui.heading(t("quality"));
                    let both = [(Quality::Main, &e.main, "quality_main"), (Quality::Sub, &e.sub, "quality_sub")];
                    for ((which, now, title), all) in both.into_iter().zip(&self.about.qualities) {
                        let Some(now) = now else { continue };
                        let text =
                            |e: &Encoding| format!("{}×{} · {} fps · {} kbit/s", e.width, e.height, e.fps, e.kbps);
                        row(ui, t(title), "", |ui| {
                            let list = egui::ComboBox::from_id_salt(title).selected_text(text(now)).width(270.0);
                            list.show_ui(ui, |ui| {
                                for one in all {
                                    if ui.selectable_label(text(one) == text(now), text(one)).clicked() {
                                        let to = Encoding { codec: now.codec, audio: now.audio, ..one.clone() };
                                        orders.push(Request::SetQuality(id.clone(), which, to));
                                    }
                                }
                            });
                        });
                    }
                    hint(ui, t("quality_real"));
                });
            }
            if self.about.settings.is_none() {
                ui.vertical_centered(|ui| ui.spinner());
            }
            let settings = self.about.settings.iter_mut().flatten().collect::<Vec<_>>();
            for section in settings.into_iter().collect::<Vec<_>>().chunk_by_mut(|a, b| a.section == b.section) {
                card(ui, |ui| {
                    ui.heading(word("section", &section[0].section));
                    for s in section {
                        if edit(ui, s) {
                            orders.push(Request::Set(id.clone(), s.id.clone(), s.value.clone()));
                        }
                    }
                });
            }
            advanced::extras(ui, id, &mut self.about.extras, &mut more);
            card(ui, |ui| advanced::documents(ui, id, &mut self.about.extras, &mut more));
            advanced::users(ui, id, &mut self.about.extras, &mut more);
            card(ui, |ui| self.device(ui, id, &mut orders));
        });
        orders.append(&mut more.requests);
        for request in orders {
            if let Request::ChangeUser(..) = request {
                let c = id.clone();
                self.ask(request, move |app, r| {
                    app.heard(&r);
                    app.look_users(&c);
                });
            } else {
                self.order(request);
            }
        }
        let still = |app: &Self, c: &CameraId| matches!(&app.page, Page::Camera(x) if x == c);
        // Only once.
        if more.look && !std::mem::replace(&mut self.about.looking, true) {
            let c = id.clone();
            self.ask(Request::Documents(id.clone()), move |app, r| {
                app.heard(&r);
                if still(app, &c) {
                    app.about.extras.documents = Some(if let Response::Names(n) = r { n } else { Vec::new() });
                }
            });
        }
        if let Some(name) = more.open {
            let c = id.clone();
            self.ask(Request::Document(id.clone(), name.trim_end_matches('*').to_owned()), move |app, r| {
                app.heard(&r);
                if let Response::Fields(fields) = r
                    && still(app, &c)
                {
                    app.about.extras.before.clone_from(&fields);
                    app.about.extras.open = Some((name, fields));
                }
            });
        }
    }

    /// What it does when it sees something.
    fn alarms(
        &self,
        ui: &mut Ui,
        id: &CameraId,
        switches: impl IntoIterator<Item = (Action, bool)>,
        orders: &mut Vec<Request>,
    ) {
        ui.heading(t("section_alarms"));
        for (action, mut on) in switches {
            // It may be on here and off in the recorder: then nothing happens.
            let general = self.general.get(&id.device).and_then(|g| g.get(&action)).copied().unwrap_or(true);
            let detail = if general { "" } else { t("general_off") };
            if switch(ui, &mut on, action_text(action), detail) {
                orders.push(Request::Do { action, on, to: Target::These(vec![id.clone()]) });
            }
        }
        if self.info.mail {
            row(ui, t("mail_here"), "", |ui| {
                ui.menu_button(t("turn_on"), |ui| {
                    ui.set_max_width(420.0);
                    ui.label(t("mail_here_detail"));
                    if ui.button(t("turn_on")).clicked() {
                        orders.push(Request::MailHere(id.clone()));
                        ui.close();
                    }
                })
            });
        }
    }

    fn device(&self, ui: &mut Ui, id: &CameraId, orders: &mut Vec<Request>) {
        let device = self.info.devices.iter().find(|d| d.id == id.device);
        ui.heading(device.map_or("", |d| &d.model));
        let mut lines = Vec::new();
        if let Some(d) = device {
            lines.extend([("firmware", d.firmware.clone()), ("address", d.host.clone())]);
        }
        if let Some(h) = &self.about.health {
            lines.extend(h.battery.map(|b| ("battery", format!("{b} %"))));
            lines.extend(h.wifi.map(|w| ("wifi", w.to_string())));
            lines.extend(h.disk.map(|(all, free)| ("disk", format!("{} / {} GB", free / 1000, all / 1000))));
        }
        for (name, value) in lines {
            row(ui, t(name), "", |ui| ui.label(RichText::new(value).color(look(ui).weak)));
        }
        if let Some(d) = device {
            let mut anywhere = d.anywhere;
            // Its only address may be its number: there is nothing to go back to.
            ui.add_enabled_ui(!camgrove_core::is_uid(&d.host), |ui| {
                if switch(ui, &mut anywhere, t("anywhere"), "") {
                    orders.push(Request::Anywhere(id.device.clone(), anywhere));
                }
            });
            hint(ui, t("anywhere_detail"));
        }
        ui.add_space(6.0);
        ui.with_layout(Layout::left_to_right(Align::Center).with_main_wrap(true), |ui| {
            if ui.button(t("set_clock")).clicked() {
                orders.push(Request::Maintain(id.device.clone(), Maintenance::SetClock));
            }
            // These are asked twice, by being inside of a menu.
            for (text, request) in [
                ("reboot", Request::Maintain(id.device.clone(), Maintenance::Reboot)),
                ("update_camera", Request::Maintain(id.device.clone(), Maintenance::Update)),
                ("remove_camera", Request::RemoveDevice(id.device.clone())),
            ] {
                ui.menu_button(t(text), |ui| {
                    if ui.add(theme::danger(ui, t(text), true)).clicked() {
                        orders.push(request);
                        ui.close();
                    }
                });
            }
        });
    }
}

/// Lets change a setting. Gives whether it has to be sent.
fn edit(ui: &mut Ui, s: &mut Setting) -> bool {
    let name = word("set", &s.id);
    match &s.kind {
        Kind::OnOff => {
            let mut on = s.value == "1";
            let changed = switch(ui, &mut on, &name, "");
            if changed {
                s.value = u8::from(on).to_string();
            }
            changed
        }
        Kind::Range(from, to) => {
            let mut value = s.value.parse().unwrap_or(*from);
            let slider = row(ui, &name, "", |ui| theme::slider(ui, &mut value, *from..=*to));
            if slider.changed() {
                s.value = value.to_string();
            }
            // Only when it is let go, not at each step.
            slider.drag_stopped()
                || slider.lost_focus()
                || (slider.changed() && !slider.dragged() && !slider.has_focus())
        }
        Kind::Choice(all) => {
            let before = s.value.clone();
            row(ui, &name, "", |ui| {
                let list = egui::ComboBox::from_id_salt(&s.id).selected_text(word("choice", &s.value)).width(230.0);
                list.show_ui(ui, |ui| {
                    for c in all {
                        ui.selectable_value(&mut s.value, c.clone(), word("choice", c));
                    }
                });
            });
            s.value != before
        }
        Kind::Text => row(ui, &name, "", |ui| {
            let text = egui::TextEdit::singleline(&mut s.value).char_limit(31).desired_width(230.0);
            ui.add(text.margin(Vec2::new(10.0, 7.0))).lost_focus()
        }),
    }
}
