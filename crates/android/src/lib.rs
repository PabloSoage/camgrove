//! The Android app below its screens. Everything is asked in JSON, as [`camgrove_core::Request`] says, but
//! the video, which goes from the network to the decoder of the phone and from there to the screen
//! without passing through Kotlin.
#![cfg(target_os = "android")]

mod player;
mod sound;

use std::fs::File;
use std::os::fd::{FromRawFd, OwnedFd};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use camgrove_core::{CameraId, Home, Moment, Mp4, News, Pairing, Problem, Quality, Request, Response, Store, Talking};
use jni::JNIEnv;
use jni::objects::{JByteArray, JClass, JObject, JShortArray, JString};
use jni::sys::{jboolean, jbyteArray, jint, jlong, jstring};
use ndk::native_window::NativeWindow;
use player::{Player, Source};
use tokio::runtime::Runtime;
use tokio::sync::broadcast;

struct App {
    runtime: Arc<Runtime>,
    store: Store,
    home: Home,
    news: Arc<tokio::sync::Mutex<broadcast::Receiver<News>>>,
}

static APP: Mutex<Option<App>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn text(env: &mut JNIEnv, s: &JString) -> Option<String> {
    if s.is_null() { None } else { env.get_string(s).ok().map(Into::into) }
}

fn give(env: &mut JNIEnv, s: Option<String>) -> jstring {
    s.and_then(|s| env.new_string(s).ok()).map_or(std::ptr::null_mut(), |s| s.into_raw())
}

fn json(value: &impl serde::Serialize) -> Option<String> {
    serde_json::to_string(value).ok()
}

/// The runtime and the home, without keeping the lock.
fn home() -> Option<(Arc<Runtime>, Home)> {
    lock(&APP).as_ref().map(|a| (a.runtime.clone(), a.home.clone()))
}

fn open(runtime: Arc<Runtime>, store: Store) -> Result<App, String> {
    let _in = runtime.enter();
    let home = Home::open(store.clone()).map_err(|e| e.to_string())?;
    let news = Arc::new(tokio::sync::Mutex::new(home.news()));
    drop(_in);
    Ok(App { runtime, store, home, news })
}

/// Starts. Gives an error, or null. Doing it again changes nothing.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_pablosoage_camgrove_Native_start(
    mut env: JNIEnv,
    _: JClass,
    folder: JString,
    key: JByteArray,
) -> jstring {
    let mut app = lock(&APP);
    if app.is_some() {
        return std::ptr::null_mut();
    }
    let started = (|| {
        let folder = PathBuf::from(text(&mut env, &folder).ok_or("no folder")?);
        let key = env.convert_byte_array(&key).map_err(|e| e.to_string())?;
        let key: [u8; 32] = key.try_into().map_err(|_| "a key of another size")?;
        let mut runtime = tokio::runtime::Builder::new_multi_thread();
        let runtime =
            runtime.worker_threads(2).thread_name("camgrove").enable_all().build().map_err(|e| e.to_string())?;
        open(Arc::new(runtime), Store::new(folder.join("home"), Some(key)))
    })();
    let problem = match started {
        Ok(a) => {
            *app = Some(a);
            None
        }
        Err(e) => Some(e),
    };
    drop(app);
    give(&mut env, problem)
}

/// Asks for something and waits: never from the thread of the screen.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_pablosoage_camgrove_Native_ask(
    mut env: JNIEnv,
    _: JClass,
    request: JString,
) -> jstring {
    let request = text(&mut env, &request).and_then(|r| serde_json::from_str::<Request>(&r).ok());
    let response = match (request, home()) {
        (Some(r), Some((runtime, home))) => runtime.block_on(home.ask(r)),
        _ => Response::Problem(Problem::Unknown),
    };
    let response = json(&response);
    give(&mut env, response)
}

/// Waits for something to happen, for up to half a minute. Null if nothing did.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_pablosoage_camgrove_Native_news(mut env: JNIEnv, _: JClass) -> jstring {
    let app = lock(&APP).as_ref().map(|a| (a.runtime.clone(), a.news.clone()));
    let Some((runtime, news)) = app else { return std::ptr::null_mut() };
    let next = runtime.block_on(async {
        let next = async { news.lock().await.recv().await };
        match tokio::time::timeout(Duration::from_secs(30), next).await {
            Ok(Ok(n)) => Some(n),
            // Some were lost, or the home is another.
            Ok(Err(broadcast::error::RecvError::Lagged(_))) => Some(News::Changed),
            Ok(Err(broadcast::error::RecvError::Closed)) => {
                tokio::time::sleep(Duration::from_millis(200)).await;
                Some(News::Changed)
            }
            Err(_) => None,
        }
    });
    let next = next.and_then(|n| json(&n));
    give(&mut env, next)
}

/// Uses the hub of a link, or none. Gives an error, or null.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_pablosoage_camgrove_Native_useHub(
    mut env: JNIEnv,
    _: JClass,
    link: JString,
) -> jstring {
    let link = text(&mut env, &link);
    let changed = (|| {
        let hub = link.map(|l| l.parse::<Pairing>()).transpose().map_err(|_| "link")?;
        let mut app = lock(&APP);
        let old = app.as_ref().ok_or("not started")?;
        let (runtime, store) = (old.runtime.clone(), old.store.clone());
        Home::set_hub(&store, hub.as_ref()).map_err(|e| e.to_string())?;
        *app = Some(open(runtime, store)?);
        Ok::<_, String>(())
    })();
    give(&mut env, changed.err())
}

/// The address of the hub in use, or null.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_pablosoage_camgrove_Native_hub(mut env: JNIEnv, _: JClass) -> jstring {
    let store = lock(&APP).as_ref().map(|a| a.store.clone());
    let link = store.and_then(|s| s.load().ok()?.hub?.parse::<Pairing>().ok());
    give(&mut env, link.map(|l| l.address))
}

/// The squares of a QR, in rows: 1 is dark.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_pablosoage_camgrove_Native_qr(mut env: JNIEnv, _: JClass, s: JString) -> jbyteArray {
    let code = text(&mut env, &s).and_then(|t| qrcode::QrCode::with_error_correction_level(t, qrcode::EcLevel::L).ok());
    let squares: Option<Vec<u8>> =
        code.map(|c| c.into_colors().into_iter().map(|c| u8::from(c == qrcode::Color::Dark)).collect());
    squares.and_then(|s| env.byte_array_from_slice(&s).ok()).map_or(std::ptr::null_mut(), |a| a.into_raw())
}

/// The number of a device, or the link of a hub, in the QR of a picture: how light each point is, in rows of `row`.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_pablosoage_camgrove_Native_findQr(
    mut env: JNIEnv,
    _: JClass,
    light: JByteArray,
    width: jint,
    height: jint,
    row: jint,
) -> jstring {
    let light = env.convert_byte_array(&light).ok();
    let sizes = (usize::try_from(width).ok(), usize::try_from(height).ok(), usize::try_from(row).ok());
    let found = match (light, sizes) {
        (Some(light), (Some(w), Some(h), Some(row))) => camgrove_core::find_qr(&light, w, h, row),
        _ => None,
    };
    give(&mut env, found)
}

/// The network is another: looks at once whether everything is still there.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_pablosoage_camgrove_Native_retry(_: JNIEnv, _: JClass) {
    if let Some((_, home)) = home() {
        home.retry();
    }
}

fn quality(main: jboolean) -> Quality {
    if main != 0 { Quality::Main } else { Quality::Sub }
}

/// The same, of the other lens.
fn second(quality: Quality) -> Quality {
    if quality == Quality::Main { Quality::Second } else { Quality::SecondSub }
}

/// `from/to`, as the camera writes its times. Nothing is now.
fn when(env: &mut JNIEnv, s: &JString) -> Result<Option<(Moment, Moment)>, String> {
    let Some(s) = text(env, s) else { return Ok(None) };
    let (from, to) = s.split_once('/').ok_or("times")?;
    Ok(Some((from.parse()?, to.parse()?)))
}

/// A file that Kotlin gave away: from here on it is closed here.
fn file(fd: jint) -> Option<File> {
    // SAFETY: Kotlin gives it with `detachFd`, and does not use it any more.
    (fd >= 0).then(|| File::from(unsafe { OwnedFd::from_raw_fd(fd) }))
}

/// Opens a view, of now or of a recording. Without a surface there is only sound. Gives what the others
/// need, or 0.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_pablosoage_camgrove_Native_open(
    mut env: JNIEnv,
    _: JClass,
    camera: JString,
    times: JString,
    main: jboolean,
    other: jboolean,
    surface: JObject,
    sound: jboolean,
) -> jlong {
    let camera = text(&mut env, &camera).and_then(|c| c.parse().ok());
    let when = when(&mut env, &times);
    let (Some(camera), Some((runtime, home)), Ok(when)) = (camera, home(), when) else { return 0 };
    // Android ends the app if it is asked about none.
    let window = if surface.is_null() {
        None
    } else {
        // SAFETY: both come from this very call, and it is a surface.
        unsafe { NativeWindow::from_surface(env.get_native_interface(), surface.as_raw()) }
    };
    let quality = if other != 0 { second(quality(main)) } else { quality(main) };
    let source = Source { camera, quality, when };
    match Player::start(runtime, home, source, window, sound != 0) {
        Ok(p) => Box::into_raw(Box::new(p)) as jlong,
        Err(_) => 0,
    }
}

/// # Safety
/// `view` is 0 or comes from `open`, and it has not been given to `close`.
unsafe fn player<'a>(view: jlong) -> Option<&'a Player> {
    // SAFETY: what is asked above.
    unsafe { (view as *const Player).as_ref() }
}

/// What a live view is doing, as JSON.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_pablosoage_camgrove_Native_state(mut env: JNIEnv, _: JClass, view: jlong) -> jstring {
    // SAFETY: `Live` in Kotlin does not use a view after closing it.
    let state = unsafe { player(view) }.and_then(|p| json(&p.state()));
    give(&mut env, state)
}

/// With sound or without.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_pablosoage_camgrove_Native_sound(_: JNIEnv, _: JClass, view: jlong, on: jboolean) {
    // SAFETY: as above.
    if let Some(p) = unsafe { player(view) } {
        p.sound(on != 0);
    }
}

/// Stops a recording for a moment, or goes on.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_pablosoage_camgrove_Native_pause(_: JNIEnv, _: JClass, view: jlong, on: jboolean) {
    // SAFETY: as above.
    if let Some(p) = unsafe { player(view) } {
        p.pause(on != 0);
    }
}

/// How fast a recording goes, per cent.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_pablosoage_camgrove_Native_speed(_: JNIEnv, _: JClass, view: jlong, percent: jint) {
    // SAFETY: as above.
    if let Some(p) = unsafe { player(view) } {
        p.speed(percent.max(0) as u32);
    }
}

/// Saves what is seen in a file, or stops with -1. False if it could not be written.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_pablosoage_camgrove_Native_save(
    _: JNIEnv,
    _: JClass,
    view: jlong,
    fd: jint,
) -> jboolean {
    let file = file(fd);
    // SAFETY: as above.
    unsafe { player(view) }.is_some_and(|p| p.save(file)).into()
}

/// Saves a recording as MP4, as fast as the camera gives it, and waits until it ends. Gives an error, or null.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_pablosoage_camgrove_Native_clip(
    mut env: JNIEnv,
    _: JClass,
    camera: JString,
    times: JString,
    main: jboolean,
    fd: jint,
) -> jstring {
    let saved = (|| {
        let file = file(fd).ok_or("file")?;
        let camera: CameraId = text(&mut env, &camera).and_then(|c| c.parse().ok()).ok_or("camera")?;
        let when = when(&mut env, &times)?.ok_or("times")?;
        let (runtime, home) = home().ok_or("not started")?;
        runtime.block_on(async {
            let mut playing = home.play(&camera, when, quality(main)).await.map_err(|e| e.to_string())?;
            let mut clip = Mp4::new(std::io::BufWriter::new(file));
            while let Some(piece) = playing.recv().await {
                clip.push(&piece).map_err(|e| e.to_string())?;
            }
            clip.finish().map_err(|e| e.to_string())?;
            Ok::<_, String>(())
        })
    })();
    give(&mut env, saved.err())
}

/// Talks through a camera. Gives what the others need, or 0.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_pablosoage_camgrove_Native_talk(
    mut env: JNIEnv,
    _: JClass,
    camera: JString,
) -> jlong {
    let camera = text(&mut env, &camera).and_then(|c| c.parse::<CameraId>().ok());
    let (Some(camera), Some((runtime, home))) = (camera, home()) else { return 0 };
    runtime.block_on(home.talk(&camera)).map_or(0, |t| Box::into_raw(Box::new(t)) as jlong)
}

/// Samples per second that a conversation takes.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_pablosoage_camgrove_Native_talkRate(_: JNIEnv, _: JClass, talk: jlong) -> jint {
    // SAFETY: it comes from `talk` and `Talk` in Kotlin does not use it after `hangUp`.
    unsafe { (talk as *const Talking).as_ref() }.map_or(0, |t| t.rate as jint)
}

/// Says something. False if there is nobody any more.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_pablosoage_camgrove_Native_say(
    env: JNIEnv,
    _: JClass,
    talk: jlong,
    samples: JShortArray,
    count: jint,
) -> jboolean {
    // SAFETY: as above.
    let Some(talking) = (unsafe { (talk as *const Talking).as_ref() }) else { return 0 };
    let mut voice = vec![0; count.max(0) as usize];
    let read = env.get_short_array_region(&samples, 0, &mut voice).is_ok();
    (read && talking.voice.blocking_send(voice).is_ok()).into()
}

/// Ends a conversation.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_pablosoage_camgrove_Native_hangUp(_: JNIEnv, _: JClass, talk: jlong) {
    if talk != 0 {
        // SAFETY: it comes from `talk` and ends only once.
        drop(unsafe { Box::from_raw(talk as *mut Talking) });
    }
}

/// Closes a view. When it comes back the surface is not used any more.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_pablosoage_camgrove_Native_close(_: JNIEnv, _: JClass, view: jlong) {
    if view != 0 {
        // SAFETY: it comes from `open` and is closed only once.
        drop(unsafe { Box::from_raw(view as *mut Player) });
    }
}
