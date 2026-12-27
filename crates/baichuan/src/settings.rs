//! What can be read and changed in a camera.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use serde::{Deserialize, Serialize};

use crate::xml::{self, Element};
use crate::{Camera, Error, VideoCodec, cmd};

/// The settings that are on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Switch {
    /// Sound the siren when something is seen.
    SirenOnAlarm,
    /// Send e-mails. The server and the addresses are those the camera already has.
    Email,
    /// The notifications of the maker's app.
    Push,
    /// Record in the card or the disk.
    Recording,
    /// Neither look nor listen, nor record.
    Privacy,
}

impl Switch {
    /// All of them.
    pub const ALL: [Self; 5] = [Self::SirenOnAlarm, Self::Email, Self::Push, Self::Recording, Self::Privacy];

    fn commands(self) -> (u32, u32) {
        match self {
            Self::SirenOnAlarm => (cmd::SIREN_ON_ALARM, cmd::SET_SIREN_ON_ALARM),
            Self::Email => (cmd::EMAIL, cmd::SET_EMAIL),
            Self::Push => (cmd::PUSH, cmd::SET_PUSH),
            Self::Recording => (cmd::RECORDING, cmd::SET_RECORDING),
            Self::Privacy => (cmd::PRIVACY, cmd::SET_PRIVACY),
        }
    }

    /// The messages of the switch that a recorder has over those of its cameras.
    fn general(self) -> Option<(u32, u32)> {
        match self {
            Self::Recording => Some((308, 309)),
            Self::Email => Some((310, 311)),
            Self::Push => Some((314, 315)),
            Self::SirenOnAlarm => Some((316, 317)),
            Self::Privacy => None,
        }
    }
}

/// How a stream is set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Encoding {
    /// Pixels across.
    pub width: u32,
    /// Pixels down.
    pub height: u32,
    /// Pictures per second.
    pub fps: u32,
    /// kbit/s it aims at.
    pub kbps: u32,
    /// How it is compressed.
    pub codec: VideoCodec,
    /// Whether it carries sound.
    pub audio: bool,
}

/// How the two streams of a camera are set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Encodings {
    /// What it records.
    pub main: Option<Encoding>,
    /// The small one.
    pub sub: Option<Encoding>,
}

fn encoding(document: &Element, stream: &str) -> Option<Encoding> {
    let s = document.find(stream)?;
    Some(Encoding {
        width: s.number("width")?,
        height: s.number("height")?,
        fps: s.number("frame").unwrap_or(0),
        kbps: s.number("bitRate").unwrap_or(0),
        codec: if s.number("videoEncType") == Some(1) { VideoCodec::H265 } else { VideoCodec::H264 },
        audio: s.number("audio") == Some(1),
    })
}

impl Camera {
    /// Whether a setting is on.
    pub async fn is_on(&self, channel: u8, what: Switch) -> Result<bool, Error> {
        let document = self.ask(what.commands().0, Some(channel), "").await?;
        let name = if what == Switch::Privacy { "sleep" } else { "enable" };
        document.number::<u8>(name).map(|e| e != 0).ok_or(Error::Unsupported)
    }

    /// Puts a setting on or off.
    pub async fn turn(&self, channel: u8, what: Switch, on: bool) -> Result<(), Error> {
        if what == Switch::Privacy {
            // This one is an order, not a document.
            if self.is_on(channel, what).await? == on {
                return Ok(());
            }
            let inside = format!("<operate>2</operate>\n<sleep>{}</sleep>", u8::from(on));
            return self.ask(cmd::SET_PRIVACY, Some(channel), &xml::body("sleepState", &inside)).await.map(drop);
        }
        self.change(what.commands(), channel, |d| d.set("enable", u8::from(on))).await
    }

    /// Whether a recorder lets its cameras do this at all, whatever each of them says.
    pub async fn is_on_in_general(&self, what: Switch) -> Result<bool, Error> {
        let (get, _) = what.general().ok_or(Error::Unsupported)?;
        let d = self.ask(get, None, "").await?;
        d.number::<u8>("mainSwitch").map(|n| n != 0).ok_or(Error::Unsupported)
    }

    /// Lets the cameras of a recorder do this, or none of them. What each has stays as it was.
    pub async fn turn_in_general(&self, what: Switch, on: bool) -> Result<(), Error> {
        let (get, set) = what.general().ok_or(Error::Unsupported)?;
        let mut d = self.ask(get, None, "").await?;
        if !d.set("mainSwitch", u8::from(on)) {
            return Err(Error::Unsupported);
        }
        self.ask(set, None, &d.document()).await.map(drop)
    }

    /// Sounds the siren now, or stops it.
    pub async fn siren(&self, channel: u8, on: bool) -> Result<(), Error> {
        let body = |mode: u8, times: u8, on: bool| {
            xml::body(
                "audioPlayInfo",
                &format!(
                    "<channelId>{channel}</channelId>\n<playMode>{mode}</playMode>\n<playDuration>10</playDuration>\n\
                     <playTimes>{times}</playTimes>\n<onOff>{}</onOff>",
                    u8::from(on)
                ),
            )
        };
        match self.ask(cmd::SIREN, Some(channel), &body(2, 1, on)).await {
            // Not every camera knows how to sound until told otherwise: twice, then.
            Err(Error::Refused(_) | Error::Unsupported) if on => {
                self.ask(cmd::SIREN, Some(channel), &body(0, 2, true)).await.map(drop)
            }
            other => other.map(drop),
        }
    }

    /// Lights the spotlight for three minutes, or puts it out.
    pub async fn spotlight(&self, channel: u8, on: bool) -> Result<(), Error> {
        let inside =
            format!("<channelId>{channel}</channelId>\n<status>{}</status>\n<duration>180</duration>", u8::from(on));
        self.ask(cmd::SPOTLIGHT, Some(channel), &xml::body("FloodlightManual", &inside)).await.map(drop)
    }

    /// How its streams are set.
    pub async fn encodings(&self, channel: u8) -> Result<Encodings, Error> {
        let d = self.ask(cmd::ENCODING, Some(channel), "").await?;
        Ok(Encodings { main: encoding(&d, "mainStream"), sub: encoding(&d, "subStream") })
    }

    /// Percent of battery, in the cameras that have one.
    pub async fn battery(&self, channel: u8) -> Result<u8, Error> {
        let d = self.ask(cmd::BATTERY, Some(channel), "").await?;
        d.number("batteryPercent").ok_or(Error::Unsupported)
    }
}

/// What can be put in a setting.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// `1` or `0`.
    OnOff,
    /// A number from one to another.
    Range(i32, i32),
    /// One of these.
    Choice(Vec<String>),
    /// Anything.
    Text,
}

/// A setting, as it is now in a camera.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setting {
    /// Its name. What it means is for the apps to say, in their language.
    pub id: String,
    /// With which others it goes. Those of a `detector` are also in [`Camera::detectors`], with all the rest of it.
    pub section: String,
    /// What can be put in it.
    pub kind: Kind,
    /// What it has.
    pub value: String,
}

#[derive(Clone, Copy)]
enum Allowed {
    OnOff,
    /// On and off are said with these words.
    Words(&'static str, &'static str),
    Range(i32, i32),
    /// From one to another, but the camera counts them backwards.
    Backwards(i32, i32),
    Choice(&'static [&'static str]),
    Text,
}

struct Known {
    id: &'static str,
    section: &'static str,
    /// The messages that read and write its document.
    commands: (u32, u32),
    /// What is detected, in the documents that are for one thing each.
    ai: Option<&'static str>,
    /// Where it is in the document.
    path: &'static str,
    allowed: Allowed,
}

macro_rules! known {
    ($($section:literal { $($id:literal: $get:literal, $set:literal, $path:literal, $allowed:expr;)* })*) => {
        &[$($(Known {
            id: $id, section: $section, commands: ($get, $set), ai: None, path: $path, allowed: $allowed,
        },)*)*]
    };
}

use Allowed::{Backwards, Choice, OnOff, Range, Text, Words};

const KNOWN: &[Known] = known! {
    "image" {
        "bright": 26, 25, "VideoInput/bright", Range(0, 255);
        "contrast": 26, 25, "VideoInput/contrast", Range(0, 255);
        "saturation": 26, 25, "VideoInput/saturation", Range(0, 255);
        "hue": 26, 25, "VideoInput/hue", Range(0, 255);
        "sharpen": 26, 25, "VideoInput/sharpen", Range(0, 255);
        "day_night": 26, 25, "DayNight/mode", Choice(&["auto", "color", "blackAndWhite"]);
        "day_night_threshold": 296, 297, "cur", Range(0, 100);
        "exposure": 26, 25, "Exposure/mode", Choice(&["auto", "lownoise", "anti-smearing", "manual"]);
        "hdr": 26, 25, "hdrSwitch", OnOff;
        "name": 44, 45, "OsdChannelName/name", Text;
        "show_name": 44, 45, "OsdChannelName/enable", OnOff;
        "show_time": 44, 45, "OsdDatetime/enable", OnOff;
        "privacy_mask": 52, 53, "Shelter/enable", OnOff;
    }
    "light" {
        "infrared": 208, 209, "state", Words("auto", "close");
        "infrared_brightness": 208, 209, "IRLedBrightness", Range(0, 100);
        "status_led": 208, 209, "lightState", Words("open", "close");
        "bell_led": 208, 209, "doorbellLightState", Choice(&["auto", "open", "close", "keepOff"]);
        "spotlight_mode": 289, 290, "alarmMode", Choice(&["0", "1", "2", "3", "4", "5"]);
        "spotlight_brightness": 289, 290, "brightness_cur", Range(1, 100);
        "spotlight_alarm_seconds": 289, 290, "duration", Range(1, 600);
        "spotlight_alarm": 289, 290, "alarmLightEnabledSL", OnOff;
        "spotlight_alarm_mode": 289, 290, "alarmLightModeSL", Choice(&["keepOn", "flicker"]);
        "spotlight_alarm_brightness": 289, 290, "brightnessAlarmSL", Range(1, 100);
        "spotlight_warmth": 289, 290, "newColorTemperature", Range(0, 100);
    }
    "sound" {
        "record_sound": 56, 57, "mainStream/audio", OnOff;
        "volume": 264, 265, "volume", Range(0, 100);
        "talk_volume": 264, 265, "talkAndReplyVolume", Range(0, 100);
        "bell_volume": 264, 265, "visitorVolume", Range(0, 100);
        "bell_loudspeaker": 264, 265, "visitorLoudspeaker", OnOff;
        "warning_before_siren": 264, 265, "preAlarm", OnOff;
    }
    "detector" {
        "motion_sensitivity": 46, 47, "sensInfoNew/sensitivityDefault", Backwards(1, 50);
    }
    "detection" {
        "infrared_sensor": 212, 213, "enable", OnOff;
        "infrared_sensor_sensitivity": 212, 213, "sensiValue", Range(1, 100);
        "fewer_false_alarms": 212, 213, "reduceFalseAlarm", OnOff;
        "cry_sensitivity": 299, 300, "cryDetectLevel", Range(1, 5);
    }
    "tracking" {
        "tracking": 299, 300, "smartTrack", OnOff;
        "tracking_back_after_lost": 299, 300, "smartTrackObjectDisappearDelay", Range(1, 300);
        "tracking_back_after_still": 299, 300, "smartTrackObjectStopDelay", Range(1, 300);
    }
    "recording" {
        "recording_after_seconds": 54, 55, "recordDelayTime", Range(8, 120);
        "recording_file_minutes": 54, 55, "packageTime", Range(5, 60);
        "overwrite": 54, 55, "cycle", OnOff;
        "pre_recording": 594, 595, "enable", OnOff;
        "pre_recording_seconds": 594, 595, "preTime", Range(2, 10);
        "pre_recording_battery": 594, 595, "value", Range(0, 100);
        "ftp": 70, 71, "enable", OnOff;
    }
    "battery" {
        "battery_mode": 626, 627, "batteryModeStr", Choice(&[
            "balancedMoniteringMode", "optimizedMoniteringMode", "AIDelayMode", "preRecordMode", "lowFpsRecordMode", "diyMode",
        ]);
    }
    "access" {
        "rtsp": 37, 36, "RtspPort/enable", OnOff;
        "onvif": 37, 36, "OnvifPort/enable", OnOff;
        "rtmp": 37, 36, "RtmpPort/enable", OnOff;
        "http": 37, 36, "HttpPort/enable", OnOff;
        "https": 37, 36, "HttpsPort/enable", OnOff;
    }
};

const DETECTED: [(&str, &str, &str); 5] = [
    ("people", "people_sensitivity", "people_seconds"),
    ("vehicle", "vehicle_sensitivity", "vehicle_seconds"),
    ("dog_cat", "animal_sensitivity", "animal_seconds"),
    ("face", "face_sensitivity", "face_seconds"),
    ("package", "package_sensitivity", "package_seconds"),
];

fn all_known() -> impl Iterator<Item = Known> {
    let copy = |k: &Known| Known { ..*k };
    let detected = DETECTED.iter().flat_map(|&(ai, sensitivity, seconds)| {
        let known =
            |id, path, allowed| Known { id, section: "detector", commands: (342, 343), ai: Some(ai), path, allowed };
        [known(sensitivity, "sensitivity", Range(0, 100)), known(seconds, "stayTime", Range(0, 8))]
    });
    KNOWN.iter().map(copy).chain(detected)
}

impl Known {
    /// The ports are of the whole device.
    fn channel(&self, channel: u8) -> Option<u8> {
        (self.commands.0 != cmd::PORTS).then_some(channel)
    }

    fn question(&self, channel: u8) -> String {
        self.ai.map_or_else(String::new, |ai| {
            xml::body("AiDetectCfg", &format!("<chn>{channel}</chn>\n<type>{ai}</type>"))
        })
    }

    fn read(&self, document: &Element) -> Option<Setting> {
        let place = self.path.split('/').try_fold(document, |e, name| e.find(name))?;
        let value = match self.allowed {
            Words(on, _) => u8::from(place.text == on).to_string(),
            Backwards(from, to) => (from + to - place.text.parse::<i32>().ok()?).to_string(),
            _ if place.text.is_empty() && !matches!(self.allowed, Text) => return None,
            _ => place.text.clone(),
        };
        let kind = match self.allowed {
            OnOff | Words(..) => Kind::OnOff,
            Range(from, to) => {
                // Better what the camera says of itself, if it does.
                let number = |name| document.number::<i32>(name);
                match (number("min"), number("max")) {
                    (Some(from), Some(to)) if from < to => Kind::Range(from, to),
                    _ => Kind::Range(from, to),
                }
            }
            Backwards(from, to) => Kind::Range(from, to),
            Choice(all) => {
                let mut all: Vec<_> = all.iter().map(|&c| c.to_owned()).collect();
                if !all.contains(&value) {
                    all.push(value.clone());
                }
                Kind::Choice(all)
            }
            Text => Kind::Text,
        };
        Some(Setting { id: self.id.into(), section: self.section.into(), kind, value })
    }

    fn write(&self, document: &mut Element, value: &str) -> bool {
        let good = self.read(document).is_some_and(|now| match &now.kind {
            Kind::OnOff => matches!(value, "0" | "1"),
            Kind::Range(from, to) => value.parse().is_ok_and(|v: i32| (*from..=*to).contains(&v)),
            Kind::Choice(all) => all.iter().any(|c| c == value),
            Kind::Text => value.chars().count() <= 31 && !value.contains(char::is_control),
        });
        let place = self.path.split('/').try_fold(document, |e, name| e.find_mut(name));
        let (true, Some(place)) = (good, place) else { return false };
        place.text = match self.allowed {
            Words(on, off) => if value == "1" { on } else { off }.to_owned(),
            Backwards(from, to) => {
                value.parse().map_or_else(|_| place.text.clone(), |v: i32| (from + to - v).to_string())
            }
            _ => value.to_owned(),
        };
        true
    }
}

impl Camera {
    /// Every setting that the camera has, of those that are known.
    pub async fn settings(&self, channel: u8) -> Result<Vec<Setting>, Error> {
        let mut settings = Vec::new();
        // Many are in the same document, which is only asked once.
        let mut read = HashMap::new();
        for known in all_known() {
            let which = (known.commands.0, known.ai);
            if let Entry::Vacant(place) = read.entry(which) {
                let document = match self.ask(which.0, known.channel(channel), &known.question(channel)).await {
                    Ok(d) => Some(d),
                    Err(e @ (Error::Connection(_) | Error::Timeout)) if self.is_closed() => return Err(e),
                    Err(_) => None,
                };
                place.insert(document);
            }
            settings.extend(read[&which].as_ref().and_then(|d| known.read(d)));
        }
        Ok(settings)
    }

    /// Changes a setting.
    pub async fn set(&self, channel: u8, id: &str, value: &str) -> Result<(), Error> {
        let known = all_known().find(|k| k.id == id).ok_or(Error::Unsupported)?;
        let (get, set) = known.commands;
        let of = known.channel(channel);
        let mut document = self.ask(get, of, &known.question(channel)).await?;
        if !known.write(&mut document, value) {
            return Err(Error::Unsupported);
        }
        let whole = match (set, known.path.split_once('/')) {
            // Only what changes, so that no other port moves.
            (cmd::SET_PORTS, Some((port, name))) => xml::body(port, &format!("<{name}>{value}</{name}>")),
            _ => document.document(),
        };
        self.ask(set, of, &whole).await.map(drop)
    }

    /// The qualities that each stream can have: main and sub.
    pub async fn qualities(&self, channel: u8) -> Result<[Vec<Encoding>; 2], Error> {
        let document = self.ask(cmd::STREAMS, Some(channel), "").await?;
        let mut qualities = [Vec::new(), Vec::new()];
        for table in document.all("encodeTable") {
            let to = match table.get("type") {
                Some("mainStream") => &mut qualities[0],
                Some("subStream") => &mut qualities[1],
                _ => continue,
            };
            let list = |name: &str| -> Vec<u32> {
                let text = table.get(name).unwrap_or("");
                text.split(',').filter_map(|n| n.trim().parse().ok()).collect()
            };
            let (Some(width), Some(height)) = (table.number("width"), table.number("height")) else { continue };
            for &fps in &list("framerateTable") {
                for &kbps in &list("bitrateTable") {
                    let one = Encoding { width, height, fps, kbps, codec: VideoCodec::H264, audio: false };
                    if !to.contains(&one) {
                        to.push(one);
                    }
                }
            }
        }
        Ok(qualities)
    }

    /// Sets the size, the pictures per second and the bitrate of a stream. The rest stays as it was.
    pub async fn set_quality(&self, channel: u8, quality: crate::Quality, to: &Encoding) -> Result<(), Error> {
        let stream = quality.stream_type();
        self.change((cmd::ENCODING, cmd::SET_ENCODING), channel, |d| {
            let Some(s) = d.find_mut(stream) else { return false };
            let values = [("width", to.width), ("height", to.height), ("frame", to.fps), ("bitRate", to.kbps)];
            values.iter().all(|(name, value)| s.set(name, value))
        })
        .await
    }
}

/// How a camera is doing. What it does not say is not there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    /// Percent of battery.
    pub battery: Option<u8>,
    /// Whether it is charging.
    pub charging: Option<bool>,
    /// The signal of the Wi-Fi, from 0 to 4, or in dBm if it is negative.
    pub wifi: Option<i32>,
    /// Megabytes of the card or the disks, and those that are free.
    pub disk: Option<(u64, u64)>,
    /// Whether its maker has a newer program for it.
    pub update: Option<bool>,
}

impl Camera {
    /// How it is doing.
    pub async fn health(&self, channel: u8) -> Health {
        let battery = self.ask(cmd::BATTERY, Some(channel), "").await.ok();
        let wifi = self.ask(cmd::WIFI_SIGNAL, Some(channel), "").await.ok();
        let disks = self.ask(cmd::DISKS, None, "").await.ok();
        let firmware = self.ask(cmd::NEW_FIRMWARE, None, "").await.ok();
        let disk = disks.and_then(|d| {
            let of = |d: &Element, g, m| d.number::<u64>(g).unwrap_or(0) * 1000 + d.number::<u64>(m).unwrap_or(0);
            let all = d.all("HddInfo");
            let sum = |g, m| all.iter().map(|d| of(d, g, m)).sum::<u64>();
            (!all.is_empty()).then(|| (sum("capacity", "capacityM"), sum("remainSize", "remainSizeM")))
        });
        Health {
            battery: battery.as_ref().and_then(|b| b.number("batteryPercent")),
            charging: battery.as_ref().and_then(|b| Some(b.get("chargeStatus")?.starts_with("charging"))),
            wifi: wifi.and_then(|w| w.number("signal")),
            disk,
            update: firmware.and_then(|f| Some(f.number::<u8>("hasNewFirmware")? != 0)),
        }
    }

    /// Starts the device again. It takes about a minute.
    pub async fn reboot(&self) -> Result<(), Error> {
        self.ask(cmd::REBOOT, None, "").await.map(drop)
    }

    /// Lets the device get the new program of its maker and put it.
    pub async fn update(&self) -> Result<(), Error> {
        self.ask(cmd::UPDATE, None, &xml::body("OnlineUpdate", "<needUpdate>1</needUpdate>")).await.map(drop)
    }

    /// Puts the clock of the device.
    pub async fn set_clock(&self, now: crate::Moment) -> Result<(), Error> {
        let mut document = self.ask(cmd::TIME, None, "").await?;
        let ((y, m, d), (h, min, s)) = (now.date, now.time);
        let small = [("month", m), ("day", d), ("hour", h), ("minute", min), ("second", s)];
        if !document.set("year", y) || !small.iter().all(|(name, value)| document.set(name, value)) {
            return Err(Error::Unsupported);
        }
        self.ask(cmd::SET_TIME, None, &document.document()).await.map(drop)
    }

    /// The things that it can say by itself: their numbers and names.
    pub async fn replies(&self, channel: u8) -> Result<Vec<(u32, String)>, Error> {
        let document = self.ask(cmd::REPLIES, Some(channel), "").await?;
        let reply = |f: &Element| Some((f.number("id")?, f.get("fileName")?.to_owned()));
        Ok(document.all("audioFileInfo").into_iter().filter_map(reply).collect())
    }

    /// Says one of them.
    pub async fn reply(&self, channel: u8, id: u32) -> Result<(), Error> {
        let inside = format!("<channelId>{channel}</channelId>\n<id>{id}</id>\n<timeout>0</timeout>");
        self.ask(cmd::REPLY, Some(channel), &xml::body("audioFileInfo", &inside)).await.map(drop)
    }
}
