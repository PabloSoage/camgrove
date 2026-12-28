//! A camera that is not one: enough of it to test and to try the app. It gives a video of its own if it
//! has none to give, which has the shape of a video but cannot be decoded.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::{Bytes, BytesMut};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::{broadcast, mpsc};

use crate::crypt::{self, SessionKey, md5_31};
use crate::documents::DOCUMENTS;
use crate::frame::{self, CLASS_MODERN, Header};
use crate::media::{self, VideoCodec};
use crate::xml::{self, Element};
use crate::{Error, cmd, udp};

const NONCE: &str = "9E6D1FCB9E69846D";

/// A picture of the video it gives.
#[derive(Clone, Debug)]
pub struct Picture {
    /// Whether decoding can start here.
    pub key: bool,
    /// Its units.
    pub data: Bytes,
}

/// What the camera is like.
#[derive(Clone, Debug)]
pub struct Model {
    /// Its name.
    pub name: String,
    /// How many channels it has.
    pub channels: u8,
    /// How many of them, the last ones, have no camera.
    pub vacant: u8,
    /// The password of `admin`.
    pub password: String,
    /// Its photo.
    pub photo: Bytes,
    /// Its video, over and over.
    pub video: Arc<Vec<Picture>>,
    /// How the video is compressed.
    pub codec: VideoCodec,
    /// Its size.
    pub size: (u32, u32),
    /// Pictures per second.
    pub fps: u8,
    /// Its sound, as ADTS, over and over. Each piece lasts 64 ms.
    pub sound: Arc<Vec<Bytes>>,
}

impl Default for Model {
    fn default() -> Self {
        let mut photo = vec![0xff, 0xd8];
        photo.resize(5000, 7);
        let picture = |key: bool, len: usize| {
            let mut data = vec![0, 0, 0, 1, if key { 0x65 } else { 0x41 }];
            data.resize(len, 0x55);
            Picture { key, data: data.into() }
        };
        let video = (0..20).map(|i| if i == 0 { picture(true, 60_000) } else { picture(false, 4_000) }).collect();
        Self {
            name: "Mock".into(),
            channels: 1,
            vacant: 0,
            password: "secret".into(),
            photo: photo.into(),
            video: Arc::new(video),
            codec: VideoCodec::H264,
            size: (640, 360),
            fps: 20,
            sound: Arc::new(Vec::new()),
        }
    }
}

/// A camera that is running. It stops when it is dropped.
pub struct Mock {
    /// The port it listens on.
    pub port: u16,
    state: Arc<State>,
    task: tokio::task::JoinHandle<()>,
    udp: Mutex<Option<tokio::task::JoinHandle<Option<()>>>>,
}

struct State {
    model: Model,
    /// What the settings are, by the number of the message that reads them and the channel.
    settings: Mutex<HashMap<(u32, u8), String>>,
    /// Every message that changed something.
    asked: Mutex<Vec<(u32, String)>>,
    /// What was said through the loudspeaker.
    heard: Mutex<Vec<i16>>,
    /// The channels whose cameras are not connected.
    away: Mutex<BTreeSet<u8>>,
    /// The messages that it says by itself, with their numbers.
    events: broadcast::Sender<(u32, String)>,
}

impl State {
    /// As it was called the last time.
    fn name(&self) -> String {
        let settings = self.settings.lock().unwrap();
        let named = settings.iter().find(|((get, _), _)| *get == cmd::TIME).and_then(|(_, d)| Element::parse(d).ok());
        named.and_then(|d| Some(d.get("deviceName")?.to_owned())).unwrap_or_else(|| self.model.name.clone())
    }
}

impl Drop for Mock {
    fn drop(&mut self) {
        self.task.abort();
        if let Some(udp) = self.udp.lock().unwrap().take() {
            udp.abort();
        }
    }
}

impl Mock {
    /// Starts one at an address, such as `127.0.0.1:0`.
    pub async fn start(address: &str, model: Model) -> std::io::Result<Self> {
        let listener = TcpListener::bind(address).await?;
        let port = listener.local_addr()?.port();
        let state = Arc::new(State {
            model,
            settings: Mutex::default(),
            asked: Mutex::default(),
            heard: Mutex::default(),
            away: Mutex::default(),
            events: broadcast::channel(16).0,
        });
        let shared = state.clone();
        let task = tokio::spawn(async move {
            let mut sessions = tokio::task::JoinSet::new();
            while let Ok((stream, _)) = listener.accept().await {
                let _ = stream.set_nodelay(true);
                sessions.spawn(serve(stream, shared.clone()));
            }
        });
        Ok(Self { port, state, task, udp: Mutex::default() })
    }

    /// Answers over UDP too, losing one datagram of each so many. Gives its port.
    pub async fn over_udp(&self, address: &str, lose: Option<u32>) -> std::io::Result<u16> {
        let socket = UdpSocket::bind(address).await?;
        let port = socket.local_addr()?.port();
        let old = self.udp.lock().unwrap().replace(tokio::spawn(meet(socket, self.state.clone(), lose)));
        if let Some(old) = old {
            old.abort();
        }
        Ok(port)
    }

    /// Can be called by its number, asking at the address that this gives.
    pub async fn from_afar(&self, uid: &str, way: Way) -> std::io::Result<std::net::SocketAddr> {
        let socket = UdpSocket::bind("127.0.0.1:0").await?;
        let at = socket.local_addr()?;
        let task = tokio::spawn(know(socket, self.state.clone(), uid.into(), way));
        if let Some(old) = self.udp.lock().unwrap().replace(task) {
            old.abort();
        }
        Ok(at)
    }

    /// Sees something: `MD`, `visitor`; and `people`, `vehicle`... or `none`.
    pub fn see(&self, channel: u8, status: &str, ai: &str) {
        let inside = format!(
            "<AlarmEvent version=\"1.1\">\n<channelId>{channel}</channelId>\n<status>{status}</status>\n\
             <AItype>{ai}</AItype>\n</AlarmEvent>"
        );
        let _ = self.state.events.send((cmd::ALARM, xml::body("AlarmEventList", &inside)));
    }

    /// Connects the camera of a channel to its recorder, or unplugs it.
    pub fn plug(&self, channel: u8, there: bool) {
        let mut away = self.state.away.lock().unwrap();
        let state = if there {
            away.remove(&channel);
            "connect"
        } else {
            away.insert(channel);
            "disconnect"
        };
        let inside = format!("<ChannelInfo><channelId>{channel}</channelId><state>{state}</state></ChannelInfo>");
        let _ = self.state.events.send((cmd::CHANNELS, xml::body("ChannelInfoList", &inside)));
    }

    /// The messages that changed something: their numbers and what they said.
    pub fn asked(&self) -> Vec<(u32, String)> {
        self.state.asked.lock().unwrap().clone()
    }
}

impl Mock {
    /// The sound that was sent to the loudspeaker.
    pub fn heard(&self) -> Vec<i16> {
        self.state.heard.lock().unwrap().clone()
    }
}

/// On the 1st and the 26th of every month there is something: two files, with one event of each kind.
fn recordings(cmd: u32, asked: &Element, turn: &mut bool) -> Option<String> {
    let n = |name| asked.number::<u32>(name);
    // As the real ones: one word that is not known, and all is refused.
    if asked.get("recordType").is_some_and(|all| all.split(", ").any(|k| matches!(k, "pir" | "cry"))) {
        return None;
    }
    let there = matches!(n("day"), Some(1 | 26));
    Some(match cmd {
        cmd::DAYS => {
            let day = |i| format!("<dayType><index>{i}</index><type>normal</type></dayType>");
            xml::body("DayRecords", &format!("<dayTypeList>{}{}</dayTypeList>", day(0), day(25)))
        }
        // The handle carries the date, for the next question.
        cmd::FILES_OPEN | cmd::MOMENTS_OPEN => {
            *turn = there;
            let stream = asked.get("streamType").filter(|s| *s != "0").unwrap_or("mainStream");
            let handle = format!("{}-{}-{}-{stream}", n("year")?, n("month")?, n("day")?);
            xml::body("FileInfoList", &format!("<handle>{handle}</handle><fileHandle>{handle}</fileHandle>"))
        }
        cmd::FILES_NEXT | cmd::MOMENTS_NEXT => {
            let handle = asked.get("handle").or(asked.get("fileHandle"))?;
            let stream = handle.rsplit('-').next()?.to_owned();
            let date: Vec<u32> = handle.split('-').filter_map(|n| n.parse().ok()).collect();
            let date = format!("<year>{}</year><month>{}</month><day>{}</day>", date[0], date[1], date[2]);
            let asked = Element::parse(&format!("<a>{date}</a>")).ok()?;
            let there = std::mem::take(turn);
            let files = if there { vec![((8, 0), (8, 5)), ((18, 30), (18, 42))] } else { Vec::new() };
            let write = |(a, b): &((u32, u32), (u32, u32))| {
                let times = when_of(&asked, "startTime", *a) + &when_of(&asked, "endTime", *b);
                format!("<FileInfo><name>f</name><streamType>{stream}</streamType>{times}</FileInfo>")
            };
            if cmd == cmd::FILES_NEXT {
                xml::body("FileInfoList", &files.iter().map(write).collect::<String>())
            } else if !there {
                xml::body("alarmVideoInfo", "<bFinished>1</bFinished><alarmVideoList/>")
            } else {
                let video = |(kind, h, m): (&str, u32, u32)| {
                    let times = when_of(&asked, "startTime", (h, m)) + &when_of(&asked, "endTime", (h, m + 1));
                    format!("<alarmVideo><fileName>01x</fileName><alarmType>{kind}</alarmType>{times}</alarmVideo>")
                };
                let all = [("md", 8, 1), ("dog_cat", 8, 3), ("md, people", 18, 31), ("vehicle, md", 18, 35)];
                let list = all.map(video).concat();
                let list = format!("<bFinished>1</bFinished><alarmVideoList>{list}</alarmVideoList>");
                xml::body("alarmVideoInfo", &list)
            }
        }
        _ => return None,
    })
}

fn when_of(date: &Element, name: &str, (h, m): (u32, u32)) -> String {
    let n = |name| date.number::<u32>(name).unwrap_or(0);
    format!(
        "<{name}><year>{}</year><month>{}</month><day>{}</day><hour>{h}</hour><minute>{m}</minute>\
         <second>0</second></{name}>",
        n("year"),
        n("month"),
        n("day")
    )
}

/// How long what is asked for lasts, in seconds.
fn length(asked: &Element) -> u64 {
    let second = |name| {
        let t = asked.find(name)?;
        let n = |name| t.number::<u64>(name);
        Some(n("day")? * 86400 + n("hour")? * 3600 + n("minute")? * 60 + n("second")?)
    };
    second("endTime").zip(second("startTime")).map_or(0, |(end, start)| end.saturating_sub(start).min(3600))
}

impl State {
    fn setting(&self, get: u32, channel: u8) -> Option<String> {
        if let Some(now) = self.settings.lock().unwrap().get(&(get, channel)) {
            return Some(now.clone());
        }
        let on_off = |name| xml::body(name, &format!("<channelId>{channel}</channelId>\n<enable>0</enable>"));
        let recorder = self.model.channels > 1;
        // As a real recorder says them.
        let task = |name: &str, first: &str| {
            let item = |kind: &str| {
                let hours = if kind == "people" { "1" } else { "0" }.repeat(7 * 24);
                format!("<item><type>{kind}</type><valueTable>{hours}</valueTable></item>")
            };
            let all: String = ["MD", first, "people", "vehicle", "dog_cat"].into_iter().map(item).collect();
            let all = all.replace(&item(""), "");
            let inside =
                format!("<channelId>{channel}</channelId><enable>0</enable><typeScheduleList>{all}</typeScheduleList>");
            xml::body(name, &inside)
        };
        let ((w, h), fps) = (self.model.size, self.model.fps);
        let codec = u8::from(self.model.codec == VideoCodec::H265);
        Some(match get {
            cmd::EMAIL if recorder => task("EmailTask", ""),
            cmd::PUSH if recorder => task("PushTask", ""),
            cmd::SIREN_ON_ALARM if recorder => task("AudioTask", ""),
            cmd::RECORDING if recorder => task("Record", "Normal"),
            cmd::BUZZER if recorder => task("BuzzerTask", ""),
            cmd::FTP if recorder => task("FtpTask", "Normal"),
            cmd::EMAIL => {
                let always = "1".repeat(7 * 24);
                xml::body(
                    "EmailTask",
                    &format!(
                        "<channelId>{channel}</channelId><enable>0</enable><typeScheduleList><typeSchedule><type>MD</type>\
                         <valueTable>{always}</valueTable></typeSchedule></typeScheduleList>"
                    ),
                )
            }
            42 => xml::body(
                "Email",
                "<smtpServer>smtp.example.com</smtpServer><smtpPort>465</smtpPort><userName>me@example.com</userName>\
                 <password>secret</password><address1>me@example.com</address1><address2></address2>\
                 <address3></address3><sendNickname>Home</sendNickname><attachment>1</attachment>\
                 <attachmentType>picture</attachmentType><textType>withText</textType><ssl>1</ssl>\
                 <interval>30</interval>",
            ),
            cmd::PUSH => on_off("PushTask"),
            // Those of the whole recorder.
            308 | 310 | 312 | 314 | 316 if self.model.channels > 1 => {
                let name = ["RecordEnable", "EmailEnable", "FtpEnable", "PushEnable", "BuzzerEnable"]
                    [(get - 308) as usize / 2];
                xml::body(name, "<enable>31</enable><mainSwitch>1</mainSwitch>")
            }
            cmd::SIREN_ON_ALARM => on_off("AudioTask"),
            cmd::RECORDING => on_off("Record"),
            cmd::PRIVACY => xml::body("sleepState", "<sleep>0</sleep>"),
            cmd::PORTS => xml::body("RtspPort", "<rtspPort>554</rtspPort><enable>0</enable>").replace(
                "</body>",
                "<OnvifPort><onvifPort>8000</onvifPort><enable>1</enable></OnvifPort>\
                 <HttpPort><httpPort>80</httpPort><enable>0</enable></HttpPort>\
                 <HttpsPort><httpsPort>443</httpsPort><enable>0</enable></HttpsPort></body>",
            ),
            38 => xml::body("Ntp", "<enable>1</enable><server>pool.ntp.org</server><port>123</port>"),
            40 => xml::body(
                "Ddns",
                "<enable>0</enable><ddnsType>no-ip</ddnsType><ddnsName></ddnsName><userName></userName><password></password>",
            ),
            // As a real one: with nothing in the list.
            52 => xml::body("Shelter", &format!("<channelId>{channel}</channelId><enable>0</enable><shelterList/>")),
            54 => xml::body(
                "RecordCfg",
                "<cycle>1</cycle><recordDelayTime>60</recordDelayTime><preRecordTime>10</preRecordTime>\
                 <packageTime>60</packageTime>",
            ),
            68 => xml::body(
                "Ftp",
                "<server></server><port>21</port><nonymous>0</nonymous><remoteDir></remoteDir><userName></userName>\
                 <password></password><fileLen>100</fileLen><intervals>15</intervals><autoDir>1</autoDir>\
                 <onlyFtps>0</onlyFtps>",
            ),
            76 => xml::body("Dhcp", "<enable>1</enable>").replace(
                "</body>",
                "<AutoDns><enable>1</enable></AutoDns><Ip><ip>10.0.0.9</ip><mask>255.255.255.0</mask>\
                 <mac>02:00:00:00:00:01</mac><gateway>10.0.0.1</gateway></Ip>\
                 <Dns><dns1>10.0.0.1</dns1><dns2></dns2></Dns></body>",
            ),
            91 if recorder => {
                let size = |(w, h)| format!("<width>{w}</width><height>{h}</height>");
                let all: String = [(1280, 720), (1920, 1080), (3840, 2160)]
                    .map(|s| format!("<resolution>{}</resolution>", size(s)))
                    .concat();
                xml::body(
                    "DisplayOutput",
                    &format!(
                        "<resolutionTable><currentResolution>{}</currentResolution><resolutionList>{all}</resolutionList>\
                         </resolutionTable><transparency><max>100</max><min>0</min><current>100</current></transparency>\
                         <mousesense><max>4</max><min>0</min><current>0</current></mousesense>\
                         <dwellTable><current>5</current></dwellTable><mute>1</mute>",
                        size((1920, 1080))
                    ),
                )
            }
            97 => xml::body("Upnp", "<enable>0</enable>"),
            101 => xml::body(
                "AutoReboot",
                "<enable>1</enable><weekDay>Sunday</weekDay><hour>2</hour><minute>0</minute><second>0</second>",
            ),
            106 => xml::body(
                "Dst",
                "<enable>1</enable><offset>1</offset><startMonth>3</startMonth><startWeekIndex>5</startWeekIndex>\
                 <startWeekday>Sunday</startWeekday><startHour>2</startHour><startMinute>0</startMinute>\
                 <endMonth>10</endMonth><endWeekIndex>5</endWeekIndex><endWeekday>Sunday</endWeekday>\
                 <endHour>3</endHour><endMinute>0</endMinute>",
            ),
            195 => xml::body("AutoUpdate", "<enable>1</enable>"),
            363 => xml::body("PushCfg", "<interval>20</interval>"),
            70 => xml::body("Ftp", "<server>10.0.0.5</server><port>21</port><enable>0</enable>"),
            289 => xml::body(
                "FloodlightTask",
                "<alarmMode>1</alarmMode><enable>1</enable><brightness_cur>80</brightness_cur><duration>60</duration>\
                 <schedule><startHour>18</startHour><startMin>0</startMin><endHour>6</endHour><endMin>0</endMin></schedule>",
            ),
            cmd::WATCH_POINT => xml::body("PtzGuard", "<benable>0</benable><bvalid>1</bvalid><timeout>60</timeout>"),
            cmd::CHIMES => xml::body(
                "dingdongList",
                "<dingdongDeviceInfo><id>7</id><name>Kitchen</name><netstate>1</netstate></dingdongDeviceInfo>",
            ),
            cmd::CHIME_SOUNDS => xml::body(
                "dingdongCfg",
                "<deviceCfg><id>7</id><alarminCfg><type>visitor</type><valid>1</valid><musicId>1</musicId></alarminCfg>\
                 <alarminCfg><type>people</type><valid>0</valid><musicId>2</musicId></alarminCfg></deviceCfg>",
            ),
            cmd::SCENES => xml::body("sceneListID", "<id>0</id><id>1</id>"),
            cmd::SCENE_NOW => xml::body("sceneModeCfg", "<enable>0</enable><curSceneId>0</curSceneId>"),
            cmd::OSD => {
                let name = match self.model.channels {
                    1 => self.model.name.clone(),
                    _ => format!("{} {}", self.model.name, channel + 1),
                };
                xml::body(
                    "OsdChannelName",
                    &format!(
                        "<channelId>{channel}</channelId>\n<name>{name}</name><enable>1</enable>\
                         <topLeftX>65536</topLeftX><topLeftY>65536</topLeftY><enWatermark>1</enWatermark>"
                    ),
                )
            }
            cmd::VERSION => xml::body(
                "VersionInfo",
                &format!(
                    "<name>{}</name>\n<type>RLC-MOCK</type>\n<firmwareVersion>v3.1.0.1</firmwareVersion>",
                    self.name()
                ),
            ),
            cmd::ENCODING => xml::body(
                "Compression",
                &format!(
                    "<channelId>{channel}</channelId>\n<mainStream><audio>1</audio><width>{w}</width><height>{h}</height>\
                     <videoEncType>{codec}</videoEncType><frame>{fps}</frame><bitRate>4096</bitRate></mainStream>\n\
                     <subStream><audio>1</audio><width>{w}</width><height>{h}</height>\
                     <videoEncType>{codec}</videoEncType><frame>{fps}</frame><bitRate>256</bitRate></subStream>"
                ),
            ),
            26 => xml::body(
                "VideoInput",
                &format!(
                    "<channelId>{channel}</channelId><bright>128</bright><contrast>120</contrast>\
                     <saturation>128</saturation><sharpen>100</sharpen>"
                ),
            )
            .replace(
                "</body>",
                "<InputAdvanceCfg><PowerLineFrequency><mode>50hz</mode></PowerLineFrequency>\
                 <Exposure><mode>auto</mode><Gainctl><defMin>1</defMin><defMax>100</defMax><curMin>1</curMin>\
                 <curMax>62</curMax></Gainctl></Exposure><Scene><mode>auto</mode><Redgain><min>0</min><max>255</max>\
                 <cur>128</cur></Redgain></Scene><DayNight><mode>auto</mode></DayNight><BLC><enable>0</enable>\
                 <mode>backLight</mode><backlight><min>0</min><max>255</max><cur>128</cur></backlight></BLC>\
                 <mirror>0</mirror><flip>0</flip><nr3d><value>high</value><enable>1</enable></nr3d>\
                 </InputAdvanceCfg></body>",
            ),
            208 => xml::body("LedState", "<channelId>0</channelId><state>auto</state><lightState>open</lightState>"),
            264 => xml::body("AudioCfg", "<channelId>0</channelId><volume>80</volume>"),
            46 if recorder => xml::body(
                "MD",
                &format!(
                    "<channelId>{channel}</channelId><enable>1</enable><scope><columns>141</columns><rows>78</rows>\
                     <valueTable>{ALL}</valueTable></scope><sensitivityInfoList><sensitivityInfo><id>0</id>\
                     <sensitivity>10</sensitivity></sensitivityInfo></sensitivityInfoList>\
                     <sensInfoNew><sensitivityDefault>10</sensitivityDefault><sensInfoList/></sensInfoNew>",
                    ALL = everything()
                ),
            ),
            46 => xml::body(
                "MD",
                &format!(
                    "<sensInfoNew><sensitivityDefault>30</sensitivityDefault></sensInfoNew><scope><columns>80</columns>\
                     <rows>45</rows><valueTable>{}</valueTable></scope>",
                    "1".repeat(80 * 45)
                ),
            ),
            _ if get % KIND == 342 => {
                let kind = KINDS.get((get / KIND) as usize)?;
                xml::body(
                    "AiDetectCfg",
                    &format!(
                        "<chn>{channel}</chn><type>{kind}</type><sensitivity>60</sensitivity><stayTime>0</stayTime>\
                         <minTargetHeight>0</minTargetHeight><minTargetWidth>0</minTargetWidth>\
                         <maxTargetHeight>0</maxTargetHeight><maxTargetWidth>0</maxTargetWidth>\
                         <width>141</width><height>78</height><area>{}</area>",
                        everything()
                    ),
                )
            }
            cmd::STREAMS => xml::body(
                "StreamInfoList",
                &format!(
                    "<StreamInfo><channelBits>1</channelBits><encodeTable><type>mainStream</type><width>{w}</width>\
                     <height>{h}</height><framerateTable>25,20,15</framerateTable><bitrateTable>4096,6144</bitrateTable>\
                     </encodeTable></StreamInfo>"
                ),
            ),
            cmd::PATROLS => xml::body(
                "PtzCruise",
                "<channelId>0</channelId><cruiseList><cruise><patrolId>0</patrolId><enable>1</enable><cruising>0</cruising>\
                 <keyPosList><keyPos><name>Gate</name></keyPos></keyPosList></cruise><cruise><patrolId>1</patrolId>\
                 <enable>0</enable></cruise><cruise><patrolId>2</patrolId><enable>1</enable><cruising>1</cruising>\
                 <name>Night</name></cruise></cruiseList>",
            ),
            cmd::ABILITIES => xml::body(
                "Support",
                "<item><chnID>0</chnID><ptzType>3</ptzType><subItem><chnID>1</chnID></subItem></item>\
                 <item><chnID>1</chnID><ptzType>0</ptzType></item>",
            ),
            cmd::USERS => xml::body(
                "UserList",
                "<User><userName>admin</userName><userLevel>1</userLevel></User>\
                 <User><userName>guest</userName><userLevel>0</userLevel></User>",
            ),
            cmd::UID => xml::body("Uid", "<uid>95270000MOCKMOCK</uid>"),
            cmd::PRESETS => xml::body(
                "PtzPreset",
                "<channelId>0</channelId><presetList><preset><id>1</id><name>Gate</name></preset>\
                 <preset><id>2</id><name>Road</name></preset></presetList>",
            ),
            cmd::ZOOM => {
                xml::body("PtzZoomFocus", "<zoom><curPos>3</curPos><minPos>0</minPos><maxPos>33</maxPos></zoom>")
            }
            cmd::TALK_ABILITY => xml::body(
                "TalkAbility",
                "<duplexList><duplex>FDX</duplex></duplexList><audioStreamModeList><audioStreamMode>followVideoStream\
                 </audioStreamMode></audioStreamModeList><audioConfigList><audioConfig><audioType>adpcm</audioType>\
                 <sampleRate>16000</sampleRate><samplePrecision>16</samplePrecision><lengthPerEncoder>1024\
                 </lengthPerEncoder><soundTrack>mono</soundTrack></audioConfig></audioConfigList>",
            ),
            cmd::WIFI_SIGNAL => xml::body("WifiSignal", "<signal>4</signal>"),
            cmd::DISKS => xml::body(
                "HddInfoList",
                "<HddInfo><number>0</number><format>1</format><mount>1</mount><capacity>119</capacity><capacityM>200</capacityM><remainSize>40</remainSize>\
                 <remainSizeM>100</remainSizeM></HddInfo>",
            ),
            cmd::NEW_FIRMWARE => xml::body("firmware", "<hasNewFirmware>0</hasNewFirmware>"),
            cmd::TIME => xml::body(
                "SystemGeneral",
                &format!(
                    "<timeZone>-3600</timeZone><osdFormat>DMY</osdFormat><timeFormat>0</timeFormat>\
                 <loginLock>1</loginLock><lockTime>300</lockTime><allowedTimes>10</allowedTimes><year>2020</year>\
                 <month>1</month><day>1</day><hour>0</hour><minute>0</minute><second>0</second>\
                 <deviceName>{}</deviceName>",
                    self.model.name
                ),
            ),
            cmd::REPLIES => xml::body(
                "audioFileInfoList",
                "<audioFileInfo><id>5</id><fileName>Leave it at the door</fileName></audioFileInfo>",
            ),
            _ => return None,
        })
    }
}

/// What the simulated one tells apart. Each has a document of its own under the same number, which is kept with this
/// many more for each.
const KINDS: [&str; 3] = ["people", "vehicle", "dog_cat"];
const KIND: u32 = 10_000;

/// The number of the document of a kind of thing, or one that is not there.
fn of_kind(body: &str) -> u32 {
    let kind = KINDS.iter().position(|k| body.contains(&format!("<type>{k}</type>")));
    342 + KIND * kind.unwrap_or(KINDS.len()) as u32
}

/// A zone with all its squares, 141 by 78, as cameras write it.
fn everything() -> String {
    format!("{}A==", "/".repeat(1833))
}

fn packet(cmd: u32, id: u32, status: u16, extension: &[u8], body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(24 + extension.len() + body.len());
    let len = (extension.len() + body.len()) as u32;
    Header { cmd, len, id, status, class: CLASS_MODERN, offset: extension.len() as u32 }.write(&mut out);
    out.extend_from_slice(extension);
    out.extend_from_slice(body);
    out
}

/// Which video it is: the camera knows them by the channel and the size, not by who asked.
fn video(id: u32, body: &str) -> u32 {
    let kind = ["mainStream", "subStream", "externStream"].iter().position(|k| body.contains(k)).unwrap_or(3);
    id & 0xff | (kind as u32) << 8
}

/// Who is asked where the cameras are, instead of the servers of their maker. For the tests.
pub static KNOWS: Mutex<Option<std::net::SocketAddr>> = Mutex::new(None);

/// How a camera from afar can be reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Its router lets the call in.
    Direct,
    /// Only through the relay.
    Relay,
    /// Only through the relay too, as recorders do: it is told apart, and the call is taken at once.
    RelayApart,
    /// It is not connected.
    Off,
}

/// Does as the servers of the maker, and as the camera when it is called through them.
async fn know(socket: UdpSocket, state: Arc<State>, uid: String, way: Way) -> Option<()> {
    let at = socket.local_addr().ok()?;
    let place = |name: &str, port: u16| format!("<{name}><ip>{}</ip><port>{port}</port></{name}>", at.ip());
    let mut buf = vec![0; 2048];
    let mut sessions = tokio::task::JoinSet::new();
    let mut calls: HashMap<u32, String> = HashMap::new();
    loop {
        let Ok((len, from)) = socket.recv_from(&mut buf).await else { continue };
        let Some(said) = udp::read_hello(&buf[..len]) else { continue };
        if said.get("uid") != Some(&uid) {
            continue;
        }
        let answer = if said.find("C2M_Q").is_some() {
            format!("<M2C_Q_R>{}<rsp>0</rsp></M2C_Q_R>", place("reg", at.port()))
        } else if let Some(cid) = said.find("C2R_C").and_then(|c| c.number::<u32>("cid")) {
            if way == Way::Off {
                format!("<R2C_C_R><cid>{cid}</cid><rsp>-3</rsp></R2C_C_R>")
            } else if let Some(told) = calls.get(&cid) {
                told.clone()
            } else if way == Way::RelayApart {
                let own = UdpSocket::bind((at.ip(), 0)).await.ok()?;
                let relay = place("relay", own.local_addr().ok()?.port());
                let (sid, did) = (7000 + cid % 1000, 500 + calls.len() as u32);
                sessions.spawn(answer_call(own, state.clone(), (sid, cid, did), "relay", true));
                calls.insert(cid, format!("<R2C_C_R>{relay}<sid>{sid}</sid><rsp>0</rsp></R2C_C_R>"));
                format!("<R2C_T><sid>{sid}</sid><cid>{cid}</cid><rsp>0</rsp></R2C_T>")
            } else {
                let own = UdpSocket::bind((at.ip(), 0)).await.ok()?;
                // Nobody answers at the discard port.
                let port = own.local_addr().ok()?.port();
                let (outside, relay) = if way == Way::Direct { (port, 9) } else { (9, port) };
                let (sid, did) = (7000 + cid % 1000, 500 + calls.len() as u32);
                let kind = if way == Way::Direct { "map" } else { "relay" };
                sessions.spawn(answer_call(own, state.clone(), (sid, cid, did), kind, false));
                let ways = [place("dev", 9), place("dmap", outside), place("relay", relay)].concat();
                let told = format!("<R2C_T><sid>{sid}</sid><cid>{cid}</cid>{ways}</R2C_T>");
                calls.entry(cid).or_insert(told).clone()
            }
        } else {
            continue;
        };
        let _ = socket.send_to(&udp::hello(&format!("<P2P>{answer}</P2P>")), from).await;
        let later = said.find("C2R_C").and_then(|c| calls.get(&c.number::<u32>("cid")?));
        if let Some(later) = later.filter(|_| way == Way::RelayApart) {
            let _ = socket.send_to(&udp::hello(&format!("<P2P>{later}</P2P>")), from).await;
        }
    }
}

async fn answer_call(
    own: UdpSocket,
    state: Arc<State>,
    (sid, cid, did): (u32, u32, u32),
    kind: &str,
    at_once: bool,
) -> Option<()> {
    let ids = format!("<sid>{sid}</sid><conn>{kind}</conn><cid>{cid}</cid><did>{did}</did>");
    let mut buf = vec![0; 2048];
    let caller = loop {
        let Ok((len, from)) = own.recv_from(&mut buf).await else { continue };
        let Some(said) = udp::read_hello(&buf[..len]) else { continue };
        if said.number::<u32>("sid") != Some(sid) || said.get("conn") != Some(kind) {
            continue;
        }
        if said.find("C2D_T").is_some() && !at_once {
            own.send_to(&udp::hello(&format!("<P2P><D2C_T>{ids}</D2C_T></P2P>")), from).await.ok()?;
        } else if at_once || said.find("C2D_A").is_some() {
            own.send_to(&udp::hello(&format!("<P2P><D2C_CFM>{ids}<rsp>0</rsp></D2C_CFM></P2P>")), from).await.ok()?;
            break from;
        }
    };
    if at_once {
        // Whoever accepts what was taken already is lost: it changes to a way that nobody hears.
        let (len, _) = own.peek_from(&mut buf).await.ok()?;
        if udp::read_hello(&buf[..len]).is_some_and(|said| said.find("C2D_A").is_some()) {
            return None;
        }
    }
    let link = udp::Link::new(own, caller, did, cid);
    let (here, there) = tokio::io::duplex(1 << 20);
    let bye = format!("<P2P><D2C_DISC><cid>{cid}</cid><did>{did}</did></D2C_DISC></P2P>");
    let _ = tokio::join!(link.run(there, &bye), serve(here, state));
    Some(())
}

/// Meets whoever calls over UDP. Each one goes on in a port of its own.
async fn meet(socket: UdpSocket, state: Arc<State>, lose: Option<u32>) -> Option<()> {
    let mut buf = vec![0; 2048];
    let mut known: HashMap<u32, Vec<u8>> = HashMap::new();
    let mut sessions = tokio::task::JoinSet::new();
    loop {
        let Ok((len, from)) = socket.recv_from(&mut buf).await else { continue };
        let Some(said) = udp::read_hello(&buf[..len]) else { continue };
        if said.find("C2D_S").is_some() {
            let uid = udp::hello("<P2P><D2C_S_R><uid>MOCK</uid></D2C_S_R></P2P>");
            let _ = socket.send_to(&uid, from).await;
        } else if let Some(cid) = said.find("C2D_C").and_then(|c| c.number::<u32>("cid")) {
            let own = UdpSocket::bind((socket.local_addr().ok()?.ip(), 0)).await.ok()?;
            // Whoever repeats it has not heard the answer: that conversation is dropped and here is another.
            let did = 500 + known.len() as u32;
            let answer = format!("<P2P><D2C_C_R><cid>{cid}</cid><did>{did}</did><rsp>0</rsp></D2C_C_R></P2P>");
            let answer = known.entry(cid).or_insert_with(|| udp::hello(&answer));
            let _ = own.send_to(answer, from).await;
            let mut link = udp::Link::new(own, from, did, cid);
            link.lose = lose;
            let (here, there) = tokio::io::duplex(1 << 20);
            let bye = format!("<P2P><D2C_DISC><cid>{cid}</cid><did>{did}</did></D2C_DISC></P2P>");
            sessions.spawn(async move { link.run(there, &bye).await });
            let state = state.clone();
            sessions.spawn(async move { serve(here, state).await.map_err(std::io::Error::other) });
        }
    }
}

async fn serve(stream: impl AsyncRead + AsyncWrite + Unpin, state: Arc<State>) -> Result<(), Error> {
    let mut buf = BytesMut::new();
    let key = SessionKey::new(NONCE, &state.model.password);
    let sealed = |text: &str| {
        let mut data = text.as_bytes().to_vec();
        key.encrypt(&mut data);
        data
    };
    let (mut read, mut write) = tokio::io::split(stream);
    let (to, mut out) = mpsc::channel::<Vec<u8>>(64);
    let mut lives: HashMap<u32, tokio::task::JoinHandle<()>> = HashMap::new();
    let mut events = None::<broadcast::Receiver<(u32, String)>>;
    let mut entered = false;
    let mut search = false;
    loop {
        while let Some(m) = frame::decode(&mut buf)? {
            let (cmd, id) = (m.header.cmd, m.header.id);
            let open = |data: &[u8]| {
                let mut data = data.to_vec();
                if entered {
                    key.decrypt(&mut data)
                } else {
                    crypt::xor(&mut data, m.header.xor_offset())
                }
                String::from_utf8_lossy(&data).into_owned()
            };
            if cmd == cmd::TALK && entered {
                // 01wb, the length twice, a mark, the state and the sound.
                state.heard.lock().unwrap().extend(crate::decode_adpcm(m.body.get(8..).unwrap_or_default()));
                continue;
            }
            let body = open(&m.body);
            let channel = (id as u8).wrapping_sub(1);
            let reply = match cmd {
                cmd::LOGIN if m.body.is_empty() => {
                    let offer = xml::body("Encryption", &format!("<type>md5</type>\n<nonce>{NONCE}</nonce>"));
                    let mut data = offer.into_bytes();
                    crypt::xor(&mut data, m.header.xor_offset());
                    packet(cmd, id, 0xdd12, &[], &data)
                }
                cmd::LOGIN => {
                    let login = Element::parse(&body)?;
                    let right = login.get("userName") == Some(&md5_31(&format!("admin{NONCE}")))
                        && login.get("password") == Some(&md5_31(&format!("{}{NONCE}", state.model.password)));
                    if !right {
                        write.write_all(&packet(cmd, id, 401, &[], &[])).await?;
                        return Err(Error::Login);
                    }
                    entered = true;
                    let kind = if state.model.channels > 1 { "nvr" } else { "ipc" };
                    let n = state.model.channels;
                    let info = format!("<type>{kind}</type>\n<channelNum>{n}</channelNum>");
                    let mut all = packet(cmd, id, 200, &[], &sealed(&xml::body("DeviceInfo", &info)));
                    if n > 1 {
                        let told = (0..n).map(|c| {
                            let there = match c {
                                _ if c >= n - state.model.vacant => "none",
                                _ if state.away.lock().unwrap().contains(&c) => "disconnect",
                                _ => "connect",
                            };
                            format!("<ChannelInfo><channelId>{c}</channelId><state>{there}</state></ChannelInfo>")
                        });
                        let told = xml::body("ChannelInfoList", &told.collect::<String>());
                        all.extend(packet(cmd::CHANNELS, 251, 200, &[], &sealed(&told)));
                    }
                    all
                }
                _ if !entered => return Err(Error::Login),
                cmd::EVENTS => {
                    events = Some(state.events.subscribe());
                    packet(cmd, id, 200, &[], &[])
                }
                cmd::LINK | cmd::LOGOUT => packet(cmd, id, 200, &[], &[]),
                cmd::SNAPSHOT => {
                    let photo = &state.model.photo;
                    let said = format!("<channelId>{channel}</channelId>\n<pictureSize>{}</pictureSize>", photo.len());
                    let mut all = packet(cmd, id, 200, &[], &sealed(&xml::body("Snap", &said)));
                    for part in photo.chunks(1024) {
                        all.extend(packet(cmd, id, 200, &sealed(BINARY), part));
                    }
                    all
                }
                cmd::LIVE_START => {
                    lives.insert(
                        video(id, &body),
                        tokio::spawn(play(state.clone(), key.clone(), (cmd, id), to.clone(), None)),
                    );
                    packet(cmd, id, 200, &[], &[])
                }
                cmd::LIVE_STOP => {
                    if let Some(live) = lives.remove(&video(id, &body)) {
                        live.abort();
                    }
                    packet(cmd, id, 200, &[], &[])
                }
                cmd::DAYS | cmd::FILES_OPEN | cmd::FILES_NEXT | cmd::MOMENTS_OPEN | cmd::MOMENTS_NEXT => {
                    let answer = recordings(cmd, &Element::parse(&body)?, &mut search);
                    match answer {
                        Some(answer) => packet(cmd, id, 200, &[], &sealed(&answer)),
                        None => packet(cmd, id, 400, &[], &[]),
                    }
                }
                cmd::FILES_CLOSE | cmd::MOMENTS_CLOSE | cmd::TALK_START | cmd::TALK_STOP => {
                    packet(cmd, id, 200, &[], &[])
                }
                cmd::PLAY => {
                    let seconds = length(&Element::parse(&body)?);
                    let playing = play(state.clone(), key.clone(), (cmd, id), to.clone(), Some(seconds));
                    if let Some(old) = lives.insert(id & 0xff, tokio::spawn(playing)) {
                        old.abort();
                    }
                    packet(cmd, id, 200, &[], &[])
                }
                cmd::PLAY_STOP => {
                    if let Some(live) = lives.remove(&(id & 0xff)) {
                        live.abort();
                    }
                    packet(cmd, id, 200, &[], &[])
                }
                _ => {
                    let get = match cmd {
                        cmd::SET_EMAIL => Some(cmd::EMAIL),
                        cmd::SET_PUSH => Some(cmd::PUSH),
                        cmd::SET_SIREN_ON_ALARM => Some(cmd::SIREN_ON_ALARM),
                        cmd::SET_RECORDING => Some(cmd::RECORDING),
                        25 | 45 | 47 | 209 | 265 | 309 | 311 | 313 | 315 | 317 => {
                            Some(cmd ^ if cmd == 25 { 3 } else { 1 })
                        }
                        92 => Some(91),
                        100 => Some(101),
                        343 => Some(of_kind(&body)),
                        cmd::FORMAT | cmd::TRY_EMAIL => None,
                        cmd::SET_ENCODING => Some(cmd::ENCODING),
                        cmd::SET_TIME => Some(cmd::TIME),
                        cmd::SIREN | cmd::SPOTLIGHT | cmd::PTZ | cmd::PTZ_PRESET | cmd::SET_ZOOM => None,
                        cmd::REBOOT | cmd::REPLY | cmd::UPDATE | cmd::SILENCE_CHIME => None,
                        cmd::SET_CHIME_SOUNDS | cmd::RECORD_NOW | cmd::SET_USERS => None,
                        cmd::SET_WATCH_POINT => Some(cmd::WATCH_POINT),
                        cmd::SET_PRIVACY => Some(cmd::PRIVACY),
                        cmd::SET_SCENE => Some(cmd::SCENE_NOW),
                        cmd::CHIME if !body.contains("getParam") => None,
                        cmd::CHIME => {
                            let inside = "<name>Kitchen</name><volLevel>3</volLevel><ledState>1</ledState>";
                            let body = sealed(&xml::body("dingdongDeviceOpt", inside));
                            write.write_all(&packet(cmd, id, 200, &[], &body)).await?;
                            continue;
                        }
                        cmd::SCENE => {
                            let scene: u32 = Element::parse(&body)?.number("id").unwrap_or(0);
                            let name = ["Home", "Away"][scene as usize % 2];
                            let body =
                                xml::body("sceneCfg", &format!("<id>{scene}</id><valid>1</valid><name>{name}</name>"));
                            write.write_all(&packet(cmd, id, 200, &[], &sealed(&body))).await?;
                            continue;
                        }
                        cmd::SET_PORTS => {
                            // It comes with only one port, and the others stay.
                            let mut ports = Element::parse(&state.setting(cmd::PORTS, channel).unwrap_or_default())?;
                            for new in Element::parse(&body)?.children {
                                if let Some(port) = ports.find_mut(&new.name) {
                                    for value in &new.children {
                                        port.set(&value.name, &value.text);
                                    }
                                }
                            }
                            state.settings.lock().unwrap().insert((cmd::PORTS, channel), ports.document());
                            None
                        }
                        _ if DOCUMENTS.iter().any(|d| d.set == Some(cmd)) => {
                            DOCUMENTS.iter().find(|d| d.set == Some(cmd)).map(|d| d.get)
                        }
                        _ => {
                            let (status, body) =
                                match state.setting(if cmd == 342 { of_kind(&body) } else { cmd }, channel) {
                                    Some(s) => (200, sealed(&s)),
                                    None => (405, Vec::new()),
                                };
                            write.write_all(&packet(cmd, id, status, &[], &body)).await?;
                            continue;
                        }
                    };
                    if let Some(get) = get {
                        state.settings.lock().unwrap().insert((get, channel), body.clone());
                    }
                    state.asked.lock().unwrap().push((cmd, body));
                    packet(cmd, id, 200, &[], &[])
                }
            };
            write.write_all(&reply).await?;
        }
        let event = async {
            match &mut events {
                Some(e) => e.recv().await.ok(),
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            n = read.read_buf(&mut buf) => if n? == 0 {
                lives.values().for_each(|l| l.abort());
                return Ok(());
            },
            Some(data) = out.recv() => write.write_all(&data).await?,
            Some((n, e)) = event => write.write_all(&packet(n, 0, 200, &[], &sealed(&e))).await?,
        }
    }
}

const BINARY: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<Extension version=\"1.1\">\n\
    <binaryData>1</binaryData>\n</Extension>\n";

/// Sends the video at its pace, or some seconds of it as fast as it goes. The start of every message is
/// encrypted, as new cameras do.
async fn play(
    state: Arc<State>,
    key: SessionKey,
    (cmd, id): (u32, u32),
    to: mpsc::Sender<Vec<u8>>,
    seconds: Option<u64>,
) {
    let model = &state.model;
    let every = Duration::from_micros(1_000_000 / u64::from(model.fps.max(1)));
    let mut tick = tokio::time::interval(every);
    let mut wire = Vec::new();
    media::write_info(&mut wire, model.size.0, model.size.1, model.fps);
    let (mut micros, mut heard, mut n) = (0u64, 0u64, 0usize);
    loop {
        match seconds {
            None => drop(tick.tick().await),
            Some(s) if micros < s * 1_000_000 => {}
            Some(_) => {
                let _ = to.send(packet(cmd, id, 200, &[], &[])).await;
                return;
            }
        }
        let p = &model.video[n % model.video.len()];
        media::write_video(&mut wire, model.codec, p.key, micros as u32, &p.data);
        while !model.sound.is_empty() && heard <= micros {
            media::write_aac(&mut wire, &model.sound[(heard / 64_000) as usize % model.sound.len()]);
            heard += 64_000;
        }
        for part in wire.chunks(32 << 10) {
            let secret = part.len().min(1024);
            let mut extension = BINARY
                .replace("</Extension>", &format!("<encryptLen>{secret}</encryptLen>\n</Extension>"))
                .into_bytes();
            key.encrypt(&mut extension);
            let mut part = part.to_vec();
            key.encrypt(&mut part[..secret]);
            if to.send(packet(cmd, id, 200, &extension, &part)).await.is_err() {
                return;
            }
        }
        wire.clear();
        n += 1;
        micros += every.as_micros() as u64;
    }
}

impl Model {
    /// Cuts a raw H.264 or H.265 file in pictures, with one slice in each.
    pub fn pictures(file: &[u8]) -> Option<(VideoCodec, Vec<Picture>)> {
        let mut starts: Vec<usize> =
            file.windows(3).enumerate().filter(|(_, w)| *w == [0, 0, 1]).map(|(i, _)| i).collect();
        let codec = match file.get(*starts.first()? + 3)? & 0x7f {
            0x40 | 0x46 => VideoCodec::H265,
            _ => VideoCodec::H264,
        };
        starts.push(file.len());
        let (mut pictures, mut data) = (Vec::new(), BytesMut::new());
        for unit in starts.windows(2) {
            let unit = &file[unit[0]..unit[1]];
            let Some(&first) = unit.get(3) else { continue };
            let (slice, key) = match codec {
                VideoCodec::H264 => (matches!(first & 31, 1 | 5), first & 31 == 5),
                VideoCodec::H265 => (first >> 1 & 63 < 32, (16..24).contains(&(first >> 1 & 63))),
            };
            data.extend_from_slice(&[0]);
            data.extend_from_slice(unit);
            if slice {
                pictures.push(Picture { key, data: data.split().freeze() });
            }
        }
        pictures.first().is_some_and(|p| p.key).then_some((codec, pictures))
    }

    /// Cuts an ADTS file in its pieces.
    pub fn adts(mut file: &[u8]) -> Vec<Bytes> {
        let mut pieces = Vec::new();
        while let [0xff, _, _, a, b, c, ..] = *file {
            let len = usize::from(a & 3) << 11 | usize::from(b) << 3 | usize::from(c >> 5);
            let Some((piece, rest)) = file.split_at_checked(len).filter(|_| len > 7) else { break };
            pieces.push(Bytes::copy_from_slice(piece));
            file = rest;
        }
        pieces
    }
}
