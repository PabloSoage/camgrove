//! It is used as Swift does: with texts that end in zero.

use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::Mutex;
use std::time::Duration;

use camgrove_core::baichuan::mock::{Mock, Model};
use camgrove_ios::*;
use serde_json::{Value, json};

fn read(s: *mut c_char) -> Option<String> {
    if s.is_null() {
        return None;
    }
    // SAFETY: it is one of theirs, and is freed once.
    unsafe {
        let text = CStr::from_ptr(s).to_str().unwrap().to_owned();
        camgrove_free(s);
        Some(text)
    }
}

fn ask(request: &Value) -> Value {
    let request = CString::new(request.to_string()).unwrap();
    // SAFETY: the text ends in zero.
    serde_json::from_str(&read(unsafe { camgrove_ask(request.as_ptr()) }).unwrap()).unwrap()
}

extern "C" fn take(who: *mut c_void, what: i32, _: *const u8, len: usize, _: u32, key: bool) {
    // SAFETY: it is the one given below, which lasts until the view is closed.
    let pieces = unsafe { &*who.cast::<Mutex<Vec<(i32, usize, bool)>>>() };
    pieces.lock().unwrap().push((what, len, key));
}

#[test]
fn a_home_from_swift() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut model = Model::default();
    for p in std::sync::Arc::make_mut(&mut model.video).iter_mut().filter(|p| p.key) {
        // Without saying how the video is there is nothing to save.
        let mut whole = vec![0, 0, 0, 1, 0x67, 66, 0, 30, 1, 0, 0, 0, 1, 0x68, 1, 2];
        whole.extend_from_slice(&p.data);
        p.data = whole.into();
    }
    let mock = runtime.block_on(Mock::start("127.0.0.1:0", model)).unwrap();
    let folder = std::env::temp_dir().join(format!("camgrove-ios-{}", std::process::id()));
    let path = CString::new(folder.to_str().unwrap()).unwrap();
    // SAFETY: a text and 32 bytes.
    assert_eq!(read(unsafe { camgrove_start(path.as_ptr(), [7; 32].as_ptr()) }), None);
    assert_eq!(read(camgrove_hub()), None);
    let login = json!({"host": "127.0.0.1", "port": mock.port, "user": "admin", "password": "secret"});
    assert_eq!(ask(&json!({"add_device": login})), json!("ok"));
    let home = ask(&json!("home"));
    let camera = home["home"]["cameras"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(ask(&json!("nothing"))["problem"], "unknown");

    let pieces: Box<Mutex<Vec<(i32, usize, bool)>>> = Box::default();
    let who = std::ptr::from_ref(&*pieces).cast_mut().cast();
    let name = CString::new(camera).unwrap();
    // SAFETY: `pieces` lasts longer than the view.
    let view = unsafe { camgrove_open(name.as_ptr(), std::ptr::null(), 1, who, take) };
    assert!(!view.is_null());
    let file = CString::new(folder.join("saved.mp4").to_str().unwrap()).unwrap();
    // SAFETY: the view is open.
    assert!(unsafe { camgrove_save(view, file.as_ptr()) });
    std::thread::sleep(Duration::from_secs(2));
    // SAFETY: the same.
    let state: Value = serde_json::from_str(&read(unsafe { camgrove_state(view) }).unwrap()).unwrap();
    assert_eq!((&state["playing"], &state["saving"]), (&json!(true), &json!(true)), "{state}");
    // SAFETY: it is not used again.
    unsafe { camgrove_close(view) };
    let got = pieces.lock().unwrap().len();
    let first = pieces.lock().unwrap().iter().find(|p| p.0 < 3).copied().unwrap();
    assert!(got > 10 && first.2, "{got} pieces, and the first is whole");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(pieces.lock().unwrap().len(), got, "nothing comes after it is closed");
    assert!(std::fs::metadata(folder.join("saved.mp4")).unwrap().len() > 1000);

    // SAFETY: a text, and samples that are there.
    unsafe {
        let talk = camgrove_talk(name.as_ptr());
        assert_eq!(camgrove_talk_rate(talk), 16000);
        assert!(camgrove_say(talk, [5i16; 2048].as_ptr(), 2048));
        std::thread::sleep(Duration::from_millis(500));
        camgrove_hang_up(talk);
        let bad = CString::new("https://example.com").unwrap();
        assert_eq!(read(camgrove_use_hub(bad.as_ptr())).as_deref(), Some("link"));
    }
    assert_eq!(mock.heard().len(), 2048);
    std::fs::remove_dir_all(folder).unwrap();
}
