//! Cameras that move, and those with zoom.

use serde::{Deserialize, Serialize};

use crate::xml;
use crate::{Camera, Error, cmd};

/// Where to turn. It goes on until told to stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum Turn {
    Stop,
    Left,
    Right,
    Up,
    Down,
    LeftUp,
    LeftDown,
    RightUp,
    RightDown,
    ZoomIn,
    ZoomOut,
    FocusNear,
    FocusFar,
    /// All around, by itself.
    Around,
}

/// A place that the camera remembers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preset {
    /// Its number.
    pub id: u8,
    /// Its name.
    pub name: String,
}

impl Camera {
    /// Turns, or stops. The speed goes from 1 to 64.
    pub async fn turn_to(&self, channel: u8, turn: Turn, speed: u8) -> Result<(), Error> {
        let word = match turn {
            Turn::Stop => "stop",
            Turn::Left => "left",
            Turn::Right => "right",
            Turn::Up => "up",
            Turn::Down => "down",
            Turn::LeftUp => "leftUp",
            Turn::LeftDown => "leftDown",
            Turn::RightUp => "rightUp",
            Turn::RightDown => "rightDown",
            Turn::ZoomIn => "zoomInc",
            Turn::ZoomOut => "zoomDec",
            Turn::FocusNear => "focusDec",
            Turn::FocusFar => "focusInc",
            Turn::Around => "auto",
        };
        let speed = speed.clamp(1, 64);
        let inside = format!("<channelId>{channel}</channelId>\n<command>{word}</command>\n<speed>{speed}</speed>");
        self.ask(cmd::PTZ, Some(channel), &xml::body("PtzControl", &inside)).await.map(drop)
    }

    /// The places it remembers.
    pub async fn presets(&self, channel: u8) -> Result<Vec<Preset>, Error> {
        let document = self.ask(cmd::PRESETS, Some(channel), "").await?;
        let preset = |p: &xml::Element| Some(Preset { id: p.number("id")?, name: p.get("name")?.to_owned() });
        Ok(document.all("preset").into_iter().filter_map(preset).collect())
    }

    /// Goes to a place.
    pub async fn go_to(&self, channel: u8, preset: u8) -> Result<(), Error> {
        self.preset(channel, preset, "toPos", "").await
    }

    /// Remembers where it looks now.
    pub async fn save_preset(&self, channel: u8, preset: &Preset) -> Result<(), Error> {
        self.preset(channel, preset.id, "setPos", &format!("\n<name>{}</name>", xml::escape(&preset.name))).await
    }

    /// Forgets a place.
    pub async fn forget_preset(&self, channel: u8, preset: u8) -> Result<(), Error> {
        self.preset(channel, preset, "delPos", "").await
    }

    async fn preset(&self, channel: u8, id: u8, word: &str, more: &str) -> Result<(), Error> {
        let inside = format!(
            "<channelId>{channel}</channelId>\n<presetList>\n<preset>\n<id>{id}</id>\n<command>{word}</command>{more}\n\
             </preset>\n</presetList>"
        );
        self.ask(cmd::PTZ_PRESET, Some(channel), &xml::body("PtzPreset", &inside)).await.map(drop)
    }

    /// The zoom: where it is, and from where to where it goes.
    pub async fn zoom(&self, channel: u8) -> Result<(u32, u32, u32), Error> {
        let document = self.ask(cmd::ZOOM, Some(channel), "").await?;
        let zoom = document.find("zoom").ok_or(Error::Unsupported)?;
        let number = |name| zoom.number(name).ok_or(Error::Unsupported);
        Ok((number("curPos")?, number("minPos")?, number("maxPos")?))
    }

    /// Puts the zoom somewhere.
    pub async fn set_zoom(&self, channel: u8, to: u32) -> Result<(), Error> {
        let inside = format!("<channelId>{channel}</channelId>\n<command>zoomPos</command>\n<movePos>{to}</movePos>");
        self.ask(cmd::SET_ZOOM, Some(channel), &xml::body("StartZoomFocus", &inside)).await.map(drop)
    }
}
