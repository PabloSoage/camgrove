//! A connection with a camera, a recorder or a hub.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use bytes::{Bytes, BytesMut};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::crypt::{self, SessionKey};
use crate::frame::{self, CLASS_LEGACY, CLASS_MODERN, Header, Message};
use crate::media::{Media, Parser};
use crate::xml::{self, Element};
use crate::{Channel, Error, cmd, far, udp};

const CONNECT: Duration = Duration::from_secs(8);
/// How long to wait for TCP before trying UDP too.
const LATE: Duration = Duration::from_millis(1500);
/// How long to look for a camera in this network before asking outside.
const NEAR: Duration = Duration::from_millis(1200);
const ANSWER: Duration = Duration::from_secs(12);
/// The same for what takes long: a disk to be formatted, or an e-mail to be sent.
const LONG: Duration = Duration::from_secs(60);
/// The camera closes connections that say nothing for a minute.
const KEEP_ALIVE: Duration = Duration::from_secs(25);
/// The device itself, and not one of its channels.
const DEVICE: u8 = 250;
const PUSHES: u8 = 251;
/// How long to wait for a recorder to say what channels it uses.
const CHANNELS: Duration = Duration::from_secs(2);
/// Pictures waiting to be drawn before starting to leave some out: about two seconds.
const WAITING: usize = 60;
const MAX_PICTURE: usize = 16 << 20;

/// Where a camera is and who enters.
#[derive(Clone, Serialize, Deserialize)]
pub struct Login {
    /// Its address or name. Or its number (UID), to reach it from anywhere through the servers of its maker.
    pub host: String,
    /// Usually 9000.
    pub port: u16,
    /// Usually `admin`.
    pub user: String,
    /// Its password.
    pub password: String,
}

impl std::fmt::Debug for Login {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}@{}:{}", self.user, self.host, self.port)
    }
}

/// What the device says it is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    /// The name its owner gave it.
    pub name: String,
    /// The model.
    pub model: String,
    /// The version of its program.
    pub firmware: String,
    /// Whether it is a recorder or a hub, with cameras behind.
    pub recorder: bool,
    /// How many channels it has.
    pub channels: u8,
}

/// Which of the videos of a camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    /// The one it records.
    Main,
    /// A small one for phones and for seeing many at once.
    Sub,
    /// The one of the other lens, in the cameras that have two in the same channel.
    Second,
    /// The small one of the other lens.
    SecondSub,
}

impl Quality {
    pub(crate) fn stream_type(self) -> &'static str {
        match self {
            Self::Main => "mainStream",
            Self::Sub => "subStream",
            Self::Second => "externStream",
            Self::SecondSub => "mobileStream",
        }
    }

    /// Whether it is one of the small ones.
    pub fn small(self) -> bool {
        matches!(self, Self::Sub | Self::SecondSub)
    }

    /// Whether it is of the other lens.
    pub fn second(self) -> bool {
        matches!(self, Self::Second | Self::SecondSub)
    }

    /// The official app makes the handle of the channel and the kind of stream.
    fn handle(self, channel: u8) -> u32 {
        let kind = match self {
            Self::Main => 0,
            Self::Sub => 1,
            Self::Second => 4,
            Self::SecondSub => 8,
        };
        u32::from(channel) | kind << 8
    }
}

/// Something that a camera saw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// Which camera of the device.
    pub channel: u8,
    /// What there is now: `motion`, `people`, `vehicle`, `dog_cat`, `face`, `package`, `visitor` (the bell)...
    /// Empty when it is over.
    pub seen: Vec<String>,
}

type Reply = oneshot::Sender<Result<Message, Error>>;
type Key = (u32, u32);

enum Stream {
    Live {
        parser: Parser,
        to: mpsc::Sender<Media>,
        until_key: bool,
    },
    /// Nothing is lost: the camera waits for whoever watches. Only for a connection of its own.
    Paced {
        parser: Parser,
        to: mpsc::Sender<Media>,
    },
    Raw(mpsc::UnboundedSender<Bytes>),
}

#[derive(Default)]
struct Routes {
    replies: HashMap<Key, Reply>,
    streams: HashMap<Key, Stream>,
}

struct Shared {
    key: SessionKey,
    /// Who entered.
    user: String,
    write: tokio::sync::Mutex<Box<dyn AsyncWrite + Send + Unpin>>,
    routes: Mutex<Routes>,
    next: AtomicU32,
    closed: AtomicBool,
    events: broadcast::Sender<Event>,
    names: Mutex<HashMap<u8, String>>,
    /// The channels of a recorder, once it says them.
    channels: watch::Sender<Option<Vec<Channel>>>,
    gone: watch::Sender<bool>,
    /// Whoever watches may have stopped to look: silence does not mean that the camera is gone.
    patient: AtomicBool,
    /// The videos that are being told to stop.
    stops: Mutex<Vec<JoinHandle<()>>>,
}

/// What has to wait for room.
type Waiting = Option<(mpsc::Sender<Media>, Vec<Media>)>;

/// An open connection. Copies of it share it, and it closes with the last one.
#[derive(Clone)]
pub struct Camera {
    shared: Arc<Shared>,
    device: Arc<Device>,
    sleeps: bool,
    relayed: bool,
    _tasks: Arc<Tasks>,
}

struct Tasks(Vec<JoinHandle<()>>);

impl Drop for Tasks {
    fn drop(&mut self) {
        self.0.iter().for_each(JoinHandle::abort);
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn text(mut data: Vec<u8>, key: Option<&SessionKey>, offset: u8) -> Result<String, Error> {
    const START: &[u8] = b"<?xml";
    if data.starts_with(START) {
        return Ok(String::from_utf8_lossy(&data).into_owned());
    }
    if let Some(key) = key {
        let mut plain = data.clone();
        key.decrypt(&mut plain);
        if plain.starts_with(START) {
            return Ok(String::from_utf8_lossy(&plain).into_owned());
        }
    }
    crypt::xor(&mut data, offset);
    if data.starts_with(START) {
        return Ok(String::from_utf8_lossy(&data).into_owned());
    }
    Err(Error::Protocol("a text that cannot be deciphered".into()))
}

async fn read_message<R: AsyncRead + Unpin>(read: &mut R, buf: &mut BytesMut) -> Result<Message, Error> {
    loop {
        if let Some(m) = frame::decode(buf)? {
            return Ok(m);
        }
        if read.read_buf(buf).await? == 0 {
            return Err(Error::Connection("it closed the connection".into()));
        }
    }
}

/// A header alone asks for the nonce. 0xdc12 says that AES is known here.
fn hello() -> Vec<u8> {
    let mut out = Vec::new();
    let id = 1 << 8 | u32::from(DEVICE);
    Header { cmd: cmd::LOGIN, len: 0, id, status: 0xdc12, class: CLASS_LEGACY, offset: 0 }.write(&mut out);
    out
}

fn device_of(login: &Element) -> Device {
    let info = login.find("DeviceInfo");
    let number = |name| info.and_then(|i| i.number::<u8>(name)).unwrap_or(0);
    let kind = |name| info.and_then(|i| i.get(name)).unwrap_or("").to_ascii_lowercase();
    let recorder = [kind("type"), kind("typeInfo")].iter().any(|k| k.contains("nvr") || k.contains("homehub"));
    Device { recorder, channels: number("channelNum").max(number("analogChnNum")).clamp(1, 64), ..Device::default() }
}

impl Camera {
    /// Connects and enters.
    pub async fn connect(login: &Login) -> Result<Self, Error> {
        if !far::is_uid(&login.host) {
            return Self::connect_near(login).await;
        }
        // At home nobody else has to know.
        let all = std::net::Ipv4Addr::BROADCAST;
        for near in udp::call(all, udp::PORT, NEAR, Some(&login.host)).await {
            match Self::connect_near(&Login { host: near.to_string(), ..login.clone() }).await {
                Err(Error::Connection(_) | Error::Timeout) => {}
                entered => return entered,
            }
        }
        Self::connect_outside(login).await
    }

    /// The same by its number, without looking for it in this network first.
    pub async fn connect_outside(login: &Login) -> Result<Self, Error> {
        #[cfg(feature = "mock")]
        let ask = *crate::mock::KNOWS.lock().unwrap();
        #[cfg(not(feature = "mock"))]
        let ask = None;
        Self::connect_far(login, ask).await
    }

    /// Through the servers of its maker. For the tests, through another.
    async fn connect_far(login: &Login, ask: Option<std::net::SocketAddr>) -> Result<Self, Error> {
        let (stream, nonce, relayed) = far::connect(&login.host, ask).await?;
        let camera = Self::over_udp(stream, nonce, login).await?;
        // From afar all of them come this way, also those that are always on.
        let sleeps = !camera.device.recorder && camera.battery(0).await.is_ok();
        Ok(Self { sleeps, relayed, ..camera })
    }

    /// The same, asking somebody else than the servers of its maker.
    #[cfg(feature = "mock")]
    pub async fn connect_by(login: &Login, server: std::net::SocketAddr) -> Result<Self, Error> {
        Self::connect_far(login, Some(server)).await
    }

    async fn connect_near(login: &Login) -> Result<Self, Error> {
        let tcp = async {
            let stream = timeout(CONNECT, TcpStream::connect((login.host.as_str(), login.port))).await;
            Ok::<_, Error>(stream.map_err(|_| Error::Timeout)??)
        };
        let udp = async {
            // Only a few need it: it starts when the usual way is late.
            tokio::time::sleep(LATE).await;
            udp::connect(&login.host, udp::PORT).await
        };
        tokio::pin!(tcp, udp);
        let stream = tokio::select! {
            stream = &mut tcp => match stream {
                Ok(stream) => stream,
                // Nobody at that port: a camera with a battery, or nothing at all.
                Err(why) => {
                    let udp = timeout(CONNECT, udp::connect(&login.host, udp::PORT)).await;
                    return match udp {
                        Ok(Ok((stream, nonce))) => Self::over_udp(stream, nonce, login).await,
                        _ => Err(why),
                    };
                }
            },
            Ok((stream, nonce)) = &mut udp => return Self::over_udp(stream, nonce, login).await,
        };
        stream.set_nodelay(true)?;
        let (read, write) = stream.into_split();
        timeout(CONNECT, Self::start(read, write, login, None)).await.map_err(|_| Error::Timeout)?
    }

    /// The same, over UDP and at another port than the usual one.
    #[cfg(feature = "mock")]
    pub async fn connect_udp(login: &Login, port: u16) -> Result<Self, Error> {
        let (stream, nonce) = timeout(CONNECT, udp::connect(&login.host, port)).await.map_err(|_| Error::Timeout)??;
        Self::over_udp(stream, nonce, login).await
    }

    async fn over_udp(stream: tokio::io::DuplexStream, nonce: Option<String>, login: &Login) -> Result<Self, Error> {
        let (read, write) = tokio::io::split(stream);
        let camera = timeout(CONNECT, Self::start(read, write, login, nonce)).await.map_err(|_| Error::Timeout)??;
        Ok(Self { sleeps: true, ..camera })
    }

    /// The cameras of a network (its broadcast address) that answer over UDP.
    pub async fn call(network: std::net::Ipv4Addr, wait: Duration) -> Vec<std::net::Ipv4Addr> {
        udp::call(network, udp::PORT, wait, None).await
    }

    /// Whether a camera answers at an address. It does not try to enter.
    pub async fn answers(address: impl tokio::net::ToSocketAddrs, wait: Duration) -> bool {
        let ask = async {
            let mut stream = TcpStream::connect(address).await?;
            stream.write_all(&hello()).await?;
            read_message(&mut stream, &mut BytesMut::new()).await
        };
        matches!(timeout(wait, ask).await, Ok(Ok(m)) if m.header.cmd == cmd::LOGIN)
    }

    async fn start<R, W>(mut read: R, mut write: W, login: &Login, nonce: Option<String>) -> Result<Self, Error>
    where
        R: AsyncRead + Send + Unpin + 'static,
        W: AsyncWrite + Send + Unpin + 'static,
    {
        let mut buf = BytesMut::with_capacity(64 << 10);
        let (nonce, account) = match nonce {
            Some(nonce) => (nonce, false),
            None => {
                write.write_all(&hello()).await?;
                let m = read_message(&mut read, &mut buf).await?;
                let offered = Element::parse(&text(m.body.to_vec(), None, m.header.xor_offset())?)?;
                let account = offered.get("sigVer") == Some("v3");
                (offered.get("nonce").ok_or(Error::AccountDevice)?.to_owned(), account)
            }
        };

        let inside = format!(
            "<userName>{}</userName>\n<password>{}</password>\n<userVer>1</userVer>",
            crypt::md5_31(&format!("{}{nonce}", login.user)),
            crypt::md5_31(&format!("{}{nonce}", login.password)),
        );
        let mut body = xml::body("LoginUser", &inside);
        let net = "<LoginNet version=\"1.1\">\n<type>LAN</type>\n<udpPort>0</udpPort>\n</LoginNet>\n</body>\n";
        body.truncate(body.len() - "</body>\n".len());
        body.push_str(net);
        let mut body = body.into_bytes();
        crypt::xor(&mut body, DEVICE);
        let id = 2 << 8 | u32::from(DEVICE);
        let mut out = Vec::new();
        Header { cmd: cmd::LOGIN, len: body.len() as u32, id, status: 0, class: CLASS_MODERN, offset: 0 }
            .write(&mut out);
        out.extend_from_slice(&body);
        write.write_all(&out).await?;
        let key = SessionKey::new(&nonce, &login.password);
        let m = loop {
            let m = read_message(&mut read, &mut buf).await?;
            if m.header.cmd == cmd::LOGIN {
                break m;
            }
        };
        match m.header.status {
            200 | 201 | 300 => {}
            _ if account => return Err(Error::AccountDevice),
            400 | 401 => return Err(Error::Login),
            other => return Err(Error::Refused(other)),
        }
        let entered = Element::parse(&text(m.body.to_vec(), Some(&key), m.header.xor_offset())?)?;

        let shared = Arc::new(Shared {
            key,
            user: login.user.clone(),
            write: tokio::sync::Mutex::new(Box::new(write)),
            routes: Mutex::default(),
            next: AtomicU32::new(3),
            closed: AtomicBool::new(false),
            events: broadcast::channel(256).0,
            names: Mutex::default(),
            channels: watch::channel(None).0,
            gone: watch::channel(false).0,
            patient: AtomicBool::new(false),
            stops: Mutex::default(),
        });
        let tasks =
            vec![tokio::spawn(receive(read, buf, shared.clone())), tokio::spawn(keep_alive(Arc::downgrade(&shared)))];
        let mut camera = Self {
            shared,
            device: Arc::new(device_of(&entered)),
            sleeps: false,
            relayed: false,
            _tasks: Arc::new(Tasks(tasks)),
        };
        if let Ok(v) = camera.ask(cmd::VERSION, None, "").await {
            let mut device = (*camera.device).clone();
            let get = |name: &str| v.get(name).unwrap_or("").to_owned();
            (device.name, device.model, device.firmware) = (get("name"), get("type"), get("firmwareVersion"));
            camera.device = Arc::new(device);
        }
        Ok(camera)
    }

    /// What the device is.
    pub fn device(&self) -> &Device {
        &self.device
    }

    /// Whether it has a battery, which lasts little if somebody is always connected.
    pub fn sleeps(&self) -> bool {
        self.sleeps
    }

    /// Whether it comes through the relay of its maker, where each connection only has room for a small video.
    pub fn relayed(&self) -> bool {
        self.relayed
    }

    /// Whether the connection is over. A new one is needed then.
    pub fn is_closed(&self) -> bool {
        self.shared.closed.load(Ordering::Acquire)
    }

    /// Waits until the connection is over.
    pub async fn closed(&self) {
        let _ = self.shared.gone.subscribe().wait_for(|gone| *gone).await;
    }

    /// Asks something and waits for the answer. An answer without a document is an empty element.
    pub async fn ask(&self, cmd: u32, channel: Option<u8>, body: &str) -> Result<Element, Error> {
        let id = self.shared.id(channel.map_or(DEVICE, |c| c + 1));
        let extension = channel.map(|c| format!("<channelId>{c}</channelId>\n")).unwrap_or_default();
        self.shared.document(&self.shared.ask_with(cmd, id, &extension, body).await?)
    }

    /// Asks something of the whole device in the name of who entered.
    pub(crate) async fn ask_as_user(&self, cmd: u32, body: &str) -> Result<Element, Error> {
        let extension = format!("<userName>{}</userName>\n", xml::escape(&self.shared.user));
        self.shared.document(&self.shared.ask_with(cmd, self.shared.id(DEVICE), &extension, body).await?)
    }

    /// Who entered.
    pub(crate) fn user(&self) -> &str {
        &self.shared.user
    }

    /// Changes a setting: reads its document, lets `change` touch it and sends it back.
    pub async fn change(
        &self,
        (get, set): (u32, u32),
        channel: u8,
        change: impl FnOnce(&mut Element) -> bool,
    ) -> Result<(), Error> {
        let mut document = self.ask(get, Some(channel), "").await?;
        let before = document.clone();
        if !change(&mut document) {
            return Err(Error::Unsupported);
        }
        if document != before {
            self.ask(set, Some(channel), &document.document()).await?;
        }
        Ok(())
    }

    /// Events from now on. The first call asks the camera for them.
    pub async fn events(&self) -> Result<broadcast::Receiver<Event>, Error> {
        let events = self.shared.events.subscribe();
        self.shared.ask(cmd::EVENTS, self.shared.id(PUSHES), None, "").await?;
        Ok(events)
    }

    /// The name of a channel: what a recorder calls it, or what is written on the picture.
    pub async fn channel_name(&self, channel: u8) -> String {
        if let Some(name) = lock(&self.shared.names).get(&channel) {
            return name.clone();
        }
        let osd = self.ask(cmd::OSD, Some(channel), "").await;
        let name = osd.ok().and_then(|o| o.find("OsdChannelName")?.get("name").map(str::to_owned));
        let name = name.unwrap_or_else(|| match self.device.recorder {
            true => format!("{} {}", self.device.name, channel + 1),
            false => self.device.name.clone(),
        });
        lock(&self.shared.names).insert(channel, name.clone());
        name
    }

    /// The places of a recorder: those that have a camera, and whether it is connected. A camera alone is one. It
    /// says them by itself, a little after entering.
    pub async fn channels(&self) -> Vec<Channel> {
        let all = |online| (0..self.device.channels).map(|number| Channel { number, taken: true, online }).collect();
        if !self.device.recorder {
            return all(true);
        }
        let mut told = self.shared.channels.subscribe();
        let told = timeout(CHANNELS, told.wait_for(Option::is_some)).await;
        told.ok().and_then(|t| t.ok()?.clone()).unwrap_or_else(|| all(true))
    }

    /// Wakes up when some camera of a recorder comes, goes or gets another name.
    pub fn channels_news(&self) -> watch::Receiver<Option<Vec<Channel>>> {
        self.shared.channels.subscribe()
    }

    /// A photo of now, as JPEG.
    pub async fn snapshot(&self, channel: u8, quality: Quality) -> Result<Vec<u8>, Error> {
        let stream = if quality.small() { "sub" } else { "main" };
        let lens = u8::from(quality.second());
        let body = xml::body(
            "Snap",
            &format!(
                "<channelId>{channel}</channelId>\n<logicChannel>{lens}</logicChannel>\n<time>0</time>\n\
                 <fullFrame>0</fullFrame>\n<streamType>{stream}</streamType>"
            ),
        );
        let id = self.shared.id(channel + 1);
        let (to, mut from) = mpsc::unbounded_channel();
        lock(&self.shared.routes).streams.insert((cmd::SNAPSHOT, id), Stream::Raw(to));
        let _end = StreamEnd { shared: self.shared.clone(), key: (cmd::SNAPSHOT, id) };
        let said = self.shared.ask(cmd::SNAPSHOT, id, Some(channel), &body).await?;
        let said = self.shared.document(&said)?;
        let size: usize = said.number("pictureSize").ok_or(Error::Unsupported)?;
        if size > MAX_PICTURE {
            return Err(Error::Protocol(format!("a photo of {size} bytes")));
        }
        let mut photo = Vec::with_capacity(size);
        while photo.len() < size {
            let more = timeout(ANSWER, from.recv()).await.map_err(|_| Error::Timeout)?;
            photo.extend_from_slice(&more.ok_or(Error::Connection("in the middle of a photo".into()))?);
        }
        photo.truncate(size);
        if !photo.starts_with(&[0xff, 0xd8]) {
            return Err(Error::Protocol("a photo that is not JPEG".into()));
        }
        Ok(photo)
    }

    /// Live video and audio, until the result is dropped.
    pub async fn live(&self, channel: u8, quality: Quality) -> Result<Live, Error> {
        let (handle, kind) = (quality.handle(channel), quality.stream_type());
        let body = xml::body(
            "Preview",
            &format!("<channelId>{channel}</channelId>\n<handle>{handle}</handle>\n<streamType>{kind}</streamType>"),
        );
        // The camera knows a video by its name: a stop that arrives late would end the new one.
        let stops = std::mem::take(&mut *lock(&self.shared.stops));
        for stop in stops {
            let _ = stop.await;
        }
        let id = self.shared.id(channel + 1);
        let (to, from) = mpsc::channel(WAITING);
        let key = (cmd::LIVE_START, id);
        let stream = Stream::Live { parser: Parser::default(), to, until_key: true };
        lock(&self.shared.routes).streams.insert(key, stream);
        let end = StreamEnd { shared: self.shared.clone(), key };
        self.shared.ask(cmd::LIVE_START, id, Some(channel), &body).await?;
        Ok(Live { from, stop: Some((self.clone(), channel, body)), stop_with: cmd::LIVE_STOP, _end: end })
    }
}

impl Camera {
    /// A recording, as fast as it is taken, until its end. The camera waits if it is not. Everything else
    /// waits too, so it needs a connection that nobody else uses.
    pub(crate) async fn stream(&self, cmd: (u32, u32), channel: u8, body: String) -> Result<Live, Error> {
        self.shared.patient.store(true, Ordering::Release);
        let id = self.shared.id(channel + 1);
        let (to, from) = mpsc::channel(8);
        let key = (cmd.0, id);
        lock(&self.shared.routes).streams.insert(key, Stream::Paced { parser: Parser::default(), to });
        let end = StreamEnd { shared: self.shared.clone(), key };
        self.shared.ask(cmd.0, id, Some(channel), &body).await?;
        Ok(Live { from, stop: Some((self.clone(), channel, body)), stop_with: cmd.1, _end: end })
    }

    /// Sends data of which there is no answer.
    pub(crate) async fn tell(&self, cmd: u32, channel: u8, data: &[u8]) -> Result<(), Error> {
        let mut extension = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<Extension version=\"1.1\">\n<binaryData>1</binaryData>\n\
             <channelId>{channel}</channelId>\n</Extension>\n"
        )
        .into_bytes();
        self.shared.key.encrypt(&mut extension);
        let mut out = Vec::with_capacity(24 + extension.len() + data.len());
        let (len, offset) = ((extension.len() + data.len()) as u32, extension.len() as u32);
        let id = self.shared.id(channel + 1);
        Header { cmd, len, id, status: 0, class: CLASS_MODERN, offset }.write(&mut out);
        out.extend_from_slice(&extension);
        out.extend_from_slice(data);
        let sent = async { self.shared.write.lock().await.write_all(&out).await };
        Ok(timeout(ANSWER, sent).await.map_err(|_| Error::Timeout)??)
    }
}

/// Live video and audio. Dropping it tells the camera to stop.
pub struct Live {
    from: mpsc::Receiver<Media>,
    stop: Option<(Camera, u8, String)>,
    stop_with: u32,
    _end: StreamEnd,
}

impl Live {
    /// The next piece, or nothing if the connection is over. If they are not taken in time, whole
    /// pictures are left out until one that decoding can start from.
    pub async fn next(&mut self) -> Option<Media> {
        self.from.recv().await
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let Some((camera, channel, body)) = self.stop.take() else { return };
        let stop = self.stop_with;
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let shared = camera.shared.clone();
            let task = runtime.spawn(async move {
                let _ = camera.ask(stop, Some(channel), &body).await;
            });
            let mut stops = lock(&shared.stops);
            stops.retain(|s| !s.is_finished());
            stops.push(task);
        }
    }
}

struct StreamEnd {
    shared: Arc<Shared>,
    key: Key,
}

impl Drop for StreamEnd {
    fn drop(&mut self) {
        lock(&self.shared.routes).streams.remove(&self.key);
    }
}

struct ReplyEnd<'a>(&'a Shared, Key);

impl Drop for ReplyEnd<'_> {
    fn drop(&mut self) {
        lock(&self.0.routes).replies.remove(&self.1);
    }
}

impl Shared {
    fn id(&self, who: u8) -> u32 {
        (self.next.fetch_add(1, Ordering::Relaxed) & 0x00ff_ffff) << 8 | u32::from(who)
    }

    async fn ask(&self, cmd: u32, id: u32, channel: Option<u8>, body: &str) -> Result<Message, Error> {
        let extension = channel.map(|c| format!("<channelId>{c}</channelId>\n")).unwrap_or_default();
        self.ask_with(cmd, id, &extension, body).await
    }

    async fn ask_with(&self, cmd: u32, id: u32, about: &str, body: &str) -> Result<Message, Error> {
        let mut extension = match about {
            "" => String::new(),
            about => format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<Extension version=\"1.1\">\n{about}</Extension>\n"
            ),
        };
        let offset = extension.len();
        let mut out = Vec::with_capacity(24 + offset + body.len());
        let len = (offset + body.len()) as u32;
        Header { cmd, len, id, status: 0, class: CLASS_MODERN, offset: offset as u32 }.write(&mut out);
        extension.push_str(body);
        let mut data = extension.into_bytes();
        // Each of the two starts from the same IV.
        let (first, second) = data.split_at_mut(offset);
        self.key.encrypt(first);
        self.key.encrypt(second);
        out.extend_from_slice(&data);

        let (to, from) = oneshot::channel();
        lock(&self.routes).replies.insert((cmd, id), to);
        let _end = ReplyEnd(self, (cmd, id));
        if self.closed.load(Ordering::Acquire) {
            return Err(Error::Connection("it is closed".into()));
        }
        let asked = async {
            self.write.lock().await.write_all(&out).await?;
            from.await.map_err(|_| Error::Connection("it was lost".into()))?
        };
        let wait = if matches!(cmd, cmd::TRY_EMAIL | cmd::FORMAT) { ANSWER.max(LONG) } else { ANSWER };
        timeout(wait, asked).await.map_err(|_| Error::Timeout)?
    }

    fn document(&self, m: &Message) -> Result<Element, Error> {
        let data = if m.body.is_empty() { &m.extension } else { &m.body };
        if data.is_empty() {
            return Ok(Element::default());
        }
        Element::parse(&text(data.to_vec(), Some(&self.key), m.header.xor_offset())?)
    }

    fn take(&self, m: Message) -> Waiting {
        let key = (m.header.cmd, m.header.id);
        let mut routes = lock(&self.routes);
        if let Some(reply) = routes.replies.remove(&key) {
            let _ = reply.send(match m.header.status {
                0 | 200 | 201 | 300 => Ok(m),
                401 => Err(Error::Login),
                404 | 405 | 501 => Err(Error::Unsupported),
                other => Err(Error::Refused(other)),
            });
            return None;
        }
        let streams = &mut routes.streams;
        let known = match streams.contains_key(&key) {
            true => Some(key),
            // Some cameras forget the number. It is clear whose it is if there is only one.
            false if m.header.id == 0 => {
                let mut same = streams.keys().filter(|k| k.0 == key.0);
                same.next().copied().filter(|_| same.next().is_none())
            }
            false => None,
        };
        if let Some(stream) = known.and_then(|k| streams.get_mut(&k)) {
            if m.body.is_empty() && m.extension.is_empty() {
                // Nothing at all is how a recording ends.
                known.and_then(|k| streams.remove(&k));
                return None;
            }
            return self.feed(stream, &m);
        }
        drop(routes);
        self.pushed(&m);
        None
    }

    fn feed(&self, stream: &mut Stream, m: &Message) -> Waiting {
        let mut data = m.body.clone();
        if !m.extension.is_empty() {
            let extension = text(m.extension.to_vec(), Some(&self.key), m.header.xor_offset());
            let secret = extension.ok().and_then(|x| Element::parse(&x).ok()?.number::<usize>("encryptLen"));
            if let Some(len) = secret.filter(|&l| l > 0) {
                let mut plain = BytesMut::from(data);
                let len = len.min(plain.len());
                self.key.decrypt(&mut plain[..len]);
                data = plain.freeze();
            }
        }
        match stream {
            Stream::Raw(to) => {
                let _ = to.send(data);
            }
            Stream::Paced { parser, to } => {
                parser.push(&data);
                return Some((to.clone(), std::iter::from_fn(|| parser.next_piece()).collect()));
            }
            Stream::Live { parser, to, until_key } => {
                parser.push(&data);
                while let Some(piece) = parser.next_piece() {
                    let video = matches!(piece, Media::Video { .. });
                    match piece {
                        Media::Video { key: true, .. } => *until_key = false,
                        Media::Video { .. } if *until_key => continue,
                        _ => {}
                    }
                    if to.try_send(piece).is_err() && video {
                        *until_key = true;
                    }
                }
            }
        }
        None
    }

    /// What the camera says without being asked.
    fn pushed(&self, m: &Message) {
        // The last of a video that is not wanted any more is not a notice.
        if (m.body.is_empty() && m.extension.is_empty()) || m.header.cmd == cmd::LIVE_START {
            return;
        }
        let document = match self.document(m) {
            Ok(d) => d,
            Err(e) => return tracing::debug!(cmd = m.header.cmd, "a push that cannot be read: {e}"),
        };
        match m.header.cmd {
            cmd::ALARM => {
                for alarm in document.all("AlarmEvent") {
                    if let Some(channel) = alarm.number("channelId") {
                        let _ = self.events.send(Event { channel, seen: seen(alarm) });
                    }
                }
            }
            cmd::CHANNELS => {
                let mut names = lock(&self.names);
                for c in document.all("ChannelInfo") {
                    if let (Some(channel), Some(name)) = (c.number("channelId"), c.get("name")) {
                        names.insert(channel, name.to_owned());
                    }
                }
                drop(names);
                let channel = |c: &Element| {
                    let state = c.get("state").unwrap_or_default();
                    // Those with a battery that sleep are there.
                    let online = state == "connect" || c.get("loginState") == Some("standby");
                    let (taken, online) = (state != "none", online);
                    Some(Channel { number: c.number("channelId")?, taken, online })
                };
                let now: Vec<_> = document.all("ChannelInfo").into_iter().filter_map(channel).collect();
                // Later only those that change may come.
                self.channels.send_modify(|all| {
                    let all = all.get_or_insert_default();
                    all.retain(|c| now.iter().all(|n| n.number != c.number));
                    all.extend(now);
                    all.sort_by_key(|c| c.number);
                });
            }
            _ => {}
        }
    }

    fn close(&self, why: &Error) {
        tracing::debug!("the connection is over: {why}");
        self.closed.store(true, Ordering::Release);
        let mut routes = lock(&self.routes);
        for (_, reply) in routes.replies.drain() {
            let _ = reply.send(Err(why.clone()));
        }
        routes.streams.clear();
        self.gone.send_replace(true);
    }
}

/// What an alarm is about, in the words of the camera, except `MD`, which is `motion`.
fn seen(alarm: &Element) -> Vec<String> {
    let lists = [alarm.get("status"), alarm.get("AItype")];
    let mut seen: Vec<String> = Vec::new();
    for word in lists.into_iter().flatten().flat_map(|l| l.split(',')).map(str::trim) {
        let word = match word {
            "" | "none" => continue,
            "MD" | "other" => "motion",
            w => w,
        };
        if !seen.iter().any(|s| s == word) {
            seen.push(word.to_owned());
        }
    }
    seen
}

async fn receive<R: AsyncRead + Unpin>(mut read: R, mut buf: BytesMut, shared: Arc<Shared>) {
    let why = loop {
        match read_message(&mut read, &mut buf).await {
            Ok(m) => {
                let Some((to, pieces)) = shared.take(m) else { continue };
                for piece in pieces {
                    if to.send(piece).await.is_err() {
                        break;
                    }
                }
            }
            Err(e) => break e,
        }
    };
    shared.close(&why);
}

async fn keep_alive(shared: std::sync::Weak<Shared>) {
    loop {
        tokio::time::sleep(KEEP_ALIVE).await;
        let Some(shared) = shared.upgrade() else { return };
        let answer = shared.ask(cmd::LINK, shared.id(DEVICE), None, "").await;
        if shared.patient.load(Ordering::Acquire) {
            continue;
        }
        if let Err(e @ (Error::Timeout | Error::Connection(_))) = answer {
            return shared.close(&e);
        }
    }
}
