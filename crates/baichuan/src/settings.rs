//! What can be read and changed in a camera.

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
}

impl Switch {
    /// All of them.
    pub const ALL: [Self; 4] = [Self::SirenOnAlarm, Self::Email, Self::Push, Self::Recording];

    fn commands(self) -> (u32, u32) {
        match self {
            Self::SirenOnAlarm => (cmd::SIREN_ON_ALARM, cmd::SET_SIREN_ON_ALARM),
            Self::Email => (cmd::EMAIL, cmd::SET_EMAIL),
            Self::Push => (cmd::PUSH, cmd::SET_PUSH),
            Self::Recording => (cmd::RECORDING, cmd::SET_RECORDING),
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
        document.number::<u8>("enable").map(|e| e != 0).ok_or(Error::Unsupported)
    }

    /// Puts a setting on or off.
    pub async fn turn(&self, channel: u8, what: Switch, on: bool) -> Result<(), Error> {
        self.change(what.commands(), channel, |d| d.set("enable", u8::from(on))).await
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
