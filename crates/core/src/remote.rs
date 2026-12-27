//! The cameras as a hub tells of them.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use camgrove_baichuan::{Media, Moment, Quality};
use rustls::pki_types::ServerName;
use tokio::net::TcpStream;
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, timeout};
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use crate::wire::{self, Down, Hello, Up, VERSION, Want, Welcome};
use crate::{CameraId, News, Pairing, Problem, Request, Response, Talking, tls};

const CONNECT: Duration = Duration::from_secs(10);
/// Doing something to all the cameras can take a while if one is not there.
const ANSWER: Duration = Duration::from_secs(40);
/// Seldom, so that the phone sleeps, and often enough for the routers in between.
const PING: Duration = Duration::from_secs(120);
const PATIENCE: Duration = Duration::from_secs(8);

struct Inner {
    pairing: Pairing,
    connector: TlsConnector,
    /// Where to ask, or why not. Nothing while it is the first time.
    line: watch::Sender<Option<Result<mpsc::Sender<Up>, Problem>>>,
    waiting: Mutex<HashMap<u32, oneshot::Sender<Response>>>,
    next: AtomicU32,
    news: broadcast::Sender<News>,
    again: tokio::sync::Notify,
}

struct Task(JoinHandle<()>);

impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// A hub, from an app. Copies of it are the same one.
#[derive(Clone)]
pub struct Remote {
    inner: Arc<Inner>,
    _task: Arc<Task>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Remote {
    /// Starts talking with a hub, and goes on trying if it is not there. Needs a tokio runtime.
    pub fn start(pairing: Pairing) -> Result<Self, Problem> {
        let connector = tls::client(pairing.fingerprint).map_err(|_| Problem::Unreachable)?.into();
        let inner = Arc::new(Inner {
            pairing,
            connector,
            line: watch::channel(None).0,
            waiting: Mutex::default(),
            next: AtomicU32::new(0),
            news: broadcast::channel(64).0,
            again: tokio::sync::Notify::new(),
        });
        let task = tokio::spawn(stay(Arc::downgrade(&inner)));
        Ok(Self { inner, _task: Arc::new(Task(task)) })
    }

    /// What happens from now on.
    pub fn news(&self) -> broadcast::Receiver<News> {
        self.inner.news.subscribe()
    }

    /// Tries now, and not when it was going to: the phone has a network again.
    pub fn retry(&self) {
        self.inner.again.notify_one();
    }

    /// Asks for something and waits for it.
    pub async fn ask(&self, request: Request) -> Response {
        self.answer(request).await.unwrap_or_else(Response::Problem)
    }

    async fn answer(&self, request: Request) -> Result<Response, Problem> {
        let mut line = self.inner.line.subscribe();
        let line = timeout(PATIENCE, line.wait_for(Option::is_some)).await;
        let line = line.map_err(|_| Problem::Unreachable)?.map_err(|_| Problem::Unreachable)?.clone();
        let line = line.unwrap_or(Err(Problem::Unreachable))?;
        self.inner.ask(&line, request).await
    }

    /// Live video and audio, until the result is dropped.
    pub async fn live(&self, camera: &CameraId, quality: Quality) -> Result<mpsc::Receiver<Media>, Problem> {
        let mut stream = self.inner.enter(Want::Live(camera.clone(), quality)).await?;
        let (to, from) = mpsc::channel(60);
        tokio::spawn(async move {
            let mut until_key = false;
            loop {
                let piece: Media = tokio::select! {
                    p = wire::receive(&mut stream, None) => match p {
                        Ok(p) => p,
                        Err(_) => return,
                    },
                    () = to.closed() => return,
                };
                let video = matches!(piece, Media::Video { .. });
                match piece {
                    Media::Video { key: true, .. } => until_key = false,
                    Media::Video { .. } if until_key => continue,
                    _ => {}
                }
                until_key |= to.try_send(piece).is_err() && video;
            }
        });
        Ok(from)
    }

    /// A recording, as fast as it is taken, until it ends or the result is dropped.
    pub async fn play(
        &self,
        camera: &CameraId,
        when: (Moment, Moment),
        quality: Quality,
    ) -> Result<mpsc::Receiver<Media>, Problem> {
        let mut stream = self.inner.enter(Want::Play(camera.clone(), when, quality)).await?;
        let (to, from) = mpsc::channel(8);
        tokio::spawn(async move {
            // If nobody takes it, it stops being read, and the hub and the camera wait too.
            while let Ok(piece) = wire::receive::<Media>(&mut stream, None).await {
                if to.send(piece).await.is_err() {
                    return;
                }
            }
        });
        Ok(from)
    }

    /// Talks through the loudspeaker of a camera, until what sends the voice is dropped.
    pub async fn talk(&self, camera: &CameraId) -> Result<Talking, Problem> {
        let mut stream = self.inner.enter(Want::Talk(camera.clone())).await?;
        let rate = timeout(CONNECT, wire::receive(&mut stream, None)).await;
        let rate = rate.map_err(|_| Problem::Unreachable)?.map_err(|_| Problem::Unreachable)?;
        let (voice, mut said) = mpsc::channel::<Vec<i16>>(32);
        tokio::spawn(async move {
            while let Some(samples) = said.recv().await {
                if wire::send(&mut stream, &samples).await.is_err() {
                    return;
                }
            }
        });
        Ok(Talking { rate, voice })
    }
}

impl Inner {
    async fn enter(&self, want: Want) -> Result<TlsStream<TcpStream>, Problem> {
        let name = ServerName::try_from("camgrove").map_err(|_| Problem::Unreachable)?;
        let entering = async {
            let stream = TcpStream::connect(&self.pairing.address).await.map_err(|_| Problem::Unreachable)?;
            let _ = stream.set_nodelay(true);
            let mut stream = self.connector.connect(name, stream).await.map_err(|e| {
                let other = e.get_ref().and_then(|e| e.downcast_ref::<rustls::Error>());
                match other {
                    Some(rustls::Error::InvalidCertificate(_)) => Problem::WrongHub,
                    _ => Problem::Unreachable,
                }
            })?;
            let hello = Hello { version: VERSION, token: self.pairing.token, want };
            wire::send(&mut stream, &hello).await.map_err(|_| Problem::Unreachable)?;
            let welcome: Welcome = wire::receive(&mut stream, None).await.map_err(|_| Problem::Unreachable)?;
            welcome.map(|()| stream)
        };
        timeout(CONNECT, entering).await.unwrap_or(Err(Problem::Unreachable))
    }

    async fn ask(&self, line: &mpsc::Sender<Up>, request: Request) -> Result<Response, Problem> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (to, from) = oneshot::channel();
        lock(&self.waiting).insert(id, to);
        let asked = async {
            line.send((id, request)).await.map_err(|_| Problem::Unreachable)?;
            from.await.map_err(|_| Problem::Unreachable)
        };
        let answer = timeout(ANSWER, asked).await.unwrap_or(Err(Problem::Unreachable));
        lock(&self.waiting).remove(&id);
        answer
    }

    /// Talks until the connection is lost.
    async fn talk(self: &Arc<Self>, stream: TlsStream<TcpStream>) -> std::io::Result<()> {
        let (mut read, mut write) = tokio::io::split(stream);
        let (line, mut out) = mpsc::channel::<Up>(16);
        self.line.send_replace(Some(Ok(line.clone())));
        let _ = self.news.send(News::Hub(None));
        let writer = async {
            while let Some(up) = out.recv().await {
                wire::send(&mut write, &up).await?;
            }
            Ok(())
        };
        let reader = async {
            loop {
                match wire::receive(&mut read, None).await? {
                    Down::News(n) => drop(self.news.send(n)),
                    Down::Answer(id, response) => {
                        if let Some(to) = lock(&self.waiting).remove(&id) {
                            let _ = to.send(response);
                        }
                    }
                }
            }
        };
        let pinger = async {
            let mut tick = tokio::time::interval_at(Instant::now() + PING, PING);
            loop {
                tokio::select! {
                    _ = tick.tick() => {}
                    // The network changed: is it still there?
                    () = self.again.notified() => {}
                }
                let answer = timeout(PATIENCE, self.ask(&line, Request::Ping)).await;
                if !matches!(answer, Ok(Ok(_))) {
                    return Err(std::io::ErrorKind::TimedOut.into());
                }
            }
        };
        tokio::select! {
            end = writer => end,
            end = reader => end,
            end = pinger => end,
        }
    }
}

async fn stay(inner: Weak<Inner>) {
    let mut wait = Duration::from_secs(1);
    let mut told = None;
    loop {
        let Some(hub) = inner.upgrade() else { return };
        let problem = match hub.enter(Want::Control).await {
            Ok(stream) => {
                (wait, told) = (Duration::from_secs(1), None);
                let end = hub.talk(stream).await;
                tracing::debug!("the hub is lost: {end:?}");
                Problem::Unreachable
            }
            Err(e) => e,
        };
        hub.line.send_replace(Some(Err(problem)));
        // Whoever waits for an answer will not have it.
        lock(&hub.waiting).clear();
        if told.replace(problem) != Some(problem) {
            let _ = hub.news.send(News::Hub(Some(problem)));
        }
        tokio::select! {
            () = tokio::time::sleep(wait) => wait = (wait * 2).min(Duration::from_secs(60)),
            () = hub.again.notified() => wait = Duration::from_secs(1),
        }
    }
}
