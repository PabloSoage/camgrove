//! The size of the pictures, as the video itself says it: recorders do not tell it apart.

use crate::VideoCodec;

/// Reads bits, and the numbers of variable length that are made of them.
struct Bits {
    data: Vec<u8>,
    at: usize,
}

impl Bits {
    fn new(unit: &[u8]) -> Self {
        // A 3 after two zeros is only there so that nothing looks like a start.
        let mut data = Vec::with_capacity(unit.len());
        for &b in unit {
            if !(b == 3 && data.ends_with(&[0, 0])) {
                data.push(b);
            }
        }
        Self { data, at: 0 }
    }

    fn skip(&mut self, bits: usize) {
        self.at += bits;
    }

    fn bit(&mut self) -> Option<u32> {
        let byte = self.data.get(self.at / 8)?;
        let bit = byte >> (7 - self.at % 8) & 1;
        self.at += 1;
        Some(bit.into())
    }

    fn bits(&mut self, n: u32) -> Option<u32> {
        (0..n).try_fold(0, |all, _| Some(all << 1 | self.bit()?))
    }

    fn number(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.bit()? == 0 {
            zeros += 1;
            if zeros > 24 {
                return None;
            }
        }
        Some((1 << zeros) - 1 + self.bits(zeros)?)
    }

    /// What is left out at the left, right, top and bottom.
    fn crop(&mut self) -> Option<[u32; 4]> {
        match self.bit()? {
            0 => Some([0; 4]),
            _ => Some([self.number()?, self.number()?, self.number()?, self.number()?]),
        }
    }
}

/// How many samples of brightness there are for each one of colour, across and down.
fn colour(format: u32) -> (u32, u32) {
    (1 + u32::from(matches!(format, 1 | 2)), 1 + u32::from(format == 1))
}

fn h264(b: &mut Bits) -> Option<(u32, u32)> {
    b.skip(8);
    let profile = b.bits(8)?;
    b.skip(16);
    b.number()?;
    let mut format = 1;
    if matches!(profile, 100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128) {
        format = b.number()?;
        if format == 3 {
            b.skip(1);
        }
        b.number()?;
        b.number()?;
        b.skip(1);
        if b.bit()? == 1 {
            for i in 0..if format == 3 { 12 } else { 8 } {
                if b.bit()? == 0 {
                    continue;
                }
                let (mut last, mut next) = (8i32, 8i32);
                for _ in 0..if i < 6 { 16 } else { 64 } {
                    if next != 0 {
                        let n = b.number()? as i32;
                        next = (last + if n % 2 == 1 { (n + 1) / 2 } else { -(n / 2) }).rem_euclid(256);
                    }
                    last = if next == 0 { last } else { next };
                }
            }
        }
    }
    b.number()?;
    match b.number()? {
        0 => drop(b.number()?),
        1 => {
            b.skip(1);
            b.number()?;
            b.number()?;
            for _ in 0..b.number()?.min(255) {
                b.number()?;
            }
        }
        _ => {}
    }
    b.number()?;
    b.skip(1);
    let (across, down) = (b.number()? + 1, b.number()? + 1);
    let fields = 2 - b.bit()?;
    if fields == 2 {
        b.skip(1);
    }
    b.skip(1);
    let [left, right, top, bottom] = b.crop()?;
    let (x, y) = colour(format);
    let width = (across * 16).checked_sub((left.checked_add(right)?).checked_mul(x)?)?;
    let height = (down * 16 * fields).checked_sub((top.checked_add(bottom)?).checked_mul(y * fields)?)?;
    Some((width, height))
}

fn h265(b: &mut Bits) -> Option<(u32, u32)> {
    b.skip(16 + 4);
    let layers = b.bits(3)?;
    b.skip(1 + 96);
    if layers > 0 {
        let mut told = Vec::new();
        for _ in 0..layers {
            told.push((b.bit()?, b.bit()?));
        }
        b.skip(2 * (8 - layers as usize));
        for (profile, level) in told {
            b.skip(88 * profile as usize + 8 * level as usize);
        }
    }
    b.number()?;
    let format = b.number()?;
    if format == 3 {
        b.skip(1);
    }
    let (width, height) = (b.number()?, b.number()?);
    let [left, right, top, bottom] = b.crop()?;
    let (x, y) = colour(format);
    Some((
        width.checked_sub(left.checked_add(right)?.checked_mul(x)?)?,
        height.checked_sub(top.checked_add(bottom)?.checked_mul(y)?)?,
    ))
}

/// The size of the pictures that start with this one, if it says it.
pub(crate) fn size(codec: VideoCodec, picture: &[u8]) -> Option<(u32, u32)> {
    // What describes the video goes before the picture itself, which is long.
    let start = picture.windows(4).take(4096).position(|w| {
        w[..3] == [0, 0, 1]
            && match codec {
                VideoCodec::H264 => w[3] & 0x9f == 7,
                VideoCodec::H265 => w[3] >> 1 == 33,
            }
    })?;
    let unit = &picture[start + 3..];
    let unit = &unit[..unit.len().min(512)];
    let mut bits = Bits::new(unit);
    let size = match codec {
        VideoCodec::H264 => h264(&mut bits),
        VideoCodec::H265 => h265(&mut bits),
    };
    size.filter(|(w, h)| (16..=16384).contains(w) && (16..=16384).contains(h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_video_says_its_size() {
        // From a recorder, and from x264.
        let h265 = b"\0\0\0\x01\x42\x01\x01\x01\x60\0\0\x03\0\0\x03\0\0\x03\0\0\x03\0\x96\xa0\0\x8d\x08\0\x9d\x1f\
            \xe2\xab\x4e\xe8\x92\xec\x80\0";
        assert_eq!(size(VideoCodec::H265, h265), Some((4512, 2512)));
        let h264 = b"\0\0\0\x01\x67\xf4\0\x16\x91\x9b\x28\x14\x05\xff\x13\x80\x88\0\0\x03\0\x08\0\0\x03\0\x50\x78\xb1\
            \x6c\xb0\0";
        assert_eq!(size(VideoCodec::H264, h264), Some((640, 360)));
        assert_eq!(size(VideoCodec::H265, h264), None);
        for cut in 0..h265.len() - 1 {
            let _ = size(VideoCodec::H265, &h265[..cut]);
            let _ = size(VideoCodec::H264, &h264[..cut.min(h264.len())]);
        }
    }
}
