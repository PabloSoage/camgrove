//! The parts of the picture that a camera covers, so that nobody sees them, live or recorded.

use serde::{Deserialize, Serialize};

use crate::xml::Element;
use crate::{Camera, Error};

const GET: u32 = 52;
const SET: u32 = 53;
/// How many a camera takes, unless it says so.
const MOST: u8 = 4;
/// The size of the picture that the areas are measured in. The camera is told it with each one.
const WHOLE: u16 = 1000;

/// A part of the picture, in thousandths of its width and of its height.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Area {
    /// From the left.
    pub x: u16,
    /// From the top.
    pub y: u16,
    /// How wide.
    pub width: u16,
    /// How high.
    pub height: u16,
}

/// What a camera covers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hidden {
    /// Whether it covers them.
    pub on: bool,
    /// How many there can be. None in the cameras that turn and take them where they look: those only go on and off.
    pub most: u8,
    /// Which ones.
    pub areas: Vec<Area>,
}

/// Each number has two: what is measured above, and the size of the whole picture below.
fn part(both: u32) -> Option<u16> {
    let (value, whole) = (both >> 16, both & 0xffff);
    (whole != 0).then(|| ((value * u32::from(WHOLE) + whole / 2) / whole).min(WHOLE.into()) as u16)
}

fn area(of: &Element) -> Option<Area> {
    let n = |name| part(of.number(name)?);
    let area = Area { x: n("topLeftX")?, y: n("topLeftY")?, width: n("width")?, height: n("height")? };
    (of.number::<u8>("enable") != Some(0) && area.width > 0 && area.height > 0).then_some(area)
}

fn is_list(e: &Element) -> bool {
    e.name.eq_ignore_ascii_case("shelterList")
}

fn read(document: &Element) -> Option<Hidden> {
    let all = document.find("Shelter")?;
    // Those that turn keep each one with where the camera was looking.
    let turns = all.number::<u8>("maxTrackShelterNum").is_some_and(|n| n > 0)
        || all.number::<u8>("trackEnable") == Some(1)
        || all.find("trackShelterList").is_some_and(|l| !l.children.is_empty());
    let list = all.children.iter().find(|c| is_list(c));
    Some(Hidden {
        on: all.number::<u8>("enable")? != 0,
        most: if turns { 0 } else { all.number("maxNum").filter(|n| (1..=16).contains(n)).unwrap_or(MOST) },
        areas: list.iter().flat_map(|l| &l.children).filter_map(area).collect(),
    })
}

fn with(name: &str, text: impl ToString) -> Element {
    Element { text: text.to_string(), ..Element::new(name) }
}

fn write(document: &mut Element, to: &Hidden) -> bool {
    let Some(all) = document.find_mut("Shelter") else { return false };
    if to.most > 0 {
        let mut list = Element::new("ShelterList");
        for i in 0..usize::from(to.most) {
            let mut one = Element::new("Shelter");
            one.children = vec![with("id", i), with("enable", u8::from(i < to.areas.len()))];
            if let Some(a) = to.areas.get(i) {
                let all = [("topLeftX", a.x), ("topLeftY", a.y), ("width", a.width), ("height", a.height)];
                let both = |n: u16| u32::from(n) << 16 | u32::from(WHOLE);
                one.children.extend(all.map(|(name, n)| with(name, both(n))));
            }
            list.children.push(one);
        }
        let at = all.children.iter().position(is_list).unwrap_or(all.children.len());
        all.children.retain(|c| !is_list(c));
        all.children.insert(at, list);
    }
    // Its own, which is before those of the list.
    let own = all.children.iter_mut().find(|c| c.name == "enable");
    own.map(|e| e.text = u8::from(to.on).to_string()).is_some()
}

impl Camera {
    /// What it covers.
    pub async fn hidden(&self, channel: u8) -> Result<Hidden, Error> {
        read(&self.ask(GET, Some(channel), "").await?).ok_or(Error::Unsupported)
    }

    /// Covers these and no others.
    pub async fn set_hidden(&self, channel: u8, to: &Hidden) -> Result<(), Error> {
        let mut document = self.ask(GET, Some(channel), "").await?;
        let now = read(&document).ok_or(Error::Unsupported)?;
        let inside = |a: &Area| {
            a.width > 0 && a.height > 0 && a.x.saturating_add(a.width) <= WHOLE && a.y.saturating_add(a.height) <= WHOLE
        };
        if to.areas.len() > now.most.into() || !to.areas.iter().all(inside) {
            return Err(Error::Unsupported);
        }
        let to = Hidden { most: now.most, ..to.clone() };
        if to == now {
            return Ok(());
        }
        if !write(&mut document, &to) {
            return Err(Error::Unsupported);
        }
        self.ask(SET, Some(channel), &document.document()).await.map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_number_has_two() {
        // Half of a picture of 1280, and the third of one of 720.
        assert_eq!(part(640 << 16 | 1280), Some(500));
        assert_eq!(part(240 << 16 | 720), Some(333));
        assert_eq!(part(5 << 16), None);
        assert_eq!(part(u32::MAX), Some(1000));
    }

    #[test]
    fn those_that_turn_only_go_on_and_off() {
        let text = "<body><Shelter><enable>0</enable><trackEnable>1</trackEnable><trackShelterList><trackShelter>\
                    <enable>1</enable></trackShelter></trackShelterList></Shelter></body>";
        let mut document = Element::parse(text).unwrap();
        let mut hidden = read(&document).unwrap();
        assert_eq!(hidden, Hidden::default());
        hidden.on = true;
        assert!(write(&mut document, &hidden));
        let same = Element::parse(&text.replacen("<enable>0", "<enable>1", 1)).unwrap();
        assert_eq!(document, same);
    }
}
