//! What can be asked, and what is told. The apps use it as JSON and the hub in binary.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use garita_baichuan::settings::{Encodings, Switch};
use garita_baichuan::{Error, Login, Quality};
use serde::{Deserialize, Serialize};

/// One camera: the device it is in, and its channel there. It is written `device/channel`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct CameraId {
    /// The device.
    pub device: String,
    /// The channel, from 0.
    pub channel: u8,
}

impl fmt::Display for CameraId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.device, self.channel)
    }
}

impl From<CameraId> for String {
    fn from(id: CameraId) -> Self {
        id.to_string()
    }
}

impl FromStr for CameraId {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let parts = s.rsplit_once('/').and_then(|(d, c)| Some((d, c.parse().ok()?)));
        let (device, channel) = parts.ok_or_else(|| format!("{s:?} is not a camera"))?;
        Ok(Self { device: device.into(), channel })
    }
}

impl TryFrom<String> for CameraId {
    type Error = String;

    fn try_from(s: String) -> Result<Self, String> {
        s.parse()
    }
}

/// Why something could not be done, for the apps to say it in their language.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    /// The camera or the hub is not there.
    Unreachable,
    /// The user or the password are wrong.
    Login,
    /// The camera only wants its maker's account.
    AccountDevice,
    /// The camera cannot do it.
    Unsupported,
    /// The camera said no.
    Refused,
    /// There is no such camera, group or alert.
    Unknown,
    /// The hub does not know this phone.
    NotPaired,
    /// The hub is not the one that was paired.
    WrongHub,
    /// The hub and the app are of versions that do not understand each other.
    Version,
    /// The settings could not be saved.
    Storage,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unreachable => "it cannot be reached",
            Self::Login => "the user or the password are wrong",
            Self::AccountDevice => "it only accepts its maker's account",
            Self::Unsupported => "it does not have this",
            Self::Refused => "it refused",
            Self::Unknown => "there is no such thing",
            Self::NotPaired => "the hub does not know this device: pair it again",
            Self::WrongHub => "the hub is not the one that was paired",
            Self::Version => "the hub is of another version",
            Self::Storage => "the settings could not be saved",
        })
    }
}

impl std::error::Error for Problem {}

impl From<Error> for Problem {
    fn from(e: Error) -> Self {
        match e {
            Error::Connection(_) | Error::Timeout => Self::Unreachable,
            Error::Login => Self::Login,
            Error::AccountDevice => Self::AccountDevice,
            Error::Unsupported => Self::Unsupported,
            Error::Refused(_) | Error::Protocol(_) => Self::Refused,
        }
    }
}

/// Which cameras something is for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// All but those always left out of this.
    All,
    /// Those of a group, but those always left out of this.
    Group(String),
    /// These, whatever they are.
    These(Vec<CameraId>),
}

/// Something that is done to many cameras at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Sound the siren. It stops by itself after three minutes.
    Siren,
    /// Light the spotlight.
    Spotlight,
    /// Sound the siren when something is seen.
    SirenOnAlarm,
    /// Send e-mails.
    Email,
    /// The notifications of the maker's app.
    Push,
    /// Record.
    Recording,
}

impl Action {
    /// The setting it changes, if it is one that stays.
    pub fn switch(self) -> Option<Switch> {
        match self {
            Self::SirenOnAlarm => Some(Switch::SirenOnAlarm),
            Self::Email => Some(Switch::Email),
            Self::Push => Some(Switch::Push),
            Self::Recording => Some(Switch::Recording),
            Self::Siren | Self::Spotlight => None,
        }
    }
}

/// Something asked of the cameras.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    /// Which cameras there are, and the groups. Answers [`Response::Home`].
    Home,
    /// What is on and off in some cameras. Answers [`Response::Switches`].
    Switches(Target),
    /// Does something to some cameras. Answers [`Response::Done`].
    Do {
        /// What.
        action: Action,
        /// To turn it on, or off.
        on: bool,
        /// To which.
        to: Target,
    },
    /// A photo of now. Answers [`Response::Photo`].
    Photo(CameraId, Quality),
    /// How the streams of a camera are set. Answers [`Response::Encodings`].
    Encodings(CameraId),
    /// The last alerts, newest first. Answers [`Response::Alerts`].
    Alerts,
    /// The photo of an alert. Answers [`Response::Photo`].
    AlertPhoto(u64),
    /// Adds a device, if it lets in. Answers [`Response::Ok`].
    AddDevice(Login),
    /// Forgets a device.
    RemoveDevice(String),
    /// Puts a group with these cameras. Without cameras there is no group.
    SetGroup(String, Vec<CameraId>),
    /// Which cameras are left out of an action when it is for all or for a group.
    SetLeftOut(Action, Vec<CameraId>),
    /// Looks for cameras in the network. Answers [`Response::Found`].
    Discover,
    /// Lets another phone use the hub, which it will look for at this address. Answers [`Response::Link`].
    Pair {
        /// Who.
        name: String,
        /// Host and port.
        address: String,
    },
    /// Who can use the hub. Answers [`Response::Phones`].
    Phones,
    /// Does not let a phone use the hub any more.
    Unpair(String),
    /// Nothing: to know that the connection lives.
    Ping,
}

/// The answer to a [`Request`].
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Response {
    /// Done.
    Ok,
    /// It could not be.
    Problem(Problem),
    /// The cameras.
    Home(HomeInfo),
    /// What is on and off in each camera. What a camera does not have is not there.
    Switches(BTreeMap<CameraId, BTreeMap<Action, bool>>),
    /// The cameras that did it, or why they did not.
    Done(BTreeMap<CameraId, Option<Problem>>),
    /// A JPEG photo.
    Photo(#[serde(with = "photo")] Vec<u8>),
    /// How the streams are set.
    Encodings(Encodings),
    /// The last alerts.
    Alerts(Vec<Alert>),
    /// Addresses of cameras.
    Found(Vec<String>),
    /// What the other phone has to scan or open. It is a secret.
    Link(String),
    /// Names of phones.
    Phones(Vec<String>),
}

/// The cameras and the groups.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeInfo {
    /// The devices.
    pub devices: Vec<DeviceInfo>,
    /// The cameras, of all the devices.
    pub cameras: Vec<CameraInfo>,
    /// The groups.
    pub groups: BTreeMap<String, Vec<CameraId>>,
    /// What is left out of each action.
    pub left_out: BTreeMap<Action, Vec<CameraId>>,
}

/// A device: a camera, or a recorder with many.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    /// Its identifier.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Its address.
    pub host: String,
    /// Its model.
    pub model: String,
    /// The version of its program.
    pub firmware: String,
    /// What is wrong with it, if anything.
    pub problem: Option<Problem>,
}

/// A camera.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameraInfo {
    /// Its identifier.
    pub id: CameraId,
    /// Its name.
    pub name: String,
    /// Whether it is there.
    pub online: bool,
}

/// Something that a camera saw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alert {
    /// Its number. Later ones are higher.
    pub id: u64,
    /// The camera.
    pub camera: CameraId,
    /// Its name.
    pub name: String,
    /// What: `motion`, `people`, `vehicle`, `dog_cat`, `visitor`...
    pub seen: Vec<String>,
    /// When, in milliseconds since 1970.
    pub at: u64,
}

/// Something that happens.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum News {
    /// A camera saw something. The photo comes a moment later.
    Alert(Alert),
    /// The photo of an alert.
    Photo(u64, #[serde(with = "photo")] Vec<u8>),
    /// A camera came or went, or the groups changed: ask again for [`Request::Home`].
    Changed,
    /// The hub was reached or lost.
    Hub(Option<Problem>),
}

/// A photo: as it is in binary, and in Base64 in JSON.
mod photo {
    use serde::{Deserialize, Deserializer, Serializer};

    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn serialize<S: Serializer>(data: &[u8], s: S) -> Result<S::Ok, S::Error> {
        if !s.is_human_readable() {
            return s.serialize_bytes(data);
        }
        let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
        for part in data.chunks(3) {
            let n = part.iter().fold(0u32, |n, &b| n << 8 | u32::from(b)) << (8 * (3 - part.len()));
            for i in 0..4 {
                let digit = DIGITS[(n >> (18 - 6 * i) & 63) as usize];
                out.push(if i <= part.len() { digit as char } else { '=' });
            }
        }
        s.serialize_str(&out)
    }

    /// Only the hub's side is read: nobody sends photos in JSON.
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        Vec::deserialize(d)
    }

    #[cfg(test)]
    #[test]
    fn base64() {
        let text = |d: &[u8]| serde_json::to_string(&super::Response::Photo(d.to_vec())).unwrap();
        assert_eq!(text(b"Man"), r#"{"photo":"TWFu"}"#);
        assert_eq!(text(b"Ma"), r#"{"photo":"TWE="}"#);
        assert_eq!(text(b"M"), r#"{"photo":"TQ=="}"#);
        assert_eq!(text(b""), r#"{"photo":""}"#);
    }
}
