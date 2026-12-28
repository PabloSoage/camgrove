//! A whole home of cameras that are not real, from here and through a hub.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use camgrove_baichuan::cmd;
use camgrove_baichuan::mock::{KNOWS, Mock, Model, Way};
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

/// A recorder with three cameras and room for two more, and a camera alone.
async fn cameras(home: &Home) -> (Mock, Mock) {
    let yard = Mock::start("127.0.0.1:0", Model { name: "Yard".into(), channels: 5, vacant: 2, ..Model::default() })
        .await
        .unwrap();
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

    // The e-mail of the whole recorder: what each camera has stays.
    let device = ids[0].device.clone();
    let general = async || match home.ask(Request::General).await {
        Response::General(g) => g,
        other => panic!("{other:?}"),
    };
    let before = general().await;
    assert_eq!(before.keys().collect::<Vec<_>>(), [&device], "a camera alone has none");
    assert!(before[&device][&Action::Email]);
    assert!(matches!(home.ask(Request::SetGeneral(device.clone(), Action::Email, false)).await, Response::Ok));
    let after = general().await;
    assert_eq!((after[&device][&Action::Email], after[&device][&Action::Recording]), (false, true));
    assert!(yard.asked().iter().any(|(c, b)| *c == 311 && b.contains("<enable>31</enable>")));
    let Response::Switches(on) = home.ask(Request::Switches(Target::All)).await else { panic!() };
    assert!(on[&ids[0]][&Action::Email]);
    // On again for all: the recorder lets them, those that had it have it, and the camera alone too.
    let whole = async |on, to| match home.ask(Request::Whole { action: Action::Email, on, to }).await {
        Response::Done(d) => assert!(!d.is_empty() && d.values().all(Option::is_none), "{d:?}"),
        other => panic!("{other:?}"),
    };
    let own = async || {
        let Response::Switches(on) = home.ask(Request::Switches(Target::All)).await else { panic!() };
        ids.iter().map(|id| on[id][&Action::Email]).collect::<Vec<_>>()
    };
    whole(true, Target::All).await;
    assert_eq!((general().await[&device][&Action::Email], own().await), (true, vec![true, false, false, true]));
    whole(false, Target::All).await;
    assert_eq!((general().await[&device][&Action::Email], own().await), (false, vec![true, false, false, false]));
    // For some, the recorder goes on letting the others.
    whole(true, Target::These(vec![ids[1].clone()])).await;
    assert_eq!((general().await[&device][&Action::Email], own().await), (true, vec![true, true, false, false]));
    whole(false, Target::These(vec![ids[1].clone()])).await;
    assert_eq!((general().await[&device][&Action::Email], own().await), (true, vec![true, false, false, false]));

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
    // With a mode it works, although the recorder did not let them.
    let steps = vec![step(Action::Buzzer, true)];
    assert!(matches!(home.ask(Request::SetMode("Night".into(), steps)).await, Response::Ok));
    assert!(matches!(home.ask(Request::SetGeneral(device.clone(), Action::Buzzer, false)).await, Response::Ok));
    assert!(matches!(home.ask(Request::Mode("Night".into())).await, Response::Done(_)));
    assert!(general().await[&device][&Action::Buzzer]);
    assert!(!general().await[&device].contains_key(&Action::SirenOnAlarm), "recorders have no switch for it");

    // What is of the whole recorder.
    let change = vec![("time_zone".to_owned(), "UTC+2".to_owned()), ("restart".to_owned(), "0".to_owned())];
    assert!(matches!(home.ask(Request::SetDevice(device.clone(), change)).await, Response::Ok));
    let Response::Settings(all) = home.ask(Request::DeviceSettings(device.clone())).await else { panic!() };
    let value = |id: &str| all.iter().find(|s| s.id == id).unwrap().value.clone();
    assert_eq!(
        (value("time_zone"), value("restart"), value("restart_hour")),
        ("UTC+2".into(), "0".into(), "02:00".into())
    );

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

    // What only some cameras have.
    let Response::Patrols(rounds) = home.ask(Request::Patrols(ids[3].clone())).await else { panic!() };
    assert_eq!(rounds.iter().map(|p| p.id).collect::<Vec<_>>(), [0, 2]);
    assert!(matches!(home.ask(Request::Patrol(ids[3].clone(), 2, true)).await, Response::Ok));
    assert!(matches!(home.ask(Request::RecordNow(ids[3].clone(), 30)).await, Response::Ok));
    assert!(gate.asked().iter().any(|(c, _)| *c == cmd::RECORD_NOW));
    assert!(matches!(home.ask(Request::SecondLens(ids[0].clone())).await, Response::SecondLens(true)));
    let Response::Users(users) = home.ask(Request::Users(ids[3].device.clone())).await else { panic!() };
    assert_eq!(users.len(), 2);
    let out = Request::ChangeUser(ids[3].device.clone(), UserChange::Remove("guest".into()));
    assert!(matches!(home.ask(out).await, Response::Ok));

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

/// At home it is at its address. Away from it, its maker says where it is.
#[tokio::test]
async fn a_camera_is_also_reached_by_its_number() {
    let folder = Folder::new("far");
    let mock = Mock::start("127.0.0.1:0", Model::default()).await.unwrap();
    *KNOWS.lock().unwrap() = Some(mock.from_afar("95270000MOCKMOCK", Way::Relay).await.unwrap());
    let home = Home::Here(Fleet::start(folder.store()).unwrap());
    assert!(matches!(home.ask(Request::AddDevice(login(&mock))).await, Response::Ok));
    let id = info(&home).await.cameras[0].id.clone();
    assert!(!info(&home).await.devices[0].anywhere);
    assert!(matches!(home.ask(Request::Anywhere(id.device.clone(), true)).await, Response::Ok));
    assert!(info(&home).await.devices[0].anywhere);
    assert!(matches!(home.ask(Request::Photo(id.clone(), Quality::Sub)).await, Response::Photo(_)));
    drop(home);

    // Nobody is at that address any more.
    let store = folder.store();
    let mut config = store.load().unwrap();
    config.devices[0].login.port = 9;
    store.save(&config).unwrap();
    let away = Home::Here(Fleet::start(store).unwrap());
    let photo = away.ask(Request::Photo(id.clone(), Quality::Sub)).await;
    assert!(matches!(photo, Response::Photo(_)), "{photo:?}");
    let mut live = away.live(&id, Quality::Sub).await.unwrap();
    assert!(live.recv().await.is_some());
}

/// A letter as the cameras send them, and what is answered to each line.
async fn write_to(port: u16, user: &str, password: &str, subject: &str) -> Vec<String> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let base64 = |text: &str| {
        let Ok(json) = serde_json::to_string(&Response::Photo(text.into())) else { panic!() };
        json.split('"').nth(3).unwrap().to_owned()
    };
    let mut stream = BufReader::new(tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap());
    let letter = format!(
        "Subject: {subject}\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: image/jpeg\r\n\
         Content-Transfer-Encoding: base64\r\n\r\n/9j/4AAQ\r\n--b--\r\n..\r\n."
    );
    let (user, password) = (base64(user), base64(password));
    let said =
        ["", "EHLO camera", "AUTH LOGIN", &user, &password, "MAIL FROM:<a>", "RCPT TO:<a>", "DATA", &letter, "QUIT"];
    let mut answers = Vec::new();
    for line in said {
        if !line.is_empty() {
            stream.write_all(format!("{line}\r\n").as_bytes()).await.unwrap();
        }
        let mut answer = String::new();
        while !answer.lines().last().is_some_and(|l| l.as_bytes()[3] == b' ') {
            assert_ne!(stream.read_line(&mut answer).await.unwrap(), 0);
        }
        answers.push(answer[..3].to_owned());
        if answer.starts_with('5') {
            break;
        }
    }
    answers
}

#[tokio::test]
async fn an_email_of_a_camera_is_an_alert() {
    let folder = Folder::new("mail");
    let mock = Mock::start("127.0.0.1:0", Model { name: "Car park".into(), ..Model::default() }).await.unwrap();
    let fleet = Fleet::start(folder.store()).unwrap();
    let home = Home::Here(fleet.clone());
    assert!(matches!(home.ask(Request::AddDevice(login(&mock))).await, Response::Ok));
    let id = info(&home).await.cameras[0].id.clone();
    let here = Request::MailHere(id.clone());
    assert!(matches!(home.ask(here.clone()).await, Response::Problem(Problem::Unsupported)), "nobody takes them");
    let mail = Mail::bind(fleet, "127.0.0.1:0").await.unwrap();
    let _task = tokio::spawn(mail.serve());
    assert!(info(&home).await.mail);
    assert!(matches!(home.ask(here).await, Response::Ok));

    // The camera has been told everything it needs.
    let Response::Fields(set) = home.ask(Request::Document(id.clone(), "mail_server".into())).await else { panic!() };
    let of = |name: &str| set.iter().find(|f| f.path.ends_with(name)).unwrap().value.clone();
    assert_eq!((of("smtpServer").as_str(), of("ssl").as_str()), ("127.0.0.1", "0"));
    let (port, user, password) = (of("smtpPort").parse().unwrap(), of("userName"), of("password"));

    let mut news = home.news();
    let answers = write_to(port, &user, "wrong", "Person").await;
    assert_eq!(answers.last().unwrap(), "535");
    let answers = write_to(port, &user, &password, "Person detected in Car park").await;
    assert_eq!(answers.last().unwrap(), "221", "{answers:?}");
    let alert = loop {
        if let News::Alert(a) = news.recv().await.unwrap() {
            break a;
        }
    };
    assert_eq!((alert.camera, alert.name.as_str(), &alert.seen[..]), (id, "Car park", &["people".to_owned()][..]));
    let News::Photo(number, photo) = news.recv().await.unwrap() else { panic!() };
    assert_eq!((number, &photo[..]), (alert.id, &[0xff, 0xd8, 0xff, 0xe0, 0, 0x10][..]));
}

#[tokio::test]
#[ignore = "it needs real cameras, those of the settings at CAMGROVE_CONFIG"]
async fn all_the_real_ones_at_once() {
    let fleet = Fleet::start(Store::new(std::env::var("CAMGROVE_CONFIG").unwrap(), None)).unwrap();
    let home = Home::Here(fleet);
    let mut cameras = Vec::new();
    while cameras.is_empty() {
        tokio::time::sleep(Duration::from_millis(200)).await;
        cameras = info(&home).await.cameras.into_iter().filter(|c| c.online).map(|c| c.id).collect();
    }
    let mut all = tokio::task::JoinSet::new();
    for id in cameras {
        let home = home.clone();
        all.spawn(async move {
            let start = std::time::Instant::now();
            let mut live = home.live(&id, Quality::Sub).await.unwrap();
            let (mut first, mut pictures) = (None, 0);
            let end = tokio::time::Instant::now() + Duration::from_secs(12);
            while let Ok(Some(piece)) = tokio::time::timeout_at(end, live.recv()).await {
                if matches!(piece, Media::Video { .. }) {
                    first.get_or_insert(start.elapsed());
                    pictures += 1;
                }
            }
            println!("{id}: {pictures} pictures, the first after {first:?}");
            pictures
        });
    }
    assert!(all.join_all().await.iter().all(|&p| p > 60));
}

#[tokio::test]
async fn a_recorder_is_managed() {
    let recorder = Mock::start("127.0.0.1:0", Model { channels: 4, vacant: 1, ..Model::default() }).await.unwrap();
    let second = Mock::start("127.0.0.1:0", Model { channels: 2, ..Model::default() }).await.unwrap();
    let folder = std::env::temp_dir().join(format!("camgrove-managed-{}", std::process::id()));
    let fleet = Fleet::start(Store::new(folder.join("config"), None)).unwrap();
    for port in [recorder.port, second.port] {
        let login = Login { host: "127.0.0.1".into(), port, user: "admin".into(), password: "secret".into() };
        assert!(matches!(fleet.ask(Request::AddDevice(login)).await, Response::Ok));
    }
    // Two at once, with the cameras of both.
    let home = async || loop {
        let Response::Home(h) = fleet.ask(Request::Home).await else { panic!() };
        if h.devices.len() == 2 && h.devices.iter().all(|d| d.recorder && d.problem.is_none() && !d.model.is_empty()) {
            return h;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    let ids: Vec<_> = home().await.cameras.into_iter().map(|c| c.id).collect();
    assert_eq!(ids.len(), 5);
    let ok = async |r| assert!(matches!(fleet.ask(r).await, Response::Ok));

    // One that is not wanted is not here any more, in no group, and it can come back.
    ok(Request::SetGroup("Yard".into(), vec![ids[0].clone(), ids[1].clone()])).await;
    ok(Request::Hide(ids[1].clone(), true)).await;
    let now = home().await;
    assert!(now.cameras.iter().all(|c| c.id != ids[1]) && now.cameras.len() == 4);
    assert_eq!((now.devices[0].hidden.len(), now.groups["Yard"].len()), (1, 1));
    ok(Request::Hide(ids[1].clone(), false)).await;
    assert_eq!(home().await.cameras.len(), 5);

    // One that is unplugged is seen so, and what is for all leaves it.
    recorder.plug(2, false);
    let away = async || home().await.cameras.iter().filter(|c| !c.online).map(|c| c.id.clone()).collect::<Vec<_>>();
    tokio::time::timeout(Duration::from_secs(5), async {
        while away().await != [ids[2].clone()] {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let Response::Switches(on) = fleet.ask(Request::Switches(Target::All)).await else { panic!() };
    assert!(on.len() == 4 && !on.contains_key(&ids[2]));

    // As one looks, so do the others, but each at its own place.
    let look = async |id: &CameraId| match fleet.ask(Request::Detectors(id.clone())).await {
        Response::Detectors(d) => d,
        other => panic!("{other:?}"),
    };
    let mut people = look(&ids[0]).await.into_iter().find(|d| d.kind == "people").unwrap();
    people.sensitivity = 77;
    people.zone.as_mut().unwrap().cells.replace_range(..1, "0");
    ok(Request::SetDetector(ids[0].clone(), people.clone())).await;
    let Response::Plans(plans) = fleet.ask(Request::Plans(ids[0].clone())).await else { panic!() };
    let mut plan = plans.into_iter().find(|p| p.task == "email" && p.kind == "vehicle").unwrap();
    plan.hours = "1".repeat(7 * 24);
    ok(Request::SetPlan(ids[0].clone(), plan.clone())).await;
    let copy = Request::CopyDetection(ids[0].clone(), Target::All);
    let Response::Done(done) = fleet.ask(copy).await else { panic!() };
    assert!(done.len() == 3 && done.values().all(Option::is_none), "{done:?}");
    let other = look(&ids[4]).await.into_iter().find(|d| d.kind == "people").unwrap();
    assert!(other.sensitivity == 77 && other.zone != people.zone);
    let Response::Plans(plans) = fleet.ask(Request::Plans(ids[4].clone())).await else { panic!() };
    assert!(plans.contains(&plan));

    let device = ids[0].device.clone();
    assert!(matches!(fleet.ask(Request::Disks(device.clone())).await, Response::Disks(d) if d.len() == 1));
    ok(Request::Format(device.clone(), 0)).await;
    ok(Request::TryEmail(device.clone())).await;
    ok(Request::Rename(device.clone(), "Shed".into())).await;
    let named = async {
        while !home().await.devices.iter().any(|d| d.id == device && d.name == "Shed") {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), named).await.expect("it has its new name");
    assert_eq!(home().await.devices.len(), 2);
    std::fs::remove_dir_all(&folder).unwrap();
}
