//! What the camera has recorded in its card or disk. Times are those of the clock of the camera.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::xml::{self, Element};
use crate::{Camera, Error, Quality, cmd};

const PAGES: usize = 100;
/// Why there is a file. A recorder refuses the whole question if there is one that it does not know, as `pir` or `cry`.
const REASONS: &str = "manual, sched, io, md, people, face, vehicle, dog_cat, visitor, other, package, crossline, \
    intrusion, loitering, legacy, loss";
const KINDS: &str = "md, pir, io, people, face, vehicle, dog_cat, visitor, other, package, cry, crossline, intrusion, \
    loitering, legacy, loss";

/// A time of the clock of the camera. It is written `2026-12-26T18:05:09`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct Moment {
    /// Year, month from 1, day from 1.
    pub date: (u16, u8, u8),
    /// Hour, minute, second.
    pub time: (u8, u8, u8),
}

impl fmt::Display for Moment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ((y, m, d), (h, min, s)) = (self.date, self.time);
        write!(f, "{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{s:02}")
    }
}

impl From<Moment> for String {
    fn from(m: Moment) -> Self {
        m.to_string()
    }
}

impl FromStr for Moment {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let bad = || format!("{s:?} is not a time like 2026-12-26T18:05:09");
        let parts: Vec<u16> = s.split(['-', 'T', ':']).map(str::parse).collect::<Result<_, _>>().map_err(|_| bad())?;
        let small = |n: u16, max: u16| u8::try_from(n).ok().filter(|_| n <= max).ok_or_else(bad);
        match parts[..] {
            [y, m, d, h, min, sec] if m > 0 && d > 0 => Ok(Self {
                date: (y, small(m, 12)?, small(d, 31)?),
                time: (small(h, 23)?, small(min, 59)?, small(sec, 59)?),
            }),
            _ => Err(bad()),
        }
    }
}

impl TryFrom<String> for Moment {
    type Error = String;

    fn try_from(s: String) -> Result<Self, String> {
        s.parse()
    }
}

impl Moment {
    fn read(e: &Element) -> Option<Self> {
        let n = |name| e.number::<u8>(name);
        let date = (e.number("year")?, n("month")?, n("day")?);
        Some(Self { date, time: (n("hour")?, n("minute")?, n("second")?) })
    }

    fn write(self, name: &str) -> String {
        let ((y, m, d), (h, min, s)) = (self.date, self.time);
        format!(
            "<{name}>\n<year>{y}</year>\n<month>{m}</month>\n<day>{d}</day>\n<hour>{h}</hour>\n\
             <minute>{min}</minute>\n<second>{s}</second>\n</{name}>\n"
        )
    }
}

fn range(start: Moment, end: Moment) -> String {
    start.write("startTime") + &end.write("endTime")
}

/// What there is of a day: from when to when, and what was seen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recordings {
    /// The files, with all that was seen in each.
    pub files: Vec<Piece>,
    /// The parts in which something was seen.
    pub events: Vec<Piece>,
}

/// From when to when, and what was seen, what matters most first: `motion` only if it was nothing that has a name.
pub type Piece = (Moment, Moment, Vec<String>);

/// What has a name in the apps.
const NAMED: [&str; 9] = ["visitor", "face", "people", "package", "cry", "vehicle", "dog_cat", "other", "motion"];

fn in_order(kinds: &[&str]) -> Vec<String> {
    NAMED.iter().filter(|k| kinds.contains(k)).map(|&k| k.to_owned()).collect()
}

/// What made an event, as the camera writes it.
fn made_by(text: &str) -> Vec<String> {
    let kinds = text.split(',').map(str::trim).filter(|k| !k.is_empty());
    let mut kinds: Vec<_> = kinds
        .map(|k| match k {
            "md" | "pir" | "other" => "motion",
            k if NAMED.contains(&k) => k,
            _ => "other",
        })
        .collect();
    // Whoever walks also moves, and that says nothing.
    if kinds.iter().any(|k| *k != "motion") {
        kinds.retain(|k| *k != "motion");
    }
    in_order(&kinds)
}

/// What was seen from a moment to another.
fn seen_in(events: &[Piece], start: Moment, end: Moment) -> Vec<String> {
    let inside = events.iter().filter(|(a, b, _)| *a < end && *b > start);
    in_order(&inside.flat_map(|e| e.2.iter().map(String::as_str)).collect::<Vec<_>>())
}

impl Camera {
    async fn uid(&self, channel: u8) -> String {
        // Only the recorders need it.
        if !self.device().recorder {
            return String::new();
        }
        let document = self.ask(cmd::UID, Some(channel), "").await.ok();
        let uid = document.and_then(|d| Some(xml::escape(d.get("uid")?).into_owned()));
        uid.map(|u| format!("<uid>{u}</uid>\n")).unwrap_or_default()
    }

    /// The days of a month that have something.
    pub async fn recorded_days(&self, channel: u8, year: u16, month: u8) -> Result<Vec<u8>, Error> {
        let (first, last) = ((year, month, 1), (year, month, days_of(year, month)));
        let range = range(Moment { date: first, time: (0, 0, 0) }, Moment { date: last, time: (23, 59, 59) });
        let uid = self.uid(channel).await;
        let inside = format!(
            "{range}<DayRecordList>\n<DayRecord>\n<index>0</index>\n<channelId>{channel}</channelId>\n{uid}\
             </DayRecord>\n</DayRecordList>"
        );
        let document = self.ask(cmd::DAYS, None, &xml::body("DayRecords", &inside)).await?;
        let days = document.all("dayType").into_iter().filter_map(|d| d.number::<u8>("index")?.checked_add(1));
        Ok(days.filter(|d| *d <= 31).collect())
    }

    /// What there is of a day.
    pub async fn recordings(&self, channel: u8, date: (u16, u8, u8), quality: Quality) -> Result<Recordings, Error> {
        let range = range(Moment { date, time: (0, 0, 0) }, Moment { date, time: (23, 59, 59) });
        let uid = self.uid(channel).await;
        let files = self.files(channel, &range, &uid, quality).await?;
        // Not every camera says what it saw.
        let events = match self.moments(channel, &range, &uid, quality).await {
            Ok(events) => events,
            Err(e @ (Error::Connection(_) | Error::Timeout)) => return Err(e),
            Err(_) => Vec::new(),
        };
        let files = files.into_iter().map(|(a, b)| (a, b, seen_in(&events, a, b))).collect();
        Ok(Recordings { files, events })
    }

    async fn files(&self, channel: u8, range: &str, uid: &str, q: Quality) -> Result<Vec<(Moment, Moment)>, Error> {
        let kind = q.stream_type();
        let inside = format!(
            "<FileInfo>\n{uid}<searchAITrack>1</searchAITrack>\n<channelId>{channel}</channelId>\n\
             <logicChnBitmap>255</logicChnBitmap>\n<streamType>{kind}</streamType>\n\
             <recordType>{REASONS}</recordType>\n{range}</FileInfo>"
        );
        let opened = self.ask(cmd::FILES_OPEN, None, &xml::body("FileInfoList", &inside)).await?;
        let Some(handle) = opened.get("handle") else { return Ok(Vec::new()) };
        let inside = format!(
            "<FileInfo>\n<channelId>{channel}</channelId>\n{uid}<searchAITrack>1</searchAITrack>\n\
             <handle>{}</handle>\n</FileInfo>",
            xml::escape(handle)
        );
        let next = xml::body("FileInfoList", &inside);
        let mut files = Vec::new();
        let reading = async {
            for _ in 0..PAGES {
                let page = self.ask(cmd::FILES_NEXT, None, &next).await?;
                let page = page.all("FileInfo");
                if page.is_empty() {
                    break;
                }
                for file in page {
                    let when = |name| file.find(name).and_then(Moment::read);
                    if let (Some(start), Some(end)) = (when("startTime"), when("endTime"))
                        && file.get("streamType").is_none_or(|t| t == kind)
                    {
                        files.push((start, end));
                    }
                }
            }
            Ok(())
        };
        let read: Result<(), Error> = reading.await;
        // The camera only allows a few open searches.
        let _ = self.ask(cmd::FILES_CLOSE, None, &next).await;
        read?;
        files.sort();
        files.dedup();
        Ok(files)
    }

    async fn moments(&self, channel: u8, range: &str, uid: &str, quality: Quality) -> Result<Vec<Piece>, Error> {
        let stream = match quality {
            Quality::Main => 0,
            Quality::Sub => 1,
            Quality::Second => 2,
            Quality::SecondSub => 3,
        };
        let inside = format!(
            "<channelId>{channel}</channelId>\n{uid}<logicChnBitmap>255</logicChnBitmap>\n\
             <streamType>{stream}</streamType>\n<notSearchVideo>0</notSearchVideo>\n{range}<alarmType>{KINDS}</alarmType>"
        );
        let opened = self.ask(cmd::MOMENTS_OPEN, Some(channel), &xml::body("findAlarmVideo", &inside)).await?;
        let handle = opened.get("fileHandle").ok_or(Error::Unsupported)?;
        let inside = format!("<channelId>{channel}</channelId>\n<fileHandle>{}</fileHandle>", xml::escape(handle));
        let next = xml::body("findAlarmVideo", &inside);
        let mut events = Vec::new();
        let reading = async {
            for _ in 0..PAGES {
                let page = self.ask(cmd::MOMENTS_NEXT, Some(channel), &next).await?;
                let videos = page.all("alarmVideo");
                for video in &videos {
                    let when = |name| video.find(name).and_then(Moment::read);
                    if let (Some(start), Some(end)) = (when("startTime"), when("endTime")) {
                        events.push((start, end, made_by(video.get("alarmType").unwrap_or(""))));
                    }
                }
                if videos.is_empty() || page.number::<u8>("bFinished") != Some(0) {
                    break;
                }
            }
            Ok(())
        };
        let read: Result<(), Error> = reading.await;
        let _ = self.ask(cmd::MOMENTS_CLOSE, Some(channel), &next).await;
        read?;
        events.sort();
        events.dedup();
        Ok(events)
    }

    /// Plays from a moment to another, as fast as it is taken. The connection has to be only for this.
    pub async fn play(
        &self,
        channel: u8,
        start: Moment,
        end: Moment,
        quality: Quality,
    ) -> Result<crate::client::Live, Error> {
        let (kind, sub) = (quality.stream_type(), u8::from(quality.small()));
        let (range, uid) = (range(start, end), self.uid(channel).await);
        let inside = format!(
            "<FileInfo>\n{uid}<logicChnBitmap>255</logicChnBitmap>\n<channelId>{channel}</channelId>\n\
             <supportSub>{sub}</supportSub>\n<streamType>{kind}</streamType>\n{range}</FileInfo>"
        );
        self.stream((cmd::PLAY, cmd::PLAY_STOP), channel, xml::body("FileInfoList", &inside)).await
    }
}

fn days_of(year: u16, month: u8) -> u8 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => 29,
        2 => 28,
        _ => 31,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_made_an_event_is_told_apart() {
        for (said, kinds) in [
            ("md", vec!["motion"]),
            ("other", vec!["motion"]),
            ("md, people", vec!["people"]),
            ("dog_cat,md,people", vec!["people", "dog_cat"]),
            ("md, crossline", vec!["other"]),
            ("", vec![]),
        ] {
            assert_eq!(made_by(said), kinds, "{said}");
        }
        let at = |h: u8, m: u8| Moment { date: (2026, 12, 26), time: (h, m, 0) };
        let events = [
            (at(7, 59), at(8, 1), made_by("vehicle")),
            (at(8, 3), at(8, 4), made_by("md")),
            (at(9, 0), at(9, 1), made_by("face")),
        ];
        assert_eq!(seen_in(&events, at(8, 0), at(9, 0)), ["vehicle", "motion"]);
    }

    #[test]
    fn moments_are_written_and_read() {
        let m: Moment = "2026-02-28T07:05:09".parse().unwrap();
        assert_eq!(m.to_string(), "2026-02-28T07:05:09");
        assert_eq!(Moment::read(&Element::parse(&m.write("startTime")).unwrap()), Some(m));
        for bad in ["", "2026-13-01T00:00:00", "2026-01-01", "2026-01-01T24:00:00", "2026-01-00T00:00:00", "a-b"] {
            assert!(bad.parse::<Moment>().is_err(), "{bad}");
        }
        assert_eq!([(2024, 2), (2026, 2), (2100, 2), (2026, 4)].map(|(y, m)| days_of(y, m)), [29, 28, 28, 30]);
    }
}
