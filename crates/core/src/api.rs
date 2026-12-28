//! What can be asked, and what is told. The apps use it as JSON and the hub in binary.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use camgrove_baichuan::settings::{Encoding, Encodings, Health, Setting, Switch};
use camgrove_baichuan::{
    Chime, Detector, Disk, Error, Field, Hidden, Login, Patrol, Plan, Preset, Quality, Recordings, Turn, User,
    UserChange,
};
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
    /// The servers of its maker do not answer for its number.
    UnknownNumber,
    /// It is not connected to the servers of its maker.
    Offline,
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
            Self::UnknownNumber => "the servers of Reolink do not answer for that UID",
            Self::Offline => "it is not connected to the internet",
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
            Error::UnknownNumber => Self::UnknownNumber,
            Error::Offline => Self::Offline,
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
    /// Those of a recorder, but those always left out of this.
    Device(String),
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
    /// Neither look nor listen: for when one is at home.
    Privacy,
    /// Sound the buzzer of the recorder when something is seen.
    Buzzer,
    /// Leave videos and photos in the user's own FTP server.
    Ftp,
}

impl Action {
    /// Those that stay on or off.
    pub const LASTING: [Self; 7] =
        [Self::SirenOnAlarm, Self::Email, Self::Push, Self::Recording, Self::Privacy, Self::Buzzer, Self::Ftp];

    /// The setting it changes, if it is one that stays.
    pub fn switch(self) -> Option<Switch> {
        match self {
            Self::SirenOnAlarm => Some(Switch::SirenOnAlarm),
            Self::Email => Some(Switch::Email),
            Self::Push => Some(Switch::Push),
            Self::Recording => Some(Switch::Recording),
            Self::Privacy => Some(Switch::Privacy),
            Self::Buzzer => Some(Switch::Buzzer),
            Self::Ftp => Some(Switch::Ftp),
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
    /// The qualities that its streams can have. Answers [`Response::Qualities`].
    Qualities(CameraId),
    /// Changes the size, the pictures per second and the bitrate of a stream.
    SetQuality(CameraId, Quality, Encoding),
    /// Every setting of a camera. Answers [`Response::Settings`].
    Settings(CameraId),
    /// Changes a setting: its name and its value.
    Set(CameraId, String, String),
    /// The settings of a whole device: its mail, its clock, its network... Answers [`Response::Settings`].
    DeviceSettings(String),
    /// Changes some of them at once: their names and their values.
    SetDevice(String, Vec<(String, String)>),
    /// Battery, signal and disk. Answers [`Response::Health`].
    Health(CameraId),
    /// Turns the camera, or stops it. The speed goes from 1 to 64.
    Turn(CameraId, Turn, u8),
    /// The places it remembers. Answers [`Response::Presets`].
    Presets(CameraId),
    /// Goes to one of them.
    GoTo(CameraId, u8),
    /// Remembers where it looks now.
    SavePreset(CameraId, Preset),
    /// Forgets a place.
    ForgetPreset(CameraId, u8),
    /// Where the zoom is. Answers [`Response::Zoom`].
    Zoom(CameraId),
    /// Puts the zoom somewhere.
    SetZoom(CameraId, u32),
    /// The things it can say by itself. Answers [`Response::Replies`].
    Replies(CameraId),
    /// Says one of them.
    Reply(CameraId, u32),
    /// The days of a month (year, and month from 1) with recordings. Answers [`Response::Days`].
    Days(CameraId, u16, u8),
    /// What there is of a day: year, month and day. Answers [`Response::Recordings`].
    Recordings(CameraId, (u16, u8, u8), Quality),
    /// Does something to a whole device.
    Maintain(String, Maintenance),
    /// Puts a mode with these steps. Without steps there is no mode.
    SetMode(String, Vec<Step>),
    /// Does the steps of a mode. Answers [`Response::Done`].
    Mode(String),
    /// Puts a guard, in the place of the one with its name.
    SetGuard(Guard),
    /// Takes a guard away.
    RemoveGuard(String),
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
    /// The documents of settings that a camera has. Answers [`Response::Names`].
    Documents(CameraId),
    /// Every value of one of them. Answers [`Response::Fields`].
    Document(CameraId, String),
    /// Changes some of its values.
    SetDocument(CameraId, String, Vec<Field>),
    /// The chimes of a doorbell. Answers [`Response::Chimes`].
    Chimes(CameraId),
    /// Leaves a chime like this.
    SetChime(CameraId, Chime),
    /// Makes a chime sound with a tune.
    Ring(CameraId, u32, i32),
    /// Silences a chime for some seconds.
    SilenceChime(CameraId, u32, u32),
    /// The scenes of a hub of the maker. Answers [`Response::Scenes`].
    Scenes(String),
    /// Puts a scene of a device, or none.
    SetScene(String, Option<u32>),
    /// Whether a camera that moves goes back by itself, and when. Answers [`Response::WatchPoint`].
    WatchPoint(CameraId),
    /// Changes that.
    SetWatchPoint {
        /// Which camera.
        camera: CameraId,
        /// Whether it goes back.
        on: bool,
        /// After how many seconds.
        seconds: u32,
        /// To where it looks now. If not, to the point it had.
        here: bool,
    },
    /// The rounds that a camera has ready. Answers [`Response::Patrols`].
    Patrols(CameraId),
    /// Starts one of them, or stops it.
    Patrol(CameraId, u8, bool),
    /// Records in the card or disk of the camera for these seconds. Zero stops it.
    RecordNow(CameraId, u32),
    /// Whether it has another lens with its own video. Answers [`Response::SecondLens`].
    SecondLens(CameraId),
    /// Who can enter a device. Answers [`Response::Users`].
    Users(String),
    /// Changes who can.
    ChangeUser(String, UserChange),
    /// Whether to reach a device through the servers of its maker when it is not at its address.
    Anywhere(String, bool),
    /// Tells a camera to send its e-mails to the hub, instead of where it did.
    MailHere(CameraId),
    /// The switches that recorders have over those of their cameras. Answers [`Response::General`].
    General,
    /// Leaves something working in some cameras, or not, whatever it takes: a recorder that does not let its cameras
    /// is told to, and what each of them had is kept if it can be. Answers [`Response::Done`].
    Whole {
        /// What.
        action: Action,
        /// To turn it on, or off.
        on: bool,
        /// To which.
        to: Target,
    },
    /// What a camera looks for, and how. Answers [`Response::Detectors`].
    Detectors(CameraId),
    /// Changes how it looks for one thing.
    SetDetector(CameraId, Detector),
    /// The parts of the picture that a camera covers. Answers [`Response::Hidden`].
    Hidden(CameraId),
    /// Has it cover these and no others.
    SetHidden(CameraId, Hidden),
    /// When it records, warns and sounds. Answers [`Response::Plans`].
    Plans(CameraId),
    /// Changes one of those.
    SetPlan(CameraId, Plan),
    /// Has others look as one does: how much it takes, and when they do something. Not where: each sees another place.
    /// Answers [`Response::Done`].
    CopyDetection(CameraId, Target),
    /// The disks of a device, or its card. Answers [`Response::Disks`].
    Disks(String),
    /// Gives one its format: what was recorded is lost.
    Format(String, u32),
    /// Has a device send an e-mail now, to know whether they arrive.
    TryEmail(String),
    /// Another name for a device.
    Rename(String, String),
    /// Forgets a camera of a recorder, or has it back. The recorder goes on with it.
    Hide(CameraId, bool),
    /// Lets the cameras of a device do something, or none of them. What each has stays as it was.
    SetGeneral(String, Action, bool),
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
    /// The qualities that the main stream and the small one can have.
    Qualities([Vec<Encoding>; 2]),
    /// The settings of a camera.
    Settings(Vec<Setting>),
    /// How a camera is doing.
    Health(Health),
    /// The places it remembers.
    Presets(Vec<Preset>),
    /// Where the zoom is, and from where to where it goes.
    Zoom(u32, u32, u32),
    /// The things it can say.
    Replies(Vec<(u32, String)>),
    /// Days of the month.
    Days(Vec<u8>),
    /// What there is of a day.
    Recordings(Recordings),
    /// The last alerts.
    Alerts(Vec<Alert>),
    /// Addresses of cameras.
    Found(Vec<String>),
    /// What the other phone has to scan or open. It is a secret.
    Link(String),
    /// Names of phones.
    Phones(Vec<String>),
    /// Names of documents. Those that end in `*` can only be read.
    Names(Vec<String>),
    /// The values of a document.
    Fields(Vec<Field>),
    /// The chimes.
    Chimes(Vec<Chime>),
    /// The scene that is on, and all of them.
    Scenes(Option<u32>, Vec<(u32, String)>),
    /// Whether it goes back by itself, and after how many seconds.
    WatchPoint(bool, u32),
    /// The rounds.
    Patrols(Vec<Patrol>),
    /// Whether it has another lens.
    SecondLens(bool),
    /// How a camera looks for each thing.
    Detectors(Vec<Detector>),
    /// What a camera covers.
    Hidden(Hidden),
    /// When it does something about each.
    Plans(Vec<Plan>),
    /// The disks.
    Disks(Vec<Disk>),
    /// Who can enter.
    Users(Vec<User>),
    /// What each device lets its cameras do. Those without such switches are not there.
    General(BTreeMap<String, BTreeMap<Action, bool>>),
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
    /// The modes.
    pub modes: BTreeMap<String, Vec<Step>>,
    /// The guards.
    pub guards: Vec<Guard>,
    /// Whether the cameras can leave their e-mails here: only in a hub that wants them.
    pub mail: bool,
}

/// What can be done to a whole device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Maintenance {
    /// Start it again.
    Reboot,
    /// Put its clock as this one.
    SetClock,
    /// Put the new program of its maker.
    Update,
}

/// A part of a mode.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// What to do.
    pub action: Action,
    /// On or off.
    pub on: bool,
    /// To which cameras.
    pub to: Target,
}

/// Does something by itself when a camera sees something: the siren of all when there is somebody at night.
/// It works while the program that looks after the cameras is running.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guard {
    /// Its name.
    pub name: String,
    /// Whether it is watching.
    pub on: bool,
    /// Which cameras have to see it.
    pub cameras: Target,
    /// What they have to see. Any of these.
    pub seen: Vec<String>,
    /// From which minute of the day to which. Nothing is always. It can go over midnight.
    pub hours: Option<(u16, u16)>,
    /// What it turns on.
    pub actions: Vec<Action>,
    /// Where.
    pub to: Target,
}

impl Guard {
    /// Whether it has something to do with this, at this minute of the day.
    pub fn minds(&self, seen: &[String], minute: u16) -> bool {
        let now = self.hours.is_none_or(|(from, to)| match from <= to {
            true => (from..to).contains(&minute),
            false => minute >= from || minute < to,
        });
        self.on && now && seen.iter().any(|s| self.seen.contains(s))
    }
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
    /// Whether it is a recorder, with the cameras of others.
    pub recorder: bool,
    /// The channels whose cameras are not wanted here, and their names.
    pub hidden: Vec<(u8, String)>,
    /// Whether it is also reached through the servers of its maker.
    pub anywhere: bool,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_guard_minds_its_hours() {
        let mut guard = Guard {
            name: "Night".into(),
            on: true,
            cameras: Target::All,
            seen: vec!["people".into()],
            hours: Some((23 * 60, 7 * 60)),
            actions: vec![Action::Siren],
            to: Target::All,
        };
        let people = ["motion".to_owned(), "people".to_owned()];
        let at = |g: &Guard, h: u16| g.minds(&people, h * 60);
        assert_eq!([22, 23, 0, 6, 7, 12].map(|h| at(&guard, h)), [false, true, true, true, false, false]);
        assert!(!guard.minds(&people[..1], 0));
        guard.hours = Some((8 * 60, 10 * 60));
        assert_eq!([7, 8, 9, 10].map(|h| at(&guard, h)), [false, true, true, false]);
        guard.hours = None;
        assert!(at(&guard, 12));
        guard.on = false;
        assert!(!at(&guard, 12));
    }
}
