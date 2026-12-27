//! What a stream really is, measured in what arrives and not in what the camera says.

use std::collections::VecDeque;

use camgrove_baichuan::{Media, VideoCodec};
use serde::{Deserialize, Serialize};

const WINDOW: u32 = 3_000_000;

/// The real quality of a stream.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Measured {
    /// Pixels across.
    pub width: u32,
    /// Pixels down.
    pub height: u32,
    /// How it is compressed.
    pub codec: Option<VideoCodec>,
    /// Pictures per second, in the last three seconds.
    pub fps: f32,
    /// Video, in kbit/s, in the last three seconds.
    pub kbps: u32,
    /// Whether there is sound.
    pub audio: bool,
}

/// Measures a stream as it goes by.
#[derive(Debug, Default)]
pub struct Meter {
    now: Measured,
    /// The time and the size of the last pictures.
    pictures: VecDeque<(u32, usize)>,
}

impl Meter {
    /// Takes a piece into account.
    pub fn see(&mut self, piece: &Media) {
        match piece {
            Media::Info { width, height, .. } => (self.now.width, self.now.height) = (*width, *height),
            Media::Video { codec, micros, data, .. } => {
                self.now.codec = Some(*codec);
                // The clock of the camera went back: another stream, or another start.
                if self.pictures.back().is_some_and(|(last, _)| micros.wrapping_sub(*last) > WINDOW) {
                    self.pictures.clear();
                }
                self.pictures.push_back((*micros, data.len()));
                while self.pictures.front().is_some_and(|(first, _)| micros.wrapping_sub(*first) > WINDOW) {
                    self.pictures.pop_front();
                }
            }
            Media::Aac(_) | Media::Adpcm(_) => self.now.audio = true,
        }
    }

    /// What it is now.
    pub fn measured(&self) -> Measured {
        let mut now = self.now;
        if let (Some((first, _)), Some((last, _))) = (self.pictures.front(), self.pictures.back()) {
            let time = last.wrapping_sub(*first) as f32 / 1e6;
            if time > 0.0 {
                // The first one only says when it starts.
                now.fps = (self.pictures.len() - 1) as f32 / time;
                let bytes: usize = self.pictures.iter().skip(1).map(|p| p.1).sum();
                now.kbps = (bytes as f32 * 8.0 / 1000.0 / time) as u32;
            }
        }
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_what_arrives() {
        let mut meter = Meter::default();
        assert_eq!(meter.measured(), Measured::default());
        // 25 a second of 20 kB, over the point where the clock starts again.
        for i in 0..200u32 {
            let micros = (u32::MAX - 1_000_000).wrapping_add(i * 40_000);
            let data = vec![0; 20_000].into();
            meter.see(&Media::Video { codec: VideoCodec::H265, key: i == 0, micros, data });
        }
        let m = meter.measured();
        assert!((m.fps - 25.0).abs() < 0.01, "{m:?}");
        assert!((m.kbps as i32 - 4000).abs() < 2, "{m:?}");
        assert_eq!(m.codec, Some(VideoCodec::H265));
    }
}
