//! A live view: a thread that takes what arrives, decodes it with the hardware and shows it at once.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use garita_core::{CameraId, Home, Measured, Media, Meter, Problem, Quality, VideoCodec};
use ndk::media::media_codec::{
    DequeuedInputBufferResult, DequeuedOutputBufferInfoResult, MediaCodec, MediaCodecDirection,
};
use ndk::media::media_format::MediaFormat;
use ndk::native_window::NativeWindow;
use serde::Serialize;
use tokio::runtime::Runtime;
use tokio::sync::Notify;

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
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    sound: AtomicBool,
    end: AtomicBool,
    ended: Notify,
}

pub struct Player {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Player {
    pub fn start(
        runtime: Arc<Runtime>,
        home: Home,
        camera: CameraId,
        quality: Quality,
        window: Option<NativeWindow>,
        sound: bool,
    ) -> std::io::Result<Self> {
        let shared = Arc::new(Shared { sound: sound.into(), ..Shared::default() });
        let (to, name) = (shared.clone(), "garita-live".to_owned());
        let thread = std::thread::Builder::new()
            .name(name)
            .spawn(move || runtime.block_on(play(&to, &home, &camera, quality, window.as_ref())))?;
        Ok(Self { shared, thread: Some(thread) })
    }

    pub fn state(&self) -> State {
        lock(&self.shared.state).clone()
    }

    pub fn sound(&self, on: bool) {
        self.shared.sound.store(on, Ordering::Relaxed);
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.end.store(true, Ordering::Release);
        self.shared.ended.notify_one();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Opens it as many times as needed, until it is told to end.
async fn play(shared: &Shared, home: &Home, camera: &CameraId, quality: Quality, window: Option<&NativeWindow>) {
    let ended = async {
        while !shared.end.load(Ordering::Acquire) {
            shared.ended.notified().await;
        }
    };
    let playing = async {
        let mut wait = Duration::from_millis(500);
        loop {
            let problem = match home.live(camera, quality).await {
                Ok(live) => {
                    wait = Duration::from_millis(500);
                    show(shared, live, window).await;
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

async fn show(shared: &Shared, mut live: tokio::sync::mpsc::Receiver<Media>, window: Option<&NativeWindow>) {
    let mut meter = Meter::default();
    let mut size = (1920, 1080);
    let mut decoder: Option<Decoder> = None;
    let mut sound: Option<Sound> = None;
    loop {
        // While the decoder has something, its pictures are awaited too.
        let busy = decoder.as_ref().is_some_and(|d| d.inside > 0);
        let wait = if busy { Duration::from_millis(4) } else { SILENCE };
        let piece = match tokio::time::timeout(wait, live.recv()).await {
            Ok(Some(p)) => p,
            Ok(None) => return,
            Err(_) if busy => {
                if let Some(d) = &mut decoder {
                    d.show();
                    // It keeps some for itself: do not go on asking for them.
                    d.asked += 1;
                    if d.asked > 25 {
                        d.inside = 0;
                    }
                }
                continue;
            }
            Err(_) => return,
        };
        meter.see(&piece);
        match &piece {
            Media::Info { width, height, .. } => size = (*width, *height),
            Media::Video { codec, key, micros, data } => {
                let mut state = lock(&shared.state);
                (state.playing, state.problem, state.measured) = (true, None, meter.measured());
                drop(state);
                let Some(window) = window else { continue };
                if *key && decoder.as_ref().is_none_or(|d| (d.codec, d.size) != (*codec, size)) {
                    // The old one first: two cannot have the same window.
                    drop(decoder.take());
                    decoder = Decoder::new(*codec, size, window);
                    lock(&shared.state).undecodable = decoder.is_none();
                }
                if let Some(d) = &mut decoder {
                    if !d.decode(data, *micros, *key) {
                        decoder = None;
                    }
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

struct Decoder {
    codec: VideoCodec,
    size: (u32, u32),
    media: MediaCodec,
    /// Pictures that went in and have not come out.
    inside: u32,
    asked: u32,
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
        let media = [true, false].into_iter().find_map(|hurry| {
            let mut format = MediaFormat::new();
            format.set_str("mime", mime);
            format.set_i32("width", size.0 as i32);
            format.set_i32("height", size.1 as i32);
            if hurry {
                format.set_i32("low-latency", 1);
                format.set_i32("priority", 0);
            }
            let media = MediaCodec::from_decoder_type(mime)?;
            media.configure(&format, Some(window), MediaCodecDirection::Decoder).ok()?;
            media.start().ok()?;
            Some(media)
        })?;
        Some(Self { codec, size, media, inside: 0, asked: 0, until_key: true })
    }

    /// False if the decoder is broken and another is needed.
    fn decode(&mut self, data: &[u8], micros: u32, key: bool) -> bool {
        if self.until_key && !key {
            return true;
        }
        self.show();
        match self.media.dequeue_input_buffer(Duration::from_millis(20)) {
            Ok(DequeuedInputBufferResult::Buffer(mut buffer)) => {
                let to = buffer.buffer_mut();
                // Bigger than what the decoder was ready for: it goes in empty.
                let len = if data.len() <= to.len() { data.len() } else { 0 };
                for (to, from) in to[..len].iter_mut().zip(data) {
                    to.write(*from);
                }
                self.until_key = len == 0;
                if self.media.queue_input_buffer(buffer, 0, len, u64::from(micros), 0).is_err() {
                    return false;
                }
                self.inside += 1;
                self.asked = 0;
            }
            Ok(DequeuedInputBufferResult::TryAgainLater) => self.until_key = true,
            Err(_) => return false,
        }
        self.show();
        true
    }

    /// Puts on the screen what is ready, without waiting for its time: it is live.
    fn show(&mut self) {
        while let Ok(out) = self.media.dequeue_output_buffer(Duration::ZERO) {
            match out {
                DequeuedOutputBufferInfoResult::Buffer(b) => {
                    let _ = self.media.release_output_buffer(b, true);
                    self.inside = self.inside.saturating_sub(1);
                }
                DequeuedOutputBufferInfoResult::TryAgainLater => return,
                _ => {}
            }
        }
    }
}
