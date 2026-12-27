//! What the cameras sound like, and the microphone.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use camgrove_core::{Media, decode_adpcm};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::decode::Aac;

/// A bit is kept, so that the network can be late.
const START_MS: usize = 120;
const MOST_MS: usize = 500;

/// Changes the samples per second, with a straight line between each two.
#[derive(Default)]
pub struct Rate {
    last: f32,
    at: f64,
}

impl Rate {
    pub fn change(&mut self, samples: &[f32], from: u32, to: u32, mut out: impl FnMut(f32)) {
        let step = f64::from(from) / f64::from(to);
        for &s in samples {
            while self.at < 1.0 {
                out(self.last + (s - self.last) * self.at as f32);
                self.at += step;
            }
            self.at -= 1.0;
            self.last = s;
        }
    }
}

/// The loudspeakers. They are closed when it is dropped.
pub struct Sound {
    queue: Arc<Mutex<VecDeque<f32>>>,
    rate: u32,
    change: Rate,
    aac: Option<Aac>,
    _stream: cpal::Stream,
}

impl Sound {
    pub fn new() -> Option<Self> {
        let device = cpal::default_host().default_output_device()?;
        let config = device.default_output_config().ok()?;
        let (rate, channels) = (config.sample_rate(), usize::from(config.channels()).max(1));
        let queue: Arc<Mutex<VecDeque<f32>>> = Arc::default();
        let from = queue.clone();
        let start = rate as usize * START_MS / 1000;
        let mut going = false;
        let mut next = move |out: &mut dyn Iterator<Item = &mut [f32]>| {
            let mut queue = from.lock().unwrap_or_else(PoisonError::into_inner);
            going = (going || queue.len() >= start) && !queue.is_empty();
            out.for_each(|frame| frame.fill(if going { queue.pop_front().unwrap_or(0.0) } else { 0.0 }));
        };
        if config.sample_format() != cpal::SampleFormat::F32 {
            return None;
        }
        let mut told = false;
        let stream = device.build_output_stream(
            config.config(),
            move |out: &mut [f32], _: &_| next(&mut out.chunks_mut(channels)),
            // It would say the same again and again.
            move |e| {
                if !std::mem::replace(&mut told, true) {
                    tracing::warn!("the sound: {e}");
                }
            },
            None,
        );
        let stream = stream.ok()?;
        stream.play().ok()?;
        Some(Self { queue, rate, change: Rate::default(), aac: None, _stream: stream })
    }

    pub fn play(&mut self, piece: &Media) {
        let (samples, from) = match piece {
            Media::Aac(adts) => {
                if self.aac.is_none() {
                    self.aac = Aac::new();
                }
                let Some(decoded) = self.aac.as_mut().and_then(|a| a.decode(adts)) else { return };
                decoded
            }
            Media::Adpcm(data) => (decode_adpcm(data).into_iter().map(|s| f32::from(s) / 32768.0).collect(), 8000),
            _ => return,
        };
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        self.change.change(&samples, from, self.rate, |s| queue.push_back(s));
        let most = self.rate as usize * MOST_MS / 1000;
        let extra = queue.len().saturating_sub(most);
        queue.drain(..extra);
    }
}

/// Who takes what is said.
pub type Voice = Box<dyn FnMut(Vec<i16>) + Send>;
/// A microphone that hears until it is dropped. It cannot go to another thread, and does not need to.
pub type Microphone = Box<dyn std::any::Any>;

/// The microphone, as `voice` wants it: one channel of these samples per second. It ends when it is dropped.
pub fn microphone(rate: u32, mut voice: Voice) -> Option<Microphone> {
    let device = cpal::default_host().default_input_device()?;
    let config = device.default_input_config().ok()?;
    let (from, channels) = (config.sample_rate(), usize::from(config.channels()).max(1));
    if config.sample_format() != cpal::SampleFormat::F32 {
        return None;
    }
    let mut change = Rate::default();
    let stream = device
        .build_input_stream(
            config.config(),
            move |data: &[f32], _: &_| {
                let one: Vec<f32> = data.chunks(channels).map(|f| f.iter().sum::<f32>() / f.len() as f32).collect();
                let mut said = Vec::with_capacity(one.len());
                change.change(&one, from, rate, |s| said.push((s * 32767.0).clamp(-32768.0, 32767.0) as i16));
                voice(said);
            },
            |e| tracing::warn!("the microphone: {e}"),
            None,
        )
        .ok()?;
    stream.play().ok()?;
    Some(Box::new(stream))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_long_as_it_was() {
        let sound: Vec<f32> = (0..16000).map(|i| (i as f32 * 0.05).sin()).collect();
        for to in [8000, 16000, 44100, 48000] {
            let (mut change, mut out) = (Rate::default(), Vec::new());
            sound.chunks(333).for_each(|c| change.change(c, 16000, to, |s| out.push(s)));
            assert!(out.len().abs_diff(to as usize) <= 2, "{} of {to}", out.len());
            // The same wave, a sample later.
            let middle = out[to as usize / 2];
            assert!((middle - (7999.0f32 * 0.05).sin()).abs() < 0.03, "{middle}");
        }
    }
}
