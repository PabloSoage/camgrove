//! A view: takes what a camera sends, decodes it and leaves the last picture for the window.

use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use camgrove_core::{CameraId, Home, Measured, Media, Meter, Moment, Mp4, Problem, Quality};
use eframe::egui;
use tokio::runtime::Runtime;
use tokio::sync::Notify;
use tokio::time::{Instant, sleep, sleep_until, timeout};

use crate::decode::Video;
use crate::paint::Canvas;
use crate::sound::Sound;

/// If nothing arrives in this time, it is opened again.
const SILENCE: Duration = Duration::from_secs(8);

/// What to see.
#[derive(Clone, PartialEq)]
pub struct Source {
    pub camera: CameraId,
    pub quality: Quality,
    /// A recording. If not, what there is now.
    pub when: Option<(Moment, Moment)>,
}

#[derive(Clone, Default)]
pub struct State {
    pub playing: bool,
    pub problem: Option<Problem>,
    pub undecodable: bool,
    pub measured: Measured,
    /// Since the start of a recording.
    pub at: Duration,
    pub over: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    sound: AtomicBool,
    paused: AtomicBool,
    speed: AtomicU32,
    file: Mutex<Option<Mp4<BufWriter<File>>>>,
    end: AtomicBool,
    ended: Notify,
}

/// A view that is open. It closes when it is dropped.
pub struct View {
    pub source: Source,
    pub canvas: Arc<Mutex<Canvas>>,
    shared: Arc<Shared>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl View {
    pub fn open(runtime: &Arc<Runtime>, home: Home, source: Source, window: egui::Context) -> Self {
        let shared = Arc::new(Shared { speed: 100.into(), ..Shared::default() });
        let canvas = Arc::<Mutex<Canvas>>::default();
        let (to, picture, what, rt) = (shared.clone(), canvas.clone(), source.clone(), runtime.clone());
        // A thread apart: decoding is long, and the sound cannot change of thread.
        let thread = std::thread::Builder::new().name("camgrove-view".into());
        let started = thread.spawn(move || rt.block_on(run(&to, &picture, &home, &what, &window)));
        if started.is_err() {
            lock(&shared.state).undecodable = true;
        }
        Self { source, canvas, shared }
    }

    pub fn state(&self) -> State {
        lock(&self.shared.state).clone()
    }

    pub fn sound(&self) -> bool {
        self.shared.sound.load(Ordering::Relaxed)
    }

    pub fn set_sound(&self, on: bool) {
        self.shared.sound.store(on, Ordering::Relaxed);
    }

    pub fn paused(&self) -> bool {
        self.shared.paused.load(Ordering::Relaxed)
    }

    pub fn pause(&self, on: bool) {
        self.shared.paused.store(on, Ordering::Relaxed);
    }

    pub fn speed(&self) -> u32 {
        self.shared.speed.load(Ordering::Relaxed)
    }

    pub fn set_speed(&self, percent: u32) {
        self.shared.speed.store(percent.max(25), Ordering::Relaxed);
    }

    pub fn saving(&self) -> bool {
        lock(&self.shared.file).is_some()
    }

    /// Saves what is seen, or stops.
    pub fn save(&self, to: Option<PathBuf>) -> std::io::Result<()> {
        let new = to.map(File::create).transpose()?.map(|f| Mp4::new(BufWriter::new(f)));
        let old = std::mem::replace(&mut *lock(&self.shared.file), new);
        old.map_or(Ok(()), |f| f.finish().map(drop))
    }
}

impl Drop for View {
    fn drop(&mut self) {
        self.shared.end.store(true, Ordering::Release);
        self.shared.ended.notify_one();
        let _ = self.save(None);
    }
}

async fn run(shared: &Shared, canvas: &Mutex<Canvas>, home: &Home, source: &Source, window: &egui::Context) {
    let ended = async {
        while !shared.end.load(Ordering::Acquire) {
            shared.ended.notified().await;
        }
    };
    let seeing = async {
        let mut wait = Duration::from_millis(500);
        loop {
            let opened = match source.when {
                None => home.live(&source.camera, source.quality).await,
                Some(when) => home.play(&source.camera, when, source.quality).await,
            };
            let problem = match opened {
                Ok(pieces) => {
                    wait = Duration::from_millis(500);
                    show(shared, canvas, pieces, source.when.is_some(), window).await;
                    None
                }
                Err(e) => Some(e),
            };
            let over = problem.is_none() && source.when.is_some();
            {
                let mut state = lock(&shared.state);
                (state.playing, state.problem, state.over) = (false, problem, over);
            }
            window.request_repaint();
            if over {
                return;
            }
            sleep(wait).await;
            wait = (wait * 2).min(Duration::from_secs(8));
        }
    };
    tokio::select! {
        () = ended => {}
        () = seeing => {}
    }
}

async fn show(
    shared: &Shared,
    canvas: &Mutex<Canvas>,
    mut pieces: tokio::sync::mpsc::Receiver<Media>,
    recorded: bool,
    window: &egui::Context,
) {
    let mut meter = Meter::default();
    let mut size = (1920, 1080);
    let mut video: Option<Video> = None;
    let mut sound: Option<Sound> = None;
    let mut last: Option<(u32, Instant)> = None;
    while let Ok(Some(piece)) = timeout(SILENCE, pieces.recv()).await {
        meter.see(&piece);
        if let Some(file) = &mut *lock(&shared.file) {
            let _ = file.push(&Media::Info { width: size.0, height: size.1, fps: 0 });
            let _ = file.push(&piece);
        }
        match &piece {
            Media::Info { width, height, .. } => size = (*width, *height),
            Media::Video { codec, key, micros, data } => {
                if recorded {
                    last = Some(pace(shared, last, *micros).await);
                }
                if *key && video.as_ref().is_none_or(|v| v.codec != *codec) {
                    video = Video::new(*codec);
                }
                let decoded = video.as_mut().map(|v| v.decode(data));
                {
                    let mut state = lock(&shared.state);
                    state.playing = true;
                    (state.problem, state.measured) = (None, meter.measured());
                    state.undecodable = *key && !matches!(decoded, Some(Ok(_)));
                }
                if let Some(Ok(Some(picture))) = decoded {
                    lock(canvas).next = Some(picture);
                }
                window.request_repaint();
            }
            Media::Aac(_) | Media::Adpcm(_) if shared.sound.load(Ordering::Relaxed) => {
                if sound.is_none() {
                    sound = Sound::new();
                }
                if let Some(s) = &mut sound {
                    s.play(&piece);
                }
            }
            Media::Aac(_) | Media::Adpcm(_) => sound = None,
        }
    }
}

/// Waits until a picture of a recording has to be seen.
async fn pace(shared: &Shared, last: Option<(u32, Instant)>, micros: u32) -> (u32, Instant) {
    let mut held = false;
    while shared.paused.load(Ordering::Relaxed) {
        held = true;
        sleep(Duration::from_millis(50)).await;
    }
    let now = Instant::now();
    let Some((then, when)) = last else { return (micros, now) };
    // A jump is a hole between two files.
    let step = Some(micros.wrapping_sub(then)).filter(|s| *s < 2_000_000).unwrap_or(0);
    lock(&shared.state).at += Duration::from_micros(step.into());
    let speed = shared.speed.load(Ordering::Relaxed).max(1);
    let due = when + Duration::from_micros(u64::from(step) * 100 / u64::from(speed));
    // After a pause, or if the network was late, it does not hurry to catch up.
    let due = if held || due + Duration::from_millis(300) < now { now } else { due };
    sleep_until(due).await;
    (micros, due)
}
