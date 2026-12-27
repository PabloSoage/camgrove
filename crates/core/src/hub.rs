//! A hub: a computer that is always on, next to the cameras. The apps talk with it from anywhere, with
//! encryption of today, and it talks with the cameras in their network, with what they know.

use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, broadcast};
use tokio::time::timeout;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

use crate::store::Phone;
use crate::wire::{self, Down, Hello, MAX_HELLO, VERSION, Want, Welcome};
use crate::{CameraId, Fleet, News, Problem, Request, Response, tls};

/// The apps say something every two minutes.
const SILENCE: Duration = Duration::from_secs(300);
const HANDSHAKE: Duration = Duration::from_secs(10);
/// Connections at once that have not yet said who they are.
const STRANGERS: usize = 32;
/// Things that one app can ask for at once.
const AT_ONCE: usize = 16;
const MAX_VOICE: usize = 256 << 10;

/// What an app needs to use a hub. It is written as a link, which also goes in a QR code.
#[derive(Clone, PartialEq, Eq)]
pub struct Pairing {
    /// The address of the hub and its port.
    pub address: String,
    /// The SHA-256 of its certificate.
    pub fingerprint: [u8; 32],
    /// What says that the app may come in. It is a secret.
    pub token: [u8; 32],
}

impl std::fmt::Debug for Pairing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pairing").field("address", &self.address).finish_non_exhaustive()
    }
}

impl std::fmt::Display for Pairing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "camgrove://{}/", self.address)?;
        self.fingerprint.iter().chain(&self.token).try_for_each(|b| write!(f, "{b:02x}"))
    }
}

impl FromStr for Pairing {
    type Err = Problem;

    fn from_str(s: &str) -> Result<Self, Problem> {
        let parts = s.trim().strip_prefix("camgrove://").and_then(|s| s.split_once('/'));
        let (address, digits) = parts.ok_or(Problem::Unknown)?;
        let digit = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
        let bytes: Option<Vec<u8>> =
            digits.as_bytes().chunks(2).map(|c| Some(digit(c[0])? << 4 | digit(*c.get(1)?)?)).collect();
        let bytes = bytes.filter(|b| b.len() == 64 && address.contains(':')).ok_or(Problem::Unknown)?;
        let (mut fingerprint, mut token) = ([0; 32], [0; 32]);
        fingerprint.copy_from_slice(&bytes[..32]);
        token.copy_from_slice(&bytes[32..]);
        Ok(Self { address: address.into(), fingerprint, token })
    }
}

/// Lets the apps use a [`Fleet`] through the network.
pub struct Hub {
    fleet: Fleet,
    listener: TcpListener,
    acceptor: TlsAcceptor,
    fingerprint: [u8; 32],
}

impl Hub {
    /// Listens at an address. The first time it makes its certificate.
    pub async fn bind(fleet: Fleet, address: &str) -> std::io::Result<Self> {
        let identity = match fleet.config().identity {
            Some(i) => i,
            None => {
                let new = tls::new_identity().map_err(std::io::Error::other)?;
                fleet.configure(|c| c.identity = Some(new.clone())).map_err(std::io::Error::other)?;
                new
            }
        };
        let fingerprint = tls::sha256(&identity.0);
        let acceptor = tls::server(identity).map_err(std::io::Error::other)?.into();
        Ok(Self { fleet, listener: TcpListener::bind(address).await?, acceptor, fingerprint })
    }

    /// The port it listens on.
    pub fn port(&self) -> std::io::Result<u16> {
        Ok(self.listener.local_addr()?.port())
    }

    /// Lets somebody else in. The apps will look for the hub at `address`.
    pub fn pair(&self, name: &str, address: &str) -> Result<Pairing, Problem> {
        pair(&self.fleet, self.fingerprint, name, address)
    }

    /// Who can come in.
    pub fn phones(&self) -> Vec<String> {
        phones(&self.fleet)
    }

    /// Attends the apps for ever.
    pub async fn serve(self) {
        let strangers = Arc::new(Semaphore::new(STRANGERS));
        let mut apps = tokio::task::JoinSet::new();
        loop {
            while apps.try_join_next().is_some() {}
            let stream = match self.listener.accept().await {
                Ok((s, _)) => s,
                Err(e) => {
                    tracing::warn!("cannot take a connection: {e}");
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                }
            };
            let Ok(stranger) = strangers.clone().try_acquire_owned() else { continue };
            let (fleet, acceptor, fingerprint) = (self.fleet.clone(), self.acceptor.clone(), self.fingerprint);
            apps.spawn(async move {
                let entered = timeout(HANDSHAKE, enter(&fleet, acceptor, stream)).await;
                drop(stranger);
                let Ok(Ok((stream, hello, who))) = entered else { return };
                let end = attend(fleet, fingerprint, stream, hello.want, &who).await;
                tracing::debug!("{who} left: {end:?}");
            });
        }
    }
}

fn pair(fleet: &Fleet, fingerprint: [u8; 32], name: &str, address: &str) -> Result<Pairing, Problem> {
    let mut token = [0; 32];
    aws_lc_rs::rand::fill(&mut token).map_err(|_| Problem::Storage)?;
    let phone = Phone { name: name.into(), token: tls::sha256(&token).to_vec() };
    fleet.configure(|c| {
        c.phones.retain(|p| p.name != name);
        c.phones.push(phone);
    })?;
    Ok(Pairing { address: address.into(), fingerprint, token })
}

fn phones(fleet: &Fleet) -> Vec<String> {
    fleet.config().phones.into_iter().map(|p| p.name).collect()
}

async fn answer(fleet: &Fleet, fingerprint: [u8; 32], request: Request) -> Response {
    match request {
        Request::Pair { name, address } => match pair(fleet, fingerprint, &name, &address) {
            Ok(link) => Response::Link(link.to_string()),
            Err(e) => Response::Problem(e),
        },
        Request::Phones => Response::Phones(phones(fleet)),
        Request::Unpair(name) => match fleet.configure(|c| c.phones.retain(|p| p.name != name)) {
            Ok(()) => Response::Ok,
            Err(e) => Response::Problem(e),
        },
        other => fleet.ask(other).await,
    }
}

type Entered = (TlsStream<TcpStream>, Hello, String);

async fn enter(fleet: &Fleet, acceptor: TlsAcceptor, stream: TcpStream) -> std::io::Result<Entered> {
    stream.set_nodelay(true)?;
    let mut stream = acceptor.accept(stream).await?;
    let hello: Hello = wire::receive(&mut stream, Some(MAX_HELLO)).await?;
    let problem = match name_of(fleet, &hello.token) {
        Some(_) if hello.version != VERSION => Problem::Version,
        Some(who) => return Ok((stream, hello, who)),
        None => Problem::NotPaired,
    };
    wire::send(&mut stream, &Welcome::Err(problem)).await?;
    Err(std::io::Error::other(problem))
}

/// Comparing digests of random tokens says nothing about the tokens, however long it takes.
fn name_of(fleet: &Fleet, token: &[u8; 32]) -> Option<String> {
    let digest = tls::sha256(token);
    fleet.config().phones.into_iter().find(|p| p.token == digest).map(|p| p.name)
}

async fn attend(
    fleet: Fleet,
    fingerprint: [u8; 32],
    mut stream: TlsStream<TcpStream>,
    want: Want,
    who: &str,
) -> std::io::Result<()> {
    let live = match want {
        Want::Control => return control(fleet, fingerprint, stream, who).await,
        Want::Talk(camera) => return talk(fleet, stream, &camera).await,
        Want::Live(camera, quality) => fleet.live(&camera, quality).await,
        Want::Play(camera, when, quality) => fleet.play(&camera, when, quality).await,
    };
    let mut live = match live {
        Ok(live) => live,
        Err(e) => return wire::send(&mut stream, &Welcome::Err(e)).await,
    };
    wire::send(&mut stream, &Welcome::Ok(())).await?;
    let (mut read, mut write) = tokio::io::split(stream);
    loop {
        tokio::select! {
            piece = live.recv() => match piece {
                Some(p) => wire::send(&mut write, &p).await?,
                None => return Ok(()),
            },
            // The app has nothing more to say here: whatever it is, it is leaving.
            _ = tokio::io::AsyncReadExt::read_u8(&mut read) => return Ok(()),
        }
    }
}

async fn talk(fleet: Fleet, mut stream: TlsStream<TcpStream>, camera: &CameraId) -> std::io::Result<()> {
    let talking = match fleet.talk(camera).await {
        Ok(t) => t,
        Err(e) => return wire::send(&mut stream, &Welcome::Err(e)).await,
    };
    wire::send(&mut stream, &Welcome::Ok(())).await?;
    wire::send(&mut stream, &talking.rate).await?;
    loop {
        // Nobody is silent for so long: a microphone also sends the silence.
        let voice: Vec<i16> = timeout(HANDSHAKE, wire::receive(&mut stream, Some(MAX_VOICE))).await??;
        if talking.voice.send(voice).await.is_err() {
            return Ok(());
        }
    }
}

async fn control(
    fleet: Fleet,
    fingerprint: [u8; 32],
    mut stream: TlsStream<TcpStream>,
    who: &str,
) -> std::io::Result<()> {
    let mut news = fleet.news();
    wire::send(&mut stream, &Welcome::Ok(())).await?;
    tracing::info!("{who} is here");
    let (mut read, mut write) = tokio::io::split(stream);
    let (to, mut out) = tokio::sync::mpsc::channel::<Down>(AT_ONCE);
    let answers = to.clone();
    let writer = async {
        while let Some(message) = out.recv().await {
            wire::send(&mut write, &message).await?;
        }
        Ok(())
    };
    let teller = async {
        loop {
            match news.recv().await {
                Ok(n) => drop(to.send(Down::News(n)).await),
                // Too slow for all of it: let it ask again.
                Err(broadcast::error::RecvError::Lagged(_)) => drop(to.send(Down::News(News::Changed)).await),
                Err(broadcast::error::RecvError::Closed) => return Ok(()),
            }
        }
    };
    let reader = async {
        let mut asked = tokio::task::JoinSet::new();
        loop {
            let (id, request) = timeout(SILENCE, wire::receive_up(&mut read)).await??;
            // Whoever was let in may have been put out since.
            if !fleet.config().phones.iter().any(|p| p.name == who) {
                return Ok(());
            }
            let Some(request) = request else {
                drop(answers.send(Down::Answer(id, Response::Problem(Problem::Version))).await);
                continue;
            };
            while asked.len() >= AT_ONCE {
                asked.join_next().await;
            }
            while asked.try_join_next().is_some() {}
            let (fleet, answers) = (fleet.clone(), answers.clone());
            asked.spawn(async move {
                drop(answers.send(Down::Answer(id, answer(&fleet, fingerprint, request).await)).await)
            });
        }
    };
    tokio::select! {
        end = writer => end,
        end = teller => end,
        end = reader => end,
    }
}
