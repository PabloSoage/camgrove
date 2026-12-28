//! The window, used as a person does: what is pressed is found by its text, and what the camera was told is
//! seen in a camera that is not one.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use camgrove_core::baichuan::cmd;
use camgrove_core::baichuan::mock::{Mock, Model};
use camgrove_core::{Fleet, Home, Hub, Login, Request, Response, Store};
use eframe::egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use tokio::runtime::Runtime;

use crate::app::App;
use crate::text::{t, word};

struct Trial {
    window: Harness<'static, App>,
    mock: Mock,
    runtime: Runtime,
    folder: PathBuf,
}

impl Drop for Trial {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// A microphone where somebody says something short.
fn microphone(_: u32, mut voice: crate::sound::Voice) -> Option<crate::sound::Microphone> {
    voice(vec![7; 1024]);
    Some(Box::new(()))
}

impl Trial {
    fn new(name: &str) -> Self {
        // The pictures of this camera are not real, and FFmpeg would say it of each one.
        // SAFETY: only a number is changed.
        unsafe { ffmpeg_sys_next::av_log_set_level(ffmpeg_sys_next::AV_LOG_QUIET) };
        let runtime = Runtime::new().unwrap();
        let mock = runtime.block_on(Mock::start("127.0.0.1:0", Model::default())).unwrap();
        let folder = std::env::temp_dir().join(format!("camgrove-window-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let store = Store::new(folder.join("app"), None);
        let window = Harness::builder()
            .with_size([1280.0, 2400.0])
            .build_eframe(move |c| App::new(&c.egui_ctx, store, microphone).unwrap());
        Self { window, mock, runtime, folder }
    }

    fn login(&self) -> Login {
        Login { host: "127.0.0.1".into(), port: self.mock.port, user: "admin".into(), password: "secret".into() }
    }

    /// A camera added by hand would go to the port of real ones.
    fn with_camera(name: &str) -> Self {
        let trial = Self::new(name);
        let store = Store::new(trial.folder.join("app"), None);
        let login = trial.login();
        trial.runtime.block_on(async {
            let home = Home::open(store.clone()).unwrap();
            assert!(matches!(home.ask(Request::AddDevice(login)).await, Response::Ok));
        });
        let window = Harness::builder()
            .with_size([1280.0, 2400.0])
            .build_eframe(move |c| App::new(&c.egui_ctx, store, microphone).unwrap());
        Self::swap(trial, window)
    }

    fn swap(mut trial: Self, window: Harness<'static, App>) -> Self {
        trial.window = window;
        trial.until(|w| w.query_by_label("Mock").is_some());
        trial
    }

    #[track_caller]
    fn until(&mut self, mut good: impl FnMut(&Harness<'static, App>) -> bool) {
        let start = Instant::now();
        // What the window says of a problem goes away before the test gives up.
        let mut seen = std::collections::BTreeSet::new();
        while !good(&self.window) {
            seen.extend(self.texts());
            assert!(start.elapsed() < Duration::from_secs(15), "it did not happen. There was: {seen:?}");
            std::thread::sleep(Duration::from_millis(20));
            self.window.step();
        }
    }

    fn texts(&self) -> Vec<String> {
        self.window
            .root()
            .children_recursive()
            .filter_map(|n| n.accesskit_node().label().or_else(|| n.accesskit_node().value()))
            .collect()
    }

    /// Waits for a text, and presses it.
    #[track_caller]
    fn press(&mut self, text: &str) {
        self.until(|w| w.query_all_by_label(text).next().is_some());
        self.window.query_all_by_label(text).next().unwrap().click_accesskit();
        self.window.step();
        self.window.step();
    }

    /// Writes in the place that is that one of its kind.
    fn write(&mut self, kind: Role, which: usize, text: &str) {
        let place = |w: &Harness<'static, App>, what: &dyn Fn(egui_kittest::Node<'_>)| {
            what(w.query_all_by_role(kind).nth(which).unwrap());
        };
        place(&self.window, &|n| n.focus());
        self.window.step();
        place(&self.window, &|n| n.type_text(text));
        self.window.step();
    }

    /// Waits for the camera to be told to cover this many parts of the picture.
    #[track_caller]
    fn covers(&mut self, many: usize) {
        let start = Instant::now();
        let now = |mock: &Mock| {
            let all = mock.asked();
            all.iter().rfind(|(c, _)| *c == 53).map(|(_, b)| b.matches("<topLeftX>").count())
        };
        while now(&self.mock) != Some(many) {
            assert!(start.elapsed() < Duration::from_secs(15), "it covers {:?}", now(&self.mock));
            std::thread::sleep(Duration::from_millis(20));
            self.window.step();
        }
    }

    /// Waits for the camera to be told something.
    #[track_caller]
    fn told(&mut self, what: &str) {
        let start = Instant::now();
        while !self.mock.asked().iter().any(|(_, body)| body.contains(what)) {
            assert!(start.elapsed() < Duration::from_secs(15), "nobody said {what:?}: {:?}", self.texts());
            std::thread::sleep(Duration::from_millis(20));
            self.window.step();
        }
    }
}

#[test]
fn the_siren_the_voice_and_the_rounds() {
    let mut trial = Trial::with_camera("camera");
    trial.press(t("siren_all"));
    trial.press(t("sound_siren"));
    trial.told("<onOff>1");
    trial.press(t("stop_sirens"));

    trial.press("Mock");
    trial.press(t("talk"));
    trial.until(|w| w.query_by_label(t("talking")).is_some());
    let start = Instant::now();
    while trial.mock.heard().is_empty() {
        assert!(start.elapsed() < Duration::from_secs(5), "nobody heard it");
        std::thread::sleep(Duration::from_millis(20));
    }
    trial.press(t("talking"));

    trial.press(t("record_there"));
    trial.told("<manualRec");
    // The rounds are where the camera is moved.
    trial.press(t("move"));
    trial.press("Night");
    trial.told("Patrol</command>");

    trial.press(t("settings"));
    trial.until(|w| w.query_by_label(t("users")).is_some() || w.query_by_label(t("check_updates")).is_some());
}

#[test]
fn a_recorder_is_entered_by_hand() {
    let mut trial = Trial::new("enter");
    let recorder = Model { channels: 4, ..Model::default() };
    let recorder = trial.runtime.block_on(Mock::start("127.0.0.1:0", recorder)).unwrap();
    // It is what is seen first, without looking for it.
    trial.until(|w| w.query_by_label(t("enter")).is_some());
    trial.write(Role::TextInput, 0, &format!("127.0.0.1:{}", recorder.port));
    trial.write(Role::PasswordInput, 0, "wrong");
    trial.press(t("enter"));
    let wrong = word("problem", "login");
    trial.until(|w| w.query_by_label(&wrong).is_some());
    for _ in 0.."wrong".len() {
        trial.window.key_press(eframe::egui::Key::Backspace);
    }
    trial.write(Role::PasswordInput, 0, "secret");
    trial.press(t("enter"));
    // Its four cameras are at the left.
    trial.until(|w| w.query_all_by_role(Role::PasswordInput).next().is_none());
    trial.until(|w| w.query_all_by_label_contains("Mock").count() >= 4);

    // The e-mail of the whole recorder is on, and that of its cameras is not: turning it on is for them.
    let told =
        |mock: &Mock, cmd, what: &str| mock.asked().iter().filter(|(c, b)| *c == cmd && b.contains(what)).count();
    let email = t("action_email");
    trial.until(|w| w.query_by_label(email).is_some());
    trial.until(|w| w.query_all_by_label_contains(t("off_in_all")).count() >= 2);
    trial.press(email);
    trial.until(|_| told(&recorder, cmd::SET_EMAIL, "<enable>1") == 4);
    assert_eq!(told(&recorder, 311, ""), 0);
    // Off is for the recorder, and what each camera has stays.
    trial.until(|w| w.query_all_by_label_contains(t("on_in_all")).next().is_some());
    trial.press(email);
    trial.until(|_| told(&recorder, 311, "<mainSwitch>0") == 1);
    trial.until(|w| w.query_all_by_label_contains(t("general_off")).next().is_some());
    trial.press(email);
    trial.until(|_| told(&recorder, 311, "<mainSwitch>1") == 1);
    assert_eq!((told(&recorder, cmd::SET_EMAIL, "<enable>0"), told(&recorder, cmd::SET_EMAIL, "<enable>1")), (0, 4));
}

#[test]
fn an_alert_is_seen() {
    let mut trial = Trial::with_camera("alert");
    trial.press(t("alerts"));
    trial.until(|w| w.query_by_label(t("no_alerts")).is_some());
    let people = word("seen", "people");
    // It is said again, as a camera does while somebody is there: the first time the app may not be listening yet.
    let start = Instant::now();
    while trial.window.query_all_by_label_contains(&people).next().is_none() {
        assert!(start.elapsed() < Duration::from_secs(15), "there is no alert: {:?}", trial.texts());
        trial.mock.see(0, "MD", "people");
        for _ in 0..25 {
            std::thread::sleep(Duration::from_millis(20));
            trial.window.step();
        }
    }
}

#[test]
fn a_hub_with_its_link() {
    let mut trial = Trial::new("hub");
    let login = trial.login();
    let store = Store::new(trial.folder.join("hub"), None);
    let link = trial.runtime.block_on(async {
        let fleet = Fleet::start(store).unwrap();
        assert!(matches!(fleet.ask(Request::AddDevice(login)).await, Response::Ok));
        let hub = Hub::bind(fleet, "127.0.0.1:0").await.unwrap();
        let link = hub.pair("Window", &format!("127.0.0.1:{}", hub.port().unwrap())).unwrap();
        tokio::spawn(hub.serve());
        link.to_string()
    });
    trial.press(t("settings"));
    trial.until(|w| w.query_by_label(t("use_a_hub")).is_some());
    let place = trial.window.query_all_by_role(Role::PasswordInput).last().unwrap();
    place.focus();
    trial.window.step();
    trial.window.query_all_by_role(Role::PasswordInput).last().unwrap().type_text(&link);
    trial.window.step();
    trial.press(t("use_a_hub"));
    trial.until(|w| w.query_by_label(t("hub_leave")).is_some());
    trial.press("Mock");
    trial.press(t("talk"));
    trial.until(|w| w.query_by_label(t("talking")).is_some());
    trial.press(t("settings"));
}

#[test]
fn a_recorder_is_managed_in_its_page() {
    let mut trial = Trial::new("machine");
    let recorder = Model { channels: 3, name: "Barn".into(), ..Model::default() };
    let recorder = trial.runtime.block_on(Mock::start("127.0.0.1:0", recorder)).unwrap();
    let store = Store::new(trial.folder.join("app"), None);
    let logins = [trial.login(), Login { port: recorder.port, ..trial.login() }];
    trial.runtime.block_on(async {
        let home = Home::open(store.clone()).unwrap();
        for login in logins {
            assert!(matches!(home.ask(Request::AddDevice(login)).await, Response::Ok));
        }
    });
    trial.window = Harness::builder()
        .with_size([1280.0, 2400.0])
        .build_eframe(move |c| App::new(&c.egui_ctx, store, microphone).unwrap());
    let told = |cmd, what: &str| recorder.asked().iter().filter(|(c, b)| *c == cmd && b.contains(what)).count();

    trial.press("Barn");
    trial.until(|w| w.query_by_label(t("format_disk")).is_some());
    // A camera goes from here, and comes back. The recorder knows nothing of it.
    trial.window.query_all_by_label(crate::theme::icon::TRASH).next().unwrap().click_accesskit();
    trial.press(&format!("{}: Barn 1", t("remove_camera")));
    trial.until(|w| w.query_all_by_label("Barn 1").next().is_none());
    trial.press(t("show_camera"));
    trial.until(|w| w.query_all_by_label("Barn 1").next().is_some());
    // Nothing is lost without saying twice that it is wanted.
    trial.press(t("format_disk"));
    trial.window.query_all_by_label(t("format_disk")).last().unwrap().click_accesskit();
    trial.window.step();
    assert_eq!(told(cmd::FORMAT, ""), 0);
    trial.press(t("format_sure"));
    trial.window.query_all_by_label(t("format_disk")).last().unwrap().click_accesskit();
    trial.until(|_| told(cmd::FORMAT, "<initId>0") == 1);

    // The mail is changed as a whole, and only when it is said.
    trial.press(&word("page", "notices"));
    trial.until(|w| w.query_all_by_label(&word("set", "mail_server")).next().is_some());
    let place = |w: &Harness<'static, App>| {
        w.query_all_by_role(Role::TextInput).position(|n| n.accesskit_node().value().as_deref() == Some("465"))
    };
    trial.until(|w| place(w).is_some());
    let port = place(&trial.window).unwrap();
    trial.window.query_all_by_role(Role::TextInput).nth(port).unwrap().focus();
    trial.window.step();
    trial.window.key_press_modifiers(eframe::egui::Modifiers::COMMAND, eframe::egui::Key::A);
    trial.write(Role::TextInput, port, "587");
    trial.until(|w| w.query_by_label(t("unsaved")).is_some());
    assert_eq!(told(43, ""), 0);
    trial.press(t("save"));
    trial.until(|_| told(43, "<smtpPort>587</smtpPort>") == 1);
    assert_eq!(told(43, "<password>secret</password>"), 1, "the password stays");
    // The network, twice.
    trial.press(&word("page", "network"));
    trial.until(|w| w.query_all_by_label(&word("set", "https_port")).next().is_some());
    assert_eq!(told(77, ""), 0);
    trial.press(&word("page", "general"));

    trial.press(&format!("{}: Barn 2", t("section_detection")));
    // How long somebody has to be there is what is seen first, for each thing.
    trial.until(|w| w.query_by_label(&format!("{}: {}", t("alarm_delay"), word("kind", "people"))).is_some());
    trial.window.query_all_by_label(&word("kind", "people")).last().unwrap().click_accesskit();
    trial.window.step();
    trial.window.step();
    trial.press(t("mark_none"));
    trial.until(|_| told(343, "<type>people</type>") == 1);
    trial.press(t("as_it_was"));
    trial.until(|_| told(343, "<type>people</type>") == 2);
    assert!(recorder.asked().iter().any(|(c, b)| *c == 343 && b.contains("<area>AAAA")));
    trial.press(t("copy_detection"));
    // The first one with that name is the place at the left.
    trial.window.query_all_by_label(t("all_cameras")).last().unwrap().click_accesskit();
    trial.until(|w| w.query_by_label(t("copied")).is_some());
}

#[test]
fn a_part_of_the_picture_is_covered() {
    let mut trial = Trial::with_camera("covered");
    trial.press("Mock");
    trial.until(|w| w.query_all_by_label(t("settings")).count() > 1);
    trial.window.query_all_by_label(t("settings")).last().unwrap().click_accesskit();
    trial.press(&word("page", "image"));
    let picture = |w: &Harness<'static, App>| {
        let all = w.query_all_by_label(t("hidden_areas"));
        all.filter(|n| n.accesskit_node().role() == Role::Image).map(|n| n.rect()).next_back()
    };
    trial.until(|w| picture(w).is_some());
    // What comes above it moves it.
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(20));
        trial.window.step();
    }
    let rect = picture(&trial.window).unwrap();
    let at = |x: f32, y: f32| rect.min + eframe::egui::vec2(x, y) * rect.size();
    let told = |trial: &Trial| trial.mock.asked().iter().filter(|(c, _)| *c == 53).map(|(_, b)| b.clone()).next_back();
    trial.window.drag_at(at(0.5, 0.5));
    trial.window.step();
    for x in [0.6, 0.7, 0.75] {
        trial.window.hover_at(at(x, 1.0));
        trial.window.step();
    }
    assert_eq!(told(&trial), None, "nothing is sent while it is drawn");
    trial.window.drop_at(at(0.75, 1.0));
    trial.covers(1);
    let said = told(&trial).unwrap();
    let left = said.split("<topLeftX>").nth(1).and_then(|s| s.split('<').next()?.parse::<u32>().ok()).unwrap();
    assert!((499..=501).contains(&(left >> 16)) && left & 0xffff == 1000, "{said}");
    // With a click it is in sight again.
    trial.window.hover_at(at(0.6, 0.8));
    trial.window.step();
    trial.window.drag_at(at(0.6, 0.8));
    trial.window.drop_at(at(0.6, 0.8));
    trial.covers(0);
    trial.press(t("as_it_was"));
    let start = Instant::now();
    while told(&trial).is_some_and(|s| s.contains("<enable>1</enable>")) {
        assert!(start.elapsed() < Duration::from_secs(15), "it is not as it was");
        trial.window.step();
    }
}

#[test]
fn a_new_version_is_said_and_can_wait() {
    let mut trial = Trial::with_camera("update");
    trial.window.state_mut().offer(crate::update::sample());
    let title = crate::text::with("update_title", &["9.0.0"]);
    let there = |w: &Harness<'static, App>, text: &str| w.query_by_label(text).is_some();
    trial.until(|w| there(w, &title));
    trial.press(t("later"));
    trial.until(|w| !there(w, &title));
    // It is still in the settings.
    trial.press(t("settings"));
    trial.press(&crate::text::with("update_available", &["9.0.0"]));
    trial.until(|w| there(w, &title));
    trial.press(t("later"));
    trial.until(|w| !there(w, &title));
    assert!(trial.window.state().looks_for_updates());
    trial.press(t("check_on_start"));
    trial.until(|w| !w.state().looks_for_updates());
}
