//! The sound of the older cameras: IMA ADPCM at 8 kHz, one channel, the high half of each byte first.

const STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107,
    118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963,
    1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894,
    6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794,
    32767,
];
const MOVES: [i32; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];

/// Samples of a [`crate::Media::Adpcm`]: 4 bytes of the camera, the state, and the sound.
pub fn decode_adpcm(piece: &[u8]) -> Vec<i16> {
    let Some((&[_, _, _, _, p0, p1, i0, i1], sound)) = piece.split_first_chunk::<8>() else { return Vec::new() };
    let mut state = State {
        sample: i32::from(i16::from_le_bytes([p0, p1])),
        index: i32::from(i16::from_le_bytes([i0, i1])).clamp(0, 88),
    };
    let mut out = Vec::with_capacity(sound.len() * 2);
    for half in sound.iter().flat_map(|b| [b >> 4, b & 15]) {
        state.follow(half);
        out.push(state.sample as i16);
    }
    out
}

/// Where the encoder and the decoder are.
#[derive(Clone, Copy, Default)]
pub(crate) struct State {
    sample: i32,
    index: i32,
}

impl State {
    fn follow(&mut self, half: u8) {
        let step = STEPS[self.index as usize];
        let mut change = step >> 3;
        for (bit, part) in [(4, step), (2, step >> 1), (1, step >> 2)] {
            change += if half & bit != 0 { part } else { 0 };
        }
        self.sample = (self.sample + if half & 8 != 0 { -change } else { change }).clamp(-32768, 32767);
        self.index = (self.index + MOVES[usize::from(half & 7)]).clamp(0, 88);
    }

    /// The other way: the state before it and the sound, as [`decode_adpcm`] takes them without the first 4 bytes.
    pub(crate) fn encode(&mut self, samples: &[i16]) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + samples.len() / 2);
        out.extend_from_slice(&(self.sample as i16).to_le_bytes());
        out.extend_from_slice(&(self.index as i16).to_le_bytes());
        for two in samples.chunks(2) {
            let mut byte = 0;
            for i in 0..2 {
                let away = two.get(i).map_or(0, |&s| i32::from(s) - self.sample);
                let mut half = if away < 0 { 8 } else { 0 };
                let (mut rest, mut step) = (away.abs(), STEPS[self.index as usize]);
                for bit in [4, 2, 1] {
                    if rest >= step {
                        half |= bit;
                        rest -= step;
                    }
                    step >>= 1;
                }
                self.follow(half);
                byte = byte << 4 | half;
            }
            out.push(byte);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_and_comes() {
        let sound: Vec<i16> = (0..2000).map(|i| ((f64::from(i) * 0.1).sin() * 8000.0) as i16).collect();
        let mut state = State::default();
        let mut back = Vec::new();
        for block in sound.chunks(500) {
            back.extend(decode_adpcm(&[&[0, 1, 0, 0][..], &state.encode(block)].concat()));
        }
        let noise: f64 = sound.iter().zip(&back).skip(100).map(|(a, b)| f64::from(a - b).powi(2)).sum();
        let signal: f64 = sound.iter().skip(100).map(|a| f64::from(*a).powi(2)).sum();
        assert!(signal / noise > 100.0, "20 dB at least: {}", signal / noise);
    }

    #[test]
    fn decodes() {
        assert!(decode_adpcm(&[0; 7]).is_empty());
        // From 100 and the first step, 7: up by 0+7+3+1, and then down with a step of 16.
        assert_eq!(decode_adpcm(&[0, 1, 4, 0, 100, 0, 0, 0, 0x7f]), [111, 81]);
        // Never out of range.
        let loud = [&[0, 1, 0, 0, 0, 0, 88, 0][..], &[0x77; 100]].concat();
        assert_eq!(decode_adpcm(&loud).last(), Some(&32767));
    }
}
