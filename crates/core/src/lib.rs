//! What every camgrove program shares: the cameras of a home and what is asked of them, done either from
//! here ([`Fleet`]) or by a hub that is always on ([`Remote`]).

mod api;
mod discover;
mod fleet;
mod hub;
mod mail;
mod meter;
mod mp4;
mod relay;
mod remote;
mod scan;
mod store;
mod tls;
mod wire;

pub use api::*;
pub use camgrove_baichuan as baichuan;
pub use camgrove_baichuan::settings::{Encoding, Encodings, Health, Kind, Setting, Switch};
pub use camgrove_baichuan::{
    Area, Chime, Detector, Disk, Field, Hidden, Login, MOTION, Media, Moment, Patrol, Piece, Plan, Preset, Quality,
    Recordings, Sizes, Turn, User, UserChange, VideoCodec, Zone, decode_adpcm, is_uid,
};
pub use discover::discover;
pub use fleet::Fleet;
pub use hub::{Hub, Pairing};
pub use mail::Mail;
pub use meter::{Measured, Meter};
pub use mp4::Mp4;
pub use remote::Remote;
pub use scan::*;
pub use store::{Config, DeviceConfig, Phone, Store};
use tokio::sync::{broadcast, mpsc};

/// A conversation with whoever is in front of a camera.
pub struct Talking {
    /// Samples per second that it takes, of one channel.
    pub rate: u32,
    /// Where to put the voice. Dropping it hangs up.
    pub voice: mpsc::Sender<Vec<i16>>,
}

/// The cameras, wherever they are looked after.
#[derive(Clone)]
pub enum Home {
    /// From this program.
    Here(Fleet),
    /// From a hub.
    Hub(Remote),
}

impl Home {
    /// The home of the settings: through a hub if they have one. Needs a tokio runtime.
    pub fn open(store: Store) -> std::io::Result<Self> {
        match store.load()?.hub {
            Some(link) => {
                let pairing: Pairing = link.parse().map_err(std::io::Error::other)?;
                Ok(Self::Hub(Remote::start(pairing).map_err(std::io::Error::other)?))
            }
            None => Ok(Self::Here(Fleet::start(store)?)),
        }
    }

    /// Sets the hub to use, or none, for the next time that the home is opened. The cameras added here
    /// are kept for when there is no hub.
    pub fn set_hub(store: &Store, hub: Option<&Pairing>) -> std::io::Result<()> {
        let mut config = store.load()?;
        config.hub = hub.map(Pairing::to_string);
        store.save(&config)
    }

    /// The phone has another network: looks at once whether everything is still there.
    pub fn retry(&self) {
        match self {
            Self::Here(f) => f.retry(),
            Self::Hub(r) => r.retry(),
        }
    }

    /// Asks for something and waits for it.
    pub async fn ask(&self, request: Request) -> Response {
        match self {
            Self::Here(f) => f.ask(request).await,
            Self::Hub(r) => r.ask(request).await,
        }
    }

    /// What happens from now on.
    pub fn news(&self) -> broadcast::Receiver<News> {
        match self {
            Self::Here(f) => f.news(),
            Self::Hub(r) => r.news(),
        }
    }

    /// Live video and audio, until the result is dropped.
    pub async fn live(&self, camera: &CameraId, quality: Quality) -> Result<mpsc::Receiver<Media>, Problem> {
        match self {
            Self::Here(f) => f.live(camera, quality).await,
            Self::Hub(r) => r.live(camera, quality).await,
        }
    }
    /// A recording, as fast as it is taken, until it ends or the result is dropped.
    pub async fn play(
        &self,
        camera: &CameraId,
        when: (Moment, Moment),
        quality: Quality,
    ) -> Result<mpsc::Receiver<Media>, Problem> {
        match self {
            Self::Here(f) => f.play(camera, when, quality).await,
            Self::Hub(r) => r.play(camera, when, quality).await,
        }
    }

    /// Talks through the loudspeaker of a camera.
    pub async fn talk(&self, camera: &CameraId) -> Result<Talking, Problem> {
        match self {
            Self::Here(f) => f.talk(camera).await,
            Self::Hub(r) => r.talk(camera).await,
        }
    }
}
