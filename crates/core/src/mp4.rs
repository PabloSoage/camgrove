//! Writes MP4 files as the pieces of a stream arrive, without converting anything. The file is made of
//! fragments: if it is cut in the middle, what there is can still be seen.

use std::io::{self, Seek, SeekFrom, Write};

use camgrove_baichuan::{Media, VideoCodec};

const VIDEO: u32 = 1;
const AUDIO: u32 = 2;
/// Times of the video are counted in microseconds.
const TICKS: u32 = 1_000_000;
/// If two pictures are further apart than this, the clock of the camera jumped.
const JUMP: u32 = 5_000_000;
/// The most places that the index of a file has, and the bytes that are kept for it.
const PLACES: usize = 200;
const ROOM: usize = 40 + PLACES * 12 + 8;

struct Sample {
    data: Vec<u8>,
    key: bool,
    length: u32,
}

/// An MP4 file that is being written.
pub struct Mp4<W: Write + Seek> {
    out: W,
    size: (u32, u32),
    /// How the video is, since the first whole picture.
    description: Option<(VideoCodec, Vec<u8>)>,
    /// Once the start of the file is written it cannot be said that there is sound.
    written: bool,
    /// Where the start of the file says how long it lasts, and the room for its index: they are known at the end.
    length: u64,
    index: u64,
    /// How many bytes and how much time each fragment has.
    fragments: Vec<(u32, u32)>,
    sequence: u32,
    /// The last picture waits, to know how long it lasts.
    last: Option<(Vec<u8>, bool, u32)>,
    video: Vec<Sample>,
    audio: Vec<Sample>,
    /// Where each track is, in its own units.
    at: [u64; 2],
    /// How the sound is, if there is.
    config: Option<AacConfig>,
}

#[derive(Clone, Copy, PartialEq)]
struct AacConfig {
    bytes: [u8; 2],
    rate: u32,
    channels: u8,
}

fn put(out: &mut Vec<u8>, kind: &[u8; 4], inside: impl FnOnce(&mut Vec<u8>)) {
    let start = out.len();
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(kind);
    inside(out);
    let len = (out.len() - start) as u32;
    out[start..start + 4].copy_from_slice(&len.to_be_bytes());
}

fn numbers(out: &mut Vec<u8>, numbers: &[u32]) {
    numbers.iter().for_each(|n| out.extend_from_slice(&n.to_be_bytes()));
}

fn shorts(out: &mut Vec<u8>, numbers: &[u16]) {
    numbers.iter().for_each(|n| out.extend_from_slice(&n.to_be_bytes()));
}

/// The units of a picture in Annex B, without their marks.
fn units(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i..i + 3] == [0, 0, 1] {
            starts.push(i);
            i += 3;
        } else {
            i += 1;
        }
    }
    let ends = starts.iter().skip(1).copied().chain([data.len()]);
    let trim = |mut unit: &'_ [u8]| -> usize {
        while let [rest @ .., 0] = unit {
            unit = rest;
        }
        unit.len()
    };
    starts
        .iter()
        .zip(ends)
        .map(|(&from, to)| &data[from + 3..to])
        .map(|unit| &unit[..trim(unit)])
        .filter(|u| !u.is_empty())
        .collect()
}

fn kind_of(codec: VideoCodec, unit: &[u8]) -> u8 {
    match codec {
        VideoCodec::H264 => unit[0] & 31,
        VideoCodec::H265 => unit[0] >> 1 & 63,
    }
}

/// Those that go in the description of the video, and not in its pictures.
fn is_parameter(codec: VideoCodec, unit: &[u8]) -> bool {
    let kind = kind_of(codec, unit);
    match codec {
        VideoCodec::H264 => matches!(kind, 7..=9),
        VideoCodec::H265 => matches!(kind, 32..=35),
    }
}

fn describe(codec: VideoCodec, units: &[&[u8]]) -> Option<Vec<u8>> {
    let of = |kind: u8| units.iter().copied().find(move |u| kind_of(codec, u) == kind);
    let mut d = Vec::new();
    match codec {
        VideoCodec::H264 => {
            let (sps, pps) = (of(7).filter(|s| s.len() > 3)?, of(8)?);
            d.extend_from_slice(&[1, sps[1], sps[2], sps[3], 0xff, 0xe1]);
            shorts(&mut d, &[sps.len() as u16]);
            d.extend_from_slice(sps);
            d.push(1);
            shorts(&mut d, &[pps.len() as u16]);
            d.extend_from_slice(pps);
        }
        VideoCodec::H265 => {
            let (vps, sps, pps) = (of(32)?, of(33)?, of(34)?);
            // The profile and the level are at the start of the SPS, whose marks have to be taken out.
            let mut plain = Vec::new();
            for &b in sps.iter().take(24) {
                if b == 3 && plain.ends_with(&[0, 0]) {
                    continue;
                }
                plain.push(b);
            }
            d.push(1);
            d.extend_from_slice(plain.get(3..15)?);
            d.extend_from_slice(&[0xf0, 0, 0xfc, 0xfd, 0xf8, 0xf8, 0, 0, 0x0f, 3]);
            for (kind, unit) in [(32u8, vps), (33, sps), (34, pps)] {
                d.push(0x80 | kind);
                shorts(&mut d, &[1, unit.len() as u16]);
                d.extend_from_slice(unit);
            }
        }
    }
    Some(d)
}

fn aac(adts: &[u8]) -> Option<(AacConfig, &[u8])> {
    const RATES: [u32; 13] = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350];
    let [_, protection, a, b, ..] = *adts else { return None };
    let (kind, rate, channels) = ((a >> 6) + 1, a >> 2 & 15, (a & 1) << 2 | b >> 6);
    let bytes = [kind << 3 | rate >> 1, rate << 7 | channels << 3];
    let sound = adts.get(if protection & 1 == 1 { 7 } else { 9 }..)?;
    Some((AacConfig { bytes, rate: *RATES.get(usize::from(rate))?, channels }, sound))
}

/// Where the fragments are, in the room that was kept. Android says that a file without this lasts nothing.
fn index(fragments: &[(u32, u32)]) -> Vec<u8> {
    let places = fragments.chunks(fragments.len().div_ceil(PLACES).max(1));
    let left = ROOM - 40 - places.len() * 12;
    let mut out = Vec::with_capacity(ROOM);
    put(&mut out, b"sidx", |o| {
        numbers(o, &[0x0100_0000, VIDEO, TICKS, 0, 0, 0, left as u32, places.len() as u32]);
        for place in places {
            let (bytes, time) =
                place.iter().fold((0u32, 0u32), |a, f| (a.0.saturating_add(f.0), a.1.saturating_add(f.1)));
            numbers(o, &[bytes.min(0x7fff_ffff), time, 0x9000_0000]);
        }
    });
    put(&mut out, b"free", |o| o.resize(o.len() + left - 8, 0));
    out
}

impl<W: Write + Seek> Mp4<W> {
    /// Starts a file. The first picture in it is the first whole one that comes.
    pub fn new(out: W) -> Self {
        Self {
            out,
            size: (1920, 1080),
            description: None,
            written: false,
            length: 0,
            index: 0,
            fragments: Vec::new(),
            sequence: 0,
            last: None,
            video: Vec::new(),
            audio: Vec::new(),
            at: [0; 2],
            config: None,
        }
    }

    /// Puts the next piece.
    pub fn push(&mut self, piece: &Media) -> io::Result<()> {
        match piece {
            Media::Info { width, height, .. } => self.size = (*width, *height),
            Media::Video { codec, key, micros, data } => {
                let units = units(data);
                if self.description.is_none() {
                    let Some(description) = describe(*codec, &units).filter(|_| *key) else { return Ok(()) };
                    self.description = Some((*codec, description));
                }
                self.close_picture(*micros);
                if *key {
                    self.flush()?;
                }
                let mut sample = Vec::with_capacity(data.len() + 16);
                for unit in units.into_iter().filter(|u| !is_parameter(*codec, u)) {
                    numbers(&mut sample, &[unit.len() as u32]);
                    sample.extend_from_slice(unit);
                }
                self.last = Some((sample, *key, *micros));
            }
            Media::Aac(adts) => {
                let Some((config, sound)) = aac(adts) else { return Ok(()) };
                if !self.written && self.config.is_none() {
                    self.config = Some(config);
                }
                // What comes before the first picture is not kept, nor what is not as was said at the start.
                if self.description.is_some() && self.config == Some(config) {
                    self.audio.push(Sample { data: sound.to_vec(), key: true, length: 1024 });
                }
            }
            Media::Adpcm(_) => {}
        }
        Ok(())
    }

    fn close_picture(&mut self, now: u32) {
        if let Some((data, key, then)) = self.last.take() {
            let length = now.wrapping_sub(then);
            let length = if length > JUMP { 50_000 } else { length };
            self.video.push(Sample { data, key, length });
        }
    }

    /// Writes what is left and gives back where it was written. Nothing is in the file if no picture came.
    pub fn finish(mut self) -> io::Result<W> {
        if let Some((_, _, then)) = self.last {
            self.close_picture(then.wrapping_add(50_000));
        }
        self.flush()?;
        if self.written {
            let milliseconds = u32::try_from(self.at[0] / 1000).unwrap_or(u32::MAX);
            self.out.seek(SeekFrom::Start(self.length))?;
            self.out.write_all(&milliseconds.to_be_bytes())?;
            self.out.seek(SeekFrom::Start(self.index))?;
            self.out.write_all(&index(&self.fragments))?;
            self.out.seek(SeekFrom::End(0))?;
        }
        self.out.flush()?;
        Ok(self.out)
    }

    fn head(&mut self, codec: VideoCodec, description: &[u8], sound: Option<AacConfig>) -> io::Result<()> {
        const MATRIX: [u32; 9] = [0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000];
        let (w, h) = self.size;
        let mut out = Vec::new();
        let start = self.out.stream_position()?;
        let mut length = 0;
        put(&mut out, b"ftyp", |o| o.extend_from_slice(b"isom\0\0\x02\0isomiso6mp41"));
        put(&mut out, b"moov", |o| {
            put(o, b"mvhd", |o| {
                numbers(o, &[0, 0, 0, 1000, 0, 0x10000, 0x0100_0000, 0, 0]);
                numbers(o, &MATRIX);
                numbers(o, &[0, 0, 0, 0, 0, 0, 3]);
            });
            let mut track = |id: u32, ticks: u32, audio: bool, entry: &dyn Fn(&mut Vec<u8>)| {
                put(o, b"trak", |o| {
                    put(o, b"tkhd", |o| {
                        numbers(o, &[3, 0, 0, id, 0, 0, 0, 0, 0, if audio { 0x0100_0000 } else { 0 }]);
                        numbers(o, &MATRIX);
                        numbers(o, &if audio { [0, 0] } else { [w << 16, h << 16] });
                    });
                    put(o, b"mdia", |o| {
                        put(o, b"mdhd", |o| numbers(o, &[0, 0, 0, ticks, 0, 0x55c4_0000]));
                        put(o, b"hdlr", |o| {
                            numbers(o, &[0, 0]);
                            o.extend_from_slice(if audio { b"soun" } else { b"vide" });
                            numbers(o, &[0, 0, 0]);
                            o.push(0);
                        });
                        put(o, b"minf", |o| {
                            if audio {
                                put(o, b"smhd", |o| numbers(o, &[0, 0]));
                            } else {
                                put(o, b"vmhd", |o| numbers(o, &[1, 0, 0]));
                            }
                            put(o, b"dinf", |o| {
                                put(o, b"dref", |o| {
                                    numbers(o, &[0, 1]);
                                    put(o, b"url ", |o| numbers(o, &[1]));
                                });
                            });
                            put(o, b"stbl", |o| {
                                put(o, b"stsd", |o| {
                                    numbers(o, &[0, 1]);
                                    entry(o);
                                });
                                put(o, b"stts", |o| numbers(o, &[0, 0]));
                                put(o, b"stsc", |o| numbers(o, &[0, 0]));
                                put(o, b"stsz", |o| numbers(o, &[0, 0, 0]));
                                put(o, b"stco", |o| numbers(o, &[0, 0]));
                            });
                        });
                    });
                });
            };
            let (entry, inside) = match codec {
                VideoCodec::H264 => (b"avc1", b"avcC"),
                VideoCodec::H265 => (b"hvc1", b"hvcC"),
            };
            track(VIDEO, TICKS, false, &|o| {
                put(o, entry, |o| {
                    numbers(o, &[0, 1, 0, 0, 0, 0]);
                    shorts(o, &[w as u16, h as u16]);
                    numbers(o, &[0x48_0000, 0x48_0000, 0]);
                    shorts(o, &[1]);
                    o.extend_from_slice(&[0; 32]);
                    shorts(o, &[24, 0xffff]);
                    put(o, inside, |o| o.extend_from_slice(description));
                });
            });
            if let Some(sound) = sound {
                track(AUDIO, sound.rate, true, &|o| {
                    put(o, b"mp4a", |o| {
                        numbers(o, &[0, 1, 0, 0]);
                        shorts(o, &[u16::from(sound.channels.max(1)), 16, 0, 0]);
                        numbers(o, &[sound.rate << 16]);
                        put(o, b"esds", |o| {
                            numbers(o, &[0]);
                            o.extend_from_slice(&[3, 25, 0, 2, 0, 4, 17, 0x40, 0x15, 0, 0, 0]);
                            numbers(o, &[0, 0]);
                            o.extend_from_slice(&[5, 2, sound.bytes[0], sound.bytes[1], 6, 1, 2]);
                        });
                    });
                });
            }
            put(o, b"mvex", |o| {
                put(o, b"mehd", |o| {
                    numbers(o, &[0]);
                    length = start + o.len() as u64;
                    numbers(o, &[0]);
                });
                for id in [VIDEO, AUDIO].into_iter().take(if sound.is_some() { 2 } else { 1 }) {
                    put(o, b"trex", |o| numbers(o, &[0, id, 1, 0, 0, 0]));
                }
            });
        });
        self.length = length;
        self.index = start + out.len() as u64;
        put(&mut out, b"free", |o| o.resize(o.len() + ROOM - 8, 0));
        self.out.write_all(&out)
    }

    /// Writes a fragment with what there is.
    fn flush(&mut self) -> io::Result<()> {
        if self.video.is_empty() && self.audio.is_empty() {
            return Ok(());
        }
        if !self.written {
            let Some((codec, description)) = self.description.clone() else { return Ok(()) };
            self.head(codec, &description, self.config)?;
            self.written = true;
        }
        self.sequence += 1;
        let before = self.at[0];
        let tracks = [(VIDEO, std::mem::take(&mut self.video)), (AUDIO, std::mem::take(&mut self.audio))];
        let mut out = Vec::new();
        let mut places = Vec::new();
        put(&mut out, b"moof", |o| {
            put(o, b"mfhd", |o| numbers(o, &[0, self.sequence]));
            for (id, samples) in tracks.iter().filter(|(_, s)| !s.is_empty()) {
                let at = &mut self.at[*id as usize - 1];
                put(o, b"traf", |o| {
                    put(o, b"tfhd", |o| numbers(o, &[0x02_0000, *id]));
                    put(o, b"tfdt", |o| numbers(o, &[0x0100_0000, (*at >> 32) as u32, *at as u32]));
                    put(o, b"trun", |o| {
                        numbers(o, &[0x701, samples.len() as u32]);
                        places.push(o.len());
                        numbers(o, &[0]);
                        for s in samples {
                            let flags = if s.key { 0x0200_0000 } else { 0x0101_0000 };
                            numbers(o, &[s.length, s.data.len() as u32, flags]);
                        }
                    });
                });
                *at += samples.iter().map(|s| u64::from(s.length)).sum::<u64>();
            }
        });
        // Where the data of each track starts, now that it is known.
        let mut start = out.len() as u32 + 8;
        let full = tracks.iter().filter(|(_, s)| !s.is_empty());
        for (place, (_, samples)) in places.into_iter().zip(full) {
            out[place..place + 4].copy_from_slice(&start.to_be_bytes());
            start += samples.iter().map(|s| s.data.len() as u32).sum::<u32>();
        }
        put(&mut out, b"mdat", |o| tracks.iter().flat_map(|(_, s)| s).for_each(|s| o.extend_from_slice(&s.data)));
        self.fragments.push((out.len() as u32, (self.at[0] - before) as u32));
        self.out.write_all(&out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_the_units() {
        assert_eq!(
            units(&[0, 0, 0, 1, 0x67, 1, 0, 0, 1, 0x68, 2, 0, 0, 0, 1, 0x65, 3]),
            [&[0x67, 1][..], &[0x68, 2], &[0x65, 3]]
        );
        assert!(units(&[1, 2, 3]).is_empty());
        assert!(units(&[0, 0, 1, 0, 0]).is_empty());
    }

    #[test]
    fn every_piece_is_in_the_file() {
        let mut file = Mp4::new(io::Cursor::new(Vec::new()));
        file.push(&Media::Info { width: 640, height: 480, fps: 10 }).unwrap();
        // AAC-LC of 16 kHz and one channel, with 2 bytes inside.
        let sound = Media::Aac(vec![0xff, 0xf1, 0x60, 0x40, 1, 0x3f, 0xfc, 0xaa, 0xbb].into());
        file.push(&sound).unwrap();
        for i in 0..100u32 {
            let key = i % 10 == 0;
            let whole = [0, 0, 1, 0x67, 1, 2, 3, 4, 0, 0, 1, 0x68, 5, 0, 0, 1, 0x65, 0x80 | i as u8];
            let data = if key { whole.to_vec() } else { vec![0, 0, 1, 0x41, 0x80 | i as u8] };
            // The clock of the camera goes round.
            let micros = (u32::MAX - 2_000_000).wrapping_add(i * 100_000);
            file.push(&Media::Video { codec: VideoCodec::H264, key, micros, data: data.into() }).unwrap();
            file.push(&sound).unwrap();
        }
        let file = file.finish().unwrap().into_inner();
        let places =
            |name: &[u8]| file.windows(4).enumerate().filter(|(_, w)| *w == name).map(|(i, _)| i).collect::<Vec<_>>();
        let number = |at: usize| u32::from_be_bytes(file[at..at + 4].try_into().unwrap());
        assert_eq!((places(b"moov").len(), places(b"moof").len(), places(b"mp4a").len()), (1, 10, 1));
        assert_eq!(number(places(b"mehd")[0] + 8), 9950);
        // The index says where each fragment is.
        let index = places(b"sidx")[0] + 4;
        assert_eq!(number(index + 28), 10);
        let mut at = index + 32 + 10 * 12 + number(index + 24) as usize;
        for (i, moof) in places(b"moof").into_iter().enumerate() {
            assert_eq!(at, moof - 4);
            at += number(index + 32 + i * 12) as usize;
        }
        assert_eq!(at, file.len());
        let samples: Vec<u32> = places(b"trun").iter().map(|&at| number(at + 8)).collect();
        assert_eq!(samples.iter().sum::<u32>(), 200, "{samples:?}");
        // The first picture of each fragment is where it says.
        for (moof, trun) in places(b"moof").iter().zip(places(b"trun").iter().step_by(2)) {
            let at = moof - 4 + number(trun + 12) as usize;
            assert_eq!((number(at), file[at + 4]), (2, 0x65));
        }
    }

    #[test]
    fn the_index_always_fits() {
        for n in [1, PLACES, PLACES + 1, 100_000] {
            assert_eq!(super::index(&vec![(1000, 1000); n]).len(), ROOM, "{n}");
        }
    }

    #[test]
    fn nothing_without_a_whole_picture() {
        let mut file = Mp4::new(io::Cursor::new(Vec::new()));
        let data = vec![0, 0, 0, 1, 0x41, 1, 2, 3].into();
        file.push(&Media::Video { codec: VideoCodec::H264, key: false, micros: 0, data }).unwrap();
        assert!(file.finish().unwrap().into_inner().is_empty());
    }
}
