//! What can be read and changed in a camera.

use std::collections::{HashMap, HashSet};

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
    /// Sound the buzzer of the recorder when something is seen.
    Buzzer,
    /// Leave videos and photos in the user's own FTP server.
    Ftp,
}

impl Switch {
    /// All of them.
    pub const ALL: [Self; 7] =
        [Self::SirenOnAlarm, Self::Email, Self::Push, Self::Recording, Self::Privacy, Self::Buzzer, Self::Ftp];

    fn commands(self) -> (u32, u32) {
        match self {
            Self::SirenOnAlarm => (cmd::SIREN_ON_ALARM, cmd::SET_SIREN_ON_ALARM),
            Self::Email => (cmd::EMAIL, cmd::SET_EMAIL),
            Self::Push => (cmd::PUSH, cmd::SET_PUSH),
            Self::Recording => (cmd::RECORDING, cmd::SET_RECORDING),
            Self::Privacy => (cmd::PRIVACY, cmd::SET_PRIVACY),
            Self::Buzzer => (cmd::BUZZER, cmd::SET_BUZZER),
            Self::Ftp => (cmd::FTP, cmd::SET_FTP),
        }
    }

    /// The messages of the switch that a recorder has over those of its cameras.
    fn general(self) -> Option<(u32, u32)> {
        match self {
            Self::Recording => Some((308, 309)),
            Self::Email => Some((310, 311)),
            Self::Push => Some((314, 315)),
            Self::Ftp => Some((312, 313)),
            Self::Buzzer => Some((316, 317)),
            Self::SirenOnAlarm | Self::Privacy => None,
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
    /// A number from one to another that is written, not slid to: a port.
    Number(i32, i32),
    /// A password. What it has is not told, and nothing changes if it is left empty.
    Secret,
}

/// A setting, as it is now in a camera.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setting {
    /// Its name. What it means is for the apps to say, in their language.
    pub id: String,
    /// With which others it goes. Those of a `detector` are also in [`Camera::detectors`], with all the rest of it.
    pub section: String,
    /// The page where its section is, which is the same in every app.
    pub page: String,
    /// What can be put in it.
    pub kind: Kind,
    /// What it has.
    pub value: String,
    /// Its section is changed as a whole, when somebody says so: half a mail server, or half an address, is of no use.
    pub together: bool,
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
    /// What the camera writes, and what is shown. What needs no translation is shown as it is.
    Named(&'static [(&'static str, &'static str)]),
    /// A name.
    Text,
    /// An address, a server, a folder.
    Long,
    /// Four numbers with dots, or nothing.
    Address,
    Secret,
    Number(i32, i32),
    /// Seconds to the west, shown as `UTC+1`.
    Zone,
    /// An hour of the day, in two fields with these names.
    Clock(&'static str, &'static str),
    /// Where a text goes over the picture.
    Place,
    /// One of these ways, or `off`.
    Gated(&'static [&'static str]),
    /// What an e-mail carries.
    Content,
    /// The size of a picture, among those that the document has.
    Size,
}

#[derive(Clone, Copy)]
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

use Allowed::{
    Address, Backwards, Choice, Clock, Content, Gated, Long, Named, Number, OnOff, Place, Range, Secret, Size, Text,
    Words, Zone,
};

const AUTO_OR_NOT: Allowed = Choice(&["auto", "manual"]);

/// Those of each camera.
const KNOWN: &[Known] = known! {
    "image" {
        "bright": 26, 25, "VideoInput/bright", Range(0, 255);
        "contrast": 26, 25, "VideoInput/contrast", Range(0, 255);
        "saturation": 26, 25, "VideoInput/saturation", Range(0, 255);
        "hue": 26, 25, "VideoInput/hue", Range(0, 255);
        "sharpen": 26, 25, "VideoInput/sharpen", Range(0, 255);
        "mirror": 26, 25, "mirror", OnOff;
        "flip": 26, 25, "flip", OnOff;
        "day_night": 26, 25, "DayNight/mode", Choice(&["auto", "color", "blackAndWhite"]);
        "day_night_threshold": 296, 297, "thresholdval/cur", Range(0, 100);
        "anti_flicker": 26, 25, "PowerLineFrequency/mode",
            Named(&[("50hz", "50 Hz"), ("60hz", "60 Hz"), ("outdoor", "outdoor"), ("off", "off")]);
        "less_noise": 26, 25, "nr3d/enable", OnOff;
        "hdr": 26, 25, "hdrSwitch", OnOff;
    }
    "exposure" {
        "exposure": 26, 25, "Exposure/mode", Choice(&["auto", "lownoise", "anti-smearing", "manual"]);
        "gain_least": 26, 25, "Gainctl/curMin", Range(1, 100);
        "gain_most": 26, 25, "Gainctl/curMax", Range(1, 100);
        "shutter_least": 26, 25, "Shutterctl/curMin", Range(0, 125);
        "shutter_most": 26, 25, "Shutterctl/curMax", Range(0, 125);
        "backlight": 26, 25, "BLC", Gated(&["backLight", "dynamicRange"]);
        "backlight_level": 26, 25, "BLC/backlight/cur", Range(0, 255);
        "dynamic_range_level": 26, 25, "BLC/dynamicrange/cur", Range(0, 255);
        "white_balance": 26, 25, "Scene/mode", AUTO_OR_NOT;
        "white_red": 26, 25, "Scene/Redgain/cur", Range(0, 255);
        "white_blue": 26, 25, "Scene/Bluegain/cur", Range(0, 255);
        "day_light": 26, 25, "bdDayColor/mode", AUTO_OR_NOT;
        "day_light_bright": 26, 25, "bdDayColor/bright/cur", Range(0, 255);
        "day_light_dark": 26, 25, "bdDayColor/dark/cur", Range(0, 255);
        "night_light": 26, 25, "bdNight/mode", AUTO_OR_NOT;
        "night_light_bright": 26, 25, "bdNight/bright/cur", Range(0, 255);
        "night_light_dark": 26, 25, "bdNight/dark/cur", Range(0, 255);
        "night_color_light": 26, 25, "bdNightColor/mode", AUTO_OR_NOT;
        "night_color_light_bright": 26, 25, "bdNightColor/bright/cur", Range(0, 255);
        "night_color_light_dark": 26, 25, "bdNightColor/dark/cur", Range(0, 255);
    }
    "text" {
        "name": 44, 45, "OsdChannelName/name", Text;
        "show_name": 44, 45, "OsdChannelName/enable", OnOff;
        "name_place": 44, 45, "OsdChannelName", Place;
        "show_time": 44, 45, "OsdDatetime/enable", OnOff;
        "time_place": 44, 45, "OsdDatetime", Place;
        "watermark": 44, 45, "enWatermark", OnOff;
        "text_background": 44, 45, "enBgcolor", OnOff;
    }
    "light" {
        "infrared": 208, 209, "state", Words("auto", "close");
        "infrared_brightness": 208, 209, "IRLedBrightness", Range(0, 100);
        "status_led": 208, 209, "lightState", Words("open", "close");
        "bell_led": 208, 209, "doorbellLightState", Choice(&["auto", "open", "close", "keepOff"]);
        "spotlight_mode": 289, 290, "alarmMode", Choice(&["0", "1", "2", "3", "4", "5"]);
        "spotlight_brightness": 289, 290, "brightness_cur", Range(1, 100);
        "spotlight_from": 289, 290, "schedule", Clock("startHour", "startMin");
        "spotlight_until": 289, 290, "schedule", Clock("endHour", "endMin");
        "spotlight_live": 289, 290, "preview_auto", OnOff;
        "spotlight_alarm_seconds": 289, 290, "duration", Range(1, 600);
        "spotlight_alarm": 289, 290, "alarmLightEnabledSL", OnOff;
        "spotlight_alarm_mode": 289, 290, "alarmLightModeSL", Choice(&["keepOn", "flicker"]);
        "spotlight_alarm_brightness": 289, 290, "brightnessAlarmSL", Range(1, 100);
        "spotlight_alarm_from": 289, 290, "lightAlarmSchedule", Clock("startHour", "startMin");
        "spotlight_alarm_until": 289, 290, "lightAlarmSchedule", Clock("endHour", "endMin");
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
        "recording_after": 54, 55, "recordDelayTime", Named(&[
            ("15", "15 s"), ("30", "30 s"), ("60", "1 min"), ("120", "2 min"), ("300", "5 min"), ("600", "10 min"),
        ]);
        "recording_file": 54, 55, "packageTime",
            Named(&[("5", "5 min"), ("30", "30 min"), ("45", "45 min"), ("60", "60 min")]);
        "keep_recordings": 54, 55, "cycle", Named(&[
            ("1", "until_full"), ("-1", "1 d"), ("-2", "2 d"), ("-3", "3 d"), ("-7", "7 d"), ("-14", "14 d"),
            ("-30", "30 d"), ("0", "keep_all"),
        ]);
        "pre_recording": 594, 595, "enable", OnOff;
        "pre_recording_seconds": 594, 595, "preTime", Range(2, 10);
        "pre_recording_battery": 594, 595, "value", Range(0, 100);
    }
    "video" {
        "main_codec": 56, 57, "mainStream/videoEncType", Named(&[("0", "H.264"), ("1", "H.265")]);
        "sub_codec": 56, 57, "subStream/videoEncType", Named(&[("0", "H.264"), ("1", "H.265")]);
    }
    "battery" {
        "battery_mode": 626, 627, "batteryModeStr", Choice(&[
            "balancedMoniteringMode", "optimizedMoniteringMode", "AIDelayMode", "preRecordMode", "lowFpsRecordMode", "diyMode",
        ]);
    }
};

const DAYS: &[&str] = &["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const EVERY_DAY: &[&str] = &["everyday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS: &[(&str, &str)] = &[
    ("1", "month_1"),
    ("2", "month_2"),
    ("3", "month_3"),
    ("4", "month_4"),
    ("5", "month_5"),
    ("6", "month_6"),
    ("7", "month_7"),
    ("8", "month_8"),
    ("9", "month_9"),
    ("10", "month_10"),
    ("11", "month_11"),
    ("12", "month_12"),
];
const WEEKS: &[(&str, &str)] =
    &[("1", "week_1"), ("2", "week_2"), ("3", "week_3"), ("4", "week_4"), ("5", "week_last")];

/// Those of a whole device, be it a recorder or a camera.
const OF_DEVICE: &[Known] = known! {
    "mail" {
        "mail_server": 42, 43, "smtpServer", Long;
        "mail_port": 42, 43, "smtpPort", Number(1, 65535);
        "mail_ssl": 42, 43, "ssl", OnOff;
        "mail_user": 42, 43, "userName", Long;
        "mail_password": 42, 43, "password", Secret;
        "mail_sender": 42, 43, "sendNickname", Long;
        "mail_to_1": 42, 43, "address1", Long;
        "mail_to_2": 42, 43, "address2", Long;
        "mail_to_3": 42, 43, "address3", Long;
        "mail_content": 42, 43, "Email", Content;
        "mail_every": 42, 43, "interval", Named(&[
            ("3", "30 s"), ("6", "1 min"), ("30", "5 min"), ("60", "10 min"), ("180", "30 min"),
        ]);
    }
    "push" {
        "push_every": 363, 364, "interval", Named(&[
            ("20", "20 s"), ("30", "30 s"), ("60", "1 min"), ("120", "2 min"), ("180", "3 min"), ("300", "5 min"),
            ("600", "10 min"),
        ]);
    }
    "clock" {
        "time_zone": 104, 105, "timeZone", Zone;
        "date_format": 104, 105, "osdFormat",
            Named(&[("DMY", "DD/MM/YYYY"), ("MDY", "MM/DD/YYYY"), ("YMD", "YYYY/MM/DD")]);
        "hour_format": 104, 105, "timeFormat", Named(&[("0", "24 h"), ("1", "12 h")]);
        "clock_by_itself": 38, 39, "Ntp/enable", OnOff;
        "clock_server": 38, 39, "Ntp/server", Long;
    }
    "summer" {
        "summer_time": 106, 107, "Dst/enable", OnOff;
        "summer_offset": 106, 107, "Dst/offset", Named(&[("1", "1 h"), ("2", "2 h")]);
        "summer_from_month": 106, 107, "Dst/startMonth", Named(MONTHS);
        "summer_from_week": 106, 107, "Dst/startWeekIndex", Named(WEEKS);
        "summer_from_day": 106, 107, "Dst/startWeekday", Choice(DAYS);
        "summer_from_hour": 106, 107, "Dst", Clock("startHour", "startMinute");
        "summer_until_month": 106, 107, "Dst/endMonth", Named(MONTHS);
        "summer_until_week": 106, 107, "Dst/endWeekIndex", Named(WEEKS);
        "summer_until_day": 106, 107, "Dst/endWeekday", Choice(DAYS);
        "summer_until_hour": 106, 107, "Dst", Clock("endHour", "endMinute");
    }
    "upkeep" {
        "restart": 101, 100, "AutoReboot/enable", OnOff;
        "restart_day": 101, 100, "AutoReboot/weekDay", Choice(EVERY_DAY);
        "restart_hour": 101, 100, "AutoReboot", Clock("hour", "minute");
        "update_by_itself": 195, 196, "AutoUpdate/enable", OnOff;
    }
    "screen" {
        "screen_resolution": 91, 92, "resolutionTable", Size;
        "screen_dwell": 91, 92, "dwellTable/current", Named(&[
            ("5", "5 s"), ("10", "10 s"), ("20", "20 s"), ("60", "1 min"), ("120", "2 min"), ("300", "5 min"),
        ]);
        "screen_mouse": 91, 92, "mousesense/current", Range(0, 4);
        "screen_transparency": 91, 92, "transparency/current", Range(0, 100);
        "screen_mute": 91, 92, "DisplayOutput/mute", OnOff;
    }
    "login" {
        "login_lock": 104, 105, "loginLock", OnOff;
        "login_tries": 104, 105, "allowedTimes", Range(3, 10);
        "login_lock_time": 104, 105, "lockTime", Named(&[
            ("60", "1 min"), ("180", "3 min"), ("300", "5 min"), ("600", "10 min"), ("1800", "30 min"),
        ]);
    }
    "network" {
        "dhcp": 76, 77, "Dhcp/enable", OnOff;
        "ip": 76, 77, "Ip/ip", Address;
        "ip_mask": 76, 77, "Ip/mask", Address;
        "ip_gateway": 76, 77, "Ip/gateway", Address;
        "dns_auto": 76, 77, "AutoDns/enable", OnOff;
        "dns_1": 76, 77, "Dns/dns1", Address;
        "dns_2": 76, 77, "Dns/dns2", Address;
    }
    "access" {
        "http": 37, 36, "HttpPort/enable", OnOff;
        "http_port": 37, 36, "HttpPort/httpPort", Number(1, 65535);
        "https": 37, 36, "HttpsPort/enable", OnOff;
        "https_port": 37, 36, "HttpsPort/httpsPort", Number(1, 65535);
        "rtsp": 37, 36, "RtspPort/enable", OnOff;
        "rtsp_port": 37, 36, "RtspPort/rtspPort", Number(1, 65535);
        "rtmp": 37, 36, "RtmpPort/enable", OnOff;
        "rtmp_port": 37, 36, "RtmpPort/rtmpPort", Number(1, 65535);
        "onvif": 37, 36, "OnvifPort/enable", OnOff;
        "onvif_port": 37, 36, "OnvifPort/onvifPort", Number(1, 65535);
        "router_ports": 97, 98, "Upnp/enable", OnOff;
    }
    "domain" {
        "domain": 40, 41, "Ddns/enable", OnOff;
        "domain_service": 40, 41, "Ddns/ddnsType", Long;
        "domain_name": 40, 41, "Ddns/ddnsName", Long;
        "domain_user": 40, 41, "Ddns/userName", Long;
        "domain_password": 40, 41, "Ddns/password", Secret;
    }
    "ftp_server" {
        "ftp_server": 68, 69, "Ftp/server", Long;
        "ftp_port": 68, 69, "Ftp/port", Number(1, 65535);
        "ftp_anonymous": 68, 69, "Ftp/nonymous", OnOff;
        "ftp_user": 68, 69, "Ftp/userName", Long;
        "ftp_password": 68, 69, "Ftp/password", Secret;
        "ftp_folder": 68, 69, "Ftp/remoteDir", Long;
        "ftp_folder_per_day": 68, 69, "Ftp/autoDir", OnOff;
        "ftp_file_size": 68, 69, "Ftp/fileLen", Number(10, 1024);
        "ftp_every": 68, 69, "Ftp/intervals", Number(1, 3600);
        "ftp_only_secure": 68, 69, "Ftp/onlyFtps", OnOff;
    }
};

/// The sections that are changed as a whole.
const TOGETHER: [&str; 5] = ["mail", "summer", "network", "domain", "ftp_server"];

fn page(section: &str) -> &'static str {
    match section {
        "image" | "exposure" | "text" | "video" => "image",
        "light" | "sound" => "light",
        "recording" | "battery" => "recording",
        "mail" | "push" | "ftp_server" => "notices",
        "clock" | "summer" | "upkeep" | "screen" => "clock",
        "network" | "access" | "domain" | "login" => "network",
        _ => "alerts",
    }
}

const DETECTED: [(&str, &str, &str); 5] = [
    ("people", "people_sensitivity", "people_seconds"),
    ("vehicle", "vehicle_sensitivity", "vehicle_seconds"),
    ("dog_cat", "animal_sensitivity", "animal_seconds"),
    ("face", "face_sensitivity", "face_seconds"),
    ("package", "package_sensitivity", "package_seconds"),
];

fn of_camera() -> Vec<Known> {
    let detected = DETECTED.iter().flat_map(|&(ai, sensitivity, seconds)| {
        let known =
            |id, path, allowed| Known { id, section: "detector", commands: (342, 343), ai: Some(ai), path, allowed };
        [known(sensitivity, "sensitivity", Range(0, 100)), known(seconds, "stayTime", Range(0, 8))]
    });
    KNOWN.iter().copied().chain(detected).collect()
}

/// The corners and sides where a text goes, as cameras write them.
const PLACES: [(&str, &str, &str); 6] = [
    ("top_left", "1", "1"),
    ("top_center", "65537", "1"),
    ("top_right", "65536", "1"),
    ("bottom_left", "1", "65536"),
    ("bottom_center", "65537", "65536"),
    ("bottom_right", "65536", "65536"),
];

/// What an e-mail carries, and the three things with which it is written.
const CONTENTS: [(&str, &str, &str, &str); 4] = [
    ("text_only", "0", "none", "withText"),
    ("picture", "1", "picture", "withText"),
    ("picture_only", "1", "picture", "withoutText"),
    ("video", "1", "video", "withText"),
];

/// Those that there are in the world, in minutes to the east.
const ZONES: [i32; 38] = [
    -720, -660, -600, -570, -540, -480, -420, -360, -300, -240, -210, -180, -120, -60, 0, 60, 120, 180, 210, 240, 270,
    300, 330, 345, 360, 390, 420, 480, 525, 540, 570, 600, 630, 660, 720, 765, 780, 840,
];

fn zone(minutes: i32) -> String {
    let (sign, all) = (if minutes < 0 { '-' } else { '+' }, minutes.abs());
    match all % 60 {
        0 => format!("UTC{sign}{}", all / 60),
        rest => format!("UTC{sign}{}:{rest:02}", all / 60),
    }
}

fn size(of: &Element) -> Option<String> {
    Some(format!("{}×{}", of.number::<u16>("width")?, of.number::<u16>("height")?))
}

/// Every half hour, which is what is needed, and the one there is.
fn half_hours() -> Vec<String> {
    (0..48).map(|n| format!("{:02}:{:02}", n / 2, n % 2 * 30)).collect()
}

fn child<'a>(of: &'a Element, name: &str) -> Option<&'a Element> {
    of.children.iter().find(|c| c.name == name)
}

impl Known {
    fn question(&self, channel: u8) -> String {
        match (self.ai, self.commands.0) {
            (Some(ai), _) => xml::body("AiDetectCfg", &format!("<chn>{channel}</chn>\n<type>{ai}</type>")),
            (_, 68) => xml::body("Ftp", "<bNameEncrypt>0</bNameEncrypt>"),
            _ => String::new(),
        }
    }

    /// What it has, as it is shown.
    fn value(&self, place: &Element) -> Option<String> {
        let text = place.text.as_str();
        Some(match self.allowed {
            Words(on, _) => u8::from(text == on).to_string(),
            Backwards(from, to) => (from + to - text.parse::<i32>().ok()?).to_string(),
            Named(all) => all.iter().find(|(raw, _)| *raw == text).map_or(text, |(_, name)| name).to_owned(),
            Zone => zone(-text.parse::<i32>().ok()? / 60),
            Clock(hour, minute) => {
                format!("{:02}:{:02}", place.number::<u8>(hour)?, place.number::<u8>(minute).unwrap_or(0))
            }
            Place => {
                let at = (place.get("topLeftX")?, place.get("topLeftY")?);
                let known = PLACES.iter().find(|(_, x, y)| (*x, *y) == at);
                known.map_or_else(|| "elsewhere".to_owned(), |(name, ..)| (*name).to_owned())
            }
            Gated(_) => match place.number::<u8>("enable")? {
                0 => "off".to_owned(),
                _ => place.get("mode")?.to_owned(),
            },
            Content => {
                let kind = place.get("attachmentType")?;
                let text = place.get("textType").unwrap_or("withText");
                let known = CONTENTS.iter().find(|(_, _, k, t)| *k == kind && (*t == text || kind != "picture"));
                known.map_or(kind, |(name, ..)| name).to_owned()
            }
            Size => size(place.find("currentResolution")?)?,
            Secret => String::new(),
            Text | Long | Address => text.to_owned(),
            _ if text.is_empty() => return None,
            _ => text.to_owned(),
        })
    }

    fn read(&self, document: &Element) -> Option<Setting> {
        let place = self.path.split('/').try_fold(document, |e, name| e.find(name))?;
        let value = self.value(place)?;
        let list = |all: Vec<String>| {
            let mut all = all;
            if !all.contains(&value) {
                all.push(value.clone());
            }
            Kind::Choice(all)
        };
        let names = |all: &[&str]| list(all.iter().map(|&c| c.to_owned()).collect());
        let kind = match self.allowed {
            OnOff | Words(..) => Kind::OnOff,
            Range(from, to) => {
                // Better what the camera says of itself, if it does.
                let around = self
                    .path
                    .rsplit_once('/')
                    .and_then(|(around, _)| around.split('/').try_fold(document, |e, name| e.find(name)));
                let end = |names: [&str; 2]| names.iter().find_map(|n| child(around?, n)?.text.parse::<i32>().ok());
                match (end(["min", "defMin"]), end(["max", "defMax"])) {
                    (Some(from), Some(to)) if from < to => Kind::Range(from, to),
                    _ => Kind::Range(from, to),
                }
            }
            Backwards(from, to) => Kind::Range(from, to),
            Choice(all) => names(all),
            Named(all) => list(all.iter().map(|(_, name)| (*name).to_owned()).collect()),
            Zone => list(ZONES.iter().map(|&z| zone(z)).collect()),
            Clock(..) => {
                let Kind::Choice(mut all) = list(half_hours()) else { return None };
                all.sort_unstable();
                Kind::Choice(all)
            }
            Place => names(&PLACES.map(|p| p.0)),
            Gated(ways) => names(&[&["off"], ways].concat()),
            Content => names(&CONTENTS.map(|c| c.0)),
            Size => list(place.all("resolution").into_iter().filter_map(size).collect()),
            Number(from, to) => Kind::Number(from, to),
            Secret => Kind::Secret,
            Text | Long | Address => Kind::Text,
        };
        let together = TOGETHER.contains(&self.section);
        let page = page(self.section).into();
        Some(Setting { id: self.id.into(), section: self.section.into(), page, kind, value, together })
    }

    fn write(&self, document: &mut Element, value: &str) -> bool {
        let clean = |most: usize| value.chars().count() <= most && !value.contains(char::is_control);
        let Some(now) = self.read(document) else { return false };
        let good = match (&now.kind, self.allowed) {
            // What is not known can stay, but not be chosen.
            _ if now.value == value && !matches!(self.allowed, Secret) => return true,
            (_, Address) => value.is_empty() || value.parse::<std::net::Ipv4Addr>().is_ok(),
            (_, Text) => clean(31),
            (Kind::OnOff, _) => matches!(value, "0" | "1"),
            (Kind::Range(from, to) | Kind::Number(from, to), _) => {
                value.parse().is_ok_and(|v: i32| (*from..=*to).contains(&v))
            }
            (Kind::Choice(all), _) => all.iter().any(|c| c == value),
            (Kind::Text | Kind::Secret, _) => clean(127),
        };
        let place = self.path.split('/').try_fold(document, |e, name| e.find_mut(name));
        let (true, Some(place)) = (good, place) else { return false };
        let put = |place: &mut Element, all: &[(&str, &str)]| all.iter().all(|(name, v)| place.set(name, v));
        place.text = match self.allowed {
            Words(on, off) => if value == "1" { on } else { off }.to_owned(),
            Backwards(from, to) => {
                value.parse().map_or_else(|_| place.text.clone(), |v: i32| (from + to - v).to_string())
            }
            Named(all) => {
                let Some((raw, _)) = all.iter().find(|(_, name)| *name == value) else { return false };
                (*raw).to_owned()
            }
            Zone => {
                let Some(z) = ZONES.iter().find(|z| zone(**z) == value) else { return false };
                (-z * 60).to_string()
            }
            Clock(hour, minute) => {
                let Some((h, m)) = value.split_once(':') else { return false };
                let tidy = |n: &str| n.parse::<u8>().unwrap_or(0).to_string();
                return put(place, &[(hour, &tidy(h)), (minute, &tidy(m))]);
            }
            Place => {
                let Some((_, x, y)) = PLACES.iter().find(|p| p.0 == value) else { return false };
                return put(place, &[("topLeftX", x), ("topLeftY", y)]);
            }
            Gated(_) if value == "off" => return put(place, &[("enable", "0")]),
            Gated(_) => return put(place, &[("enable", "1"), ("mode", value)]),
            Content => {
                let Some((_, some, kind, text)) = CONTENTS.iter().find(|c| c.0 == value) else { return false };
                place.set("textType", text);
                return put(place, &[("attachment", some), ("attachmentType", kind)]);
            }
            Size => {
                let Some((w, h)) = value.split_once('×') else { return false };
                return place.find_mut("currentResolution").is_some_and(|now| put(now, &[("width", w), ("height", h)]));
            }
            Secret if value.is_empty() => return true,
            _ => value.to_owned(),
        };
        true
    }
}

/// How long a document that a camera may not have is waited for.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(8);

impl Camera {
    /// Every setting that the camera has, of those that are known.
    pub async fn settings(&self, channel: u8) -> Result<Vec<Setting>, Error> {
        self.read_all(of_camera(), Some(channel)).await
    }

    /// Those of the whole device: its mail, its clock, its network...
    pub async fn device_settings(&self) -> Result<Vec<Setting>, Error> {
        self.read_all(OF_DEVICE.to_vec(), None).await
    }

    async fn read_all(&self, known: Vec<Known>, channel: Option<u8>) -> Result<Vec<Setting>, Error> {
        // Many are in the same document, which is only asked once. And some documents at a time: it is a small computer.
        let turns = std::sync::Arc::new(tokio::sync::Semaphore::new(6));
        let mut asked = HashSet::new();
        let mut answers = tokio::task::JoinSet::new();
        for k in &known {
            let which = (k.commands.0, k.ai);
            if asked.insert(which) {
                let (camera, turns, question) = (self.clone(), turns.clone(), k.question(channel.unwrap_or(0)));
                answers.spawn(async move {
                    let _turn = turns.acquire().await;
                    let answer = tokio::time::timeout(PATIENCE, camera.ask(which.0, channel, &question)).await;
                    (which, answer.unwrap_or(Err(Error::Timeout)))
                });
            }
        }
        let mut read = HashMap::new();
        for (which, answer) in answers.join_all().await {
            match answer {
                Ok(d) => drop(read.insert(which, d)),
                Err(e @ (Error::Connection(_) | Error::Timeout)) if self.is_closed() => return Err(e),
                Err(_) => {}
            }
        }
        Ok(known.iter().filter_map(|k| k.read(read.get(&(k.commands.0, k.ai))?)).collect())
    }

    /// Changes a setting.
    pub async fn set(&self, channel: u8, id: &str, value: &str) -> Result<(), Error> {
        self.write_all(&of_camera(), Some(channel), &[(id.to_owned(), value.to_owned())]).await
    }

    /// Changes some settings of the whole device: their names and their values.
    pub async fn set_device(&self, changes: &[(String, String)]) -> Result<(), Error> {
        self.write_all(OF_DEVICE, None, changes).await
    }

    async fn write_all(&self, known: &[Known], channel: Option<u8>, changes: &[(String, String)]) -> Result<(), Error> {
        let mut documents: Vec<Vec<(Known, &str)>> = Vec::new();
        for (id, value) in changes {
            let k = *known.iter().find(|k| k.id == id).ok_or(Error::Unsupported)?;
            let same = |d: &&mut Vec<(Known, &str)>| (d[0].0.commands, d[0].0.ai) == (k.commands, k.ai);
            match documents.iter_mut().find(same) {
                Some(d) => d.push((k, value)),
                None => documents.push(vec![(k, value)]),
            }
        }
        for changes in documents {
            let (get, set) = changes[0].0.commands;
            let mut document = self.ask(get, channel, &changes[0].0.question(channel.unwrap_or(0))).await?;
            let before = document.clone();
            if !changes.iter().all(|(k, value)| k.write(&mut document, value)) {
                return Err(Error::Unsupported);
            }
            if document == before {
                continue;
            }
            if set != cmd::SET_PORTS {
                self.ask(set, channel, &document.document()).await?;
                continue;
            }
            // Only the ones that change, so that no other port moves.
            for (port, was) in document.children.iter().zip(&before.children).filter(|(now, was)| now != was) {
                let new = port.children.iter().zip(&was.children).filter(|(now, was)| now != was);
                let inside: String =
                    new.map(|(n, _)| format!("<{0}>{1}</{0}>", n.name, xml::escape(&n.text))).collect();
                self.ask(set, channel, &xml::body(&port.name, &inside)).await?;
            }
        }
        Ok(())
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
