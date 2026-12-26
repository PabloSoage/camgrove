//! What every garita program shares: the cameras of a home and what is asked of them, done either from
//! here ([`Fleet`]) or by a hub that is always on ([`Remote`]).

mod api;
mod discover;
mod fleet;
mod hub;
mod meter;
mod remote;
mod store;
mod tls;
mod wire;

pub use api::*;
pub use discover::discover;
pub use fleet::Fleet;
pub use garita_baichuan as baichuan;
pub use garita_baichuan::settings::{Encoding, Encodings, Switch};
pub use garita_baichuan::{Login, Media, Quality, VideoCodec};
pub use hub::{Hub, Pairing};
pub use meter::{Measured, Meter};
pub use remote::Remote;
pub use store::{Config, DeviceConfig, Phone, Store};
use tokio::sync::{broadcast, mpsc};

/// The cameras, wherever they are looked after.
#[derive(Clone)]
pub enum Home {
    /// From this program.
    Here(Fleet),
    /// From a hub.
    Hub(Remote),
}

impl Home {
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
}
