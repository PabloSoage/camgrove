//! The window: what it knows, what it asks for, and which page is seen.

mod frame;
mod past;
mod set;
mod watch;

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use camgrove_core::{
    Action, Alert, CameraId, Encoding, Encodings, Health, Home, HomeInfo, Login, Moment, News, Pairing, Patrol,
    Problem, Recordings, Request, Response, Setting, Store, Target,
};
use eframe::egui::{self, Ui};
use tokio::runtime::Runtime;

use crate::advanced::Extras;
use crate::live::{Source, View};
use crate::paint::{self, Canvas};
use crate::rules::Rules;
use crate::sound::{Microphone, Voice};
use crate::text::{t, word};
use crate::{theme, update};

pub const SWITCHES: [Action; 3] = [Action::Email, Action::SirenOnAlarm, Action::Recording];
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
    /// What the recorders let their cameras do.
    general: BTreeMap<String, BTreeMap<Action, bool>>,
    /// What was asked for and is not done yet.
    wanted: BTreeMap<Action, bool>,
    /// How many orders were given, and how many have no answer yet: what was asked before them is old.
    orders: Cell<(u64, u32)>,
    logo: Option<egui::TextureHandle>,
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
        theme::put(window);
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
            general: BTreeMap::new(),
            wanted: BTreeMap::new(),
            orders: Cell::new((0, 0)),
            logo: None,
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
        let (all, waiting) = self.orders.get();
        self.orders.set((all + 1, waiting + 1));
        self.ask(request, |app, response| {
            let (all, waiting) = app.orders.get();
            app.orders.set((all, waiting - 1));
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
        let given = self.orders.get().0;
        let fresh = move |app: &Self| app.orders.get() == (given, 0);
        self.ask(Request::Switches(Target::All), move |app, r| {
            if let Response::Switches(s) = r
                && fresh(app)
            {
                app.switches = s;
            }
        });
        self.ask(Request::General, move |app, r| {
            if fresh(app) {
                app.wanted.clear();
                if let Response::General(g) = r {
                    app.general = g;
                }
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
                self.general.clear();
                self.photos.clear();
                self.listen();
                self.refresh();
            }
            Err(e) => self.tell(e.to_string()),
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
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        while let Ok(then) = self.hear.try_recv() {
            then(self);
        }
        if let Some(gl) = frame.gl() {
            self.old.drain(..).for_each(|c| paint::forget(&c, gl));
        }
        let look = theme::look(ui);
        let side = egui::Frame::new().fill(look.side).inner_margin(egui::Margin::symmetric(10, 10));
        egui::Panel::left("cameras").exact_size(232.0).resizable(false).frame(side).show(ui, |ui| self.side(ui));
        let head =
            egui::Frame::new().fill(look.back).inner_margin(egui::Margin { left: 20, right: 20, top: 14, bottom: 6 });
        let bar = egui::Panel::top("head").exact_size(62.0).show_separator_line(false).frame(head);
        bar.show(ui, |ui| self.head(ui));
        let page =
            egui::Frame::new().fill(look.back).inner_margin(egui::Margin { left: 20, right: 20, top: 8, bottom: 16 });
        egui::CentralPanel::default().frame(page).show(ui, |ui| match self.page.clone() {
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
