//! Everything against a camera that is not one.

use std::time::Duration;

use garita_baichuan::mock::{Mock, Model};
use garita_baichuan::settings::Switch;
use garita_baichuan::{Camera, Error, Event, Login, Media, Quality, VideoCodec, cmd};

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
