//! A live view: a thread that takes what arrives, decodes it with the hardware and shows it at once.

use std::collections::VecDeque;
use std::fs::File;
use std::io::BufWriter;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use camgrove_core::{CameraId, Home, Measured, Media, Meter, Moment, Mp4, Problem, Quality, VideoCodec};
use ndk::media::media_codec::{AsyncNotifyCallback, MediaCodec, MediaCodecDirection};
use ndk::media::media_format::MediaFormat;
use ndk::native_window::NativeWindow;
use serde::Serialize;
use tokio::runtime::Runtime;
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::time::Instant;

use crate::lock;
use crate::sound::Sound;

/// If nothing arrives in this time, it is opened again.
const SILENCE: Duration = Duration::from_secs(8);

#[derive(Clone, Default, Serialize)]
pub struct State {
    playing: bool,
    problem: Option<Problem>,
    /// The phone cannot decode it.
    undecodable: bool,
    measured: Measured,
    /// Milliseconds since the start, in a recording.
    at: u32,
    /// The recording is over.
    over: bool,
    /// It is being saved.
    saving: bool,
}

/// What to show.
pub struct Source {
    pub camera: CameraId,
    pub quality: Quality,
    /// A recording, from when to when. If not, what there is now.
    pub when: Option<(Moment, Moment)>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    sound: AtomicBool,
    paused: AtomicBool,
    /// Per cent of the speed of a recording.
    speed: AtomicU32,
    file: Mutex<Option<Mp4<BufWriter<File>>>>,
    end: AtomicBool,
    ended: Notify,
}

impl Shared {
    fn finish(&self) {
        let mut state = lock(&self.state);
        (state.playing, state.over) = (false, true);
    }
}

pub struct Player {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Player {
    pub fn start(
        runtime: Arc<Runtime>,
        home: Home,
        source: Source,
        window: Option<NativeWindow>,
        sound: bool,
    ) -> std::io::Result<Self> {
        let shared = Arc::new(Shared { sound: sound.into(), speed: 100.into(), ..Shared::default() });
        let (to, name) = (shared.clone(), "camgrove-live".to_owned());
        let thread = std::thread::Builder::new()
            .name(name)
            .spawn(move || runtime.block_on(play(&to, &home, &source, window.as_ref())))?;
        Ok(Self { shared, thread: Some(thread) })
    }

    pub fn state(&self) -> State {
        lock(&self.shared.state).clone()
    }

    pub fn sound(&self, on: bool) {
        self.shared.sound.store(on, Ordering::Relaxed);
    }

    /// Stops a recording for a moment, or goes on.
    pub fn pause(&self, on: bool) {
        self.shared.paused.store(on, Ordering::Relaxed);
    }

    /// Per cent of the speed.
    pub fn speed(&self, percent: u32) {
        self.shared.speed.store(percent.clamp(25, 1600), Ordering::Relaxed);
    }

    /// Saves what is seen from now on, or stops saving. False if something could not be written.
    pub fn save(&self, file: Option<File>) -> bool {
        let old = std::mem::replace(&mut *lock(&self.shared.file), file.map(|f| Mp4::new(BufWriter::new(f))));
        lock(&self.shared.state).saving = lock(&self.shared.file).is_some();
        old.is_none_or(|f| f.finish().is_ok())
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.end.store(true, Ordering::Release);
        self.shared.ended.notify_one();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.save(None);
    }
}

/// Opens it as many times as needed, until it is told to end.
async fn play(shared: &Shared, home: &Home, source: &Source, window: Option<&NativeWindow>) {
    let ended = async {
        while !shared.end.load(Ordering::Acquire) {
            shared.ended.notified().await;
        }
    };
    let playing = async {
        let mut wait = Duration::from_millis(500);
        loop {
            let opened = match source.when {
                None => home.live(&source.camera, source.quality).await,
                Some(when) => home.play(&source.camera, when, source.quality).await,
            };
            let problem = match opened {
                Ok(live) => {
                    wait = Duration::from_millis(500);
                    show(shared, live, window, source.when.is_some()).await;
                    if source.when.is_some() {
                        shared.finish();
                        return std::future::pending().await;
                    }
                    None
                }
                Err(e) => Some(e),
            };
            {
                let mut state = lock(&shared.state);
                (state.playing, state.problem) = (false, problem);
            }
            tokio::time::sleep(wait).await;
            wait = (wait * 2).min(Duration::from_secs(8));
        }
    };
    tokio::select! {
        () = ended => {}
        () = playing => {}
    }
}

/// When each picture of a recording has to be seen.
struct Pace {
    /// The time of the last picture, in the recording and here.
    last: Option<(u32, Instant)>,
    /// Microseconds since the start.
    at: u64,
}

impl Pace {
    async fn wait(&mut self, shared: &Shared, micros: u32) {
        let mut held = false;
        while shared.paused.load(Ordering::Relaxed) {
            held = true;
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let now = Instant::now();
        let due = match self.last {
            Some((then, when)) => {
                // A jump of the clock is a hole between two files.
                let step = Some(micros.wrapping_sub(then)).filter(|s| *s < 2_000_000).unwrap_or(0);
                self.at += u64::from(step);
                let step = u64::from(step) * 100 / u64::from(shared.speed.load(Ordering::Relaxed));
                let due = when + Duration::from_micros(step);
                // After a pause, or if the network was late, it does not hurry to catch up.
                if held || due + Duration::from_millis(300) < now { now } else { due }
            }
            None => now,
        };
        self.last = Some((micros, due));
        tokio::time::sleep_until(due).await;
        lock(&shared.state).at = (self.at / 1000) as u32;
    }
}

async fn show(
    shared: &Shared,
    mut live: tokio::sync::mpsc::Receiver<Media>,
    window: Option<&NativeWindow>,
    recorded: bool,
) {
    let mut pace = recorded.then_some(Pace { last: None, at: 0 });
    let mut meter = Meter::default();
    let mut size = (1920, 1080);
    let mut decoder: Option<Decoder> = None;
    let mut sound: Option<Sound> = None;
    let mut silence = Instant::now() + SILENCE;
    loop {
        let piece = tokio::select! {
            piece = live.recv() => match piece {
                Some(p) => p,
                None => return,
            },
            ready = ready(&mut decoder) => {
                if !decoder.as_mut().is_some_and(|d| d.take(ready)) {
                    decoder = None;
                }
                continue;
            }
            () = tokio::time::sleep_until(silence) => return,
        };
        silence = Instant::now() + SILENCE;
        meter.see(&piece);
        if let (Some(p), Media::Video { micros, .. }) = (&mut pace, &piece) {
            let turn = p.wait(shared, *micros);
            tokio::pin!(turn);
            loop {
                tokio::select! {
                    () = &mut turn => break,
                    ready = ready(&mut decoder) => {
                        if !decoder.as_mut().is_some_and(|d| d.take(ready)) {
                            decoder = None;
                        }
                    }
                }
            }
            // A pause is not silence.
            silence = Instant::now() + SILENCE;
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
                }
                let Some(window) = window else { continue };
                if *key && decoder.as_ref().is_none_or(|d| (d.codec, d.size) != (*codec, size)) {
                    // The old one first: two cannot have the same window.
                    drop(decoder.take());
                    decoder = Decoder::new(*codec, size, window);
                    lock(&shared.state).undecodable = decoder.is_none();
                }
                if let Some(d) = &mut decoder
                    && !d.decode(data, *micros, *key).await
                {
                    decoder = None;
                }
            }
            Media::Aac(_) | Media::Adpcm(_) if shared.sound.load(Ordering::Relaxed) => {
                sound.get_or_insert_default().play(&piece);
                if window.is_none() {
                    let mut state = lock(&shared.state);
                    (state.playing, state.problem, state.measured) = (true, None, meter.measured());
                }
            }
            Media::Aac(_) | Media::Adpcm(_) => sound = None,
        }
    }
}

/// What a decoder says. Nobody has to ask it: that would keep the phone awake.
enum Ready {
    Place(usize),
    Picture(usize),
    Broken,
}

async fn ready(decoder: &mut Option<Decoder>) -> Ready {
    match decoder {
        Some(d) => d.says.recv().await.unwrap_or(Ready::Broken),
        None => std::future::pending().await,
    }
}

struct Decoder {
    codec: VideoCodec,
    size: (u32, u32),
    media: MediaCodec,
    /// What it says, in its own thread.
    says: UnboundedReceiver<Ready>,
    /// The places where the next pictures can go.
    free: VecDeque<usize>,
    /// One was left out: the next ones are of no use until a whole one.
    until_key: bool,
}

impl Decoder {
    fn new(codec: VideoCodec, size: (u32, u32), window: &NativeWindow) -> Option<Self> {
        let mime = match codec {
            VideoCodec::H264 => "video/avc",
            VideoCodec::H265 => "video/hevc",
        };
        // Some decoders do not accept that they are asked to hurry.
        let (media, says) = [true, false].into_iter().find_map(|hurry| {
            let mut format = MediaFormat::new();
            format.set_str("mime", mime);
            format.set_i32("width", size.0 as i32);
            format.set_i32("height", size.1 as i32);
            if hurry {
                format.set_i32("low-latency", 1);
                format.set_i32("priority", 0);
            }
            let mut media = MediaCodec::from_decoder_type(mime)?;
            let (place, says) = unbounded_channel();
            let (picture, broken) = (place.clone(), place.clone());
            let tell = AsyncNotifyCallback {
                on_input_available: Some(Box::new(move |i| drop(place.send(Ready::Place(i))))),
                on_output_available: Some(Box::new(move |i, _| drop(picture.send(Ready::Picture(i))))),
                on_format_changed: None,
                on_error: Some(Box::new(move |_, code, _| {
                    if !code.is_transient() {
                        let _ = broken.send(Ready::Broken);
                    }
                })),
            };
            media.set_async_notify_callback(Some(tell)).ok()?;
            media.configure(&format, Some(window), MediaCodecDirection::Decoder).ok()?;
            media.start().ok()?;
            Some((media, says))
        })?;
        Some(Self { codec, size, media, says, free: VecDeque::new(), until_key: true })
    }

    /// False if the decoder is broken and another is needed.
    async fn decode(&mut self, data: &[u8], micros: u32, key: bool) -> bool {
        if self.until_key && !key {
            return true;
        }
        let until = Instant::now() + Duration::from_millis(20);
        while self.free.is_empty() {
            match tokio::time::timeout_at(until, self.says.recv()).await {
                Ok(ready) => {
                    if !self.take(ready.unwrap_or(Ready::Broken)) {
                        return false;
                    }
                }
                Err(_) => {
                    self.until_key = true;
                    return true;
                }
            }
        }
        let Some(place) = self.free.pop_front() else { return true };
        let Some(to) = self.media.input_buffer(place) else { return false };
        // Bigger than what the decoder was ready for: it goes in empty.
        let len = if data.len() <= to.len() { data.len() } else { 0 };
        for (to, from) in to[..len].iter_mut().zip(data) {
            to.write(*from);
        }
        self.until_key = len == 0;
        self.media.queue_input_buffer_by_index(place, 0, len, u64::from(micros), 0).is_ok()
    }

    /// Pictures go to the screen at once: it is live. False if it is broken.
    fn take(&mut self, ready: Ready) -> bool {
        match ready {
            Ready::Place(i) => self.free.push_back(i),
            Ready::Picture(i) => drop(self.media.release_output_buffer_by_index(i, true)),
            Ready::Broken => return false,
        }
        true
    }
}
