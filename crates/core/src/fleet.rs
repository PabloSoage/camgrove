//! Looks after the cameras: keeps a connection with each device, does things to many at once, and turns
//! what they see into alerts with a photo.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use camgrove_baichuan::settings::Switch;
use camgrove_baichuan::{Camera, Event, Login, Media, Moment, Quality};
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
const REMEMBERED: usize = 100;
/// How long to wait for a camera that is just connecting.
const PATIENCE: Duration = Duration::from_secs(6);
/// The same for one that has to wake up.
const WAKING: Duration = Duration::from_secs(15);
/// A camera with a battery is left alone when nobody has wanted anything of it for this long.
const REST: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 30 });

struct Device {
    login: Login,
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
        let (to, state) = watch::channel(State { rests: false, now: None, names: device.names });
        let wanted = Arc::new(Wanted { last: Mutex::new(Instant::now()), now: tokio::sync::Notify::new() });
        let (fleet, who) = (Arc::downgrade(&self.0), wanted.clone());
        let task = tokio::spawn(look_after(fleet, device.id.clone(), device.login.clone(), to, who));
        lock(&self.0.devices).insert(device.id, Device { login: device.login, state, wanted, task });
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
            Request::Discover => Response::Found(discover().await),
            Request::Ping => Response::Ok,
            // The hub answers these.
            Request::Pair { .. } | Request::Phones | Request::Unpair(_) => return Err(Problem::Unsupported),
        })
    }

    async fn add(&self, login: Login) -> Result<(), Problem> {
        let camera = Camera::connect(&login).await?;
        let names = names(&camera).await;
        drop(camera);
        // The same one again is a new password.
        let old =
            self.config().devices.into_iter().find(|d| (&d.login.host, d.login.port) == (&login.host, login.port));
        let id = old.map_or_else(random_id, |d| d.id);
        let device = DeviceConfig { id: id.clone(), login, names };
        self.configure(|c| match c.devices.iter_mut().find(|d| d.id == id) {
            Some(d) => *d = device.clone(),
            None => c.devices.push(device.clone()),
        })?;
        self.watch(device);
        Ok(())
    }

    fn home(&self) -> HomeInfo {
        let config = self.config();
        let devices = lock(&self.0.devices);
        let mut home = HomeInfo {
            groups: config.groups,
            left_out: config.left_out,
            modes: config.modes,
            guards: config.guards,
            ..HomeInfo::default()
        };
        // In the order in which they were added.
        for id in config.devices.iter().map(|d| &d.id) {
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
                problem: state.now.as_ref().and_then(|s| s.as_ref().err().copied()),
            });
            for (channel, name) in state.names.iter().enumerate() {
                let id = CameraId { device: id.clone(), channel: channel as u8 };
                home.cameras.push(CameraInfo { id, name: name.clone(), online: camera.is_some() || state.rests });
            }
        }
        home
    }

    /// The cameras that a target means, for an action.
    fn cameras(&self, to: &Target, action: Option<Action>) -> Result<Vec<CameraId>, Problem> {
        let home = self.home();
        let mut cameras: Vec<_> = match to {
            Target::These(list) => return Ok(list.clone()),
            Target::All => home.cameras.into_iter().map(|c| c.id).collect(),
            Target::Group(name) => home.groups.get(name).cloned().ok_or(Problem::Unknown)?,
        };
        if let Some(out) = action.and_then(|a| home.left_out.get(&a)) {
            cameras.retain(|c| !out.contains(c));
        }
        Ok(cameras)
    }

    /// The connection with a camera, waiting a little if it is on its way.
    async fn camera(&self, id: &CameraId) -> Result<Camera, Problem> {
        let mut state = {
            let devices = lock(&self.0.devices);
            let device = devices.get(&id.device).ok_or(Problem::Unknown)?;
            *lock(&device.wanted.last) = Instant::now();
            device.wanted.now.notify_one();
            device.state.clone()
        };
        let wait = if state.borrow().rests { WAKING } else { PATIENCE };
        let state = tokio::time::timeout(wait, state.wait_for(|s| s.now.is_some())).await;
        let state = state.map_err(|_| Problem::Unreachable)?.map_err(|_| Problem::Unknown)?;
        state.now.clone().unwrap_or(Err(Problem::Unreachable))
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

    async fn switches(&self, to: &Target) -> Result<BTreeMap<CameraId, BTreeMap<Action, bool>>, Problem> {
        let read = |camera: Camera, channel| async move {
            let mut on = BTreeMap::new();
            for action in [Action::SirenOnAlarm, Action::Email, Action::Push, Action::Recording, Action::Privacy] {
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
        let relay = Relay::start(self.camera(id).await?.live(id.channel, quality).await?);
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
        let login = lock(&self.0.devices).get(&id.device).ok_or(Problem::Unknown)?.login.clone();
        let camera = Camera::connect(&login).await?;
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
        let at = now();
        let new = {
            let mut alerts = lock(&self.0.alerts);
            let mut new = false;
            for what in &event.seen {
                let last = alerts.seen.insert((id.clone(), what.clone()), at);
                new |= last.is_none_or(|t| at.saturating_sub(t) > SAME.as_millis() as u64);
            }
            new
        };
        if !new {
            return;
        }
        let name = camera.channel_name(event.channel).await;
        let number = self.0.next_alert.fetch_add(1, Ordering::Relaxed);
        let alert = Alert { id: number, camera: id, name, seen: event.seen, at };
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
        let photo = camera.snapshot(event.channel, Quality::Sub).await.unwrap_or_else(|e| {
            tracing::warn!("no photo of an alert: {e}");
            Vec::new()
        });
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

async fn names(camera: &Camera) -> Vec<String> {
    let mut names = Vec::new();
    for channel in 0..camera.device().channels {
        names.push(camera.channel_name(channel).await);
    }
    names
}

/// Keeps the connection with a device, for as long as the fleet has it.
async fn look_after(fleet: Weak<Inner>, id: String, login: Login, state: watch::Sender<State>, wanted: Arc<Wanted>) {
    let tell = |now: Result<Camera, Problem>, names: Option<Vec<String>>| {
        let was = state.borrow().now.as_ref().map(|n| n.as_ref().err().copied());
        let is = now.as_ref().err().copied();
        state.send_modify(|s| {
            s.now = Some(now);
            s.rests = false;
            if let Some(names) = names {
                s.names = names;
            }
        });
        if let (true, Some(fleet)) = (was != Some(is), fleet.upgrade()) {
            let _ = fleet.news.send(News::Changed);
        }
    };
    let mut wait = Duration::from_secs(1);
    loop {
        match Camera::connect(&login).await {
            Ok(camera) => {
                wait = Duration::from_secs(1);
                // Before anything else, so that nothing is missed.
                let events = camera.events().await;
                let names = names(&camera).await;
                let changed = state.borrow().names != names;
                tell(Ok(camera.clone()), Some(names.clone()));
                if let (true, Some(inner)) = (changed, fleet.upgrade()) {
                    let save = |c: &mut Config| {
                        if let Some(d) = c.devices.iter_mut().find(|d| d.id == id) {
                            d.names = names;
                        }
                    };
                    let _ = Fleet(inner).configure(save);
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
        mock.over_udp("127.0.0.5:2015", None).await.unwrap();
        let file = std::env::temp_dir().join(random_id());
        let fleet = Fleet::start(Store::new(&file, None)).unwrap();
        let login = Login { host: "127.0.0.5".into(), port: 9, user: "admin".into(), password: "secret".into() };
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
