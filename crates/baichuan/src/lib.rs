//! The protocol that Reolink cameras, recorders and hubs speak on TCP port 9000, which its owner calls
//! Baichuan: login, settings, events, and live video and audio over one connection.
//!
//! Written from [reolink_aio](https://github.com/starkillerOG/reolink_aio) (MIT), and from what the
//! official app does for the live video and the talk, which that library does not have.

mod adpcm;
mod client;
pub mod cmd;
pub mod crypt;
mod detection;
mod documents;
mod far;
pub mod frame;
mod hidden;
pub mod media;
#[cfg(feature = "mock")]
pub mod mock;
mod more;
mod ptz;
mod recordings;
pub mod settings;
mod sps;
mod talk;
mod udp;
pub mod xml;

pub use adpcm::decode_adpcm;
pub use client::{Camera, Device, Event, Live, Login, Quality};
pub use detection::{Channel, Detector, Disk, MOTION, Plan, Sizes, Zone};
pub use documents::{Chime, Field};
pub use far::{is_uid, tidy_host, uid_in};
pub use hidden::{Area, Hidden};
pub use media::{Media, VideoCodec};
pub use more::{Patrol, User, UserChange};
pub use ptz::{Preset, Turn};
pub use recordings::{Moment, Piece, Recordings};
pub use talk::Talk;

/// What can go wrong with a camera.
#[derive(Clone, Debug, thiserror::Error)]
pub enum Error {
    /// The camera is not there, or it stopped being.
    #[error("no connection with the camera: {0}")]
    Connection(String),
    /// The servers of its maker do not answer for that number (UID).
    #[error("nobody knows a camera with that number")]
    UnknownNumber,
    /// The servers of its maker know it, but it is not connected to them.
    #[error("the camera is not connected to the internet")]
    Offline,
    /// It takes too long.
    #[error("the camera does not answer")]
    Timeout,
    /// The name or the password are not right.
    #[error("the camera does not accept the user or the password")]
    Login,
    /// The device is tied to an account of its maker and refuses to be used without it.
    #[error("the camera only accepts its maker's account: it has to be reset to be a local device")]
    AccountDevice,
    /// The camera said no, with its code.
    #[error("the camera refused it (code {0})")]
    Refused(u16),
    /// The camera does not have this.
    #[error("the camera does not have this")]
    Unsupported,
    /// Something arrived that makes no sense.
    #[error("the camera sent something unexpected: {0}")]
    Protocol(String),
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::Connection(e.to_string())
    }
}
