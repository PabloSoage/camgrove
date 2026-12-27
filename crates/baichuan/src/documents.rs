//! The settings as the camera keeps them, for what has no page of its own: every value of a document can
//! be read and changed. Also the chimes and the scenes.

use serde::{Deserialize, Serialize};

use crate::detection::{close_tables, open_tables};
use crate::xml::{self, Element};
use crate::{Camera, Error, cmd};

/// How long to wait to know whether there is a document.
const PROBE: std::time::Duration = std::time::Duration::from_secs(4);

/// A document of settings.
pub(crate) struct Document {
    pub name: &'static str,
    pub get: u32,
    /// The message that writes it. Without it, it can only be read.
    pub set: Option<u32>,
    /// Of the whole device, and not of a camera.
    device: bool,
}

macro_rules! documents {
    ($($name:literal: $get:literal, $set:expr, $device:literal;)*) => {
        &[$(Document { name: $name, get: $get, set: $set, device: $device }),*]
    };
}

pub(crate) const DOCUMENTS: &[Document] = documents! {
    "email": 217, Some(216), false;
    "push": 219, Some(218), false;
    "siren_on_alarm": 232, Some(231), false;
    "recording": 81, Some(82), false;
    "recording_options": 54, Some(55), false;
    "pre_recording": 594, Some(595), false;
    "ftp_server": 68, Some(69), false;
    "wifi": 116, Some(117), false;
    "ftp": 70, Some(71), false;
    "quality": 56, Some(57), false;
    "image": 26, Some(25), false;
    "text_in_video": 44, Some(45), false;
    "privacy_zones": 52, Some(53), false;
    "lights": 208, Some(209), false;
    "spotlight": 289, Some(290), false;
    "sound": 264, Some(265), false;
    "motion": 46, Some(47), false;
    "infrared_sensor": 212, Some(213), false;
    "tracking": 299, Some(300), false;
    "crossline": 527, Some(528), false;
    "intrusion": 529, Some(530), false;
    "loitering": 531, Some(532), false;
    "left_object": 549, Some(550), false;
    "taken_object": 551, Some(552), false;
    "other_objects": 628, Some(629), false;
    "battery_mode": 626, Some(627), false;
    "powered_mode": 771, Some(772), false;
    "webhook": 806, Some(807), true;
    "clock": 104, Some(105), true;
    "mail_server": 42, Some(43), false;
    "nas_share": 301, Some(302), false;
    "buzzer": 306, Some(307), false;
    "cloud": 234, Some(235), false;
    "video_lost": 50, Some(51), false;
    "camera_hidden": 48, Some(49), false;
    "push_options": 363, Some(364), false;
    "auto_reply": 427, Some(428), false;
    "turn_limits": 434, Some(435), false;
    "tracking_schedule": 436, Some(437), false;
    "less_noise": 439, Some(440), false;
    "fisheye": 443, Some(444), false;
    "power": 451, Some(452), false;
    "focus": 453, Some(454), false;
    "photo_series": 479, Some(480), false;
    "motion_timelapse": 520, Some(521), false;
    "third_party_cloud": 543, Some(544), false;
    "patrols": 64, Some(20), false;
    "phone_tracking": 571, Some(572), false;
    "timelapse": 576, Some(577), false;
    "gps": 583, Some(584), false;
    "power_output": 617, Some(618), false;
    "infrared_directions": 694, Some(695), false;
    "wake_log": 703, Some(704), false;
    "alarm_scene": 733, Some(734), false;
    "better_detection": 739, Some(740), false;
    "event_recording": 655, Some(656), false;
    "network": 76, Some(77), false;
    "clock_server": 38, Some(39), true;
    "domain_name": 40, Some(41), true;
    "router_ports": 97, Some(98), true;
    "summer_time": 106, Some(107), true;
    "automatic_updates": 195, Some(196), false;
    "login_at_start": 118, Some(119), false;
    "ports": 37, None, true;
};

impl Document {
    /// What has to be said to read it. Most need nothing.
    fn question(&self) -> String {
        match self.get {
            68 => xml::body("Ftp", "<bNameEncrypt>0</bNameEncrypt>"),
            116 => xml::body("Wifi", "<scanAp>0</scanAp>"),
            _ => String::new(),
        }
    }
}

/// A value of a document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
    /// Where it is: the names of the elements, with a number when there are many of the same name.
    pub path: String,
    /// What it has.
    pub value: String,
}

/// Goes through every value of a document, with its place.
fn visit(element: &mut Element, path: &str, with: &mut impl FnMut(&str, &mut String)) {
    if element.children.is_empty() {
        return with(path, &mut element.text);
    }
    let names: Vec<String> = element.children.iter().map(|c| c.name.clone()).collect();
    for (i, child) in element.children.iter_mut().enumerate() {
        let same = |n: &[String]| n.iter().filter(|n| **n == names[i]).count();
        let number = if same(&names) > 1 { format!("[{}]", same(&names[..i]) + 1) } else { String::new() };
        let slash = if path.is_empty() { "" } else { "/" };
        visit(child, &format!("{path}{slash}{}{number}", names[i]), with);
    }
}

/// Puts these values in their places. False if a place is not there.
fn put(document: &mut Element, fields: &[Field]) -> bool {
    let mut left = fields.len();
    visit(document, "", &mut |path, text| {
        if let Some(f) = fields.iter().find(|f| f.path == path) {
            text.clone_from(&f.value);
            left = left.saturating_sub(1);
        }
    });
    left == 0
}

impl Camera {
    /// The names of the documents that this camera has. Those that end in `*` can only be read.
    pub async fn documents(&self, channel: u8) -> Vec<String> {
        // Some at a time: it is a small computer, and it may say nothing to what it does not know.
        let turns = std::sync::Arc::new(tokio::sync::Semaphore::new(8));
        let mut all = tokio::task::JoinSet::new();
        for (n, d) in DOCUMENTS.iter().enumerate() {
            let (camera, turns) = (self.clone(), turns.clone());
            all.spawn(async move {
                let _turn = turns.acquire().await;
                let read = tokio::time::timeout(PROBE, camera.document(channel, d.name)).await;
                matches!(read, Ok(Ok(fields)) if fields.len() > 1).then_some(n)
            });
        }
        let mut here: Vec<usize> = all.join_all().await.into_iter().flatten().collect();
        here.sort_unstable();
        here.iter()
            .map(|n| &DOCUMENTS[*n])
            .map(|d| format!("{}{}", d.name, if d.set.is_some() { "" } else { "*" }))
            .collect()
    }

    /// Every value of a document.
    pub async fn document(&self, channel: u8, name: &str) -> Result<Vec<Field>, Error> {
        let known = DOCUMENTS.iter().find(|d| d.name == name).ok_or(Error::Unsupported)?;
        let mut document = self.ask(known.get, (!known.device).then_some(channel), &known.question()).await?;
        open_tables(&mut document);
        let mut fields = Vec::new();
        visit(&mut document, "", &mut |path, value| {
            fields.push(Field { path: path.to_owned(), value: value.clone() });
        });
        Ok(fields)
    }

    /// Changes some values of a document. The others stay as they are.
    pub async fn set_document(&self, channel: u8, name: &str, fields: &[Field]) -> Result<(), Error> {
        let known = DOCUMENTS.iter().find(|d| d.name == name).ok_or(Error::Unsupported)?;
        let set = known.set.ok_or(Error::Unsupported)?;
        let channel = (!known.device).then_some(channel);
        let mut document = self.ask(known.get, channel, &known.question()).await?;
        let before = document.clone();
        // The squares of a zone are many.
        if fields.iter().any(|f| f.value.len() > 1 << 16 || f.value.contains('\0')) || !put(&mut document, fields) {
            return Err(Error::Unsupported);
        }
        close_tables(&mut document, &before);
        // The zones and lines say what is being done with them.
        document.set("op", "modify");
        self.ask(set, channel, &document.document()).await.map(drop)
    }
}

/// A chime that is paired with a doorbell or a hub.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chime {
    /// Its number.
    pub id: u32,
    /// Its name.
    pub name: String,
    /// Whether it is there.
    pub online: bool,
    /// From 0 to 4.
    pub volume: u8,
    /// Its light.
    pub led: bool,
    /// What makes it sound, whether it does, and with which tune.
    pub sounds: Vec<(String, bool, i32)>,
}

impl Camera {
    async fn chime(&self, channel: u8, id: u32, order: &str, more: &str) -> Result<Element, Error> {
        let inside = format!("<opt>{order}</opt>\n<id>{id}</id>{more}");
        self.ask(cmd::CHIME, Some(channel), &xml::body("dingdongDeviceOpt", &inside)).await
    }

    /// The chimes.
    pub async fn chimes(&self, channel: u8) -> Result<Vec<Chime>, Error> {
        let list = self.ask(cmd::CHIMES, Some(channel), "").await?;
        let sounds = self.ask(cmd::CHIME_SOUNDS, Some(channel), "").await.unwrap_or_default();
        let mut chimes = Vec::new();
        for one in list.all("dingdongDeviceInfo") {
            let Some(id) = one.number("id") else { continue };
            let online = one.number::<u8>("netstate").or_else(|| one.number("netState")).is_some_and(|n| n != 0);
            let more = if online { self.chime(channel, id, "getParam", "").await.ok() } else { None };
            let of = sounds.all("deviceCfg").into_iter().find(|d| d.number("id") == Some(id));
            let sound = |s: &Element| {
                Some((s.get("type")?.to_owned(), s.number::<u8>("valid")? != 0, s.number("musicId").unwrap_or(-1)))
            };
            chimes.push(Chime {
                id,
                name: one.get("name").unwrap_or_default().to_owned(),
                online,
                volume: more.as_ref().and_then(|m| m.number("volLevel")).unwrap_or(0),
                led: more.as_ref().and_then(|m| m.number::<u8>("ledState")).is_some_and(|l| l != 0),
                sounds: of.map(|o| o.all("alarminCfg").into_iter().filter_map(sound).collect()).unwrap_or_default(),
            });
        }
        Ok(chimes)
    }

    /// Leaves a chime like this. Only what is different is sent.
    pub async fn set_chime(&self, channel: u8, chime: &Chime) -> Result<(), Error> {
        let all = self.chimes(channel).await?;
        let old = all.iter().find(|c| c.id == chime.id).ok_or(Error::Unsupported)?;
        if (&old.name, old.volume, old.led) != (&chime.name, chime.volume, chime.led) {
            let more = format!(
                "\n<volLevel>{}</volLevel>\n<ledState>{}</ledState>\n<name>{}</name>",
                chime.volume.min(4),
                u8::from(chime.led),
                xml::escape(&chime.name)
            );
            self.chime(channel, chime.id, "setParam", &more).await?;
        }
        for (what, on, tune) in chime.sounds.iter().filter(|s| !old.sounds.contains(s)) {
            let inside = format!(
                "<deviceCfg>\n<id>{}</id>\n<alarminCfg>\n<valid>{}</valid>\n<musicId>{tune}</musicId>\n\
                 <type>{}</type>\n</alarminCfg>\n</deviceCfg>",
                chime.id,
                u8::from(*on),
                xml::escape(what)
            );
            self.ask(cmd::SET_CHIME_SOUNDS, Some(channel), &xml::body("dingdongCfg", &inside)).await?;
        }
        Ok(())
    }

    /// Makes a chime sound with a tune, from 0 to 9.
    pub async fn ring(&self, channel: u8, chime: u32, tune: i32) -> Result<(), Error> {
        self.chime(channel, chime, "ringWithMusic", &format!("\n<musicId>{tune}</musicId>")).await.map(drop)
    }

    /// Silences a chime for some seconds. With 0 it sounds again.
    pub async fn silence_chime(&self, channel: u8, chime: u32, seconds: u32) -> Result<(), Error> {
        let inside = format!("<id>{chime}</id>\n<time>{seconds}</time>\n<type>63</type>");
        self.ask(cmd::SILENCE_CHIME, Some(channel), &xml::body("dingdongSilentMode", &inside)).await.map(drop)
    }

    /// The scenes of a hub of the maker, and which one is on.
    pub async fn scenes(&self) -> Result<(Option<u32>, Vec<(u32, String)>), Error> {
        let list = self.ask(cmd::SCENES, None, "").await?;
        let mut scenes = Vec::new();
        for id in list.all("id").into_iter().filter_map(|i| i.text.parse::<u32>().ok()) {
            let one = self.ask(cmd::SCENE, None, &xml::body("sceneCfg", &format!("<id>{id}</id>"))).await?;
            if one.number::<u8>("valid") == Some(1) {
                scenes.push((id, one.get("name").unwrap_or_default().to_owned()));
            }
        }
        let now = self.ask(cmd::SCENE_NOW, None, "").await?;
        let on = now.number::<u8>("enable") == Some(1);
        Ok((now.number("curSceneId").filter(|_| on), scenes))
    }

    /// Puts a scene, or none.
    pub async fn set_scene(&self, scene: Option<u32>) -> Result<(), Error> {
        let inside = scene.map_or_else(
            || "<enable>0</enable>".to_owned(),
            |id| format!("<enable>1</enable>\n<curSceneId>{id}</curSceneId>"),
        );
        self.ask(cmd::SET_SCENE, None, &xml::body("sceneModeCfg", &inside)).await.map(drop)
    }

    /// Where a camera that moves goes back to: whether it does, and after how many seconds.
    pub async fn watch_point(&self, channel: u8) -> Result<(bool, u32), Error> {
        let document = self.ask(cmd::WATCH_POINT, Some(channel), "").await?;
        let on = document.number::<u8>("benable").ok_or(Error::Unsupported)?;
        Ok((on != 0, document.number("timeout").unwrap_or(60)))
    }

    /// Whether it goes back by itself to its watch point, and when. With `here`, the point is where it looks now.
    pub async fn set_watch_point(&self, channel: u8, on: bool, seconds: u32, here: bool) -> Result<(), Error> {
        let inside = format!(
            "<channelId>{channel}</channelId>\n<benable>{}</benable>\n<command>setGrd</command>\n\
             <timeout>{seconds}</timeout>\n<needSetPos>{}</needSetPos>\n<imageName></imageName>",
            u8::from(on),
            u8::from(here)
        );
        self.ask(cmd::SET_WATCH_POINT, Some(channel), &xml::body("PtzGuard", &inside)).await.map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_value_has_its_place() {
        let mut d = Element::parse("<body><A><x>1</x><b><y>2</y></b><b><y>3</y></b></A></body>").unwrap();
        let mut seen = Vec::new();
        visit(&mut d, "", &mut |p, v| seen.push(format!("{p}={v}")));
        assert_eq!(seen, ["A/x=1", "A/b[1]/y=2", "A/b[2]/y=3"]);
        let field = |path: &str| Field { path: path.into(), value: "9".into() };
        assert!(put(&mut d, &[field("A/b[2]/y")]));
        assert_eq!(d.all("y")[1].text, "9");
        assert!(!put(&mut d, &[field("A/b/y")]));
    }
}
