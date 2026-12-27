//! A whole home of cameras that are not real, from here and through a hub.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use camgrove_baichuan::cmd;
use camgrove_baichuan::mock::{Mock, Model};
use camgrove_core::*;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("camgrove-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        Self(path)
    }

    fn store(&self) -> Store {
        Store::new(self.0.join("config.json"), None)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn login(mock: &Mock) -> Login {
    Login { host: "127.0.0.1".into(), port: mock.port, user: "admin".into(), password: "secret".into() }
}

async fn info(home: &Home) -> HomeInfo {
    match home.ask(Request::Home).await {
        Response::Home(h) => h,
        other => panic!("{other:?}"),
    }
}

/// A recorder with three cameras and a camera alone.
async fn cameras(home: &Home) -> (Mock, Mock) {
    let yard =
        Mock::start("127.0.0.1:0", Model { name: "Yard".into(), channels: 3, ..Model::default() }).await.unwrap();
    let gate = Mock::start("127.0.0.1:0", Model { name: "Gate".into(), ..Model::default() }).await.unwrap();
    for mock in [&yard, &gate] {
        assert!(matches!(home.ask(Request::AddDevice(login(mock))).await, Response::Ok));
    }
    (yard, gate)
}

async fn act(home: &Home, action: Action, on: bool, to: Target) -> BTreeMap<CameraId, Option<Problem>> {
    match home.ask(Request::Do { action, on, to }).await {
        Response::Done(d) => d,
        other => panic!("{other:?}"),
    }
}

fn sirens(mock: &Mock) -> usize {
    mock.asked().iter().filter(|(c, b)| *c == cmd::SIREN && b.contains("<onOff>1")).count()
}

async fn everything(home: &Home) {
    let (yard, gate) = cameras(home).await;
    let all = info(home).await;
    let names: Vec<_> = all.cameras.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Yard 1", "Yard 2", "Yard 3", "Gate"]);
    let ids: Vec<_> = all.cameras.iter().map(|c| c.id.clone()).collect();

    // The siren of all but one that is always left out.
    assert!(matches!(home.ask(Request::SetLeftOut(Action::Siren, vec![ids[1].clone()])).await, Response::Ok));
    let done = act(home, Action::Siren, true, Target::All).await;
    assert_eq!(done.len(), 3);
    assert!(!done.contains_key(&ids[1]) && done.values().all(Option::is_none));
    assert_eq!((sirens(&yard), sirens(&gate)), (2, 1));
    assert_eq!(act(home, Action::Siren, false, Target::All).await.len(), 4, "silence is for all");

    // E-mail of a group.
    let group = vec![ids[0].clone(), ids[3].clone()];
    assert!(matches!(home.ask(Request::SetGroup("Street".into(), group.clone())).await, Response::Ok));
    act(home, Action::Email, true, Target::Group("Street".into())).await;
    let Response::Switches(on) = home.ask(Request::Switches(Target::All)).await else { panic!() };
    for id in &ids {
        assert_eq!(on[id][&Action::Email], group.contains(id), "{id}");
    }
    let nobody = Request::Do { action: Action::Email, on: true, to: Target::Group("None".into()) };
    assert!(matches!(home.ask(nobody).await, Response::Problem(Problem::Unknown)));

    // An alert, its photo, and only one if it repeats.
    let mut news = home.news();
    gate.see(0, "MD", "people");
    let alert = loop {
        if let News::Alert(a) = news.recv().await.unwrap() {
            break a;
        }
    };
    assert_eq!((alert.name.as_str(), &alert.camera), ("Gate", &ids[3]));
    assert_eq!(alert.seen, ["motion", "people"]);
    let News::Photo(id, photo) = news.recv().await.unwrap() else { panic!() };
    assert_eq!((id, &photo[..]), (alert.id, &Model::default().photo[..]));
    gate.see(0, "MD", "people");
    assert!(tokio::time::timeout(Duration::from_millis(300), news.recv()).await.is_err());
    let Response::Photo(again) = home.ask(Request::AlertPhoto(id)).await else { panic!() };
    assert_eq!(again, photo);

    // Live.
    let mut live = home.live(&ids[2], Quality::Main).await.unwrap();
    let mut pictures = 0;
    while pictures < 5 {
        match live.recv().await.unwrap() {
            Media::Video { key, .. } => {
                assert_eq!(key, pictures == 0);
                pictures += 1;
            }
            Media::Info { width, .. } => assert_eq!(width, 640),
            _ => {}
        }
    }
    // Another one that looks at the same starts at once, and goes on when the first leaves.
    let mut other = home.live(&ids[2], Quality::Main).await.unwrap();
    assert!(matches!(other.recv().await.unwrap(), Media::Info { .. }));
    assert!(matches!(other.recv().await.unwrap(), Media::Video { key: true, .. }));
    drop(live);
    for _ in 0..20 {
        assert!(other.recv().await.is_some());
    }
    let missing = CameraId { device: "none".into(), channel: 0 };
    assert_eq!(home.live(&missing, Quality::Sub).await.unwrap_err(), Problem::Unknown);

    // A recording, whole.
    let Response::Days(days) = home.ask(Request::Days(ids[2].clone(), 2026, 12)).await else { panic!() };
    assert_eq!(days, [1, 26]);
    let when = ("2026-12-26T08:00:00".parse().unwrap(), "2026-12-26T08:00:10".parse().unwrap());
    let mut playing = home.play(&ids[2], when, Quality::Main).await.unwrap();
    let mut pictures = 0;
    while let Some(piece) = playing.recv().await {
        pictures += usize::from(matches!(piece, Media::Video { .. }));
    }
    assert_eq!(pictures, 200);

    // Talking.
    let talking = home.talk(&ids[3]).await.unwrap();
    assert_eq!(talking.rate, 16000);
    talking.voice.send(vec![500; 2048]).await.unwrap();
    for _ in 0..50 {
        if gate.heard().len() == 2048 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(gate.heard().len(), 2048);
    drop(talking);

    // A mode of two steps, with one tap.
    let step = |action, on| Step { action, on, to: Target::These(ids[..2].to_vec()) };
    let steps = vec![step(Action::Email, false), step(Action::SirenOnAlarm, true)];
    assert!(matches!(home.ask(Request::SetMode("Night".into(), steps)).await, Response::Ok));
    assert!(matches!(home.ask(Request::Mode("Night".into())).await, Response::Done(d) if d.len() == 2));
    let Response::Switches(on) = home.ask(Request::Switches(Target::These(vec![ids[0].clone()]))).await else {
        panic!()
    };
    assert_eq!((on[&ids[0]][&Action::Email], on[&ids[0]][&Action::SirenOnAlarm]), (false, true));

    // A guard: a car at the gate sounds the siren of the yard.
    let guard = Guard {
        name: "Cars".into(),
        on: true,
        cameras: Target::These(vec![ids[3].clone()]),
        seen: vec!["vehicle".into()],
        hours: None,
        actions: vec![Action::Siren],
        to: Target::These(vec![ids[0].clone()]),
    };
    assert!(matches!(home.ask(Request::SetGuard(guard)).await, Response::Ok));
    let before = sirens(&yard);
    yard.see(0, "MD", "vehicle");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(sirens(&yard), before, "the yard is not the gate");
    gate.see(0, "MD", "vehicle");
    for _ in 0..50 {
        if sirens(&yard) > before {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(sirens(&yard), before + 1);

    // A camera that goes.
    drop(gate);
    let mut left = false;
    for _ in 0..50 {
        left = !info(home).await.cameras[3].online;
        if left {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(left);
    let done = act(home, Action::Email, false, Target::All).await;
    assert_eq!(done[&ids[3]], Some(Problem::Unreachable));
    assert_eq!(done[&ids[0]], None, "the others do it anyway");

    // Forgetting it takes it out of its groups.
    assert!(matches!(home.ask(Request::RemoveDevice(ids[3].device.clone())).await, Response::Ok));
    let after = info(home).await;
    assert_eq!((after.cameras.len(), &after.groups["Street"][..]), (3, &ids[..1]));
}

#[tokio::test]
async fn from_here() {
    let folder = Folder::new("here");
    everything(&Home::Here(Fleet::start(folder.store()).unwrap())).await;
    // It is all there after a restart, even before the cameras answer.
    let again = Home::Here(Fleet::start(folder.store()).unwrap());
    assert_eq!(info(&again).await.cameras.len(), 3);
}

async fn hub(folder: &Folder) -> (Pairing, tokio::task::JoinHandle<()>) {
    let hub = Hub::bind(Fleet::start(folder.store()).unwrap(), "127.0.0.1:0").await.unwrap();
    let pairing = hub.pair("Phone", &format!("127.0.0.1:{}", hub.port().unwrap())).unwrap();
    (pairing, tokio::spawn(hub.serve()))
}

#[tokio::test]
async fn through_a_hub() {
    let folder = Folder::new("hub");
    let (pairing, _task) = hub(&folder).await;
    let link: Pairing = pairing.to_string().parse().unwrap();
    assert_eq!(link, pairing);
    let home = Home::Hub(Remote::start(link).unwrap());
    everything(&home).await;

    // One phone lets another in, and puts it out.
    let pair = Request::Pair { name: "Mother".into(), address: pairing.address.clone() };
    let Response::Link(link) = home.ask(pair).await else { panic!() };
    let other = Remote::start(link.parse().unwrap()).unwrap();
    let Response::Phones(phones) = other.ask(Request::Phones).await else { panic!() };
    assert_eq!(phones, ["Phone", "Mother"]);
    assert!(matches!(home.ask(Request::Unpair("Mother".into())).await, Response::Ok));
    assert!(matches!(other.ask(Request::Home).await, Response::Problem(_)));
}

#[tokio::test]
async fn a_hub_only_lets_in_who_it_knows_and_an_app_only_trusts_its_hub() {
    let folder = Folder::new("strangers");
    let (pairing, _task) = hub(&folder).await;
    let stranger = Remote::start(Pairing { token: [1; 32], ..pairing.clone() }).unwrap();
    assert!(matches!(stranger.ask(Request::Home).await, Response::Problem(Problem::NotPaired)));
    let camera = CameraId { device: "a".into(), channel: 0 };
    assert_eq!(stranger.live(&camera, Quality::Sub).await.unwrap_err(), Problem::NotPaired);
    let other = Remote::start(Pairing { fingerprint: [1; 32], ..pairing }).unwrap();
    assert!(matches!(other.ask(Request::Home).await, Response::Problem(Problem::WrongHub)));
}

#[test]
fn bad_links_are_refused() {
    for link in ["", "camgrove://", "camgrove://host/00", "https://host:1/00", "camgrove://h:1/zz", "camgrove://h:1/é"]
    {
        assert!(link.parse::<Pairing>().is_err(), "{link}");
    }
}
