//! The iOS app below its screens, for Swift (ios/Sources/camgrove.h). Everything is asked in JSON, as
//! [`camgrove_core::Request`] says, but the video and the sound, which are given as they come: the phone
//! decodes them. There is nothing of iOS here, so it is tried in any computer.

mod view;

use std::ffi::{CStr, CString, c_char};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use camgrove_core::{Home, News, Pairing, Problem, Request, Response, Store, Talking};
use tokio::runtime::Runtime;
use tokio::sync::broadcast;

pub use view::*;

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

/// # Safety
/// It is null or a text that ends in zero, good until this returns.
unsafe fn text(s: *const c_char) -> Option<String> {
    // SAFETY: what is asked above.
    (!s.is_null()).then(|| unsafe { CStr::from_ptr(s) }.to_str().ok().map(str::to_owned))?
}

fn give(s: Option<String>) -> *mut c_char {
    s.and_then(|s| CString::new(s).ok()).map_or(std::ptr::null_mut(), CString::into_raw)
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

/// Frees a text that was given by the others.
///
/// # Safety
/// It is null or was given by one of these, and is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn camgrove_free(s: *mut c_char) {
    if !s.is_null() {
        // SAFETY: what is asked above.
        drop(unsafe { CString::from_raw(s) });
    }
}

/// Starts, with the settings in a folder, encrypted with a key of 32 bytes. Gives an error, or null. Doing
/// it again changes nothing.
///
/// # Safety
/// `folder` is a text that ends in zero, and `key` has 32 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn camgrove_start(folder: *const c_char, key: *const u8) -> *mut c_char {
    // SAFETY: what is asked above.
    let (folder, key) = unsafe { (text(folder), key.cast::<[u8; 32]>().read_unaligned()) };
    let mut app = lock(&APP);
    if app.is_some() {
        return std::ptr::null_mut();
    }
    let started = (|| {
        let folder = PathBuf::from(folder.ok_or("no folder")?);
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let mut runtime = tokio::runtime::Builder::new_multi_thread();
        let runtime =
            runtime.worker_threads(2).thread_name("camgrove").enable_all().build().map_err(|e| e.to_string())?;
        open(Arc::new(runtime), Store::new(folder.join("home"), Some(key)))
    })();
    match started {
        Ok(a) => {
            *app = Some(a);
            std::ptr::null_mut()
        }
        Err(e) => give(Some(e)),
    }
}

/// The number of a device, or the link of a hub, in the text of a QR. Null if it is of something else.
///
/// # Safety
/// `said` is a text that ends in zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn camgrove_in_qr(said: *const c_char) -> *mut c_char {
    // SAFETY: what is asked above.
    give(unsafe { text(said) }.and_then(|s| camgrove_core::in_qr(&s)))
}

/// Asks for something and waits: never from the thread of the screen.
///
/// # Safety
/// `request` is a text that ends in zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn camgrove_ask(request: *const c_char) -> *mut c_char {
    // SAFETY: what is asked above.
    let request = unsafe { text(request) }.and_then(|r| serde_json::from_str::<Request>(&r).ok());
    let response = match (request, home()) {
        (Some(r), Some((runtime, home))) => runtime.block_on(home.ask(r)),
        _ => Response::Problem(Problem::Unknown),
    };
    give(json(&response))
}

/// Waits for something to happen, for up to half a minute. Null if nothing did.
#[unsafe(no_mangle)]
pub extern "C" fn camgrove_news() -> *mut c_char {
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
    give(next.and_then(|n| json(&n)))
}

/// Uses the hub of a link, or none if it is null. Gives an error, or null.
///
/// # Safety
/// `link` is null or a text that ends in zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn camgrove_use_hub(link: *const c_char) -> *mut c_char {
    // SAFETY: what is asked above.
    let link = unsafe { text(link) };
    let changed = (|| {
        let hub = link.map(|l| l.parse::<Pairing>()).transpose().map_err(|_| "link")?;
        let mut app = lock(&APP);
        let old = app.as_ref().ok_or("not started")?;
        let (runtime, store) = (old.runtime.clone(), old.store.clone());
        Home::set_hub(&store, hub.as_ref()).map_err(|e| e.to_string())?;
        *app = Some(open(runtime, store)?);
        Ok::<_, String>(())
    })();
    give(changed.err())
}

/// The address of the hub in use, or null.
#[unsafe(no_mangle)]
pub extern "C" fn camgrove_hub() -> *mut c_char {
    let store = lock(&APP).as_ref().map(|a| a.store.clone());
    let link = store.and_then(|s| s.load().ok()?.hub?.parse::<Pairing>().ok());
    give(link.map(|l| l.address))
}

/// The network is another: looks at once whether everything is still there.
#[unsafe(no_mangle)]
pub extern "C" fn camgrove_retry() {
    if let Some((_, home)) = home() {
        home.retry();
    }
}

/// Starts to talk through a camera, and waits until it listens. Null if it cannot be.
///
/// # Safety
/// `camera` is a text that ends in zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn camgrove_talk(camera: *const c_char) -> *mut Talking {
    // SAFETY: what is asked above.
    let camera = unsafe { text(camera) }.and_then(|c| c.parse().ok());
    let (Some(camera), Some((runtime, home))) = (camera, home()) else { return std::ptr::null_mut() };
    runtime.block_on(home.talk(&camera)).map_or(std::ptr::null_mut(), |t| Box::into_raw(Box::new(t)))
}

/// The samples per second that it takes.
///
/// # Safety
/// `talk` was given by `camgrove_talk`, and is not hung up.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn camgrove_talk_rate(talk: *const Talking) -> u32 {
    // SAFETY: what is asked above.
    unsafe { talk.as_ref() }.map_or(0, |t| t.rate)
}

/// Says something. False if nobody listens any more.
///
/// # Safety
/// `talk` was given by `camgrove_talk` and is not hung up, and there are `count` samples.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn camgrove_say(talk: *const Talking, samples: *const i16, count: usize) -> bool {
    // SAFETY: what is asked above.
    let (talk, said) = unsafe { (talk.as_ref(), std::slice::from_raw_parts(samples, count)) };
    talk.is_some_and(|t| match t.voice.try_send(said.to_vec()) {
        // What does not fit is lost: it is better than being late.
        Ok(()) | Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => true,
        Err(_) => false,
    })
}

/// Stops talking.
///
/// # Safety
/// `talk` is null or was given by `camgrove_talk`, and is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn camgrove_hang_up(talk: *mut Talking) {
    if !talk.is_null() {
        // SAFETY: what is asked above.
        drop(unsafe { Box::from_raw(talk) });
    }
}
