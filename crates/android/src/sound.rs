//! The sound of a camera: decoded, and played through a short queue so that it does not get late.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use garita_core::{Media, decode_adpcm};
use ndk::audio::{AudioCallbackResult, AudioDirection, AudioFormat, AudioStream, AudioStreamBuilder};
use ndk::media::media_codec::{
    DequeuedInputBufferResult, DequeuedOutputBufferInfoResult, MediaCodec, MediaCodecDirection,
};
use ndk::media::media_format::MediaFormat;

use crate::lock;

/// What is waited for before starting, so that the network has some slack.
const START_MS: usize = 150;
/// More than this and the oldest goes away.
const MAX_MS: usize = 500;

#[derive(Default)]
pub struct Sound {
    aac: Option<(MediaCodec, [u8; 2])>,
    output: Option<Output>,
}

struct Output {
    rate: i32,
    channels: i32,
    queue: Arc<Mutex<Queue>>,
    lost: Arc<AtomicBool>,
    _stream: AudioStream,
}

#[derive(Default)]
struct Queue {
    samples: VecDeque<i16>,
    started: bool,
}

impl Sound {
    pub fn play(&mut self, piece: &Media) {
        match piece {
            Media::Adpcm(data) => self.push(&decode_adpcm(data), 8000, 1),
            Media::Aac(data) => self.aac(data),
            _ => {}
        }
    }

    fn aac(&mut self, adts: &[u8]) {
        let [_, _, a, b, ..] = *adts else { return };
        // The kind, the rate and the channels, as the decoder wants them.
        let (kind, rate, channels) = ((a >> 6) + 1, a >> 2 & 15, (a & 1) << 2 | b >> 6);
        let config = [kind << 3 | rate >> 1, rate << 7 | channels << 3];
        if self.aac.as_ref().is_none_or(|(_, c)| *c != config) {
            self.aac = decoder(config, rate, channels).map(|d| (d, config));
        }
        let Some((codec, _)) = &self.aac else { return };
        let mut broken = false;
        match codec.dequeue_input_buffer(Duration::from_millis(5)) {
            Ok(DequeuedInputBufferResult::Buffer(mut buffer)) => {
                let to = buffer.buffer_mut();
                let len = adts.len().min(to.len());
                for (to, from) in to.iter_mut().zip(adts) {
                    to.write(*from);
                }
                broken = codec.queue_input_buffer(buffer, 0, len, 0, 0).is_err();
            }
            Ok(DequeuedInputBufferResult::TryAgainLater) => {}
            Err(_) => broken = true,
        }
        let mut ready = Vec::new();
        while let Ok(out) = codec.dequeue_output_buffer(Duration::ZERO) {
            match out {
                DequeuedOutputBufferInfoResult::Buffer(b) => {
                    let (from, len) = (b.info().offset() as usize, b.info().size() as usize);
                    let data = b.buffer().get(from..from + len).unwrap_or_default();
                    ready.extend(data.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]])));
                    let _ = codec.release_output_buffer(b, false);
                }
                DequeuedOutputBufferInfoResult::TryAgainLater => break,
                _ => {}
            }
        }
        // The decoder knows better than the header, which may say half the rate.
        let format = codec.output_format();
        let (rate, channels) = (format.i32("sample-rate"), format.i32("channel-count"));
        if broken {
            self.aac = None;
        }
        if let (Some(rate), Some(channels)) = (rate, channels) {
            self.push(&ready, rate, channels);
        }
    }

    fn push(&mut self, samples: &[i16], rate: i32, channels: i32) {
        if samples.is_empty() {
            return;
        }
        let good = |o: &Output| (o.rate, o.channels) == (rate, channels) && !o.lost.load(Ordering::Relaxed);
        if !self.output.as_ref().is_some_and(good) {
            self.output = Output::open(rate, channels).ok();
        }
        let Some(output) = &self.output else { return };
        let mut queue = lock(&output.queue);
        queue.samples.extend(samples);
        let ms = |ms: usize| ms * rate as usize / 1000 * channels as usize;
        if queue.samples.len() > ms(MAX_MS) {
            let extra = queue.samples.len() - ms(START_MS);
            queue.samples.drain(..extra);
        }
        queue.started |= queue.samples.len() >= ms(START_MS);
    }
}

fn decoder(config: [u8; 2], rate: u8, channels: u8) -> Option<MediaCodec> {
    const RATES: [i32; 13] = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350];
    let mut format = MediaFormat::new();
    format.set_str("mime", "audio/mp4a-latm");
    format.set_i32("sample-rate", *RATES.get(usize::from(rate))?);
    format.set_i32("channel-count", i32::from(channels).max(1));
    format.set_i32("is-adts", 1);
    format.set_buffer("csd-0", &config);
    let codec = MediaCodec::from_decoder_type("audio/mp4a-latm")?;
    codec.configure(&format, None, MediaCodecDirection::Decoder).ok()?;
    codec.start().ok()?;
    Some(codec)
}

impl Output {
    fn open(rate: i32, channels: i32) -> Result<Self, ndk::audio::AudioError> {
        let (queue, lost) = (Arc::new(Mutex::new(Queue::default())), Arc::new(AtomicBool::new(false)));
        let (from, gone) = (queue.clone(), lost.clone());
        let stream = AudioStreamBuilder::new()?
            .direction(AudioDirection::Output)
            .sample_rate(rate)
            .channel_count(channels)
            .format(AudioFormat::PCM_I16)
            .data_callback(Box::new(move |_, out, frames| {
                let len = usize::try_from(frames).unwrap_or(0) * channels as usize;
                // SAFETY: the buffer that AAudio gives for these frames, only for this call.
                let out = unsafe { std::slice::from_raw_parts_mut(out.cast::<i16>(), len) };
                let mut queue = lock(&from);
                if queue.started && queue.samples.len() < len {
                    // It ran out: wait again for some slack, in place of stuttering.
                    queue.started = false;
                }
                let started = queue.started;
                for s in out {
                    *s = if started { queue.samples.pop_front().unwrap_or(0) } else { 0 };
                }
                AudioCallbackResult::Continue
            }))
            .error_callback(Box::new(move |_, _| gone.store(true, Ordering::Relaxed)))
            .open_stream()?;
        stream.request_start()?;
        Ok(Self { rate, channels, queue, lost, _stream: stream })
    }
}
