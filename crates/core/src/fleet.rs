//! Looks after the cameras: keeps a connection with each device, does things to many at once, and turns
//! what they see into alerts with a photo.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use camgrove_baichuan::settings::Switch;
use camgrove_baichuan::{Camera, Detector, Event, Login, Media, Moment, Quality, is_uid, tidy_host};
use tokio::sync::{broadcast, mpsc, watch};
use tokio::task::{JoinHandle, JoinSet};

use crate::relay::Relay;
use crate::store::{Config, DeviceConfig, Store};
use crate::{
    Action, Alert, CameraId, CameraInfo, DeviceInfo, HomeInfo, Maintenance, News, Problem, Request, Response, Talking,
    Target, discover,
};

/// The siren stops by itself after this, in case whoever sounded it cannot.
const SIREN: Duration = Duration::from_secs(180);
/// The same thing again within this time is the same alert.
const SAME: Duration = Duration::from_secs(30);
/// How long the address of a camera has before its maker is asked where it is.
const LATE: Duration = Duration::from_millis(2500);
const REMEMBERED: usize = 100;
/// How long to wait for a camera that is just connecting.
const PATIENCE: Duration = Duration::from_secs(6);
/// The same for one that has to wake up.
const WAKING: Duration = Duration::from_secs(15);
/// A camera with a battery is left alone when nobody has wanted anything of it for this long.
const REST: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 30 });

struct Device {
    login: Login,
    uid: Option<String>,
    state: watch::Receiver<State>,
    wanted: Arc<Wanted>,
    task: JoinHandle<()>,
}

impl Drop for Device {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// When somebody wanted something of a device.
struct Wanted {
    last: Mutex<Instant>,
    now: tokio::sync::Notify,
}

#[derive(Clone)]
struct State {
    /// It has a battery and it rests: it is there if somebody wants it.
    rests: bool,
    /// Nothing while it is the first time.
    now: Option<Result<Camera, Problem>>,
    names: Vec<String>,
    /// The channels whose camera is not connected to its recorder.
    away: Vec<u8>,
}

#[derive(Default)]
struct Alerts {
    /// The newest is the last.
    last: VecDeque<Alert>,
    /// When each camera last saw each thing.
    seen: HashMap<(CameraId, String), u64>,
}

/// The video of a camera, while somebody looks at it.
type Slot = Arc<tokio::sync::Mutex<Option<Relay>>>;

struct Inner {
    store: Store,
    config: Mutex<Config>,
    devices: Mutex<BTreeMap<String, Device>>,
    alerts: Mutex<Alerts>,
    next_alert: AtomicU64,
    sirens: Mutex<HashMap<CameraId, JoinHandle<()>>>,
    lives: Mutex<HashMap<(CameraId, Quality), Slot>>,
    /// The port where the e-mails of the cameras are taken.
    mail: Mutex<Option<u16>>,
    news: broadcast::Sender<News>,
    again: tokio::sync::Notify,
}

impl Drop for Inner {
    fn drop(&mut self) {
        lock(&self.sirens).values().for_each(JoinHandle::abort);
    }
}

/// The cameras of a home, looked after from this program. Copies of it are the same one.
#[derive(Clone)]
pub struct Fleet(Arc<Inner>);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

impl Fleet {
    /// Starts looking after the cameras of the settings. Needs a tokio runtime.
    pub fn start(store: Store) -> std::io::Result<Self> {
        let config = store.load()?;
        let fleet = Self(Arc::new(Inner {
            config: Mutex::new(config.clone()),
            devices: Mutex::default(),
            alerts: Mutex::new(Alerts { last: store.alerts().into(), seen: HashMap::new() }),
            // Numbers go on growing after a restart.
            next_alert: AtomicU64::new(now()),
            sirens: Mutex::default(),
            lives: Mutex::default(),
            mail: Mutex::default(),
            news: broadcast::channel(64).0,
            again: tokio::sync::Notify::new(),
            store,
        }));
        for device in config.devices {
            fleet.watch(device);
        }
        Ok(fleet)
    }

    /// What happens from now on.
    pub fn news(&self) -> broadcast::Receiver<News> {
        self.0.news.subscribe()
    }

    /// Tries now with the devices that are not there.
    pub fn retry(&self) {
        self.0.again.notify_waiters();
    }

    /// The settings as they are.
    pub(crate) fn config(&self) -> Config {
        lock(&self.0.config).clone()
    }

    /// Changes the settings and saves them, or leaves them as they were.
    pub(crate) fn configure(&self, change: impl FnOnce(&mut Config)) -> Result<(), Problem> {
        let mut config = lock(&self.0.config);
        let mut new = config.clone();
        change(&mut new);
        self.0.store.save(&new).map_err(|e| {
            tracing::error!("cannot save the settings: {e}");
            Problem::Storage
        })?;
        *config = new;
        drop(config);
        let _ = self.0.news.send(News::Changed);
        Ok(())
    }

    fn watch(&self, device: DeviceConfig) {
        let (to, state) = watch::channel(State { rests: false, now: None, names: device.names, away: Vec::new() });
        let wanted = Arc::new(Wanted { last: Mutex::new(Instant::now()), now: tokio::sync::Notify::new() });
        let (fleet, who) = (Arc::downgrade(&self.0), wanted.clone());
        let (login, uid) = (device.login, device.uid);
        let task = tokio::spawn(look_after(fleet, device.id.clone(), login.clone(), uid.clone(), to, who));
        lock(&self.0.devices).insert(device.id, Device { login, uid, state, wanted, task });
    }

    /// Asks for something and waits for it.
    pub async fn ask(&self, request: Request) -> Response {
        self.answer(request).await.unwrap_or_else(Response::Problem)
    }

    async fn answer(&self, request: Request) -> Result<Response, Problem> {
        Ok(match request {
            Request::Home => Response::Home(self.home()),
            Request::Switches(to) => Response::Switches(self.switches(&to).await?),
            Request::Do { action, on, to } => Response::Done(self.act(action, on, &to).await?),
            Request::Photo(id, quality) => {
                Response::Photo(self.camera(&id).await?.snapshot(id.channel, quality).await?)
            }
            Request::Encodings(id) => Response::Encodings(self.camera(&id).await?.encodings(id.channel).await?),
            Request::Qualities(id) => Response::Qualities(self.camera(&id).await?.qualities(id.channel).await?),
            Request::SetQuality(id, quality, to) => {
                self.camera(&id).await?.set_quality(id.channel, quality, &to).await?;
                Response::Ok
            }
            Request::Settings(id) => Response::Settings(self.camera(&id).await?.settings(id.channel).await?),
            Request::Set(id, name, value) => {
                self.camera(&id).await?.set(id.channel, &name, &value).await?;
                Response::Ok
            }
            Request::DeviceSettings(device) => Response::Settings(self.device(device).await?.device_settings().await?),
            Request::SetDevice(device, changes) => {
                self.device(device).await?.set_device(&changes).await?;
                Response::Ok
            }
            Request::Health(id) => Response::Health(self.camera(&id).await?.health(id.channel).await),
            Request::Turn(id, turn, speed) => {
                self.camera(&id).await?.turn_to(id.channel, turn, speed).await?;
                Response::Ok
            }
            Request::Presets(id) => Response::Presets(self.camera(&id).await?.presets(id.channel).await?),
            Request::GoTo(id, preset) => {
                self.camera(&id).await?.go_to(id.channel, preset).await?;
                Response::Ok
            }
            Request::SavePreset(id, preset) => {
                self.camera(&id).await?.save_preset(id.channel, &preset).await?;
                Response::Ok
            }
            Request::ForgetPreset(id, preset) => {
                self.camera(&id).await?.forget_preset(id.channel, preset).await?;
                Response::Ok
            }
            Request::Zoom(id) => {
                let (now, from, to) = self.camera(&id).await?.zoom(id.channel).await?;
                Response::Zoom(now, from, to)
            }
            Request::SetZoom(id, to) => {
                self.camera(&id).await?.set_zoom(id.channel, to).await?;
                Response::Ok
            }
            Request::Replies(id) => Response::Replies(self.camera(&id).await?.replies(id.channel).await?),
            Request::Reply(id, reply) => {
                self.camera(&id).await?.reply(id.channel, reply).await?;
                Response::Ok
            }
            Request::Days(id, year, month) if (1..=12).contains(&month) => {
                Response::Days(self.camera(&id).await?.recorded_days(id.channel, year, month).await?)
            }
            Request::Days(..) => return Err(Problem::Unknown),
            Request::Recordings(id, date, quality) => {
                Response::Recordings(self.camera(&id).await?.recordings(id.channel, date, quality).await?)
            }
            Request::Maintain(device, what) => {
                let camera = self.camera(&CameraId { device, channel: 0 }).await?;
                match what {
                    Maintenance::Reboot => camera.reboot().await?,
                    Maintenance::SetClock => camera.set_clock(local_time().0).await?,
                    Maintenance::Update => camera.update().await?,
                }
                Response::Ok
            }
            Request::SetMode(name, steps) => {
                self.configure(|c| {
                    c.modes.remove(&name);
                    if !steps.is_empty() {
                        c.modes.insert(name, steps);
                    }
                })?;
                Response::Ok
            }
            Request::Mode(name) => {
                let steps = self.config().modes.remove(&name).ok_or(Problem::Unknown)?;
                let mut done = BTreeMap::new();
                for step in steps {
                    if step.on {
                        self.let_them(step.action, &step.to).await;
                    }
                    for (id, problem) in self.act(step.action, step.on, &step.to).await? {
                        // What failed once stays said.
                        let all = done.entry(id).or_insert(problem);
                        *all = all.or(problem);
                    }
                }
                Response::Done(done)
            }
            Request::SetGuard(guard) => {
                self.configure(|c| match c.guards.iter_mut().find(|g| g.name == guard.name) {
                    Some(g) => *g = guard,
                    None => c.guards.push(guard),
                })?;
                Response::Ok
            }
            Request::RemoveGuard(name) => {
                self.configure(|c| c.guards.retain(|g| g.name != name))?;
                Response::Ok
            }
            Request::Alerts => Response::Alerts(lock(&self.0.alerts).last.iter().rev().cloned().collect()),
            Request::AlertPhoto(id) => {
                let store = self.0.store.clone();
                let kept = tokio::task::spawn_blocking(move || store.kept_alert(id)).await;
                let photo = kept.ok().and_then(Result::ok).map(|k| k.1).filter(|p| !p.is_empty());
                Response::Photo(photo.ok_or(Problem::Unknown)?)
            }
            Request::AddDevice(login) => {
                self.add(login).await?;
                Response::Ok
            }
            Request::RemoveDevice(id) => {
                self.configure(|c| {
                    c.devices.retain(|d| d.id != id);
                    let lists = c.groups.values_mut().chain(c.left_out.values_mut());
                    lists.for_each(|l| l.retain(|camera| camera.device != id));
                    c.groups.retain(|_, l| !l.is_empty());
                })?;
                lock(&self.0.devices).remove(&id);
                Response::Ok
            }
            Request::SetGroup(name, cameras) => {
                self.configure(|c| {
                    c.groups.remove(&name);
                    if !cameras.is_empty() {
                        c.groups.insert(name, cameras);
                    }
                })?;
                Response::Ok
            }
            Request::SetLeftOut(action, cameras) => {
                self.configure(|c| drop(c.left_out.insert(action, cameras)))?;
                Response::Ok
            }
            Request::Documents(id) => Response::Names(self.camera(&id).await?.documents(id.channel).await),
            Request::Document(id, name) => Response::Fields(self.camera(&id).await?.document(id.channel, &name).await?),
            Request::SetDocument(id, name, fields) => {
                self.camera(&id).await?.set_document(id.channel, &name, &fields).await?;
                Response::Ok
            }
            Request::Detectors(id) => Response::Detectors(self.camera(&id).await?.detectors(id.channel).await?),
            Request::SetDetector(id, to) => {
                self.camera(&id).await?.set_detector(id.channel, &to).await?;
                Response::Ok
            }
            Request::Hidden(id) => Response::Hidden(self.camera(&id).await?.hidden(id.channel).await?),
            Request::SetHidden(id, to) => {
                self.camera(&id).await?.set_hidden(id.channel, &to).await?;
                Response::Ok
            }
            Request::Plans(id) => Response::Plans(self.camera(&id).await?.plans(id.channel).await?),
            Request::SetPlan(id, plan) => {
                self.camera(&id).await?.set_plan(id.channel, &plan).await?;
                Response::Ok
            }
            Request::CopyDetection(from, to) => Response::Done(self.copy_detection(&from, &to).await?),
            Request::Disks(id) => Response::Disks(self.device(id).await?.disks().await?),
            Request::Format(id, disk) => {
                self.device(id).await?.format(disk).await?;
                Response::Ok
            }
            Request::TryEmail(id) => {
                self.device(id).await?.try_email().await?;
                Response::Ok
            }
            Request::Rename(id, name) => {
                self.device(id.clone()).await?.rename(&name).await?;
                // It says its name when it is entered.
                if let Some(d) = self.config().devices.into_iter().find(|d| d.id == id) {
                    self.watch(d);
                }
                Response::Ok
            }
            Request::Hide(id, away) => {
                self.hide(&id, away)?;
                Response::Ok
            }
            Request::Chimes(id) => Response::Chimes(self.camera(&id).await?.chimes(id.channel).await?),
            Request::SetChime(id, chime) => {
                self.camera(&id).await?.set_chime(id.channel, &chime).await?;
                Response::Ok
            }
            Request::Ring(id, chime, tune) => {
                self.camera(&id).await?.ring(id.channel, chime, tune).await?;
                Response::Ok
            }
            Request::SilenceChime(id, chime, seconds) => {
                self.camera(&id).await?.silence_chime(id.channel, chime, seconds).await?;
                Response::Ok
            }
            Request::Scenes(device) => {
                let (now, all) = self.camera(&CameraId { device, channel: 0 }).await?.scenes().await?;
                Response::Scenes(now, all)
            }
            Request::SetScene(device, scene) => {
                self.camera(&CameraId { device, channel: 0 }).await?.set_scene(scene).await?;
                Response::Ok
            }
            Request::WatchPoint(id) => {
                let (on, seconds) = self.camera(&id).await?.watch_point(id.channel).await?;
                Response::WatchPoint(on, seconds)
            }
            Request::SetWatchPoint { camera, on, seconds, here } => {
                self.camera(&camera).await?.set_watch_point(camera.channel, on, seconds, here).await?;
                Response::Ok
            }
            Request::Patrols(id) => Response::Patrols(self.camera(&id).await?.patrols(id.channel).await?),
            Request::Patrol(id, patrol, go) => {
                self.camera(&id).await?.patrol(id.channel, patrol, go).await?;
                Response::Ok
            }
            Request::RecordNow(id, seconds) => {
                self.camera(&id).await?.record_now(id.channel, seconds).await?;
                Response::Ok
            }
            Request::SecondLens(id) => {
                Response::SecondLens(self.camera(&id).await?.second_lens(id.channel).await.unwrap_or(false))
            }
            Request::Users(device) => {
                Response::Users(self.camera(&CameraId { device, channel: 0 }).await?.users().await?)
            }
            Request::ChangeUser(device, change) => {
                self.camera(&CameraId { device, channel: 0 }).await?.change_user(&change).await?;
                Response::Ok
            }
            Request::Anywhere(device, on) => {
                self.anywhere(device, on).await?;
                Response::Ok
            }
            Request::MailHere(id) => {
                self.mail_here(&id).await?;
                Response::Ok
            }
            Request::General => {
                let devices = self.home().devices.into_iter().filter(|d| d.problem.is_none()).map(|d| d.id).collect();
                let all = Action::LASTING.to_vec();
                Response::General(self.general_of(devices, all).await)
            }
            Request::Whole { action, on, to } => Response::Done(self.whole(action, on, &to).await?),
            Request::SetGeneral(device, action, on) => {
                let switch = action.switch().ok_or(Problem::Unsupported)?;
                self.camera(&CameraId { device, channel: 0 }).await?.turn_in_general(switch, on).await?;
                Response::Ok
            }
            Request::Discover => Response::Found(discover().await),
            Request::Ping => Response::Ok,
            // The hub answers these.
            Request::Pair { .. } | Request::Phones | Request::Unpair(_) => return Err(Problem::Unsupported),
        })
    }

    async fn add(&self, mut login: Login) -> Result<(), Problem> {
        login.host = tidy_host(&login.host);
        let camera = Camera::connect(&login).await?;
        let names = names(&camera).await.0;
        drop(camera);
        // The same one again is a new password.
        let old =
            self.config().devices.into_iter().find(|d| (&d.login.host, d.login.port) == (&login.host, login.port));
        let (id, uid, hidden) = old.map_or_else(|| (random_id(), None, Vec::new()), |d| (d.id, d.uid, d.hidden));
        let device = DeviceConfig { id: id.clone(), login, uid, names, hidden };
        self.configure(|c| match c.devices.iter_mut().find(|d| d.id == id) {
            Some(d) => *d = device.clone(),
            None => c.devices.push(device.clone()),
        })?;
        self.watch(device);
        Ok(())
    }

    async fn anywhere(&self, device: String, on: bool) -> Result<(), Problem> {
        let uid = match on {
            true => Some(self.camera(&CameraId { device: device.clone(), channel: 0 }).await?.number().await?),
            false => None,
        };
        let mut changed = None;
        self.configure(|c| {
            if let Some(d) = c.devices.iter_mut().find(|d| d.id == device) {
                d.uid = uid;
                changed = Some(d.clone());
            }
        })?;
        self.watch(changed.ok_or(Problem::Unknown)?);
        Ok(())
    }

    /// From now on the cameras can leave their e-mails at this port.
    pub(crate) fn takes_mail(&self, port: u16) -> Result<(), Problem> {
        if self.config().mail.is_none() {
            let mut key = vec![0; 32];
            aws_lc_rs::rand::fill(&mut key).map_err(|_| Problem::Storage)?;
            self.configure(|c| c.mail = Some(key))?;
        }
        *lock(&self.0.mail) = Some(port);
        Ok(())
    }

    /// The user and the password with which a camera leaves its e-mails. Each has its own.
    fn sender_of(&self, id: &CameraId) -> Option<(String, String)> {
        let key = aws_lc_rs::hmac::Key::new(aws_lc_rs::hmac::HMAC_SHA256, &self.config().mail?);
        let user = format!("{}.{}@camgrove", id.device, id.channel);
        let tag = aws_lc_rs::hmac::sign(&key, user.as_bytes());
        // As long as the shortest that the cameras take.
        Some((user, tag.as_ref()[..10].iter().map(|b| format!("{b:02x}")).collect()))
    }

    /// Which camera leaves an e-mail, if it is one.
    pub(crate) fn sender(&self, user: &str, password: &str) -> Option<CameraId> {
        let id = self.home().cameras.into_iter().map(|c| c.id).find(|id| {
            let of = self.sender_of(id);
            of.is_some_and(|(u, p)| {
                u == user && crate::tls::sha256(p.as_bytes()) == crate::tls::sha256(password.as_bytes())
            })
        });
        if id.is_none() {
            tracing::warn!("somebody who is not a camera wants to leave an e-mail");
        }
        id
    }

    pub(crate) fn name_of(&self, id: &CameraId) -> String {
        self.home().cameras.into_iter().find(|c| c.id == *id).map(|c| c.name).unwrap_or_default()
    }

    /// A camera wrote that it saw something.
    pub(crate) fn wrote(&self, id: CameraId, name: String, seen: Vec<String>, photo: Vec<u8>) {
        if self.is_new(&id, &seen) {
            let fleet = self.clone();
            tokio::spawn(async move { fleet.tell(id, name, seen, async { photo }).await });
        }
    }

    async fn mail_here(&self, id: &CameraId) -> Result<(), Problem> {
        let port = (*lock(&self.0.mail)).ok_or(Problem::Unsupported)?;
        let (user, password) = self.sender_of(id).ok_or(Problem::Unsupported)?;
        let host = lock(&self.0.devices).get(&id.device).ok_or(Problem::Unknown)?.login.host.clone();
        let camera = self.camera(id).await?;
        let own = own_address(&host).await.ok_or(Problem::Unreachable)?.to_string();
        let mut fields = camera.document(id.channel, "mail_server").await?;
        let port = port.to_string();
        let mut put = 0;
        for f in &mut fields {
            let value = match f.path.rsplit('/').next().unwrap_or_default() {
                "smtpServer" => &own,
                "smtpPort" => &port,
                "userName" | "loginUser" | "address1" => &user,
                "password" => &password,
                "address2" | "address3" => "",
                "ssl" | "anonymous" => "0",
                "attachment" => "picture",
                _ => continue,
            };
            put += u8::from(f.path.ends_with("smtpServer") || f.path.ends_with("password"));
            value.clone_into(&mut f.value);
        }
        if put < 2 {
            return Err(Problem::Unsupported);
        }
        camera.set_document(id.channel, "mail_server", &fields).await?;
        Ok(camera.turn(id.channel, Switch::Email, true).await?)
    }

    fn home(&self) -> HomeInfo {
        let config = self.config();
        let devices = lock(&self.0.devices);
        let mut home = HomeInfo {
            groups: config.groups,
            left_out: config.left_out,
            modes: config.modes,
            guards: config.guards,
            mail: lock(&self.0.mail).is_some(),
            ..HomeInfo::default()
        };
        // In the order in which they were added.
        for (id, hidden) in config.devices.iter().map(|d| (&d.id, &d.hidden)) {
            let Some(device) = devices.get(id) else { continue };
            let state = device.state.borrow().clone();
            let camera = state.now.as_ref().and_then(|s| s.as_ref().ok());
            let info = camera.map(|c| c.device().clone()).unwrap_or_default();
            home.devices.push(DeviceInfo {
                id: id.clone(),
                name: if info.name.is_empty() { device.login.host.clone() } else { info.name },
                host: device.login.host.clone(),
                model: info.model,
                firmware: info.firmware,
                recorder: info.recorder || state.names.len() > 1,
                hidden: hidden
                    .iter()
                    .map(|&n| (n, state.names.get(usize::from(n)).cloned().unwrap_or_default()))
                    .collect(),
                anywhere: device.uid.is_some() || is_uid(&device.login.host),
                problem: state.now.as_ref().and_then(|s| s.as_ref().err().copied()),
            });
            for (channel, name) in state.names.iter().enumerate().filter(|(_, n)| !n.is_empty()) {
                let channel = channel as u8;
                if hidden.contains(&channel) {
                    continue;
                }
                let id = CameraId { device: id.clone(), channel };
                let online = (camera.is_some() && !state.away.contains(&channel)) || state.rests;
                home.cameras.push(CameraInfo { id, name: name.clone(), online });
            }
        }
        home
    }

    /// The cameras that a target means, for an action.
    fn cameras(&self, to: &Target, action: Option<Action>) -> Result<Vec<CameraId>, Problem> {
        let home = self.home();
        // Those that are not connected to their recorder cannot do anything: it is known already.
        let away = |id: &CameraId| {
            let devices = lock(&self.0.devices);
            let state = devices.get(&id.device).map(|d| d.state.borrow().clone());
            state.is_some_and(|s| matches!(s.now, Some(Ok(_))) && s.away.contains(&id.channel))
        };
        let mut cameras: Vec<_> = match to {
            Target::These(list) => return Ok(list.clone()),
            Target::All => home.cameras.into_iter().map(|c| c.id).collect(),
            Target::Device(device) => {
                home.cameras.into_iter().map(|c| c.id).filter(|id| id.device == *device).collect()
            }
            Target::Group(name) => home.groups.get(name).cloned().ok_or(Problem::Unknown)?,
        };
        if let Some(out) = action.and_then(|a| home.left_out.get(&a)) {
            cameras.retain(|c| !out.contains(c));
        }
        cameras.retain(|c| !away(c));
        Ok(cameras)
    }

    /// The connection with a camera, waiting a little if it is on its way.
    async fn camera(&self, id: &CameraId) -> Result<Camera, Problem> {
        let (mut state, far) = {
            let devices = lock(&self.0.devices);
            let device = devices.get(&id.device).ok_or(Problem::Unknown)?;
            *lock(&device.wanted.last) = Instant::now();
            device.wanted.now.notify_one();
            (device.state.clone(), device.uid.is_some() || is_uid(&device.login.host))
        };
        let wait = if far || state.borrow().rests { WAKING } else { PATIENCE };
        let state = tokio::time::timeout(wait, state.wait_for(|s| s.now.is_some())).await;
        let state = state.map_err(|_| Problem::Unreachable)?.map_err(|_| Problem::Unknown)?;
        state.now.clone().unwrap_or(Err(Problem::Unreachable))
    }

    /// How to enter a device by its number.
    fn login_outside(&self, id: &CameraId) -> Option<Login> {
        let devices = lock(&self.0.devices);
        let device = devices.get(&id.device)?;
        let host = device.uid.clone().or_else(|| Some(device.login.host.clone()).filter(|h| is_uid(h)))?;
        Some(Login { host, ..device.login.clone() })
    }

    /// Does the same to many cameras at once, so that a slow one does not hold the others.
    async fn each<T, F>(
        &self,
        cameras: Vec<CameraId>,
        what: impl Fn(Camera, u8) -> F,
    ) -> BTreeMap<CameraId, Result<T, Problem>>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, Problem>> + Send + 'static,
    {
        let mut results = BTreeMap::new();
        let mut all = JoinSet::new();
        for id in cameras {
            match self.camera(&id).await {
                Ok(camera) => {
                    let done = what(camera, id.channel);
                    all.spawn(async move { (id, done.await) });
                }
                Err(e) => drop(results.insert(id, Err(e))),
            }
        }
        results.extend(all.join_all().await);
        results
    }

    /// What the recorders of these devices let their cameras do. Those that are only a camera are not there.
    async fn general_of(&self, devices: Vec<String>, actions: Vec<Action>) -> BTreeMap<String, BTreeMap<Action, bool>> {
        let devices = devices.into_iter().map(|device| CameraId { device, channel: 0 }).collect();
        let read = |camera: Camera, _| {
            let actions = if camera.device().recorder { actions.clone() } else { Vec::new() };
            async move {
                let mut on = BTreeMap::new();
                for action in actions {
                    if let Some(switch) = action.switch()
                        && let Ok(is) = camera.is_on_in_general(switch).await
                    {
                        on.insert(action, is);
                    }
                }
                Ok(on)
            }
        };
        let all = self.each(devices, read).await;
        all.into_iter().filter_map(|(id, on)| Some((id.device, on.ok().filter(|o| !o.is_empty())?))).collect()
    }

    /// Has the recorders of these cameras let them do it.
    async fn let_them(&self, action: Action, to: &Target) {
        let (Some(switch), Ok(cameras)) = (action.switch(), self.cameras(to, Some(action))) else { return };
        let devices: BTreeSet<_> = cameras.into_iter().map(|c| c.device).collect();
        for (device, is) in self.general_of(devices.into_iter().collect(), vec![action]).await {
            if is.get(&action) == Some(&false)
                && let Ok(camera) = self.camera(&CameraId { device, channel: 0 }).await
                && let Err(e) = camera.turn_in_general(switch, true).await
            {
                tracing::warn!("a recorder does not let its cameras: {e}");
            }
        }
    }

    async fn whole(
        &self,
        action: Action,
        on: bool,
        to: &Target,
    ) -> Result<BTreeMap<CameraId, Option<Problem>>, Problem> {
        let Some(switch) = action.switch() else { return self.act(action, on, to).await };
        let own = self.each(self.cameras(to, Some(action))?, move |camera, channel| async move {
            Ok(camera.is_on(channel, switch).await?)
        });
        let own = own.await;
        let devices: BTreeSet<_> = own.keys().map(|id| id.device.clone()).collect();
        let general = self.general_of(devices.into_iter().collect(), vec![action]).await;
        let entire = matches!(to, Target::All | Target::Device(_));
        let mut done = BTreeMap::new();
        for (device, is) in &general {
            // The recorder is not only of a group.
            if is.get(&action) == Some(&on) || !(on || entire) {
                continue;
            }
            let camera = self.camera(&CameraId { device: device.clone(), channel: 0 }).await?;
            let problem = camera.turn_in_general(switch, on).await.err().map(Problem::from);
            let theirs = own.iter().filter(|(id, _)| id.device == *device);
            done.extend(theirs.map(|(id, _)| (id.clone(), problem)));
        }
        let mut these = Vec::new();
        for (id, is) in &own {
            let general = general.contains_key(&id.device);
            let some = own.iter().any(|(c, is)| c.device == id.device && matches!(is, Ok(true)));
            match is {
                Err(Problem::Unsupported) => drop(done.remove(id)),
                Err(p) => drop(done.insert(id.clone(), Some(*p))),
                // What each camera of a recorder had is kept, unless nobody would do it.
                Ok(_) if !general || if on { !some } else { !entire } => these.push(id.clone()),
                Ok(_) => {}
            }
        }
        if !these.is_empty() {
            done.append(&mut self.act(action, on, &Target::These(these)).await?);
        }
        Ok(done)
    }

    async fn switches(&self, to: &Target) -> Result<BTreeMap<CameraId, BTreeMap<Action, bool>>, Problem> {
        let read = |camera: Camera, channel| async move {
            let mut on = BTreeMap::new();
            for action in Action::LASTING {
                let switch = action.switch().unwrap_or(Switch::Email);
                if let Ok(is) = camera.is_on(channel, switch).await {
                    on.insert(action, is);
                }
            }
            Ok(on)
        };
        let all = self.each(self.cameras(to, None)?, read).await;
        Ok(all.into_iter().filter_map(|(id, on)| Some((id, on.ok()?))).collect())
    }

    async fn device(&self, id: String) -> Result<Camera, Problem> {
        self.camera(&CameraId { device: id, channel: 0 }).await
    }

    async fn copy_detection(
        &self,
        from: &CameraId,
        to: &Target,
    ) -> Result<BTreeMap<CameraId, Option<Problem>>, Problem> {
        let first = self.camera(from).await?;
        let (detectors, plans) = (first.detectors(from.channel).await?, first.plans(from.channel).await?);
        let mut others = self.cameras(to, None)?;
        others.retain(|id| id != from);
        let (detectors, plans) = (Arc::new(detectors), Arc::new(plans));
        let copy = |camera: Camera, channel| {
            let (detectors, plans) = (detectors.clone(), plans.clone());
            async move {
                // Only what both have.
                for own in camera.detectors(channel).await? {
                    let Some(d) = detectors.iter().find(|d| d.kind == own.kind && d.most == own.most) else { continue };
                    let sizes = own.sizes.and(d.sizes);
                    let seconds = own.seconds.and(d.seconds);
                    let to = Detector { sensitivity: d.sensitivity, seconds, sizes, ..own.clone() };
                    if to != own {
                        camera.set_detector(channel, &to).await?;
                    }
                }
                for own in camera.plans(channel).await? {
                    let same = plans.iter().find(|p| p.task == own.task && p.kind == own.kind);
                    if let Some(plan) = same.filter(|p| **p != own) {
                        camera.set_plan(channel, plan).await?;
                    }
                }
                Ok(())
            }
        };
        Ok(self.each(others, copy).await.into_iter().map(|(id, r)| (id, r.err())).collect())
    }

    fn hide(&self, id: &CameraId, away: bool) -> Result<(), Problem> {
        self.configure(|c| {
            let Some(d) = c.devices.iter_mut().find(|d| d.id == id.device) else { return };
            d.hidden.retain(|n| *n != id.channel);
            if away {
                d.hidden.push(id.channel);
                d.hidden.sort_unstable();
                let lists = c.groups.values_mut().chain(c.left_out.values_mut());
                lists.for_each(|l| l.retain(|camera| camera != id));
                c.groups.retain(|_, l| !l.is_empty());
            }
        })?;
        let _ = self.0.news.send(News::Changed);
        Ok(())
    }

    async fn act(&self, action: Action, on: bool, to: &Target) -> Result<BTreeMap<CameraId, Option<Problem>>, Problem> {
        // Silence is for all, also for those that are left out when it sounds.
        let filter = (on || action != Action::Siren).then_some(action);
        let done = self
            .each(self.cameras(to, filter)?, move |camera, channel| async move {
                match action.switch() {
                    Some(switch) => camera.turn(channel, switch, on).await?,
                    None if action == Action::Siren => camera.siren(channel, on).await?,
                    None => camera.spotlight(channel, on).await?,
                }
                Ok(())
            })
            .await;
        if action == Action::Siren {
            for id in done.iter().filter(|(_, r)| r.is_ok()).map(|(id, _)| id) {
                self.hush_later(id, on);
            }
        }
        Ok(done.into_iter().map(|(id, r)| (id, r.err())).collect())
    }

    fn hush_later(&self, id: &CameraId, on: bool) {
        let mut sirens = lock(&self.0.sirens);
        if let Some(old) = sirens.remove(id) {
            old.abort();
        }
        if on {
            let (inner, camera) = (Arc::downgrade(&self.0), id.clone());
            let later = async move {
                tokio::time::sleep(SIREN).await;
                let Some(inner) = inner.upgrade() else { return };
                if let Ok(c) = Fleet(inner).camera(&camera).await {
                    let _ = c.siren(camera.channel, false).await;
                }
            };
            sirens.insert(id.clone(), tokio::spawn(later));
        }
    }

    /// Live video and audio, until the result is dropped.
    pub async fn live(&self, id: &CameraId, quality: Quality) -> Result<mpsc::Receiver<Media>, Problem> {
        let slot = lock(&self.0.lives).entry((id.clone(), quality)).or_default().clone();
        // If two come at once, the second waits for the video that the first is opening.
        let mut slot = slot.lock().await;
        if let Some(from) = slot.as_ref().and_then(Relay::join) {
            return Ok(from);
        }
        let mut camera = self.camera(id).await?;
        if camera.relayed()
            && let Some(login) = self.login_outside(id)
        {
            match Camera::connect_outside(&login).await {
                Ok(own) => camera = own,
                // Better a slow one than none: it may not take more connections.
                Err(e) => tracing::debug!("no connection only for a video: {e}"),
            }
        }
        let relay = Relay::start(camera.live(id.channel, quality).await?);
        let from = relay.join().ok_or(Problem::Unreachable)?;
        *slot = Some(relay);
        Ok(from)
    }

    /// A recording, as fast as it is taken, until it ends or the result is dropped.
    pub async fn play(
        &self,
        id: &CameraId,
        (start, end): (Moment, Moment),
        quality: Quality,
    ) -> Result<mpsc::Receiver<Media>, Problem> {
        // It has its own connection: whoever watches may stop, and the alerts must not.
        let (login, uid) = {
            let devices = lock(&self.0.devices);
            let device = devices.get(&id.device).ok_or(Problem::Unknown)?;
            (device.login.clone(), device.uid.clone())
        };
        let camera = enter(&login, uid.as_deref()).await?;
        let mut playing = camera.play(id.channel, start, end, quality).await?;
        let (to, from) = mpsc::channel(8);
        tokio::spawn(async move {
            while let Some(piece) = playing.next().await {
                if to.send(piece).await.is_err() {
                    break;
                }
            }
            drop(playing);
            // Time for it to be told to stop, before the connection closes.
            tokio::time::sleep(Duration::from_millis(300)).await;
            drop(camera);
        });
        Ok(from)
    }

    /// Talks through the loudspeaker of a camera, until what sends the voice is dropped.
    pub async fn talk(&self, id: &CameraId) -> Result<Talking, Problem> {
        let mut talk = self.camera(id).await?.talk(id.channel).await?;
        let rate = talk.rate();
        let (voice, mut said) = mpsc::channel::<Vec<i16>>(32);
        tokio::spawn(async move {
            while let Some(samples) = said.recv().await {
                if talk.say(&samples).await.is_err() {
                    return;
                }
            }
        });
        Ok(Talking { rate, voice })
    }

    /// The guards that mind what a camera saw do their part.
    async fn alarm(&self, camera: &CameraId, seen: &[String]) {
        let minute = local_time().1;
        for guard in self.config().guards.into_iter().filter(|g| g.minds(seen, minute)) {
            if !self.cameras(&guard.cameras, None).is_ok_and(|c| c.contains(camera)) {
                continue;
            }
            tracing::info!("{}: {camera} saw {}", guard.name, seen.join(", "));
            for action in guard.actions {
                if let Err(e) = self.act(action, true, &guard.to).await {
                    tracing::warn!("{}: {e}", guard.name);
                }
            }
        }
    }

    async fn saw(&self, camera: &Camera, device: &str, event: Event) {
        let id = CameraId { device: device.into(), channel: event.channel };
        let hidden = |c: &Config| c.devices.iter().any(|d| d.id == id.device && d.hidden.contains(&id.channel));
        if hidden(&self.config()) || !self.is_new(&id, &event.seen) {
            return;
        }
        let name = camera.channel_name(event.channel).await;
        let photo = async {
            camera.snapshot(event.channel, Quality::Sub).await.unwrap_or_else(|e| {
                tracing::warn!("no photo of an alert: {e}");
                Vec::new()
            })
        };
        self.tell(id, name, event.seen, photo).await;
    }

    /// Whether a camera has not just seen the same.
    fn is_new(&self, id: &CameraId, seen: &[String]) -> bool {
        let at = now();
        let mut alerts = lock(&self.0.alerts);
        let mut new = false;
        for what in seen {
            let last = alerts.seen.insert((id.clone(), what.clone()), at);
            new |= last.is_none_or(|t| at.saturating_sub(t) > SAME.as_millis() as u64);
        }
        new
    }

    /// Tells everybody that a camera saw something, and then shows its photo.
    async fn tell(&self, id: CameraId, name: String, seen: Vec<String>, photo: impl Future<Output = Vec<u8>>) {
        let number = self.0.next_alert.fetch_add(1, Ordering::Relaxed);
        let alert = Alert { id: number, camera: id, name, seen, at: now() };
        let (fleet, whose, what) = (self.clone(), alert.camera.clone(), alert.seen.clone());
        tokio::spawn(async move { fleet.alarm(&whose, &what).await });
        let mut old = Vec::new();
        {
            let mut alerts = lock(&self.0.alerts);
            alerts.last.push_back(alert.clone());
            while alerts.last.len() > REMEMBERED {
                old.extend(alerts.last.pop_front());
            }
        }
        // First the alert, which cannot wait for the photo.
        let _ = self.0.news.send(News::Alert(alert.clone()));
        let photo = photo.await;
        let store = self.0.store.clone();
        let kept = photo.clone();
        let keep = tokio::task::spawn_blocking(move || {
            if let Err(e) = store.keep_alert(&alert, &kept) {
                tracing::warn!("cannot keep an alert: {e}");
            }
            old.iter().for_each(|a| store.forget_alert(a.id));
        });
        // Whoever hears of the photo may ask for it.
        let _ = keep.await;
        if !photo.is_empty() {
            let _ = self.0.news.send(News::Photo(number, photo));
        }
    }
}

/// The time here, and the minute of the day.
fn local_time() -> (Moment, u16) {
    let now = jiff::Zoned::now();
    let small = |n: i8| n.unsigned_abs();
    let date = (now.year().unsigned_abs(), small(now.month()), small(now.day()));
    let time = (small(now.hour()), small(now.minute()), small(now.second()));
    (Moment { date, time }, u16::from(time.0) * 60 + u16::from(time.1))
}

fn random_id() -> String {
    let mut bytes = [0u8; 4];
    // It only has to be different from the others.
    if aws_lc_rs::rand::fill(&mut bytes).is_err() {
        bytes = (now() as u32).to_le_bytes();
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The names of the cameras of a device, by channel. Those of the channels without a camera are empty.
async fn names(camera: &Camera) -> (Vec<String>, Vec<u8>) {
    let channels = camera.channels().await;
    let mut asked = tokio::task::JoinSet::new();
    let mut names = vec![String::new(); camera.device().channels.into()];
    for channel in channels.iter().filter(|c| c.taken).map(|c| c.number) {
        let camera = camera.clone();
        asked.spawn(async move { (channel, camera.channel_name(channel).await) });
    }
    while let Some(answer) = asked.join_next().await {
        if let Ok((channel, name)) = answer {
            // One without a name is still a camera.
            if let Some(place) = names.get_mut(usize::from(channel)) {
                *place = if name.is_empty() { (channel + 1).to_string() } else { name };
            }
        }
    }
    (names, channels.into_iter().filter(|c| c.taken && !c.online).map(|c| c.number).collect())
}

/// Enters a device: at its address, or through the servers of its maker if it does not answer there.
async fn enter(login: &Login, uid: Option<&str>) -> Result<Camera, camgrove_baichuan::Error> {
    use camgrove_baichuan::Error;
    let Some(uid) = uid else { return Camera::connect(login).await };
    let near = Camera::connect(login);
    let far = async {
        tokio::time::sleep(LATE).await;
        Camera::connect(&Login { host: uid.into(), ..login.clone() }).await
    };
    tokio::pin!(near, far);
    tokio::select! {
        r = &mut near => match r {
            Err(Error::Connection(_) | Error::Timeout) => far.await,
            other => other,
        },
        r = &mut far => match r {
            Err(_) => near.await,
            entered => entered,
        },
    }
}

/// The address with which this computer goes to a camera. Nothing is sent.
async fn own_address(host: &str) -> Option<std::net::IpAddr> {
    let socket = tokio::net::UdpSocket::bind("0.0.0.0:0").await.ok()?;
    // With only a number, the way to anywhere. That address is of the documentation: it is of nobody.
    let to = if is_uid(host) { "192.0.2.1" } else { host };
    socket.connect((to, 9)).await.ok()?;
    Some(socket.local_addr().ok()?.ip())
}

/// Keeps the connection with a device, for as long as the fleet has it.
async fn look_after(
    fleet: Weak<Inner>,
    id: String,
    login: Login,
    uid: Option<String>,
    state: watch::Sender<State>,
    wanted: Arc<Wanted>,
) {
    let tell = |now: Result<Camera, Problem>, names: Option<(Vec<String>, Vec<u8>)>| {
        let was = state.borrow().now.as_ref().map(|n| n.as_ref().err().copied());
        let is = now.as_ref().err().copied();
        state.send_modify(|s| {
            s.now = Some(now);
            s.rests = false;
            if let Some((names, away)) = names {
                (s.names, s.away) = (names, away);
            }
        });
        if let (true, Some(fleet)) = (was != Some(is), fleet.upgrade()) {
            let _ = fleet.news.send(News::Changed);
        }
    };
    let mut wait = Duration::from_secs(1);
    loop {
        match enter(&login, uid.as_deref()).await {
            Ok(camera) => {
                wait = Duration::from_secs(1);
                // Before anything else, so that nothing is missed.
                let events = camera.events().await;
                let mut channels = camera.channels_news();
                let keep = |names: Vec<String>| {
                    if let Some(inner) = fleet.upgrade() {
                        let save = |c: &mut Config| {
                            if let Some(d) = c.devices.iter_mut().find(|d| d.id == id) {
                                d.names = names;
                            }
                        };
                        let _ = Fleet(inner).configure(save);
                    }
                };
                // What it has said until now is about to be read.
                camera.channels().await;
                channels.mark_unchanged();
                let now = names(&camera).await;
                let changed = state.borrow().names != now.0;
                tell(Ok(camera.clone()), Some(now.clone()));
                if changed {
                    keep(now.0);
                }
                let sleeps = camera.sleeps();
                // Whoever has waited for it to connect uses it from now.
                *lock(&wanted.last) = Instant::now();
                let idle = async {
                    if !sleeps {
                        std::future::pending::<()>().await;
                    }
                    loop {
                        let more = REST.saturating_sub(lock(&wanted.last).elapsed());
                        if more.is_zero() {
                            return;
                        }
                        tokio::time::sleep(more).await;
                    }
                };
                tokio::pin!(idle);
                let mut rests = false;
                if let Ok(mut events) = events {
                    loop {
                        let event = tokio::select! {
                            e = events.recv() => e,
                            () = camera.closed() => break,
                            Ok(()) = channels.changed() => {
                                let now = names(&camera).await;
                                let renamed = state.borrow().names != now.0;
                                if renamed || state.borrow().away != now.1 {
                                    state.send_modify(|s| (s.names, s.away) = now.clone());
                                    if renamed {
                                        keep(now.0);
                                    }
                                    let Some(inner) = fleet.upgrade() else { return };
                                    let _ = inner.news.send(News::Changed);
                                }
                                continue;
                            }
                            () = &mut idle => {
                                rests = true;
                                break;
                            }
                        };
                        let Some(inner) = fleet.upgrade() else { return };
                        match event {
                            Ok(e) if !e.seen.is_empty() => {
                                let (camera, id) = (camera.clone(), id.clone());
                                tokio::spawn(async move { Fleet(inner).saw(&camera, &id, e).await });
                            }
                            Err(broadcast::error::RecvError::Closed) => break,
                            _ => {}
                        }
                    }
                } else {
                    tokio::select! {
                        () = camera.closed() => {}
                        () = &mut idle => rests = true,
                    }
                }
                // One with a battery also goes to sleep by itself.
                if rests || sleeps {
                    drop(camera);
                    state.send_modify(|s| (s.now, s.rests) = (None, true));
                    // The notice may be an old one.
                    while lock(&wanted.last).elapsed() >= REST {
                        wanted.now.notified().await;
                    }
                    if !rests {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                    continue;
                }
                tell(Err(Problem::Unreachable), None);
            }
            Err(e) => {
                tracing::debug!("{}: {e}", login.host);
                let problem = Problem::from(e);
                tell(Err(problem), None);
                // A wrong password does not get better, and cameras lock out who insists.
                if matches!(problem, Problem::Login | Problem::AccountDevice) {
                    wait = Duration::from_secs(600);
                }
            }
        }
        let Some(inner) = fleet.upgrade() else { return };
        tokio::select! {
            () = tokio::time::sleep(wait) => wait = (wait * 2).min(Duration::from_secs(60)),
            () = inner.again.notified() => wait = Duration::from_secs(1),
        }
    }
}

#[cfg(all(test, feature = "mock"))]
mod battery {
    use camgrove_baichuan::mock::{Mock, Model};

    use super::*;

    /// It is only over UDP, at the address of its own that the port asks for.
    #[tokio::test]
    async fn a_camera_with_a_battery_rests_and_comes_back() {
        let mock = Mock::start("127.0.0.1:0", Model::default()).await.unwrap();
        // Apart from what else there may be in this computer; macOS only has the first one.
        let own = if cfg!(target_os = "macos") { "127.0.0.1" } else { "127.0.0.5" };
        mock.over_udp(&format!("{own}:2015"), None).await.unwrap();
        let file = std::env::temp_dir().join(random_id());
        let fleet = Fleet::start(Store::new(&file, None)).unwrap();
        let login = Login { host: own.into(), port: 9, user: "admin".into(), password: "secret".into() };
        assert!(matches!(fleet.ask(Request::AddDevice(login)).await, Response::Ok));
        let id = fleet.home().cameras[0].id.clone();
        let resting = |f: &Fleet| lock(&f.0.devices)[&id.device].state.borrow().rests;
        for _ in 0..2 {
            assert!(matches!(fleet.ask(Request::Photo(id.clone(), Quality::Sub)).await, Response::Photo(_)));
            assert!(!resting(&fleet));
            tokio::time::sleep(REST * 3).await;
            assert!(resting(&fleet));
            assert!(fleet.home().cameras[0].online);
        }
        std::fs::remove_file(file).unwrap();
    }
}
