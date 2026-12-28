//! An NVR: its cameras, its disks, who enters it, and the rest of what is of the whole of it.

use camgrove_core::{CameraId, DeviceInfo, Disk, Maintenance, Request, Response, Target};
use eframe::egui::{self, Align, Layout, ProgressBar, RichText, Ui, vec2};

use super::{App, Page, action_text, problem_text, set};
use crate::advanced;
use crate::text::{t, with, word};
use crate::theme::{self, card, column, hint, icon, look, row, switch};

#[derive(Default)]
pub(super) struct Machine {
    disks: Option<Vec<Disk>>,
    /// Whether somebody knows what is lost with a format.
    sure: bool,
    /// The new name, once it is being written.
    name: Option<String>,
    trying: bool,
}

impl App {
    pub(super) fn look_machine(&mut self, id: &str) {
        self.look_users(id);
        self.look_device_settings(id);
        self.fetch(Request::Disks(id.to_owned()), |app, r| {
            if let Response::Disks(d) = r {
                app.about.machine.disks = Some(d);
            }
        });
        self.fetch(Request::Scenes(id.to_owned()), |app, r| {
            if let Response::Scenes(now, all) = r {
                app.about.extras.scenes = Some((now, all));
            }
        });
    }

    fn look_device_settings(&self, id: &str) {
        self.fetch(Request::DeviceSettings(id.to_owned()), |app, r| {
            app.heard(&r);
            let all = if let Response::Settings(s) = r { s } else { Vec::new() };
            app.about.of_device = (Some(all.clone()), all);
        });
    }

    /// The names of the pages, to go from one to another. Gives the one that is seen.
    pub(super) fn pages(&mut self, ui: &mut Ui, pages: &[&str]) -> String {
        let now = if pages.contains(&self.about.tab.as_str()) { self.about.tab.clone() } else { pages[0].to_owned() };
        let all: Vec<_> = pages.iter().map(|p| ((*p).to_owned(), word("page", p))).collect();
        if let Some(other) = theme::tabs(ui, &now, &all) {
            self.about.tab = other;
        }
        ui.add_space(4.0);
        now
    }

    /// The settings of a device that are in a page.
    fn device_settings(&mut self, ui: &mut Ui, device: &str, page: &str) {
        let (Some(all), sent) = &mut self.about.of_device else {
            ui.vertical_centered(|ui| ui.spinner());
            return;
        };
        let mut changes = Vec::new();
        let mut ours: Vec<_> = all.iter_mut().zip(sent.iter()).filter(|(s, _)| s.page == page).collect();
        for section in ours.chunk_by_mut(|(a, _), (b, _)| a.section == b.section) {
            card(ui, |ui| {
                let (name, together) = (section[0].0.section.clone(), section[0].0.together);
                set::title(ui, &name);
                for (s, before) in section.iter_mut() {
                    if set::edit(ui, s) && !together && s.value != before.value {
                        changes = vec![(s.id.clone(), s.value.clone())];
                    }
                }
                if !together {
                    return;
                }
                let new: Vec<_> = section.iter().filter(|(s, b)| s.value != b.value).collect();
                let whole = || new.iter().map(|(s, _)| (s.id.clone(), s.value.clone())).collect();
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!new.is_empty(), |ui| {
                        if name != "network" {
                            let button = theme::primary(ui, t("save"));
                            if ui.add(button).clicked() {
                                changes = whole();
                            }
                            return;
                        }
                        // This one is asked twice: with a mistake, somebody has to go to where the device is.
                        ui.menu_button(t("save"), |ui| {
                            ui.set_max_width(320.0);
                            ui.label(t("about_network"));
                            if ui.add(theme::danger(ui, t("change_network"), true)).clicked() {
                                changes = whole();
                                ui.close();
                            }
                        });
                    });
                    hint(ui, if new.is_empty() { "" } else { t("unsaved") });
                });
            });
        }
        if changes.is_empty() {
            return;
        }
        let id = device.to_owned();
        self.fetch(Request::SetDevice(id.clone(), changes.clone()), move |app, r| {
            if let Response::Problem(p) = r {
                app.tell(problem_text(p));
                return app.look_device_settings(&id);
            }
            let (now, sent) = &mut app.about.of_device;
            for s in now.iter_mut().flatten().chain(sent) {
                if let Some((_, value)) = changes.iter().find(|(id, _)| *id == s.id) {
                    // Nobody has to see a password again.
                    s.value = if s.kind == camgrove_core::Kind::Secret { String::new() } else { value.clone() };
                }
            }
            app.tell(t("done").to_owned());
        });
    }

    pub(super) fn device(&mut self, ui: &mut Ui, id: &str) {
        self.see(&[]);
        let Some(device) = self.info.devices.iter().find(|d| d.id == id).cloned() else { return self.go(Page::All) };
        let mut orders = Vec::new();
        let mut more = advanced::Orders::default();
        // Its documents are asked for through a camera that is connected.
        let through = self.info.cameras.iter().find(|c| c.id.device == id && c.online);
        let first = through.map_or_else(|| CameraId { device: id.to_owned(), channel: 0 }, |c| c.id.clone());
        column(ui, 720.0, |ui| {
            if let Some(p) = device.problem {
                card(ui, |ui| ui.colored_label(ui.visuals().error_fg_color, problem_text(p)));
            }
            let page = self.pages(ui, &["general", "notices", "clock", "network", "more"]);
            if page == "general" {
                card(ui, |ui| self.cameras_of(ui, &device, &mut orders));
            }
            if let Some(general) = self.general.get(id).cloned().filter(|_| page == "general") {
                card(ui, |ui| {
                    ui.heading(t("general"));
                    hint(ui, t("general_detail"));
                    for (action, mut on) in general {
                        if switch(ui, &mut on, action_text(action), "") {
                            self.set_general(id, action, on);
                        }
                    }
                });
            }
            self.machine(ui, &page, &device, &first, &mut orders, &mut more);
        });
        self.send(&first, orders, more);
    }

    fn cameras_of(&mut self, ui: &mut Ui, device: &DeviceInfo, orders: &mut Vec<Request>) {
        ui.heading(t("cameras"));
        let cameras: Vec<_> = self.info.cameras.iter().filter(|c| c.id.device == device.id).cloned().collect();
        let on = cameras.iter().filter(|c| c.online).count();
        hint(ui, &with("connected_count", &[&on.to_string(), &cameras.len().to_string()]));
        let mut go = None;
        for c in cameras {
            let state = t(if c.online { "connected" } else { "offline" });
            row(ui, &format!("{}. {}", c.id.channel + 1, c.name), state, |ui| {
                ui.menu_button(icon::TRASH, |ui| {
                    ui.set_max_width(320.0);
                    ui.label(t("hide_camera_detail"));
                    if ui.add(theme::danger(ui, &format!("{}: {}", t("remove_camera"), c.name), true)).clicked() {
                        orders.push(Request::Hide(c.id.clone(), true));
                        ui.close();
                    }
                })
                .response
                .on_hover_text(t("remove_camera"));
                if theme::small(ui, icon::SCAN, &format!("{}: {}", t("section_detection"), c.name)).clicked() {
                    go = Some(Page::Detection(c.id.clone()));
                }
                if theme::small(ui, icon::GEAR_SIX, &format!("{}: {}", t("settings"), c.name)).clicked() {
                    go = Some(Page::Camera(c.id.clone()));
                }
            });
        }
        if !device.hidden.is_empty() {
            ui.separator();
            ui.label(theme::strong(t("removed_cameras")));
            for (channel, name) in &device.hidden {
                row(ui, &format!("{}. {name}", channel + 1), "", |ui| {
                    if ui.button(t("show_camera")).clicked() {
                        let id = CameraId { device: device.id.clone(), channel: *channel };
                        orders.push(Request::Hide(id, false));
                    }
                });
            }
        }
        if device.recorder {
            hint(ui, t("free_channel"));
        }
        if let Some(to) = go {
            self.go(to);
        }
    }

    /// What is of the whole of a device, also when it is only a camera.
    pub(super) fn machine(
        &mut self,
        ui: &mut Ui,
        page: &str,
        device: &DeviceInfo,
        first: &CameraId,
        orders: &mut Vec<Request>,
        more: &mut advanced::Orders,
    ) {
        match page {
            "general" => {
                if self.about.machine.disks.as_ref().is_some_and(|d| !d.is_empty()) {
                    card(ui, |ui| self.disks(ui, &device.id));
                }
                card(ui, |ui| self.keep_well(ui, device, orders));
            }
            "notices" => {
                self.device_settings(ui, &device.id, page);
                self.try_email(ui, device);
            }
            "clock" => self.device_settings(ui, &device.id, page),
            "network" => {
                self.device_settings(ui, &device.id, page);
                advanced::users(ui, first, &mut self.about.extras, more);
            }
            "more" if device.recorder => {
                advanced::scenes(ui, &device.id, &mut self.about.extras, more);
                card(ui, |ui| advanced::documents(ui, first, &mut self.about.extras, more));
            }
            _ => {}
        }
    }

    fn try_email(&mut self, ui: &mut Ui, device: &DeviceInfo) {
        card(ui, |ui| {
            row(ui, t("email_test"), t("email_test_detail"), |ui| {
                let trying = self.about.machine.trying;
                if ui.add_enabled(!trying, egui::Button::new(t("email_test"))).clicked() {
                    self.about.machine.trying = true;
                    self.fetch(Request::TryEmail(device.id.clone()), |app, r| {
                        app.about.machine.trying = false;
                        match r {
                            Response::Problem(p) => app.tell(problem_text(p)),
                            _ => app.tell(t("email_sent").to_owned()),
                        }
                    });
                }
            });
        });
    }

    fn disks(&mut self, ui: &mut Ui, device: &str) {
        ui.heading(t("disks"));
        let mut format = None;
        let look = look(ui);
        for d in self.about.machine.disks.iter().flatten() {
            let gigas = |mb: u64| (mb / 1000).to_string();
            let detail =
                if d.ready { with("disk_free", &[&gigas(d.free), &gigas(d.size)]) } else { t("disk_bad").into() };
            row(ui, &with("disk_number", &[&(d.number + 1).to_string()]), &detail, |ui| {
                let menu = ui.menu_button(t("format_disk"), |ui| {
                    ui.set_max_width(320.0);
                    ui.label(t("format_detail"));
                    ui.checkbox(&mut self.about.machine.sure, t("format_sure"));
                    let sure = self.about.machine.sure;
                    if ui.add_enabled(sure, theme::danger(ui, t("format_disk"), true)).clicked() {
                        format = Some(d.number);
                        ui.close();
                    }
                });
                if menu.inner.is_none() && menu.response.clicked() {
                    self.about.machine.sure = false;
                }
            });
            if d.ready && d.size > 0 {
                let used = 1.0 - d.free as f32 / d.size as f32;
                ui.add(ProgressBar::new(used).desired_height(6.0).fill(look.accent));
                ui.add_space(6.0);
            }
        }
        if let Some(n) = format {
            self.about.machine.sure = false;
            let id = device.to_owned();
            self.fetch(Request::Format(id.clone(), n), move |app, r| {
                match r {
                    Response::Problem(p) => app.tell(problem_text(p)),
                    _ => app.tell(t("format_done").to_owned()),
                }
                app.look_machine(&id);
            });
        }
    }

    fn keep_well(&mut self, ui: &mut Ui, device: &DeviceInfo, orders: &mut Vec<Request>) {
        ui.heading(&device.model);
        let new = self.about.machine.name.get_or_insert_with(|| device.name.clone());
        row(ui, t("name"), "", |ui| {
            let ready = !new.trim().is_empty() && new.trim() != device.name;
            if ui.add_enabled(ready, egui::Button::new(t("save"))).clicked() {
                orders.push(Request::Rename(device.id.clone(), new.trim().to_owned()));
            }
            ui.add(egui::TextEdit::singleline(new).char_limit(31).desired_width(220.0).margin(vec2(10.0, 7.0)));
        });
        let mut lines = vec![("firmware", device.firmware.clone()), ("address", device.host.clone())];
        if let Some(h) = &self.about.health {
            lines.extend(h.battery.map(|b| ("battery", format!("{b} %"))));
            lines.extend(h.wifi.map(|w| ("wifi", w.to_string())));
        }
        for (name, value) in lines {
            row(ui, t(name), "", |ui| ui.label(RichText::new(value).color(look(ui).weak)));
        }
        let mut anywhere = device.anywhere;
        // Its only address may be its number: there is nothing to go back to.
        ui.add_enabled_ui(!camgrove_core::is_uid(&device.host), |ui| {
            if switch(ui, &mut anywhere, t("anywhere"), "") {
                orders.push(Request::Anywhere(device.id.clone(), anywhere));
            }
        });
        hint(ui, t("anywhere_detail"));
        ui.add_space(6.0);
        ui.with_layout(Layout::left_to_right(Align::Center).with_main_wrap(true), |ui| {
            if ui.button(t("set_clock")).clicked() {
                orders.push(Request::Maintain(device.id.clone(), Maintenance::SetClock));
            }
            // These are asked twice, by being inside of a menu.
            for (text, request) in [
                ("reboot", Request::Maintain(device.id.clone(), Maintenance::Reboot)),
                ("update_camera", Request::Maintain(device.id.clone(), Maintenance::Update)),
                ("remove_camera", Request::RemoveDevice(device.id.clone())),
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

    pub(super) fn is_of(&self, target: &Target, id: &CameraId) -> bool {
        match target {
            Target::All => true,
            Target::Device(d) => id.device == *d,
            Target::Group(g) => self.info.groups.get(g).is_none_or(|g| g.contains(id)),
            Target::These(all) => all.contains(id),
        }
    }

    pub(super) fn target_name(&self, target: &Target) -> String {
        match target {
            Target::Device(d) => {
                self.info.devices.iter().find(|x| x.id == *d).map_or_else(String::new, |d| d.name.clone())
            }
            Target::Group(g) => g.clone(),
            _ => t("all").to_owned(),
        }
    }

    /// What can be chosen: all, one recorder, or a group.
    pub(super) fn targets(&self) -> Vec<(Target, String)> {
        let mut all = vec![Target::All];
        if self.info.devices.len() > 1 {
            all.extend(self.info.devices.iter().filter(|d| d.recorder).map(|d| Target::Device(d.id.clone())));
        }
        all.extend(self.info.groups.keys().cloned().map(Target::Group));
        all.into_iter().map(|t| (t.clone(), self.target_name(&t))).collect()
    }
}
