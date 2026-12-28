//! What a camera looks for and where, when it does something about it, and what a recorder has in it.

use serde::{Deserialize, Serialize};

use crate::xml::{self, Element};
use crate::{Camera, Error, cmd};

/// What can be told apart, in the words of the camera.
const KINDS: [&str; 6] = ["people", "vehicle", "dog_cat", "face", "package", "other"];
/// Movement of any kind.
pub const MOTION: &str = "motion";
/// The camera counts its sensitivity to movement backwards: 1 is the most, and 50 the least.
pub(crate) const BACKWARDS: i32 = 51;

/// Which part of the picture matters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Zone {
    /// Squares across.
    pub columns: u32,
    /// Squares down.
    pub rows: u32,
    /// `1` where it looks and `0` where it does not, row by row from the top.
    pub cells: String,
}

/// How big something has to be to matter, in thousandths of the picture. Zero is any size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sizes {
    /// At least this wide and this high.
    pub min: (u16, u16),
    /// At most this wide and this high.
    pub max: (u16, u16),
}

/// How a camera looks for something.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Detector {
    /// What: `motion`, `people`, `vehicle`, `dog_cat`, `face`, `package`...
    pub kind: String,
    /// The more, the less it takes.
    pub sensitivity: i32,
    /// The most that it can be. The least is 1 for the movement and 0 for the rest.
    pub most: i32,
    /// For how many seconds it has to be there, where it can be said.
    pub seconds: Option<u8>,
    /// How big it has to be, where it can be said.
    pub sizes: Option<Sizes>,
    /// Where.
    pub zone: Option<Zone>,
}

/// When a camera does something about what it sees.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    /// What it does: `recording`, `email`, `push` or `siren_on_alarm`.
    pub task: String,
    /// About what: as in [`Detector::kind`], or `always` to record without a reason.
    pub kind: String,
    /// The hours of the week, `1` or `0`, 24 for each day from Sunday.
    pub hours: String,
}

/// A disk or a card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Disk {
    /// Its number.
    pub number: u32,
    /// Megabytes.
    pub size: u64,
    /// Megabytes that are free.
    pub free: u64,
    /// Whether it can be used: it has its format and is in its place.
    pub ready: bool,
}

/// A place for a camera in a recorder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    /// Its number, from 0.
    pub number: u8,
    /// Whether there is a camera, connected or not.
    pub taken: bool,
    /// Whether its camera is connected.
    pub online: bool,
}

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The squares of a table, as `0` and `1`. Some cameras write them so, and the others eight in each byte, in base64.
fn unpack(text: &str, squares: usize) -> Option<String> {
    let text = text.trim();
    if squares == 0 || squares > 1 << 20 {
        return None;
    }
    if text.len() == squares && text.bytes().all(|b| matches!(b, b'0' | b'1')) {
        return Some(text.to_owned());
    }
    let text = text.trim_end_matches('=');
    if text.len() * 6 < squares {
        return None;
    }
    let mut cells = String::with_capacity(text.len() * 6);
    for b in text.bytes() {
        let n = DIGITS.iter().position(|d| *d == b)?;
        cells.extend((0..6).rev().map(|i| if n >> i & 1 == 1 { '1' } else { '0' }));
    }
    cells.truncate(squares);
    Some(cells)
}

/// Writes them as they were.
fn pack(cells: &str, before: &str) -> String {
    if before.trim().len() == cells.len() {
        return cells.to_owned();
    }
    // Whole bytes, and then whole groups of three.
    let bits: Vec<u8> = cells.bytes().map(|b| b - b'0').collect();
    let bytes = bits.len().div_ceil(8);
    let bit = |i: usize| bits.get(i).copied().unwrap_or(0);
    let digits = (bytes * 8).div_ceil(6);
    let mut text: String =
        (0..digits).map(|d| DIGITS[(0..6).fold(0, |n, i| n << 1 | usize::from(bit(d * 6 + i)))] as char).collect();
    while !text.len().is_multiple_of(4) {
        text.push('=');
    }
    text
}

/// Where the squares are, and how many.
fn table(of: &Element) -> Option<(&'static str, u32, u32)> {
    let has = |n: &str| of.children.iter().find(|c| c.name == n);
    let number = |n: &str| has(n)?.text.trim().parse::<u32>().ok();
    let cells = ["valueTable", "area"].into_iter().find(|n| has(n).is_some())?;
    let size = number("columns").zip(number("rows")).or_else(|| number("width").zip(number("height")))?;
    Some((cells, size.0, size.1))
}

/// Writes every table of a document with `0` and `1`. For who looks at the document as it is.
pub(crate) fn open_tables(document: &mut Element) {
    if let Some((name, columns, rows)) = table(document)
        && let Some(cells) = document.children.iter_mut().find(|c| c.name == name)
        && let Some(open) = unpack(&cells.text, columns as usize * rows as usize)
    {
        cells.text = open;
    }
    document.children.iter_mut().for_each(open_tables);
}

/// Writes them again as they were `before`.
pub(crate) fn close_tables(document: &mut Element, before: &Element) {
    for (now, before) in document.children.iter_mut().zip(&before.children) {
        let table = matches!(now.name.as_str(), "valueTable" | "area") && !now.text.is_empty();
        if table && now.text != before.text && now.text.bytes().all(|b| matches!(b, b'0' | b'1')) {
            now.text = pack(&now.text, &before.text);
        }
        close_tables(now, before);
    }
}

fn zone(document: &Element, place: &str) -> Option<Zone> {
    let of = document.find(place)?;
    let (name, columns, rows) = table(of)?;
    let cells = unpack(of.get(name)?, columns as usize * rows as usize)?;
    Some(Zone { columns, rows, cells })
}

fn set_zone(document: &mut Element, place: &str, zone: &Zone) -> bool {
    let Some(of) = document.find_mut(place) else { return false };
    let Some((name, columns, rows)) = table(of) else { return false };
    let good = (columns, rows) == (zone.columns, zone.rows)
        && zone.cells.len() == columns as usize * rows as usize
        && zone.cells.bytes().all(|b| matches!(b, b'0' | b'1'));
    let Some(cells) = of.children.iter_mut().find(|c| c.name == name).filter(|_| good) else { return false };
    cells.text = pack(&zone.cells, &cells.text);
    true
}

const SIZES: [&str; 4] = ["minTargetWidth", "minTargetHeight", "maxTargetWidth", "maxTargetHeight"];

fn sizes(document: &Element) -> Option<Sizes> {
    let mut n = [0; 4];
    for (n, name) in n.iter_mut().zip(SIZES) {
        *n = (document.number::<f64>(name)?.clamp(0.0, 1.0) * 1000.0).round() as u16;
    }
    Some(Sizes { min: (n[0], n[1]), max: (n[2], n[3]) })
}

/// What records, warns or sounds, and the messages that read and write when.
const TASKS: [(&str, (u32, u32)); 6] = [
    ("recording", (cmd::RECORDING, cmd::SET_RECORDING)),
    ("email", (cmd::EMAIL, cmd::SET_EMAIL)),
    ("push", (cmd::PUSH, cmd::SET_PUSH)),
    ("siren_on_alarm", (cmd::SIREN_ON_ALARM, cmd::SET_SIREN_ON_ALARM)),
    ("buzzer", (cmd::BUZZER, cmd::SET_BUZZER)),
    ("ftp", (cmd::FTP, cmd::SET_FTP)),
];

fn known_as(word: &str) -> &str {
    match word {
        "MD" => MOTION,
        "Normal" => "always",
        other => other,
    }
}

impl Camera {
    /// What it looks for, and how.
    pub async fn detectors(&self, channel: u8) -> Result<Vec<Detector>, Error> {
        let motion = self.ask(46, Some(channel), "").await?;
        let mut all = Vec::new();
        let newer = motion.find("sensInfoNew").and_then(|s| s.number::<i32>("sensitivityDefault"));
        if let Some(s) = newer.or_else(|| motion.find("sensitivityInfo")?.number("sensitivity")) {
            let zone = zone(&motion, "scope");
            let (kind, sensitivity, most) = (MOTION.to_owned(), BACKWARDS - s, BACKWARDS - 1);
            all.push(Detector { kind, sensitivity, most, seconds: None, sizes: None, zone });
        }
        // Cameras also answer about what they do not tell apart: what they warn about says it better.
        let warns = self.ask(cmd::PUSH, Some(channel), "").await.unwrap_or_default();
        let mut words: Vec<String> = warns.all("type").into_iter().map(|t| t.text.clone()).collect();
        if let Ok(ai) = self.ask(299, Some(channel), "").await {
            words.extend(ai.get("detectType").unwrap_or("").split(',').map(|w| w.trim().to_owned()));
        }
        let told = words.iter().any(|w| KINDS.contains(&w.as_str()));
        for kind in KINDS.into_iter().filter(|k| !told || words.iter().any(|w| w == k)) {
            let Ok(d) = self.ask(342, Some(channel), &question(channel, kind)).await else { continue };
            let Some(sensitivity) = d.number("sensitivity") else { continue };
            all.push(Detector {
                kind: kind.to_owned(),
                sensitivity,
                most: 100,
                seconds: d.number("stayTime"),
                sizes: sizes(&d),
                zone: zone(&d, "AiDetectCfg"),
            });
        }
        Ok(all)
    }

    /// Changes how it looks for something. Only what is different is sent.
    pub async fn set_detector(&self, channel: u8, to: &Detector) -> Result<(), Error> {
        let motion = to.kind == MOTION;
        if !(i32::from(motion)..=if motion { BACKWARDS - 1 } else { 100 }).contains(&to.sensitivity) {
            return Err(Error::Unsupported);
        }
        let (get, set, question, place) = if motion {
            (46, 47, String::new(), "scope")
        } else if KINDS.contains(&to.kind.as_str()) {
            (342, 343, question(channel, &to.kind), "AiDetectCfg")
        } else {
            return Err(Error::Unsupported);
        };
        let mut document = self.ask(get, Some(channel), &question).await?;
        let before = document.clone();
        let mut good = true;
        if motion {
            let value = (BACKWARDS - to.sensitivity).to_string();
            match document.find_mut("sensInfoNew") {
                Some(new) => good &= new.set("sensitivityDefault", &value),
                None => each(&mut document, "sensitivity", &mut |e| e.text.clone_from(&value)),
            }
        } else {
            good &= document.set("sensitivity", to.sensitivity);
            if let Some(s) = to.seconds {
                good &= document.set("stayTime", s.min(8));
            }
            if let Some(s) = to.sizes.filter(|s| sizes(&before) != Some(*s)) {
                for (name, n) in SIZES.into_iter().zip([s.min.0, s.min.1, s.max.0, s.max.1]) {
                    good &= document.set(name, f64::from(n.min(1000)) / 1000.0);
                }
            }
        }
        if let Some(z) = to.zone.as_ref().filter(|z| zone(&before, place).as_ref() != Some(z)) {
            good &= set_zone(&mut document, place, z);
        }
        match good {
            false => Err(Error::Unsupported),
            true if document == before => Ok(()),
            true => self.ask(set, Some(channel), &document.document()).await.map(drop),
        }
    }

    /// When it records, warns and sounds, for each thing that it can see.
    pub async fn plans(&self, channel: u8) -> Result<Vec<Plan>, Error> {
        let mut all = Vec::new();
        for (task, (get, _)) in TASKS {
            let document = match self.ask(get, Some(channel), "").await {
                Ok(d) => d,
                Err(e) if self.is_closed() => return Err(e),
                Err(_) => continue,
            };
            let list = document.find("typeScheduleList");
            for item in list.iter().flat_map(|l| &l.children) {
                let (Some(kind), Some(hours)) = (item.get("type"), item.get("valueTable")) else { continue };
                if let Some(hours) = unpack(hours, 7 * 24) {
                    all.push(Plan { task: task.to_owned(), kind: known_as(kind).to_owned(), hours });
                }
            }
        }
        Ok(all)
    }

    /// Changes when it does one thing about another.
    pub async fn set_plan(&self, channel: u8, plan: &Plan) -> Result<(), Error> {
        let (_, commands) = TASKS.into_iter().find(|(t, _)| *t == plan.task).ok_or(Error::Unsupported)?;
        if plan.hours.len() != 7 * 24 || plan.hours.bytes().any(|b| !matches!(b, b'0' | b'1')) {
            return Err(Error::Unsupported);
        }
        self.change(commands, channel, |d| {
            let Some(list) = d.find_mut("typeScheduleList") else { return false };
            let own = |i: &&mut Element| i.get("type").is_some_and(|t| known_as(t) == plan.kind);
            let Some(item) = list.children.iter_mut().find(own) else { return false };
            let hours = pack(&plan.hours, item.get("valueTable").unwrap_or_default());
            item.set("valueTable", hours)
        })
        .await
    }

    /// Its disks, or its card.
    pub async fn disks(&self) -> Result<Vec<Disk>, Error> {
        let document = self.ask(cmd::DISKS, None, "").await?;
        let disk = |(i, d): (usize, &Element)| {
            let of = |g, m| d.number::<u64>(g).unwrap_or(0) * 1024 + d.number::<u64>(m).unwrap_or(0);
            let is = |name| d.number::<u8>(name) != Some(0);
            Disk {
                number: d.number("number").unwrap_or(i as u32),
                size: of("capacity", "capacityM"),
                free: of("remainSize", "remainSizeM"),
                ready: is("format") && is("mount"),
            }
        };
        Ok(document.all("HddInfo").into_iter().enumerate().map(disk).collect())
    }

    /// Gives a disk its format. Everything that was recorded in it is lost.
    pub async fn format(&self, disk: u32) -> Result<(), Error> {
        if !self.disks().await?.iter().any(|d| d.number == disk) {
            return Err(Error::Unsupported);
        }
        let inside = format!("<HddInit>\n<initId>{disk}</initId>\n</HddInit>");
        // The official app always says this too.
        let first = "<body>\n<formatExpandCfg>\n<time>0</time>\n</formatExpandCfg>\n";
        let body = xml::body("HddInitList", &inside).replacen("<body>\n", first, 1);
        self.ask(cmd::FORMAT, None, &body).await.map(drop)
    }

    /// Has it send an e-mail now, with the server and the addresses that it already has.
    pub async fn try_email(&self) -> Result<(), Error> {
        let document = self.ask(42, None, "").await?;
        self.ask(cmd::TRY_EMAIL, None, &document.document()).await.map(drop)
    }

    /// Changes the name of the device.
    pub async fn rename(&self, name: &str) -> Result<(), Error> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 31 || name.contains(char::is_control) {
            return Err(Error::Unsupported);
        }
        let mut document = self.ask(cmd::TIME, None, "").await?;
        if !document.set("deviceName", name) {
            return Err(Error::Unsupported);
        }
        self.ask(cmd::SET_TIME, None, &document.document()).await.map(drop)
    }
}

fn question(channel: u8, kind: &str) -> String {
    xml::body("AiDetectCfg", &format!("<chn>{channel}</chn>\n<type>{kind}</type>"))
}

/// Does something with every element of a name.
fn each(of: &mut Element, name: &str, with: &mut impl FnMut(&mut Element)) {
    if of.name == name && of.children.is_empty() {
        with(of);
    }
    of.children.iter_mut().for_each(|c| each(c, name, with));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squares_go_eight_in_each_byte() {
        // As a real one says that it looks at everything: 141 by 78, and the last byte is not whole.
        let all = "1".repeat(141 * 78);
        let written = pack(&all, "");
        assert_eq!((written.len(), &written[written.len() - 4..]), (1836, "/A=="));
        assert_eq!(unpack(&written, all.len()).as_ref(), Some(&all));
        let mut some = "0".repeat(141 * 78);
        some.replace_range(0..1, "1");
        some.replace_range(150..153, "101");
        assert!(pack(&some, "").starts_with('g'));
        assert_eq!(unpack(&pack(&some, ""), some.len()), Some(some));
        // Those that write them one by one get them so.
        assert_eq!(unpack("0110", 4).unwrap(), "0110");
        assert_eq!(pack("0110", "1111"), "0110");
        assert_eq!(unpack("AA", 100), None);
    }

    #[test]
    fn tables_open_and_close() {
        let d = "<body><MD><scope><columns>8</columns><rows>2</rows><valueTable>/wA=</valueTable></scope></MD></body>";
        let before = Element::parse(d).unwrap();
        let mut open = before.clone();
        open_tables(&mut open);
        assert_eq!(open.get("valueTable"), Some("1111111100000000"));
        let mut same = open.clone();
        close_tables(&mut same, &before);
        assert_eq!(same, before);
        open.set("valueTable", "1111111100000001");
        close_tables(&mut open, &before);
        assert_eq!(open.get("valueTable"), Some("/wE="));
    }
}
