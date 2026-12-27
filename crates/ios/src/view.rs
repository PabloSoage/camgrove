//! What there is to see of a camera, of now or of a recording, given piece by piece to who shows it.

use std::ffi::{c_char, c_void};
use std::fs::File;
use std::io::BufWriter;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use camgrove_core::{CameraId, Home, Measured, Media, Meter, Moment, Mp4, Problem, Quality, VideoCodec, decode_adpcm};
use serde::Serialize;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::{give, home, json, lock, text};

/// If nothing arrives in this time, it is opened again.
const SILENCE: Duration = Duration::from_secs(8);

/// Takes a piece: who, what (1 H.264, 2 H.265, 3 AAC with its header, 4 samples at 8 kHz), the bytes and how
/// many, the time in microseconds, and whether decoding can start there. The bytes are only good meanwhile.
pub type Take = extern "C" fn(who: *mut c_void, what: i32, data: *const u8, len: usize, micros: u32, key: bool);

/// Who takes the pieces. It is only given back.
struct Who(*mut c_void);

// SAFETY: it is never looked into, and `camgrove_open` asks that it can be used from any thread.
unsafe impl Send for Who {}
// SAFETY: the same.
unsafe impl Sync for Who {}

#[derive(Clone, Default, Serialize)]
struct State {
    playing: bool,
    problem: Option<Problem>,
    measured: Measured,
    /// Milliseconds since the start, in a recording.
    at: u64,
    /// The recording is over.
    over: bool,
    saving: bool,
}

struct Shared {
    who: Who,
    take: Take,
    state: Mutex<State>,
    paused: AtomicBool,
    /// Per cent of the speed of a recording.
    speed: AtomicU32,
    file: Mutex<Option<Mp4<BufWriter<File>>>>,
    /// Closed: nobody takes anything more. It is held while a piece is taken.
    closed: Mutex<bool>,
}

/// A view that is open.
pub struct View {
    shared: Arc<Shared>,
    task: JoinHandle<()>,
}

impl Shared {
    fn give(&self, what: i32, data: &[u8], micros: u32, key: bool) {
        let closed = lock(&self.closed);
        if !*closed {
            (self.take)(self.who.0, what, data.as_ptr(), data.len(), micros, key);
        }
    }

    fn save(&self, file: Option<File>) -> bool {
        let new = file.map(|f| Mp4::new(BufWriter::new(f)));
        lock(&self.state).saving = new.is_some();
        let old = std::mem::replace(&mut *lock(&self.file), new);
        old.is_none_or(|f| f.finish().is_ok())
    }
}

async fn play(shared: &Shared, home: &Home, camera: &CameraId, when: Option<(Moment, Moment)>, quality: Quality) {
    let mut wait = Duration::from_millis(500);
    loop {
        let opened = match when {
            None => home.live(camera, quality).await,
            Some(when) => home.play(camera, when, quality).await,
        };
        let problem = match opened {
            Ok(live) => {
                wait = Duration::from_millis(500);
                show(shared, live, when.is_some()).await;
                None
            }
            Err(e) => Some(e),
        };
        {
            let mut state = lock(&shared.state);
            (state.playing, state.problem) = (false, problem);
            if when.is_some() && problem.is_none() {
                state.over = true;
                return;
            }
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(Duration::from_secs(8));
    }
}

async fn show(shared: &Shared, mut live: tokio::sync::mpsc::Receiver<Media>, recorded: bool) {
    let mut meter = Meter::default();
    let mut size = (0, 0);
    // The time of the last picture, in the recording and here.
    let mut last: Option<(u32, Instant)> = None;
    let mut at = 0;
    while let Ok(Some(piece)) = tokio::time::timeout(SILENCE, live.recv()).await {
        meter.see(&piece);
        if let (true, Media::Video { micros, .. }) = (recorded, &piece) {
            let mut held = false;
            while shared.paused.load(Ordering::Relaxed) {
                held = true;
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let now = Instant::now();
            let mut due = now;
            if let Some((then, when)) = last {
                // A jump of the clock is a hole between two files.
                let step = Some(micros.wrapping_sub(then)).filter(|s| *s < 2_000_000).unwrap_or(0);
                at += u64::from(step);
                let step = u64::from(step) * 100 / u64::from(shared.speed.load(Ordering::Relaxed));
                due = when + Duration::from_micros(step);
                // After a pause, or if the network was late, it does not hurry to catch up.
                if held || due + Duration::from_millis(300) < now {
                    due = now;
                }
            }
            last = Some((*micros, due));
            tokio::time::sleep_until(due).await;
        }
        if let Some(file) = &mut *lock(&shared.file) {
            // The size is only said at the start.
            let _ = file.push(&Media::Info { width: size.0, height: size.1, fps: 0 });
            if file.push(&piece).is_err() {
                lock(&shared.state).saving = false;
            }
        }
        match &piece {
            Media::Info { width, height, .. } => size = (*width, *height),
            Media::Video { codec, key, micros, data } => {
                {
                    let mut state = lock(&shared.state);
                    (state.playing, state.problem, state.measured) = (true, None, meter.measured());
                    state.at = at / 1000;
                }
                shared.give(if *codec == VideoCodec::H264 { 1 } else { 2 }, data, *micros, *key);
            }
            Media::Aac(data) => shared.give(3, data, 0, true),
            Media::Adpcm(data) => {
                let samples: Vec<u8> = decode_adpcm(data).iter().flat_map(|s| s.to_le_bytes()).collect();
                shared.give(4, &samples, 0, true);
            }
        }
    }
}

/// Opens a view of a camera. `times` is null for now, or `from/to` for a recording. `quality` is 0 for the
/// best one and 1 for the small one, and 2 and 3 for those of the other lens. Null if it cannot be.
///
/// # Safety
/// The texts end in zero, and `take` can be called with `who` from any thread until the view is closed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn camgrove_open(
    camera: *const c_char,
    times: *const c_char,
    quality: i32,
    who: *mut c_void,
    take: Take,
) -> *mut View {
    // SAFETY: what is asked above.
    let (camera, times) = unsafe { (text(camera), text(times)) };
    let when = match times.as_deref().map(|t| t.split_once('/').map(|(a, b)| (a.parse(), b.parse()))) {
        None => None,
        Some(Some((Ok(a), Ok(b)))) => Some((a, b)),
        Some(_) => return std::ptr::null_mut(),
    };
    let quality = match quality {
        0 => Quality::Main,
        1 => Quality::Sub,
        2 => Quality::Second,
        _ => Quality::SecondSub,
    };
    let (Some(camera), Some((runtime, home))) = (camera.and_then(|c| c.parse::<CameraId>().ok()), home()) else {
        return std::ptr::null_mut();
    };
    let shared = Arc::new(Shared {
        who: Who(who),
        take,
        state: Mutex::default(),
        paused: false.into(),
        speed: 100.into(),
        file: Mutex::default(),
        closed: Mutex::default(),
    });
    let to = shared.clone();
    let task = runtime.spawn(async move { play(&to, &home, &camera, when, quality).await });
    Box::into_raw(Box::new(View { shared, task }))
}

/// What a view is doing, as JSON.
///
/// # Safety
/// `view` was given by `camgrove_open`, and is not closed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn camgrove_state(view: *const View) -> *mut c_char {
    // SAFETY: what is asked above.
    let state = unsafe { view.as_ref() }.map(|v| lock(&v.shared.state).clone());
    give(state.and_then(|s| json(&s)))
}

/// Stops a recording for a moment, or goes on, and at which per cent of its speed.
///
/// # Safety
/// `view` was given by `camgrove_open`, and is not closed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn camgrove_pace(view: *const View, paused: bool, speed: u32) {
    // SAFETY: what is asked above.
    if let Some(v) = unsafe { view.as_ref() } {
        v.shared.paused.store(paused, Ordering::Relaxed);
        v.shared.speed.store(speed.clamp(25, 1600), Ordering::Relaxed);
    }
}

/// Saves what is seen in a file, or stops if it is null. False if something could not be written.
///
/// # Safety
/// `view` was given by `camgrove_open` and is not closed; `path` is null or a text that ends in zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn camgrove_save(view: *const View, path: *const c_char) -> bool {
    // SAFETY: what is asked above.
    let (view, path) = unsafe { (view.as_ref(), text(path)) };
    let Some(view) = view else { return false };
    match path.map(File::create) {
        Some(Err(_)) => false,
        Some(Ok(f)) => view.shared.save(Some(f)),
        None => view.shared.save(None),
    }
}

/// Closes a view. When this returns nothing more is given to who took the pieces.
///
/// # Safety
/// `view` is null or was given by `camgrove_open`, and is not used again. Not from inside of `take`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn camgrove_close(view: *mut View) {
    if view.is_null() {
        return;
    }
    // SAFETY: what is asked above.
    let view = unsafe { Box::from_raw(view) };
    *lock(&view.shared.closed) = true;
    view.task.abort();
    view.shared.save(None);
}
