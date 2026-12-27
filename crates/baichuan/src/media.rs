//! The video and audio inside a stream: pieces with a header of their own, which do not line up with
//! the messages that bring them.

use bytes::{Buf, Bytes, BytesMut};
use serde::{Deserialize, Serialize};

use crate::sps;

/// How the video is compressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VideoCodec {
    /// H.264, AVC.
    H264,
    /// H.265, HEVC.
    H265,
}

/// A piece of a stream.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Media {
    /// What the camera says the video is like, at the start.
    Info {
        /// Pixels across.
        width: u32,
        /// Pixels down.
        height: u32,
        /// Pictures per second it aims at.
        fps: u8,
    },
    /// A picture, as Annex B units.
    Video {
        /// How it is compressed.
        codec: VideoCodec,
        /// Whether decoding can start here.
        key: bool,
        /// When it was taken, in microseconds of a clock that goes around every 71 minutes.
        micros: u32,
        /// The units.
        data: Bytes,
    },
    /// AAC with its ADTS header.
    Aac(Bytes),
    /// IMA ADPCM at 8 kHz: 4 bytes of the camera, 4 of state and two samples per byte.
    Adpcm(Bytes),
}

const MAX_FRAME: usize = 8 << 20;

/// Puts the pieces together.
#[derive(Debug, Default)]
pub struct Parser {
    buf: BytesMut,
    codec: Option<VideoCodec>,
    /// The size of the pictures, once it is known.
    size: Option<(u32, u32)>,
    /// Bytes thrown away because they were nothing known.
    pub skipped: u64,
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn padded(len: usize) -> usize {
    len.next_multiple_of(8)
}

/// What starts a piece, from its first four bytes.
fn known(magic: &[u8]) -> bool {
    match magic {
        b"1001" | b"1002" | b"05wb" | b"01wb" => true,
        // The first digit is the lens; the second, 0 in pictures to start from and 1 in the others.
        [b'0'..=b'9', b'0' | b'1', b'd', b'c'] => true,
        _ => false,
    }
}

/// The codec that the units themselves say: some headers lie (the Argus 4 Pro says H264 of its H265).
fn codec_of(data: &[u8]) -> Option<VideoCodec> {
    let start = data.windows(4).take(64).position(|w| w[..3] == [0, 0, 1])?;
    let unit = data[start + 3];
    match (unit & 0x1f, (unit >> 1) & 0x3f) {
        _ if unit & 0x80 != 0 => None,
        (_, 32..=34) if unit & 1 == 0 => Some(VideoCodec::H265),
        (5 | 7 | 8, _) => Some(VideoCodec::H264),
        _ => None,
    }
}

impl Parser {
    /// Adds what arrived.
    pub fn push(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    /// The next whole piece, if it is there.
    pub fn next_piece(&mut self) -> Option<Media> {
        loop {
            let b = &self.buf[..];
            if b.len() < 8 {
                return None;
            }
            let magic = &b[..4];
            if !known(magic) {
                let next = (1..=b.len() - 4).find(|&i| known(&b[i..i + 4])).unwrap_or(b.len() - 3);
                self.skipped += next as u64;
                self.buf.advance(next);
                continue;
            }
            match &magic[2..] {
                b"01" | b"02" => {
                    if b.len() < 32 {
                        return None;
                    }
                    let info = Media::Info { width: u32_at(b, 8), height: u32_at(b, 12), fps: b[17] };
                    self.size = Some((u32_at(b, 8), u32_at(b, 12)));
                    self.buf.advance(32);
                    return Some(info);
                }
                b"dc" => {
                    if b.len() < 24 {
                        return None;
                    }
                    let (len, extra) = (u32_at(b, 8) as usize, u32_at(b, 12) as usize);
                    if len > MAX_FRAME || extra > 1024 {
                        self.skip_one();
                        continue;
                    }
                    let whole = 24 + extra + padded(len);
                    if b.len() < whole {
                        self.buf.reserve(whole - self.buf.len());
                        return None;
                    }
                    let key = magic[1] == b'0';
                    let said = if &b[4..8] == b"H265" { VideoCodec::H265 } else { VideoCodec::H264 };
                    let micros = u32_at(b, 16);
                    let start = 24 + extra;
                    if key {
                        self.codec = codec_of(&b[start..start + len]).or(Some(said));
                    }
                    let codec = self.codec.unwrap_or(said);
                    // Recorders do not say it apart. Then it goes before the picture, which waits here.
                    if key
                        && self.size.is_none()
                        && let Some((width, height)) = sps::size(codec, &b[start..start + len])
                    {
                        self.size = Some((width, height));
                        return Some(Media::Info { width, height, fps: 0 });
                    }
                    let data = self.take(start, len, whole);
                    return Some(Media::Video { codec, key, micros, data });
                }
                _ => {
                    let len = usize::from(u16::from_le_bytes([b[4], b[5]]));
                    let whole = 8 + padded(len);
                    if b.len() < whole {
                        return None;
                    }
                    let aac = magic[1] == b'5';
                    let data = self.take(8, len, whole);
                    return Some(if aac { Media::Aac(data) } else { Media::Adpcm(data) });
                }
            }
        }
    }

    fn skip_one(&mut self) {
        self.skipped += 1;
        self.buf.advance(1);
    }

    fn take(&mut self, start: usize, len: usize, whole: usize) -> Bytes {
        let mut piece = self.buf.split_to(whole);
        piece.advance(start);
        piece.truncate(len);
        piece.freeze()
    }
}

/// Writes a picture as a camera does.
#[cfg(any(test, feature = "mock"))]
pub fn write_video(out: &mut Vec<u8>, codec: VideoCodec, key: bool, micros: u32, data: &[u8]) {
    out.extend_from_slice(if key { b"00dc" } else { b"01dc" });
    out.extend_from_slice(if codec == VideoCodec::H265 { b"H265" } else { b"H264" });
    for v in [data.len() as u32, 0, micros, 0] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(data);
    out.resize(out.len() + padded(data.len()) - data.len(), 0);
}

/// Writes the start of a stream.
#[cfg(any(test, feature = "mock"))]
pub fn write_info(out: &mut Vec<u8>, width: u32, height: u32, fps: u8) {
    out.extend_from_slice(b"1001");
    for v in [32, width, height] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&[0, fps]);
    out.extend_from_slice(&[0; 14]);
}

/// Writes a piece of AAC.
#[cfg(any(test, feature = "mock"))]
pub fn write_aac(out: &mut Vec<u8>, data: &[u8]) {
    out.extend_from_slice(b"05wb");
    let len = data.len() as u16;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(data);
    out.resize(out.len() + padded(data.len()) - data.len(), 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_across_messages_and_noise() {
        let idr = [0, 0, 0, 1, 0x67, 1, 2, 3, 0, 0, 0, 1, 0x65, 9];
        let mut wire = Vec::new();
        write_info(&mut wire, 2560, 1440, 25);
        wire.extend_from_slice(b"noise");
        write_video(&mut wire, VideoCodec::H264, true, 40_000, &idr);
        write_aac(&mut wire, &[0xff, 0xf1, 7]);
        write_video(&mut wire, VideoCodec::H264, false, 80_000, &[0, 0, 0, 1, 0x41, 5]);
        for size in [1, 7, 64, wire.len()] {
            let mut p = Parser::default();
            let mut got = Vec::new();
            for chunk in wire.chunks(size) {
                p.push(chunk);
                while let Some(m) = p.next_piece() {
                    got.push(m);
                }
            }
            assert_eq!(got.len(), 4, "in pieces of {size}");
            assert_eq!(got[0], Media::Info { width: 2560, height: 1440, fps: 25 });
            assert!(matches!(&got[1], Media::Video { key: true, micros: 40_000, data, .. } if data[..] == idr));
            assert_eq!(got[2], Media::Aac(Bytes::from_static(&[0xff, 0xf1, 7])));
            assert!(matches!(&got[3], Media::Video { key: false, .. }));
            assert_eq!(p.skipped, 5);
        }
    }

    #[test]
    fn believes_the_units_and_not_the_header() {
        let mut wire = Vec::new();
        write_video(&mut wire, VideoCodec::H264, true, 0, &[0, 0, 0, 1, 0x40, 1, 12]);
        let mut p = Parser::default();
        p.push(&wire);
        assert!(matches!(p.next_piece(), Some(Media::Video { codec: VideoCodec::H265, .. })));
    }

    #[test]
    fn a_size_that_is_a_lie_does_not_stop_it() {
        let mut wire = b"00dcH264".to_vec();
        wire.extend_from_slice(&[0xff; 16]);
        write_aac(&mut wire, &[1; 8]);
        let mut p = Parser::default();
        p.push(&wire);
        assert_eq!(p.next_piece(), Some(Media::Aac(Bytes::from_static(&[1; 8]))));
    }
}
