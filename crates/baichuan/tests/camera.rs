//! Everything against a camera that is not one.

use std::time::Duration;

use camgrove_baichuan::mock::{Mock, Model, Way};
use camgrove_baichuan::settings::{Kind, Setting, Switch};
use camgrove_baichuan::{
    Area, Camera, Error, Event, Field, Hidden, Login, Media, Patrol, Plan, Preset, Quality, Recordings, Sizes, Turn,
    User, UserChange, VideoCodec, cmd, xml::Element,
};

async fn camera(model: Model) -> (Mock, Camera) {
    let mock = Mock::start("127.0.0.1:0", model).await.unwrap();
    let camera = Camera::connect(&login(&mock, "secret")).await.unwrap();
    (mock, camera)
}

fn login(mock: &Mock, password: &str) -> Login {
    Login { host: "127.0.0.1".into(), port: mock.port, user: "admin".into(), password: password.into() }
}

#[tokio::test]
async fn enters_and_says_what_it_is() {
    let (_mock, camera) = camera(Model { name: "Gate & yard".replace('&', "and"), ..Model::default() }).await;
    assert_eq!(camera.device().model, "RLC-MOCK");
    assert_eq!(camera.device().channels, 1);
    assert!(!camera.device().recorder);
    assert_eq!(camera.channel_name(0).await, "Gate and yard");
}

#[tokio::test]
async fn a_wrong_password_is_told_as_such() {
    let mock = Mock::start("127.0.0.1:0", Model::default()).await.unwrap();
    assert!(matches!(Camera::connect(&login(&mock, "other")).await, Err(Error::Login)));
}

#[tokio::test]
async fn switches_go_on_and_off() {
    let (mock, camera) = camera(Model { channels: 3, ..Model::default() }).await;
    for what in Switch::ALL {
        assert!(!camera.is_on(2, what).await.unwrap());
        camera.turn(2, what, true).await.unwrap();
        assert!(camera.is_on(2, what).await.unwrap());
        assert!(!camera.is_on(1, what).await.unwrap(), "the others stay as they were");
        let changes = mock.asked().len();
        camera.turn(2, what, true).await.unwrap();
        assert_eq!(mock.asked().len(), changes, "nothing is written if it is already so");
    }
}

#[tokio::test]
async fn siren_photo_and_quality() {
    let (mock, camera) = camera(Model::default()).await;
    camera.siren(0, true).await.unwrap();
    let (number, body) = mock.asked().pop().unwrap();
    assert_eq!(number, cmd::SIREN);
    assert!(body.contains("<onOff>1</onOff>"));
    assert_eq!(camera.snapshot(0, Quality::Sub).await.unwrap(), Model::default().photo);
    let main = camera.encodings(0).await.unwrap().main.unwrap();
    assert_eq!((main.width, main.height, main.kbps, main.codec), (640, 360, 4096, VideoCodec::H264));
    assert!(matches!(camera.battery(0).await, Err(Error::Unsupported)));
}

#[tokio::test]
async fn events_arrive() {
    let (mock, camera) = camera(Model::default()).await;
    let mut events = camera.events().await.unwrap();
    mock.see(0, "MD", "people,vehicle");
    mock.see(0, "none", "none");
    let seen = ["motion", "people", "vehicle"].map(String::from).to_vec();
    assert_eq!(events.recv().await.unwrap(), Event { channel: 0, seen });
    assert_eq!(events.recv().await.unwrap(), Event { channel: 0, seen: vec![] });
}

#[tokio::test]
async fn the_same_video_can_be_opened_again_at_once() {
    let (_mock, camera) = camera(Model::default()).await;
    for _ in 0..20 {
        let mut live = camera.live(0, Quality::Main).await.unwrap();
        for _ in 0..3 {
            tokio::time::timeout(Duration::from_secs(5), live.next()).await.expect("it is seen").unwrap();
        }
    }
}

#[tokio::test]
async fn live_video_starts_with_a_whole_picture() {
    let (_mock, camera) = camera(Model { fps: 100, ..Model::default() }).await;
    let mut live = camera.live(0, Quality::Main).await.unwrap();
    assert!(matches!(live.next().await, Some(Media::Info { width: 640, height: 360, .. })));
    let mut pictures = 0;
    while pictures < 45 {
        if let Some(Media::Video { key, data, .. }) = live.next().await {
            assert_eq!(key, pictures % 20 == 0);
            assert_eq!(data.len(), if key { 60_000 } else { 4_000 });
            assert!(data[5..].iter().all(|&b| b == 0x55), "deciphered whole");
            pictures += 1;
        }
    }
    // Settings can be used in the meantime.
    camera.turn(0, Switch::Email, true).await.unwrap();
}

#[tokio::test]
async fn a_slow_viewer_loses_pictures_but_never_sees_garbage() {
    let (_mock, camera) = camera(Model { fps: 200, ..Model::default() }).await;
    let mut live = camera.live(0, Quality::Main).await.unwrap();
    tokio::time::sleep(Duration::from_millis(900)).await;
    let mut last = None;
    for _ in 0..150 {
        let Some(Media::Video { key, micros, .. }) = live.next().await else { continue };
        if let Some(last) = last
            && micros != last + 5_000
        {
            assert!(key, "after a gap it starts with a whole picture");
        }
        last = Some(micros);
    }
}

#[tokio::test]
async fn it_is_known_when_the_camera_goes() {
    let (mock, camera) = camera(Model::default()).await;
    let mut live = camera.live(0, Quality::Sub).await.unwrap();
    drop(mock);
    tokio::time::timeout(Duration::from_secs(5), camera.closed()).await.unwrap();
    while live.next().await.is_some() {}
    assert!(camera.is_closed());
    assert!(matches!(camera.is_on(0, Switch::Email).await, Err(Error::Connection(_))));
}

#[tokio::test]
async fn settings_are_read_and_written() {
    let (_mock, camera) = camera(Model::default()).await;
    let all = camera.settings(0).await.unwrap();
    let get = |all: &[Setting], id: &str| all.iter().find(|s| s.id == id).cloned();
    assert_eq!(get(&all, "bright").unwrap().value, "128");
    assert_eq!(get(&all, "infrared").unwrap().kind, Kind::OnOff);
    assert_eq!(get(&all, "people_sensitivity").unwrap().value, "60");
    assert_eq!(get(&all, "volume").unwrap().kind, Kind::Range(0, 100));
    assert!(get(&all, "hue").is_none(), "what it does not have is not there");
    for (id, value) in [("bright", "90"), ("day_night", "color"), ("infrared", "0"), ("volume", "20")] {
        camera.set(0, id, value).await.unwrap();
        assert_eq!(get(&camera.settings(0).await.unwrap(), id).unwrap().value, value);
    }
    for (id, value) in [("bright", "300"), ("day_night", "purple"), ("infrared", "auto"), ("hue", "1"), ("no", "1")] {
        assert!(matches!(camera.set(0, id, value).await, Err(Error::Unsupported)), "{id}");
    }
}

#[tokio::test]
async fn settings_are_shown_as_people_say_them() {
    let (mock, camera) = camera(Model { channels: 2, ..Model::default() }).await;
    let value =
        |all: &[Setting], id: &str| all.iter().find(|s| s.id == id).map(|s| s.value.clone()).unwrap_or_default();
    let all = camera.settings(1).await.unwrap();
    for (id, now, new, raw) in [
        ("name_place", "bottom_right", "top_center", "<topLeftX>65537</topLeftX>\n<topLeftY>1</topLeftY>"),
        ("backlight", "off", "dynamicRange", "<enable>1</enable>\n<mode>dynamicRange</mode>"),
        ("spotlight_from", "18:00", "21:30", "<startHour>21</startHour>\n<startMin>30</startMin>"),
        ("recording_after", "1 min", "5 min", "<recordDelayTime>300</recordDelayTime>"),
        ("keep_recordings", "until_full", "7 d", "<cycle>-7</cycle>"),
        ("gain_most", "62", "70", "<curMax>70</curMax>"),
    ] {
        assert_eq!(value(&all, id), now, "{id}");
        camera.set(1, id, new).await.unwrap();
        let said = mock.asked().pop().unwrap().1;
        assert!(said.contains(raw), "{id}: {said}");
        assert_eq!(value(&camera.settings(1).await.unwrap(), id), new);
    }
    let all = camera.device_settings().await.unwrap();
    let is = |id: &str| value(&all, id);
    assert_eq!(
        (is("time_zone"), is("mail_every"), is("mail_content")),
        ("UTC+1".into(), "5 min".into(), "picture".into())
    );
    assert_eq!(is("mail_password"), "", "a password is not told");
    let mail = all.iter().find(|s| s.id == "mail_password").unwrap();
    assert!(mail.together && mail.kind == Kind::Secret);

    // What goes together is only one message, and what is not said stays.
    let to = |id: &str, value: &str| (id.to_owned(), value.to_owned());
    let before = mock.asked().len();
    let new = [
        to("mail_server", "mail.example.org"),
        to("mail_port", "587"),
        to("mail_password", ""),
        to("mail_content", "text_only"),
    ];
    camera.set_device(&new).await.unwrap();
    assert_eq!(mock.asked().len(), before + 1);
    let said = mock.asked().pop().unwrap().1;
    for part in ["mail.example.org", "587", "<password>secret</password>", "<attachmentType>none</attachmentType>"] {
        assert!(said.contains(part), "{part}: {said}");
    }
    // The monitor of the recorder: the sizes are those that it says.
    assert_eq!((is("screen_resolution"), is("screen_dwell")), ("1920×1080".into(), "5 s".into()));
    let bad = camera.set_device(&[to("screen_resolution", "800×600")]).await;
    assert!(matches!(bad, Err(Error::Unsupported)));
    camera.set_device(&[to("screen_resolution", "3840×2160"), to("screen_dwell", "1 min")]).await.unwrap();
    let said = mock.asked().pop().unwrap().1;
    let now = "<currentResolution>\n<width>3840</width>\n<height>2160</height>";
    assert!(said.contains(now) && said.contains("<current>60</current>") && said.contains("<width>1280</width>"));
    camera.set_device(&[to("time_zone", "UTC-3:30")]).await.unwrap();
    assert!(mock.asked().pop().unwrap().1.contains("<timeZone>12600</timeZone>"));
    let before = mock.asked().len();
    for (id, bad) in [
        ("ip", "10.0.0.999"),
        ("mail_port", "70000"),
        ("time_zone", "Madrid"),
        ("restart_day", "Someday"),
        ("bright", "1"),
    ] {
        assert!(
            matches!(camera.set_device(&[to("push_every", "1 min"), to(id, bad)]).await, Err(Error::Unsupported)),
            "{id}"
        );
    }
    assert_eq!(mock.asked().iter().skip(before).filter(|(_, s)| !s.contains("PushCfg")).count(), 0);
}

/// A recorder refuses the whole question for one word that it does not know.
#[tokio::test]
async fn recordings_are_not_asked_with_words_that_recorders_refuse() {
    let (_mock, camera) = camera(Model { channels: 2, ..Model::default() }).await;
    for quality in [Quality::Main, Quality::Sub] {
        assert_eq!(camera.recordings(1, (2026, 12, 26), quality).await.unwrap().files.len(), 2);
    }
    let bad = "<recordType>manual, pir</recordType>";
    let asked = camera.ask(cmd::FILES_OPEN, None, &format!("<body><FileInfoList>{bad}</FileInfoList></body>")).await;
    assert!(matches!(asked, Err(Error::Refused(400))));
}

#[tokio::test]
async fn quality_is_changed() {
    let (_mock, camera) = camera(Model::default()).await;
    let [main, sub] = camera.qualities(0).await.unwrap();
    assert_eq!((main.len(), sub.len()), (6, 0));
    camera.set_quality(0, Quality::Main, &main[5]).await.unwrap();
    let now = camera.encodings(0).await.unwrap();
    assert_eq!((now.main.as_ref().unwrap().fps, now.main.unwrap().kbps), (15, 6144));
    assert_eq!(now.sub.unwrap().kbps, 256);
}

#[tokio::test]
async fn it_turns_and_remembers_places() {
    let (mock, camera) = camera(Model::default()).await;
    camera.turn_to(0, Turn::LeftUp, 200).await.unwrap();
    camera.turn_to(0, Turn::Stop, 1).await.unwrap();
    assert!(mock.asked()[0].1.contains("<command>leftUp</command>\n<speed>64</speed>"));
    assert_eq!(camera.presets(0).await.unwrap()[1], Preset { id: 2, name: "Road".into() });
    camera.go_to(0, 2).await.unwrap();
    assert!(mock.asked()[2].1.contains("toPos"));
    assert_eq!(camera.zoom(0).await.unwrap(), (3, 0, 33));
}

#[tokio::test]
async fn recordings_are_found_and_played_at_the_pace_of_who_watches() {
    let (mock, camera) = camera(Model::default()).await;
    assert_eq!(camera.recorded_days(0, 2026, 12).await.unwrap(), [1, 26]);
    let day = camera.recordings(0, (2026, 12, 26), Quality::Main).await.unwrap();
    assert_eq!((day.files.len(), day.events.len()), (2, 4));
    assert_eq!(day.files[1].0.to_string(), "2026-12-26T18:30:00");
    let kinds: Vec<_> = day.events.iter().map(|e| e.2.join(" ")).collect();
    assert_eq!(kinds, ["motion", "dog_cat", "people", "vehicle"]);
    assert_eq!(
        (&day.files[0].2[..], &day.files[1].2[..]),
        (&["dog_cat", "motion"].map(String::from)[..], &["people", "vehicle"].map(String::from)[..])
    );
    assert_eq!(camera.recordings(0, (2026, 12, 25), Quality::Main).await.unwrap(), Recordings::default());

    let own = Camera::connect(&login(&mock, "secret")).await.unwrap();
    let (start, end) = (day.files[0].0, "2026-12-26T08:00:20".parse().unwrap());
    let mut play = own.play(0, start, end, Quality::Main).await.unwrap();
    // Whoever watches stops for a moment: nothing is lost.
    let mut pictures = 0u32;
    while let Some(piece) = play.next().await {
        if let Media::Video { micros, .. } = piece {
            assert_eq!(micros, pictures * 50_000);
            pictures += 1;
            if pictures == 100 {
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }
    }
    assert_eq!(pictures, 400, "20 seconds of 20 pictures, and then it ends");
}

#[tokio::test]
async fn what_is_said_is_heard() {
    let (mock, camera) = camera(Model::default()).await;
    let mut talk = camera.talk(0).await.unwrap();
    assert_eq!(talk.rate(), 16000);
    let voice: Vec<i16> = (0..8192).map(|i| ((f64::from(i) * 0.05).sin() * 6000.0) as i16).collect();
    for some in voice.chunks(300) {
        talk.say(some).await.unwrap();
    }
    // Something with an answer, so that all of it has arrived.
    let health = camera.health(0).await;
    let heard = mock.heard();
    assert_eq!(heard.len(), voice.len());
    assert!(heard.iter().zip(&voice).skip(200).all(|(a, b)| (i32::from(*a) - i32::from(*b)).abs() < 1000));
    assert_eq!((health.wifi, health.disk, health.update), (Some(4), Some((119_200, 40_100)), Some(false)));
    assert_eq!(camera.replies(0).await.unwrap(), [(5, "Leave it at the door".to_owned())]);
    camera.set_clock("2026-12-26T10:20:30".parse().unwrap()).await.unwrap();
    assert!(mock.asked().last().unwrap().1.contains("<year>2026</year>"));
}

#[tokio::test]
async fn what_has_no_page_of_its_own() {
    let (mock, camera) = camera(Model::default()).await;
    let value = |f: &[Field], path: &str| f.iter().find(|f| f.path == path).map(|f| f.value.clone());
    let there = camera.documents(0).await;
    assert!(there.contains(&"mail_server".into()) && there.contains(&"ports*".into()), "{there:?}");
    assert!(!there.contains(&"gps".into()));
    let fields = camera.document(0, "ftp").await.unwrap();
    assert_eq!(value(&fields, "Ftp/server").as_deref(), Some("10.0.0.5"));
    let field = |path: &str, value: &str| Field { path: path.into(), value: value.into() };
    camera.set_document(0, "ftp", &[field("Ftp/server", "ftp & co"), field("Ftp/enable", "1")]).await.unwrap();
    let fields = camera.document(0, "ftp").await.unwrap();
    assert_eq!(value(&fields, "Ftp/server").as_deref(), Some("ftp & co"));
    assert_eq!(value(&fields, "Ftp/port").as_deref(), Some("21"));
    assert!(camera.set_document(0, "ftp", &[field("Ftp/nothing", "1")]).await.is_err());
    assert!(camera.set_document(0, "ports", &[]).await.is_err());

    let to = |id: &str, value: &str| (id.to_owned(), value.to_owned());
    camera.set_device(&[to("rtsp", "1"), to("https_port", "8443")]).await.unwrap();
    let ports: Vec<_> = mock.asked().into_iter().rev().take(2).map(|(_, said)| said).collect();
    assert!(ports.iter().all(|p| !p.contains("OnvifPort")) && !ports[1].contains("<rtspPort>"), "only what changes");
    let all = camera.device_settings().await.unwrap();
    let on = |id: &str| all.iter().find(|s| s.id == id).map(|s| s.value.clone());
    assert_eq!((on("rtsp").as_deref(), on("onvif").as_deref()), (Some("1"), Some("1")));
    camera.turn(0, Switch::Privacy, true).await.unwrap();
    assert!(camera.is_on(0, Switch::Privacy).await.unwrap());

    let mut chime = camera.chimes(0).await.unwrap().remove(0);
    assert_eq!((chime.name.as_str(), chime.volume, chime.sounds.len()), ("Kitchen", 3, 2));
    (chime.volume, chime.sounds[1].1) = (4, true);
    camera.set_chime(0, &chime).await.unwrap();
    let last: Vec<_> = mock.asked().into_iter().rev().take(2).collect();
    assert!(last[1].1.contains("<volLevel>4</volLevel>") && last[0].1.contains("<type>people</type>"));

    assert_eq!(camera.scenes().await.unwrap(), (None, vec![(0, "Home".into()), (1, "Away".into())]));
    camera.set_scene(Some(1)).await.unwrap();
    assert_eq!(camera.scenes().await.unwrap().0, Some(1));
    camera.set_watch_point(0, true, 90, true).await.unwrap();
    assert_eq!(camera.watch_point(0).await.unwrap(), (true, 90));
}

/// One of each seven datagrams is lost on its way from the camera, and everything arrives, and in order.
#[tokio::test]
async fn over_udp_and_a_bad_network() {
    let mock = Mock::start("127.0.0.1:0", Model { fps: 60, ..Model::default() }).await.unwrap();
    for lose in [None, Some(7)] {
        let port = mock.over_udp("127.0.0.1:0", lose).await.unwrap();
        let camera = Camera::connect_udp(&login(&mock, "secret"), port).await.unwrap();
        assert_eq!(camera.device().model, "RLC-MOCK");
        assert_eq!(camera.snapshot(0, Quality::Main).await.unwrap().len(), 5000);
        let mut live = camera.live(0, Quality::Main).await.unwrap();
        let mut pictures = 0;
        while pictures < 45 {
            let piece = tokio::time::timeout(Duration::from_secs(5), live.next()).await.unwrap().unwrap();
            if let Media::Video { key, data, .. } = piece {
                assert_eq!(data.len(), if key { 60_000 } else { 4_000 });
                pictures += 1;
            }
        }
        drop(live);
        assert!(matches!(Camera::connect_udp(&login(&mock, "other"), port).await, Err(Error::Login)));
    }
}

const UID: &str = "95270000MOCKMOCK";

#[tokio::test]
async fn a_camera_from_afar_directly_and_through_the_relay() {
    let mock = Mock::start("127.0.0.1:0", Model::default()).await.unwrap();
    let who = Login { host: UID.into(), port: 9000, user: "admin".into(), password: "secret".into() };
    for way in [Way::Direct, Way::Relay, Way::RelayApart] {
        let server = mock.from_afar(UID, way).await.unwrap();
        let camera = Camera::connect_by(&who, server).await.unwrap();
        assert!(!camera.sleeps(), "it has no battery");
        assert_eq!(camera.snapshot(0, Quality::Sub).await.unwrap().len(), 5000, "{way:?}");
        let mut live = camera.live(0, Quality::Main).await.unwrap();
        let mut pictures = 0;
        while pictures < 30 {
            let piece = tokio::time::timeout(Duration::from_secs(5), live.next()).await.unwrap().unwrap();
            pictures += u32::from(matches!(piece, Media::Video { .. }));
        }
        let wrong = Login { password: "other".into(), ..who.clone() };
        assert!(matches!(Camera::connect_by(&wrong, server).await, Err(Error::Login)));
    }
}

#[tokio::test]
async fn a_camera_from_afar_that_is_not_there() {
    let mock = Mock::start("127.0.0.1:0", Model::default()).await.unwrap();
    let server = mock.from_afar(UID, Way::Off).await.unwrap();
    let who = |uid: &str| Login { host: uid.into(), port: 9000, user: "admin".into(), password: "secret".into() };
    let why = |r: Result<Camera, Error>| r.err().unwrap().to_string();
    assert!(why(Camera::connect_by(&who(UID), server).await).contains("not connected"));
    assert!(why(Camera::connect_by(&who("95270000NOBODY00"), server).await).contains("nobody knows"));
}

#[tokio::test]
async fn patrols_and_recording_now() {
    let (mock, camera) = camera(Model::default()).await;
    let patrol = |id, name: &str, going| Patrol { id, name: name.into(), going };
    assert_eq!(camera.patrols(0).await.unwrap(), [patrol(0, "1", false), patrol(2, "Night", true)]);
    camera.patrol(0, 2, true).await.unwrap();
    camera.patrol(0, 2, false).await.unwrap();
    camera.record_now(0, 60).await.unwrap();
    camera.record_now(0, 0).await.unwrap();
    let asked = mock.asked();
    for ((number, body), (cmd, words)) in asked.iter().zip([
        (cmd::PTZ, ["<command>startPatrol<", "<patrolId>2<"]),
        (cmd::PTZ, ["<command>stopPatrol<", "<patrolId>2<"]),
        (cmd::RECORD_NOW, ["<stat>1<", "<duration>60<"]),
        (cmd::RECORD_NOW, ["<stat>0<", "<channelId>0<"]),
    ]) {
        assert_eq!(*number, cmd);
        assert!(words.iter().all(|w| body.contains(w)), "{body}");
    }
    assert_eq!(asked.len(), 4);
}

#[tokio::test]
async fn the_second_lens_has_its_own_video() {
    let (_mock, camera) = camera(Model { channels: 2, ..Model::default() }).await;
    assert!(camera.second_lens(0).await.unwrap());
    assert!(!camera.second_lens(1).await.unwrap());
    let mut both = [camera.live(0, Quality::Sub).await.unwrap(), camera.live(0, Quality::SecondSub).await.unwrap()];
    for live in &mut both {
        assert!(tokio::time::timeout(Duration::from_secs(5), live.next()).await.unwrap().is_some());
    }
}

#[tokio::test]
async fn who_can_enter() {
    let (mock, camera) = camera(Model::default()).await;
    let user = |name: &str, admin| User { name: name.into(), admin };
    assert_eq!(camera.users().await.unwrap(), [user("admin", true), user("guest", false)]);
    camera.change_user(&UserChange::Add(user("Ana & Co", false), "p<1".into())).await.unwrap();
    camera.change_user(&UserChange::Password("guest".into(), "other".into())).await.unwrap();
    camera.change_user(&UserChange::Remove("guest".into())).await.unwrap();
    let asked: Vec<String> = mock.asked().into_iter().map(|(n, b)| (assert_eq!(n, cmd::SET_USERS), b).1).collect();
    assert!(asked[0].contains("Ana &amp; Co") && asked[0].contains("p&lt;1") && asked[0].contains(">add<"));
    assert!(asked[1].contains(">modify<") && asked[1].contains("<userLevel>0<"));
    assert!(asked[2].contains(">delete<"));
    // Neither oneself, nor who is not there, nor who already is.
    for no in [
        UserChange::Remove("admin".into()),
        UserChange::Password("admin".into(), "x".into()),
        UserChange::Remove("nobody".into()),
        UserChange::Add(user("guest", true), "x".into()),
        UserChange::Add(user("new", true), String::new()),
    ] {
        assert!(camera.change_user(&no).await.is_err(), "{no:?}");
    }
    assert_eq!(mock.asked().len(), 3);
    assert!(!format!("{:?}", UserChange::Password("a".into(), "hidden".into())).contains("hidden"));
}

#[tokio::test]
async fn it_looks_where_and_when_it_is_told() {
    let (mock, camera) = camera(Model { channels: 3, ..Model::default() }).await;
    let get = async |kind: &str| {
        let all = camera.detectors(1).await.unwrap();
        assert_eq!(all.iter().map(|d| d.kind.as_str()).collect::<Vec<_>>(), ["motion", "people", "vehicle", "dog_cat"]);
        all.into_iter().find(|d| d.kind == kind).unwrap()
    };
    let mut motion = get("motion").await;
    // The camera says 10 of 50, which is a lot: it counts backwards.
    assert_eq!((motion.sensitivity, motion.most, motion.seconds), (41, 50, None));
    let changes = mock.asked().len();
    camera.set_detector(1, &motion).await.unwrap();
    assert_eq!(mock.asked().len(), changes, "nothing is written if it is already so");
    motion.sensitivity = 50;
    let zone = motion.zone.as_mut().unwrap();
    assert_eq!((zone.columns, zone.rows, zone.cells.matches('1').count()), (141, 78, 141 * 78));
    zone.cells.replace_range(..141, &"0".repeat(141));
    camera.set_detector(1, &motion).await.unwrap();
    assert_eq!(get("motion").await, motion);
    let (number, body) = mock.asked().pop().unwrap();
    assert_eq!(number, 47);
    assert!(body.contains("<sensitivityDefault>1</sensitivityDefault>") && body.contains("<valueTable>AAAA"));
    // Its document, seen as it is, says the squares one by one, and writes them as the camera does.
    let field = async || {
        let all = camera.document(1, "motion").await.unwrap();
        all.into_iter().find(|f| f.path.ends_with("valueTable")).unwrap()
    };
    let mut cells = field().await;
    assert_eq!(cells.value, motion.zone.as_ref().unwrap().cells);
    cells.value.replace_range(..1, "1");
    camera.set_document(1, "motion", std::slice::from_ref(&cells)).await.unwrap();
    assert!(mock.asked().pop().unwrap().1.contains("<valueTable>gAAA"));
    assert_eq!(field().await, cells);

    let mut people = get("people").await;
    assert_eq!((people.sensitivity, people.most, people.seconds), (60, 100, Some(0)));
    people.sensitivity = 80;
    people.seconds = Some(3);
    people.sizes = Some(Sizes { min: (50, 100), max: (900, 1000) });
    camera.set_detector(1, &people).await.unwrap();
    assert_eq!(get("people").await, people);
    // The others, and the other cameras, are as they were.
    assert_eq!(get("vehicle").await.sensitivity, 60);
    assert_eq!(camera.detectors(0).await.unwrap()[1].sensitivity, 60);
    people.sensitivity = 101;
    assert!(matches!(camera.set_detector(1, &people).await, Err(Error::Unsupported)));

    let plans = camera.plans(1).await.unwrap();
    let find =
        |all: &[Plan], task: &str, kind: &str| all.iter().find(|p| p.task == task && p.kind == kind).unwrap().clone();
    assert_eq!(plans.len(), 6 * 4 + 2);
    assert!(find(&plans, "email", "people").hours.bytes().all(|b| b == b'1'));
    let mut always = find(&plans, "recording", "always");
    always.hours.replace_range(..24, &"1".repeat(24));
    camera.set_plan(1, &always).await.unwrap();
    let after = camera.plans(1).await.unwrap();
    assert_eq!(find(&after, "recording", "always"), always);
    assert_eq!(after.iter().filter(|p| !plans.contains(p)).count(), 1);
}

#[tokio::test]
async fn a_recorder_says_what_it_has() {
    let (mock, camera) = camera(Model { channels: 4, vacant: 1, ..Model::default() }).await;
    let online = async || camera.channels().await.iter().map(|c| (c.taken, c.online)).collect::<Vec<_>>();
    assert_eq!(online().await, [(true, true), (true, true), (true, true), (false, false)]);
    let _events = camera.events().await.unwrap();
    let mut news = camera.channels_news();
    mock.plug(1, false);
    news.changed().await.unwrap();
    assert_eq!(online().await, [(true, true), (true, false), (true, true), (false, false)]);

    let disks = camera.disks().await.unwrap();
    assert_eq!((disks.len(), disks[0].number, disks[0].ready), (1, 0, true));
    assert!(matches!(camera.format(5).await, Err(Error::Unsupported)));
    camera.format(0).await.unwrap();
    assert!(matches!(mock.asked().pop(), Some((103, b)) if b.contains("<initId>0</initId>")));
    camera.try_email().await.unwrap();
    assert!(matches!(mock.asked().pop(), Some((141, b)) if b.contains("<smtpServer>smtp.example.com</smtpServer>")));
    camera.rename("Barn").await.unwrap();
    assert!(matches!(mock.asked().pop(), Some((105, b)) if b.contains("<deviceName>Barn</deviceName>")));
    let again = Camera::connect(&login(&mock, "secret")).await.unwrap();
    assert_eq!(again.device().name, "Barn");
}

#[tokio::test]
async fn it_covers_what_it_is_told() {
    let (mock, camera) = camera(Model { channels: 2, ..Model::default() }).await;
    let mut hidden = camera.hidden(1).await.unwrap();
    assert_eq!(hidden, Hidden { on: false, most: 4, areas: Vec::new() });
    camera.set_hidden(1, &hidden).await.unwrap();
    assert!(mock.asked().is_empty(), "nothing is written if it is already so");
    hidden.on = true;
    hidden.areas = vec![Area { x: 0, y: 0, width: 250, height: 500 }, Area { x: 900, y: 700, width: 100, height: 300 }];
    camera.set_hidden(1, &hidden).await.unwrap();
    assert_eq!(camera.hidden(1).await.unwrap(), hidden);
    assert_eq!(camera.hidden(0).await.unwrap().areas, []);
    // As the official app writes it: the size of the whole picture is in every number.
    let (number, body) = mock.asked().pop().unwrap();
    assert_eq!(number, 53);
    let list = Element::parse(&body).unwrap();
    let all = list.all("ShelterList")[0].children.clone();
    assert_eq!(all.iter().map(|a| a.get("enable").unwrap()).collect::<Vec<_>>(), ["1", "1", "0", "0"]);
    assert_eq!(all[1].number("topLeftX"), Some(900 << 16 | 1000));
    assert_eq!(all[1].number("height"), Some(300 << 16 | 1000));
    assert!(all[2].find("width").is_none());
    // What is out of the picture, or too many.
    for areas in [vec![Area { x: 900, y: 0, width: 101, height: 10 }], vec![Area::default()], vec![hidden.areas[0]; 5]]
    {
        assert!(matches!(camera.set_hidden(1, &Hidden { areas, ..hidden.clone() }).await, Err(Error::Unsupported)));
    }
    hidden.areas.clear();
    camera.set_hidden(1, &hidden).await.unwrap();
    assert_eq!(camera.hidden(1).await.unwrap(), hidden);
}
