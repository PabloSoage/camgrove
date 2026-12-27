//! The window: the cameras at the left, what is used every day above, and the rest in the middle.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use camgrove_core::{
    Action, Alert, CameraId, Encoding, Encodings, Health, Home, HomeInfo, Kind, Login, Maintenance, Moment, News,
    Pairing, Patrol, Problem, Quality, Recordings, Request, Response, Setting, Store, Target, Turn,
};
use eframe::egui::{self, Align, Color32, Layout, RichText, Ui, Vec2};
use tokio::runtime::Runtime;

use crate::advanced::{self, Extras};
use crate::live::{Source, View};
use crate::paint::{self, Canvas};
use crate::rules::Rules;
use crate::sound::{Microphone, Voice};
use crate::text::{t, with, word};
use crate::update;

const RED: Color32 = Color32::from_rgb(0xb3, 0x26, 0x1e);
pub const SWITCHES: [Action; 3] = [Action::Email, Action::SirenOnAlarm, Action::Recording];
const SIREN: Duration = Duration::from_secs(180);
/// How long a camera records when it is told to.
const RECORD: Duration = Duration::from_secs(60);

/// Something to do in the window when an answer comes.
type Then = Box<dyn FnOnce(&mut App) + Send>;

#[derive(Clone, PartialEq)]
enum Page {
    All,
    Live(CameraId),
    Recordings(CameraId),
    Alerts,
    Settings,
    /// Where a device is entered for the first time.
    Enter,
    Camera(CameraId),
}

/// What is known of the camera whose page is open.
#[derive(Default)]
struct About {
    settings: Option<Vec<Setting>>,
    encodings: Option<Encodings>,
    qualities: [Vec<Encoding>; 2],
    health: Option<Health>,
    presets: Vec<camgrove_core::Preset>,
    replies: Vec<(u32, String)>,
    patrols: Vec<Patrol>,
    /// Whether it has another lens, and whether it is the one seen.
    lenses: (bool, bool),
    /// Whether the best quality is wanted, once somebody has said it.
    best: Option<bool>,
    /// When it was told to record by itself.
    recording: Option<Instant>,
    extras: Extras,
    looking: bool,
}

/// What is known of newer versions of this program.
#[derive(Default)]
enum Newer {
    #[default]
    Nothing,
    Looking,
    UpToDate,
    There(update::Update),
    /// How much of it has come.
    Coming(update::Update, u64),
    Here(PathBuf),
}

struct Calendar {
    month: (i16, i8),
    day: i8,
    days: Vec<u8>,
    found: Option<Recordings>,
}

pub struct App {
    window: egui::Context,
    runtime: Arc<Runtime>,
    store: Store,
    home: Home,
    say: Sender<Then>,
    hear: Receiver<Then>,
    info: HomeInfo,
    known: bool,
    switches: BTreeMap<CameraId, BTreeMap<Action, bool>>,
    alerts: Vec<Alert>,
    photos: HashMap<u64, Option<egui::TextureHandle>>,
    page: Page,
    group: Option<String>,
    views: Vec<View>,
    /// Those that are not seen any more, and still have something in the graphics card.
    old: Vec<Arc<std::sync::Mutex<Canvas>>>,
    about: About,
    calendar: Calendar,
    message: Option<(String, Instant)>,
    sirens: Option<Instant>,
    asking: Option<Vec<(CameraId, String, bool)>>,
    /// The devices of this network, once they were looked for.
    found: Option<Vec<String>>,
    searching: bool,
    login: Login,
    entering: bool,
    /// Why the last device was not entered. It stays until it is tried again.
    refused: Option<Problem>,
    link: String,
    naming: String,
    chosen: Vec<CameraId>,
    rules: Rules,
    voice: Option<(CameraId, Microphone)>,
    microphone: fn(u32, Voice) -> Option<Microphone>,
    newer: Newer,
}

fn problem_text(p: Problem) -> String {
    let name = match p {
        Problem::Unreachable => "unreachable",
        Problem::UnknownNumber => "unknown_number",
        Problem::Offline => "offline",
        Problem::Login => "login",
        Problem::AccountDevice => "account_device",
        Problem::Unsupported => "unsupported",
        Problem::Refused => "refused",
        Problem::Unknown => "unknown",
        Problem::NotPaired => "not_paired",
        Problem::WrongHub => "wrong_hub",
        Problem::Version => "version",
        Problem::Storage => "storage",
    };
    word("problem", name)
}

/// A button that stays pressed. Gives whether it changed.
fn switch(ui: &mut Ui, on: &mut bool, text: &str) -> bool {
    let clicked = ui.add(egui::Button::new(text).selected(*on)).clicked();
    *on ^= clicked;
    clicked
}

pub fn action_text(a: Action) -> &'static str {
    match a {
        Action::Siren => t("action_siren"),
        Action::Spotlight => t("action_spotlight"),
        Action::Email => t("action_email"),
        Action::SirenOnAlarm => t("action_siren_on_alarm"),
        Action::Recording => t("action_recording"),
        Action::Push => t("action_push"),
        Action::Privacy => t("action_privacy"),
    }
}

pub fn seen_text(seen: &[String]) -> String {
    seen.iter().map(|s| word("seen", s)).collect::<Vec<_>>().join(", ")
}

/// The time here of something in milliseconds since 1970.
fn when(ms: u64) -> String {
    let at = jiff::Timestamp::from_millisecond(ms as i64).unwrap_or_default();
    at.to_zoned(jiff::tz::TimeZone::system()).strftime("%d/%m %H:%M:%S").to_string()
}

fn after(m: Moment, by: Duration) -> Moment {
    let ((y, mo, d), (h, mi, s)) = (m.date, m.time);
    let date = jiff::civil::DateTime::new(y as i16, mo as i8, d as i8, h as i8, mi as i8, s as i8, 0);
    let later = date.ok().and_then(|x| x.checked_add(jiff::SignedDuration::from_secs(by.as_secs() as i64)).ok());
    later.map_or(m, |l| Moment {
        date: (l.year() as u16, l.month() as u8, l.day() as u8),
        time: (l.hour() as u8, l.minute() as u8, l.second() as u8),
    })
}

fn between(a: Moment, b: Moment) -> Duration {
    let day = |m: Moment| jiff::civil::date(m.date.0 as i16, m.date.1 as i8, m.date.2 as i8);
    let second = |m: Moment| i64::from(m.time.0) * 3600 + i64::from(m.time.1) * 60 + i64::from(m.time.2);
    let days = day(a).until(day(b)).map_or(0, |s| i64::from(s.get_days()));
    Duration::from_secs((days * 86400 + second(b) - second(a)).max(0) as u64)
}

fn time(m: Moment) -> String {
    format!("{:02}:{:02}:{:02}", m.time.0, m.time.1, m.time.2)
}

/// Where photos and videos are left.
fn file(name: &str, kind: &str) -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default();
    let videos = if cfg!(target_os = "macos") { "Movies" } else { "Videos" };
    let folder = PathBuf::from(home).join(if kind == "mp4" { videos } else { "Pictures" }).join("Camgrove");
    let _ = std::fs::create_dir_all(&folder);
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).collect();
    folder.join(format!("{clean} {}.{kind}", jiff::Zoned::now().strftime("%Y-%m-%d %H.%M.%S")))
}

impl App {
    pub fn new(
        window: &egui::Context,
        store: Store,
        microphone: fn(u32, Voice) -> Option<Microphone>,
    ) -> std::io::Result<Self> {
        let mut style = egui::Style::default();
        style.spacing.item_spacing = Vec2::new(10.0, 8.0);
        style.spacing.button_padding = Vec2::new(12.0, 7.0);
        for (kind, size) in [
            (egui::TextStyle::Body, 15.0),
            (egui::TextStyle::Button, 15.0),
            (egui::TextStyle::Heading, 21.0),
            (egui::TextStyle::Small, 12.5),
        ] {
            style.text_styles.insert(kind, egui::FontId::proportional(size));
        }
        window.set_style_of(egui::Theme::Dark, style.clone());
        window.set_style_of(egui::Theme::Light, egui::Style { visuals: egui::Visuals::light(), ..style });
        let mut runtime = tokio::runtime::Builder::new_multi_thread();
        let runtime = Arc::new(runtime.worker_threads(2).enable_all().build()?);
        let home = {
            let _in = runtime.enter();
            Home::open(store.clone())?
        };
        let (say, hear) = channel();
        let today = jiff::Zoned::now();
        let app = Self {
            window: window.clone(),
            runtime,
            store,
            home,
            say,
            hear,
            info: HomeInfo::default(),
            known: false,
            switches: BTreeMap::new(),
            alerts: Vec::new(),
            photos: HashMap::new(),
            page: Page::All,
            group: None,
            views: Vec::new(),
            old: Vec::new(),
            about: About::default(),
            calendar: Calendar {
                month: (today.year(), today.month()),
                day: today.day(),
                days: Vec::new(),
                found: None,
            },
            message: None,
            sirens: None,
            asking: None,
            found: None,
            searching: false,
            login: Login { host: String::new(), port: 9000, user: "admin".into(), password: String::new() },
            entering: false,
            refused: None,
            link: String::new(),
            naming: String::new(),
            chosen: Vec::new(),
            rules: Rules::default(),
            voice: None,
            microphone,
            newer: Newer::Nothing,
        };
        app.listen();
        app.refresh();
        Ok(app)
    }

    /// Hears the news of the home until it is another.
    fn listen(&self) {
        let (mut news, say, window) = (self.home.news(), self.say.clone(), self.window.clone());
        self.runtime.spawn(async move {
            loop {
                let then: Then = match news.recv().await {
                    Ok(News::Alert(a)) => Box::new(move |app| {
                        app.message = Some((format!("{}: {}", a.name, seen_text(&a.seen)), Instant::now()));
                        app.alerts.insert(0, a);
                        app.alerts.truncate(100);
                        let attention = egui::UserAttentionType::Informational;
                        app.window.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(attention));
                    }),
                    Ok(News::Photo(id, _)) => Box::new(move |app| drop(app.photos.remove(&id))),
                    Ok(News::Changed) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        Box::new(|app| app.refresh())
                    }
                    Ok(News::Hub(problem)) => Box::new(move |app| match problem {
                        Some(p) => app.tell(format!("{}: {}", t("hub"), problem_text(p))),
                        None => app.refresh(),
                    }),
                    Err(_) => return,
                };
                if say.send(then).is_err() {
                    return;
                }
                window.request_repaint();
            }
        });
    }

    /// Asks for something, and does `then` in the window with the answer.
    fn ask(&self, request: Request, then: impl FnOnce(&mut Self, Response) + Send + 'static) {
        let (home, say, window) = (self.home.clone(), self.say.clone(), self.window.clone());
        self.runtime.spawn(async move {
            let response = home.ask(request).await;
            let _ = say.send(Box::new(move |app| then(app, response)));
            window.request_repaint();
        });
    }

    /// Asks for something that is only done or not.
    fn order(&self, request: Request) {
        self.ask(request, |app, response| {
            app.heard(&response);
            app.refresh();
        });
    }

    /// Says what went wrong, if something did.
    fn heard(&mut self, response: &Response) {
        match response {
            Response::Problem(p) => self.tell(problem_text(*p)),
            Response::Done(done) => {
                let bad = done.iter().filter_map(|(id, p)| Some(format!("{}: {}", self.name(id), problem_text((*p)?))));
                let bad: Vec<_> = bad.collect();
                if !bad.is_empty() {
                    self.tell(bad.join("\n"));
                }
            }
            _ => {}
        }
    }

    fn tell(&mut self, text: String) {
        self.message = Some((text, Instant::now()));
    }

    fn refresh(&self) {
        self.ask(Request::Home, |app, r| {
            app.known = true;
            match r {
                Response::Home(info) => app.info = info,
                other => app.heard(&other),
            }
        });
        self.ask(Request::Switches(Target::All), |app, r| {
            if let Response::Switches(s) = r {
                app.switches = s;
            }
        });
        self.ask(Request::Alerts, |app, r| {
            if let Response::Alerts(a) = r {
                app.alerts = a;
            }
        });
    }

    /// Does something that waits, and `then` in the window with what it gave.
    fn wait<T: Send + 'static>(
        &self,
        what: impl FnOnce(&Sender<Then>) -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T) + Send + 'static,
    ) {
        let (say, window) = (self.say.clone(), self.window.clone());
        self.runtime.spawn_blocking(move || {
            let done = what(&say);
            let _ = say.send(Box::new(move |app| then(app, done)));
            window.request_repaint();
        });
    }

    pub fn look_for_updates(&self, asked: bool) {
        self.wait(
            |_| update::check(),
            move |app, found| {
                app.newer = match found {
                    Ok(Some(u)) => Newer::There(u),
                    Ok(None) => Newer::UpToDate,
                    Err(e) => {
                        tracing::debug!("cannot look for updates: {e}");
                        if asked {
                            app.tell(t("update_failed").to_owned());
                        }
                        Newer::Nothing
                    }
                };
            },
        );
    }

    fn download(&mut self, new: update::Update) {
        let (package, window) = (new.package.clone(), self.window.clone());
        self.newer = Newer::Coming(new.clone(), 0);
        self.wait(
            move |say| {
                let mut told = 0;
                update::download(&package, &update::downloads(), |all| {
                    if all - told > 1 << 20 {
                        told = all;
                        let _ = say.send(Box::new(move |app| {
                            if let Newer::Coming(_, n) = &mut app.newer {
                                *n = all;
                            }
                        }));
                        window.request_repaint();
                    }
                })
            },
            |app, done| match done {
                Ok(file) => app.newer = Newer::Here(file),
                Err(e) => {
                    app.tell(format!("{}: {e}", t("download_failed")));
                    app.newer = Newer::There(new);
                }
            },
        );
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
                        ui.label(t("up_to_date"));
                    }
                });
            }
            Newer::There(new) => {
                ui.strong(with("update_available", &[&new.version]));
                ui.label(&new.notes);
                ui.horizontal(|ui| {
                    if ui.button(t("download")).clicked() {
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
                ui.label(file.display().to_string());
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

    fn name(&self, id: &CameraId) -> String {
        self.info.cameras.iter().find(|c| c.id == *id).map_or_else(|| id.to_string(), |c| c.name.clone())
    }

    fn target(&self) -> Target {
        self.group.clone().filter(|g| self.info.groups.contains_key(g)).map_or(Target::All, Target::Group)
    }

    fn shown(&self) -> Vec<CameraId> {
        let group = self.group.as_ref().and_then(|g| self.info.groups.get(g));
        let all = self.info.cameras.iter().map(|c| c.id.clone());
        all.filter(|id| group.is_none_or(|g| g.contains(id))).collect()
    }

    fn go(&mut self, page: Page) {
        if self.page == page {
            return;
        }
        self.about = About::default();
        self.voice = None;
        let camera = match &page {
            Page::Live(c) | Page::Camera(c) | Page::Recordings(c) => Some(c.clone()),
            _ => None,
        };
        self.page = page;
        let Some(c) = camera else { return };
        // The answer may come when another page is open.
        let still = |app: &Self, c: &CameraId| matches!(&app.page, Page::Live(x) | Page::Camera(x) if x == c);
        match self.page {
            Page::Recordings(_) => self.look_month(),
            Page::Live(_) => {
                let id = c.clone();
                self.ask(Request::Presets(c.clone()), move |app, r| match r {
                    Response::Presets(p) if still(app, &id) => app.about.presets = p,
                    _ => {}
                });
                let id = c.clone();
                self.ask(Request::Patrols(c.clone()), move |app, r| match r {
                    Response::Patrols(p) if still(app, &id) => app.about.patrols = p,
                    _ => {}
                });
                let id = c.clone();
                self.ask(Request::SecondLens(c.clone()), move |app, r| match r {
                    Response::SecondLens(x) if still(app, &id) => app.about.lenses.0 = x,
                    _ => {}
                });
                self.ask(Request::Replies(c.clone()), move |app, r| match r {
                    Response::Replies(x) if still(app, &c) => app.about.replies = x,
                    _ => {}
                });
            }
            Page::Camera(_) => {
                self.look_users(&c);
                let id = c.clone();
                self.ask(Request::Chimes(c.clone()), move |app, r| match r {
                    Response::Chimes(x) if still(app, &id) => app.about.extras.chimes = x,
                    _ => {}
                });
                let id = c.clone();
                self.ask(Request::WatchPoint(c.clone()), move |app, r| match r {
                    Response::WatchPoint(on, s) if still(app, &id) => app.about.extras.watch = Some((on, s)),
                    _ => {}
                });
                let id = c.clone();
                self.ask(Request::Scenes(c.device.clone()), move |app, r| match r {
                    Response::Scenes(now, all) if still(app, &id) => app.about.extras.scenes = Some((now, all)),
                    _ => {}
                });
                let id = c.clone();
                self.ask(Request::Settings(c.clone()), move |app, r| {
                    app.heard(&r);
                    if still(app, &id) {
                        app.about.settings = Some(if let Response::Settings(s) = r { s } else { Vec::new() });
                    }
                });
                let id = c.clone();
                self.ask(Request::Encodings(c.clone()), move |app, r| match r {
                    Response::Encodings(e) if still(app, &id) => app.about.encodings = Some(e),
                    _ => {}
                });
                let id = c.clone();
                self.ask(Request::Qualities(c.clone()), move |app, r| match r {
                    Response::Qualities(q) if still(app, &id) => app.about.qualities = q,
                    _ => {}
                });
                self.ask(Request::Health(c.clone()), move |app, r| match r {
                    Response::Health(h) if still(app, &c) => app.about.health = Some(h),
                    _ => {}
                });
            }
            _ => {}
        }
    }

    fn look_users(&self, c: &CameraId) {
        let id = c.clone();
        self.ask(Request::Users(c.device.clone()), move |app, r| match r {
            Response::Users(u) if app.page == Page::Camera(id) => app.about.extras.users = Some(u),
            _ => {}
        });
    }

    /// Leaves open only these views, and opens those that are not.
    fn see(&mut self, wanted: &[Source]) {
        for i in (0..self.views.len()).rev() {
            if !wanted.contains(&self.views[i].source) {
                self.old.push(self.views.swap_remove(i).canvas.clone());
            }
        }
        for source in wanted {
            if !self.views.iter().any(|v| v.source == *source) {
                let view = View::open(&self.runtime, self.home.clone(), source.clone(), self.window.clone());
                view.set_sound(source.when.is_some());
                self.views.push(view);
            }
        }
    }

    fn use_hub(&mut self, link: Option<&Pairing>) {
        self.see(&[]);
        let opened = Home::set_hub(&self.store, link).and_then(|()| {
            let _in = self.runtime.enter();
            Home::open(self.store.clone())
        });
        match opened {
            Ok(home) => {
                self.home = home;
                (self.info, self.known) = (HomeInfo::default(), false);
                self.switches.clear();
                self.photos.clear();
                self.listen();
                self.refresh();
            }
            Err(e) => self.tell(e.to_string()),
        }
    }

    // What is always seen.

    fn cameras(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        let mut go = None;
        let mut item = |ui: &mut Ui, on: bool, text: RichText, to: Page| {
            if ui.add_sized([ui.available_width(), 34.0], egui::Button::selectable(on, text)).clicked() {
                go = Some(to);
            }
        };
        item(ui, self.page == Page::All, RichText::new(t("all")).strong(), Page::All);
        for c in &self.info.cameras {
            let here = matches!(&self.page, Page::Live(x) | Page::Camera(x) | Page::Recordings(x) if *x == c.id);
            let name = if c.online { RichText::new(&c.name) } else { RichText::new(&c.name).weak().strikethrough() };
            item(ui, here, name, Page::Live(c.id.clone()));
        }
        ui.separator();
        item(ui, self.page == Page::Enter, RichText::new(format!("+ {}", t("add"))), Page::Enter);
        item(ui, self.page == Page::Alerts, RichText::new(t("alerts")), Page::Alerts);
        item(ui, self.page == Page::Settings, RichText::new(t("settings")), Page::Settings);
        if let Some(to) = go {
            self.go(to);
        }
    }

    fn everyday(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let sounding = self.sirens.is_some_and(|s| s.elapsed() < SIREN);
            let text = match &self.group {
                _ if sounding => t("stop_sirens").to_owned(),
                Some(g) => with("siren_of", &[g]),
                None => t("siren_all").to_owned(),
            };
            let button = egui::Button::new(RichText::new(text).size(18.0).strong().color(Color32::WHITE)).fill(RED);
            if ui.add(button.min_size(Vec2::new(180.0, 44.0))).clicked() {
                if sounding {
                    self.sirens = None;
                    self.order(Request::Do { action: Action::Siren, on: false, to: Target::All });
                } else {
                    let out = self.info.left_out.get(&Action::Siren).cloned().unwrap_or_default();
                    let all = self.shown().into_iter();
                    self.asking = Some(all.map(|c| (c.clone(), self.name(&c), !out.contains(&c))).collect());
                }
            }
            for mode in self.info.modes.keys().cloned().collect::<Vec<_>>() {
                if ui.button(&mode).clicked() {
                    self.order(Request::Mode(mode));
                }
            }
            ui.separator();
            let shown = self.shown();
            for action in SWITCHES {
                let out = self.info.left_out.get(&action).cloned().unwrap_or_default();
                let on: Vec<bool> = shown
                    .iter()
                    .filter(|c| !out.contains(c))
                    .filter_map(|c| self.switches.get(c)?.get(&action).copied())
                    .collect();
                if on.is_empty() {
                    continue;
                }
                let count = on.iter().filter(|o| **o).count();
                let mut all = count == on.len();
                let text = format!("{} ({count}/{})", action_text(action), on.len());
                if ui.checkbox(&mut all, text).changed() {
                    let to = self.target();
                    self.order(Request::Do { action, on: all, to });
                }
            }
        });
        if !self.info.groups.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.group, None, t("all"));
                for g in self.info.groups.keys() {
                    ui.selectable_value(&mut self.group, Some(g.clone()), g);
                }
            });
        }
        ui.add_space(4.0);
    }

    fn which_sirens(&mut self, ui: &Ui) {
        let Some(mut cameras) = self.asking.take() else { return };
        let (mut open, mut done) = (true, false);
        egui::Window::new(t("siren_which"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .open(&mut open)
            .show(ui.ctx(), |ui| {
                for (_, name, on) in &mut cameras {
                    ui.checkbox(on, name.as_str());
                }
                let sound = egui::Button::new(RichText::new(t("sound_siren")).color(Color32::WHITE)).fill(RED);
                let any = cameras.iter().any(|c| c.2);
                done = ui.add_enabled(any, sound).clicked();
            });
        if done {
            let these = cameras.into_iter().filter(|c| c.2).map(|c| c.0).collect();
            self.sirens = Some(Instant::now());
            self.order(Request::Do { action: Action::Siren, on: true, to: Target::These(these) });
        } else if open {
            self.asking = Some(cameras);
        }
    }

    // The pages.

    /// A view, with its problem over it. Gives whether it was clicked.
    fn view(ui: &mut Ui, view: &View, size: Vec2, name: &str) -> bool {
        let state = view.state();
        let (rect, touched) = ui.allocate_exact_size(size, egui::Sense::click());
        ui.painter().rect_filled(rect, 6.0, Color32::BLACK);
        let m = state.measured;
        let ratio = if m.height > 0 { m.width as f32 / m.height as f32 } else { 16.0 / 9.0 };
        let fit = Vec2::new(rect.width().min(rect.height() * ratio), rect.height().min(rect.width() / ratio));
        let inside = egui::Rect::from_center_size(rect.center(), fit);
        if state.playing || state.over || state.at > Duration::ZERO {
            Canvas::show(&view.canvas, ui, inside);
        } else if state.problem.is_none() {
            let place = egui::Rect::from_center_size(rect.center(), Vec2::splat(32.0));
            // Only painted: as a widget, the buttons after it would be others when it goes, and lose a click.
            egui::Spinner::new().paint_at(ui, place);
        }
        let label = |at: egui::Pos2, align: egui::Align2, text: String| {
            let font = egui::FontId::proportional(14.0);
            let text = ui.painter().layout_no_wrap(text, font, Color32::WHITE);
            let place = align.anchor_size(at, text.size() + Vec2::splat(8.0));
            ui.painter().rect_filled(place, 4.0, Color32::from_black_alpha(150));
            ui.painter().galley(place.min + Vec2::splat(4.0), text, Color32::WHITE);
        };
        label(rect.left_bottom() + Vec2::new(8.0, -8.0), egui::Align2::LEFT_BOTTOM, name.to_owned());
        if state.playing {
            let codec = m.codec.map_or_else(String::new, |c| format!("{c:?} "));
            let mbps = f64::from(m.kbps) / 1000.0;
            let real = format!("{}×{}  {codec} {:.0} fps  {mbps:.1} Mbit/s", m.width, m.height, m.fps);
            label(rect.right_top() + Vec2::new(-8.0, 8.0), egui::Align2::RIGHT_TOP, real);
        }
        let wrong = if state.undecodable { Some(t("undecodable").to_owned()) } else { state.problem.map(problem_text) };
        if let Some(w) = wrong {
            label(rect.center(), egui::Align2::CENTER_CENTER, w);
        }
        touched.clicked()
    }

    fn all(&mut self, ui: &mut Ui) {
        let online = |c: &CameraId| self.info.cameras.iter().any(|x| x.id == *c && x.online);
        let cameras: Vec<_> = self.shown().into_iter().filter(online).collect();
        let source = |c: &CameraId| Source { camera: c.clone(), quality: Quality::Sub, when: None };
        self.see(&cameras.iter().map(source).collect::<Vec<_>>());
        if cameras.is_empty() {
            if self.known && self.info.cameras.is_empty() {
                self.enter(ui);
            }
            return;
        }
        // As many columns as make them biggest.
        let (space, room) = (8.0, ui.available_size());
        let width = |columns: usize| {
            let rows = cameras.len().div_ceil(columns) as f32;
            let across = (room.x - space * (columns as f32 - 1.0)) / columns as f32;
            across.min((room.y - space * (rows - 1.0)) / rows * 16.0 / 9.0)
        };
        let columns = (1..=cameras.len()).max_by(|a, b| width(*a).total_cmp(&width(*b))).unwrap_or(1);
        let size = Vec2::new(width(columns), width(columns) * 9.0 / 16.0).max(Vec2::new(64.0, 36.0));
        let mut go = None;
        egui::Grid::new("all").spacing(Vec2::splat(space)).show(ui, |ui| {
            for (i, c) in cameras.iter().enumerate() {
                if let Some(v) = self.views.iter().find(|v| v.source.camera == *c)
                    && Self::view(ui, v, size, &self.name(c))
                {
                    go = Some(Page::Live(c.clone()));
                }
                if (i + 1) % columns == 0 {
                    ui.end_row();
                }
            }
        });
        if let Some(to) = go {
            self.go(to);
        }
    }

    fn live(&mut self, ui: &mut Ui, id: &CameraId) {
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
        let few = self.about.replies.is_empty() && self.about.presets.is_empty() && self.about.patrols.is_empty();
        let more = if few { 60.0 } else { 104.0 };
        let size = Vec2::new(ui.available_width(), (ui.available_height() - more).max(120.0));
        let _ = Self::view(ui, view, size, &name);
        let mut go = None;
        let mut said = None;
        let mut orders = Vec::new();
        let mut talk = false;
        let mut record = self.about.recording.is_some_and(|r| r.elapsed() < RECORD);
        let mut told = false;
        let mut lenses = self.about.lenses;
        ui.horizontal_wrapped(|ui| {
            let mut sound = view.sound();
            if switch(ui, &mut sound, t("sound")) {
                view.set_sound(sound);
            }
            switch(ui, &mut best, t("best"));
            let mut talking = self.voice.is_some();
            let text = t(if talking { "talking" } else { "talk" });
            talk = switch(ui, &mut talking, text);
            if ui.button(t("photo")).clicked() {
                let to = file(&name, "jpg");
                let whole = if self.about.lenses.1 { Quality::Second } else { Quality::Main };
                self.ask(Request::Photo(id.clone(), whole), move |app, r| {
                    app.heard(&r);
                    if let Response::Photo(p) = r {
                        let saved =
                            std::fs::write(&to, p).map_or_else(|e| e.to_string(), |()| to.display().to_string());
                        app.tell(saved);
                    }
                });
            }
            let mut saving = view.saving();
            if switch(ui, &mut saving, t("record_here")) {
                let to = file(&name, "mp4");
                let done = view.save(saving.then(|| to.clone()));
                said = Some(done.map_or_else(
                    |e| e.to_string(),
                    |()| if saving { to.display().to_string() } else { t("done").into() },
                ));
            }
            told = switch(ui, &mut record, t("record_there"));
            let one = || Target::These(vec![id.clone()]);
            for (action, text) in [(Action::Siren, t("siren")), (Action::Spotlight, t("light"))] {
                ui.menu_button(text, |ui| {
                    for (on, text) in [(true, t("turn_on")), (false, t("turn_off"))] {
                        if ui.button(text).clicked() {
                            orders.push(Request::Do { action, on, to: one() });
                            ui.close();
                        }
                    }
                });
            }
            // They move while they are pressed.
            for (arrow, turn) in [
                ("⬅", Turn::Left),
                ("⬆", Turn::Up),
                ("⬇", Turn::Down),
                ("➡", Turn::Right),
                ("➕", Turn::ZoomIn),
                ("➖", Turn::ZoomOut),
            ] {
                let button = ui.add(egui::Button::new(arrow).sense(egui::Sense::drag()));
                if button.drag_started() {
                    orders.push(Request::Turn(id.clone(), turn, 32));
                }
                if button.drag_stopped() {
                    orders.push(Request::Turn(id.clone(), Turn::Stop, 1));
                }
            }
            if ui.button(t("recordings")).clicked() {
                go = Some(Page::Recordings(id.clone()));
            }
            if ui.button(t("settings")).clicked() {
                go = Some(Page::Camera(id.clone()));
            }
            // The last one: it comes late, and would move the others under the finger.
            if lenses.0 {
                switch(ui, &mut lenses.1, t("other_lens"));
            }
        });
        ui.horizontal_wrapped(|ui| {
            for p in &self.about.presets {
                if ui.button(format!("⌖ {}", p.name)).clicked() {
                    orders.push(Request::GoTo(id.clone(), p.id));
                }
            }
            for p in &mut self.about.patrols {
                if switch(ui, &mut p.going, &format!("⟳ {}", p.name)) {
                    orders.push(Request::Patrol(id.clone(), p.id, p.going));
                }
            }
            for (n, text) in &self.about.replies {
                if ui.button(format!("💬 {text}")).clicked() {
                    orders.push(Request::Reply(id.clone(), *n));
                }
            }
        });
        for request in orders {
            self.ask(request, |app, r| app.heard(&r));
        }
        if let Some(s) = said {
            self.tell(s);
        }
        self.about.lenses.1 = lenses.1;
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
        if let Some(to) = go {
            self.go(to);
        }
    }

    /// Starts to talk through a camera, or stops.
    fn talk(&mut self, id: &CameraId) {
        if self.voice.take().is_some() {
            return;
        }
        let (home, id, say, window) = (self.home.clone(), id.clone(), self.say.clone(), self.window.clone());
        self.runtime.spawn(async move {
            let talking = home.talk(&id).await;
            let _ = say.send(Box::new(move |app| match talking {
                Ok(talking) if app.page == Page::Live(id.clone()) => {
                    let voice = talking.voice;
                    let microphone = (app.microphone)(talking.rate, Box::new(move |said| drop(voice.try_send(said))));
                    match microphone {
                        Some(m) => app.voice = Some((id, m)),
                        None => app.tell(t("cannot_talk").to_owned()),
                    }
                }
                Ok(_) => {}
                Err(p) => app.tell(problem_text(p)),
            }));
            window.request_repaint();
        });
    }

    fn look_month(&mut self) {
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

    fn recordings(&mut self, ui: &mut Ui, id: &CameraId) {
        let mut look = false;
        ui.horizontal_wrapped(|ui| {
            ui.heading(self.name(id));
            let (year, month) = self.calendar.month;
            let first = jiff::civil::date(year, month, 1);
            for (text, by) in [("◀", -1), ("▶", 1)] {
                if ui.button(text).clicked()
                    && let Ok(other) = first.checked_add(jiff::Span::new().months(by))
                {
                    self.calendar.month = (other.year(), other.month());
                    self.calendar.day = 1;
                    look = true;
                }
            }
            ui.label(format!("{month:02}/{year}"));
            let mut day = self.calendar.day;
            for d in 1..=first.days_in_month() {
                let there = self.calendar.days.contains(&(d as u8));
                let button = egui::Button::selectable(d == day, d.to_string()).min_size(Vec2::splat(30.0));
                if ui.add_enabled(there || d == day, button).clicked() {
                    day = d;
                }
            }
            if day != self.calendar.day {
                self.calendar.day = day;
                look = true;
            }
        });
        if look {
            self.look_month();
        }
        let mut chosen = None;
        egui::Panel::left("pieces").default_size(290.0).min_size(230.0).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let Some(found) = &self.calendar.found else { return drop(ui.spinner()) };
                if found.files.is_empty() && found.events.is_empty() {
                    ui.label(t("nothing_recorded"));
                }
                for (a, b, seen) in found.events.iter().rev() {
                    let text = format!("{}  {}", time(*a), seen_text(seen));
                    if ui.add(egui::Button::new(text).truncate()).clicked() {
                        chosen = Some((*a, *b));
                    }
                }
                if !found.files.is_empty() {
                    ui.strong(t("whole_files"));
                }
                for (a, b) in found.files.iter().rev() {
                    if ui.button(format!("{} – {}", time(*a), time(*b))).clicked() {
                        chosen = Some((*a, *b));
                    }
                }
            });
        });
        if let Some(when) = chosen {
            self.see(&[Source { camera: id.clone(), quality: Quality::Main, when: Some(when) }]);
        }
        let name = self.name(id);
        let Some(view) = self.views.iter().find(|v| v.source.when.is_some()) else { return };
        let Some((start, end)) = view.source.when else { return };
        let size = Vec2::new(ui.available_width(), (ui.available_height() - 90.0).max(120.0));
        if Self::view(ui, view, size, &name) {
            view.pause(!view.paused());
        }
        let state = view.state();
        let mut to = None;
        ui.horizontal(|ui| {
            if ui.button(if view.paused() { "▶" } else { "⏸" }).clicked() {
                view.pause(!view.paused());
            }
            ui.monospace(time(after(start, state.at)));
            let mut at = state.at.as_secs_f32();
            let total = between(start, end).as_secs_f32().max(1.0);
            ui.spacing_mut().slider_width = (ui.available_width() - 20.0).max(60.0);
            let slider = ui.add(egui::Slider::new(&mut at, 0.0..=total).show_value(false));
            if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                to = Some((after(start, Duration::from_secs_f32(at)), end));
            }
        });
        let mut save = false;
        ui.horizontal(|ui| {
            for speed in [50, 100, 200, 400, 800] {
                if ui.selectable_label(view.speed() == speed, format!("{}×", speed as f32 / 100.0)).clicked() {
                    view.set_speed(speed);
                    view.set_sound(speed == 100);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| save = ui.button(t("save")).clicked());
        });
        if save {
            self.save_clip(id, &name, (start, end));
        }
        if to.is_some() {
            self.see(&[Source { camera: id.clone(), quality: Quality::Main, when: to }]);
        }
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

    fn alerts(&mut self, ui: &mut Ui) {
        self.see(&[]);
        if self.alerts.is_empty() {
            ui.label(t("no_alerts"));
        }
        let mut go = None;
        let mut wanted = Vec::new();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for a in &self.alerts {
                    ui.vertical(|ui| {
                        ui.set_width(300.0);
                        let size = Vec2::new(300.0, 169.0);
                        let (rect, touched) = ui.allocate_exact_size(size, egui::Sense::click());
                        ui.painter().rect_filled(rect, 6.0, ui.visuals().extreme_bg_color);
                        match self.photos.get(&a.id) {
                            Some(Some(photo)) => egui::Image::new(photo).corner_radius(6.0).paint_at(ui, rect),
                            Some(None) => {}
                            None if ui.is_rect_visible(rect) => wanted.push(a.id),
                            None => {}
                        }
                        if touched.clicked() {
                            go = Some(Page::Live(a.camera.clone()));
                        }
                        ui.strong(seen_text(&a.seen));
                        ui.label(format!("{} · {}", a.name, when(a.at)));
                    });
                }
            });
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
    fn enter(&mut self, ui: &mut Ui) {
        self.see(&[]);
        if self.found.is_none() && !self.searching {
            self.search();
        }
        let wide = 380.0;
        let side = ((ui.available_width() - wide) / 2.0).max(0.0);
        let mut enter = false;
        let mut again = false;
        let form = |ui: &mut Ui| {
            ui.set_width(wide);
            ui.add_space(24.0);
            ui.heading(t("add_camera"));
            ui.add_space(12.0);
            let field = |ui: &mut Ui, name: &str, text: &mut String, secret: bool| {
                let label = ui.label(t(name));
                let edit = egui::TextEdit::singleline(text).password(secret).desired_width(f32::INFINITY);
                let edit = ui.add(edit.margin(Vec2::new(8.0, 8.0))).labelled_by(label.id);
                ui.add_space(6.0);
                edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
            };
            enter |= field(ui, "address", &mut self.login.host, false);
            ui.weak(t("uid_where"));
            ui.add_space(6.0);
            enter |= field(ui, "user", &mut self.login.user, false);
            enter |= field(ui, "password", &mut self.login.password, true);
            ui.weak(t("password_whose"));
            ui.add_space(12.0);
            let ready = !self.login.host.trim().is_empty() && !self.entering;
            let text = RichText::new(t(if self.entering { "connecting" } else { "enter" })).size(16.0).strong();
            let button = egui::Button::new(text).min_size(Vec2::new(wide, 40.0));
            enter = (ui.add_enabled(ready, button).clicked() || enter) && ready;
            // What comes and goes is after the rest, not to move it.
            if let Some(p) = self.refused {
                ui.colored_label(ui.visuals().error_fg_color, problem_text(p));
            }
            ui.add_space(20.0);
            ui.strong(t("found_here"));
            again = ui.add_enabled(!self.searching, egui::Button::new(t("search_again"))).clicked();
            if self.searching {
                ui.label(t("searching"));
            }
            for f in self.found.iter().flatten() {
                let on = self.login.host == *f;
                if ui.add_sized([wide, 34.0], egui::Button::selectable(on, f)).clicked() {
                    self.login.host.clone_from(f);
                }
            }
            if !self.searching && self.found.as_ref().is_some_and(Vec::is_empty) {
                ui.label(t("none_found"));
            }
        };
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(side);
                ui.vertical(form);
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

    fn settings(&mut self, ui: &mut Ui) {
        self.see(&[]);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            self.groups(ui);
            ui.separator();
            let hub = matches!(self.home, Home::Hub(_));
            for request in self.rules.show(ui, &self.info, hub) {
                self.order(request);
            }
            ui.separator();
            self.hub(ui);
            ui.separator();
            self.version(ui);
        });
    }

    fn groups(&mut self, ui: &mut Ui) {
        ui.heading(t("groups"));
        for (g, cameras) in self.info.groups.clone() {
            ui.horizontal(|ui| {
                let names: Vec<_> = cameras.iter().map(|c| self.name(c)).collect();
                ui.label(format!("{g}: {}", names.join(", ")));
                if ui.button(t("remove")).clicked() {
                    self.order(Request::SetGroup(g, Vec::new()));
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.naming).hint_text(t("name")).desired_width(180.0));
            for c in &self.info.cameras {
                let mut on = self.chosen.contains(&c.id);
                if ui.checkbox(&mut on, &c.name).changed() {
                    self.chosen.retain(|x| *x != c.id);
                    if on {
                        self.chosen.push(c.id.clone());
                    }
                }
            }
            let ready = !self.naming.trim().is_empty() && !self.chosen.is_empty();
            if ui.add_enabled(ready, egui::Button::new(t("new_group"))).clicked() {
                let cameras = std::mem::take(&mut self.chosen);
                let name = std::mem::take(&mut self.naming).trim().to_owned();
                self.order(Request::SetGroup(name, cameras));
            }
        });
    }

    fn hub(&mut self, ui: &mut Ui) {
        ui.heading(t("hub"));
        ui.label(t("hub_detail"));
        if let Home::Hub(_) = self.home {
            if ui.button(t("hub_leave")).clicked() {
                self.use_hub(None);
            }
            return;
        }
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.link).hint_text(t("hub_link")).password(true));
            if ui.add_enabled(!self.link.is_empty(), egui::Button::new(t("use_a_hub"))).clicked() {
                match std::mem::take(&mut self.link).trim().parse::<Pairing>() {
                    Ok(link) => self.use_hub(Some(&link)),
                    Err(_) => self.tell(t("bad_link").to_owned()),
                }
            }
        });
    }

    fn camera(&mut self, ui: &mut Ui, id: &CameraId) {
        self.see(&[]);
        let mut orders = Vec::new();
        let mut more = advanced::Orders::default();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.heading(self.name(id));
            for (action, on) in self.switches.get(id).cloned().unwrap_or_default() {
                let mut on = on;
                if ui.checkbox(&mut on, action_text(action)).changed() {
                    orders.push(Request::Do { action, on, to: Target::These(vec![id.clone()]) });
                }
            }
            if let Some(e) = &self.about.encodings {
                let both = [(Quality::Main, &e.main, "quality_main"), (Quality::Sub, &e.sub, "quality_sub")];
                for ((which, now, title), all) in both.into_iter().zip(&self.about.qualities) {
                    let Some(now) = now else { continue };
                    let text = |e: &Encoding| format!("{}×{}  {} fps  {} kbit/s", e.width, e.height, e.fps, e.kbps);
                    egui::ComboBox::from_label(t(title)).selected_text(text(now)).width(280.0).show_ui(ui, |ui| {
                        for one in all {
                            if ui.selectable_label(text(one) == text(now), text(one)).clicked() {
                                let to = Encoding { codec: now.codec, audio: now.audio, ..one.clone() };
                                orders.push(Request::SetQuality(id.clone(), which, to));
                            }
                        }
                    });
                }
                ui.weak(t("quality_real"));
            }
            if self.about.settings.is_none() {
                ui.spinner();
            }
            let mut section = String::new();
            for s in self.about.settings.iter_mut().flatten() {
                if s.section != section {
                    section.clone_from(&s.section);
                    ui.separator();
                    ui.heading(word("section", &section));
                }
                if edit(ui, s) {
                    orders.push(Request::Set(id.clone(), s.id.clone(), s.value.clone()));
                }
            }
            advanced::extras(ui, id, &mut self.about.extras, &mut more);
            ui.separator();
            advanced::documents(ui, id, &mut self.about.extras, &mut more);
            ui.separator();
            advanced::users(ui, id, &mut self.about.extras, &mut more);
            ui.separator();
            if let Some(h) = &self.about.health {
                let disk = h.disk.map(|(all, free)| format!("{} / {} GB", free / 1000, all / 1000));
                let lines = [
                    ("battery", h.battery.map(|b| format!("{b} %"))),
                    ("wifi", h.wifi.map(|w| w.to_string())),
                    ("disk", disk),
                ];
                for (name, value) in lines {
                    if let Some(v) = value {
                        ui.label(format!("{}: {v}", t(name)));
                    }
                }
            }
            if let Some(d) = self.info.devices.iter().find(|d| d.id == id.device) {
                ui.label(format!("{}  {}  {}", d.model, d.firmware, d.host));
                let mut anywhere = d.anywhere;
                // Its only address may be its number: there is nothing to go back to.
                let can = !camgrove_core::is_uid(&d.host);
                if ui.add_enabled(can, egui::Checkbox::new(&mut anywhere, t("anywhere"))).changed() {
                    orders.push(Request::Anywhere(id.device.clone(), anywhere));
                }
                ui.weak(t("anywhere_detail"));
            }
            if self.info.mail {
                ui.menu_button(t("mail_here"), |ui| {
                    ui.set_max_width(420.0);
                    ui.label(t("mail_here_detail"));
                    if ui.button(t("turn_on")).clicked() {
                        orders.push(Request::MailHere(id.clone()));
                        ui.close();
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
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
                        if ui.button(RichText::new(t(text)).color(RED)).clicked() {
                            orders.push(request);
                            ui.close();
                        }
                    });
                }
            });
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

    fn message(&mut self, ui: &Ui) {
        let Some((text, since)) = &self.message else { return };
        if since.elapsed() > Duration::from_secs(6) {
            self.message = None;
            return;
        }
        ui.ctx().request_repaint_after(Duration::from_secs(1));
        egui::Area::new(egui::Id::unique("message")).anchor(egui::Align2::CENTER_BOTTOM, [0.0, -24.0]).show(
            ui.ctx(),
            |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(14.0)
                    .show(ui, |ui| ui.label(RichText::new(text).size(16.0)));
            },
        );
    }
}

/// Lets change a setting. Gives whether it has to be sent.
fn edit(ui: &mut Ui, s: &mut Setting) -> bool {
    let name = word("set", &s.id);
    match &s.kind {
        Kind::OnOff => {
            let mut on = s.value == "1";
            let changed = ui.checkbox(&mut on, name).changed();
            if changed {
                s.value = u8::from(on).to_string();
            }
            changed
        }
        Kind::Range(from, to) => {
            let mut value = s.value.parse().unwrap_or(*from);
            let slider = ui.add(egui::Slider::new(&mut value, *from..=*to).text(name));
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
            egui::ComboBox::from_label(name).selected_text(word("choice", &s.value)).show_ui(ui, |ui| {
                for c in all {
                    ui.selectable_value(&mut s.value, c.clone(), word("choice", c));
                }
            });
            s.value != before
        }
        Kind::Text => {
            ui.horizontal(|ui| {
                ui.label(name);
                ui.add(egui::TextEdit::singleline(&mut s.value).char_limit(31)).lost_focus()
            })
            .inner
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        while let Ok(then) = self.hear.try_recv() {
            then(self);
        }
        if let Some(gl) = frame.gl() {
            self.old.drain(..).for_each(|c| paint::forget(&c, gl));
        }
        egui::Panel::left("cameras").default_size(200.0).show(ui, |ui| self.cameras(ui));
        egui::Panel::top("everyday").show(ui, |ui| self.everyday(ui));
        egui::CentralPanel::default().show(ui, |ui| match self.page.clone() {
            Page::All => self.all(ui),
            Page::Live(id) => self.live(ui, &id),
            Page::Recordings(id) => self.recordings(ui, &id),
            Page::Alerts => self.alerts(ui),
            Page::Settings => self.settings(ui),
            Page::Enter => self.enter(ui),
            Page::Camera(id) => self.camera(ui, &id),
        });
        self.which_sirens(ui);
        self.message(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.views.clear();
    }
}
