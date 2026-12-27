//! What goes inside the encryption: messages in binary, with their length before.

use std::io::{Error, ErrorKind, Result};

use camgrove_baichuan::{Moment, Quality};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::{CameraId, News, Problem, Request, Response};

/// It changes when the messages do.
pub(crate) const VERSION: u16 = 1;
/// A photo or a picture of video fits.
const MAX: usize = 16 << 20;
/// Before knowing who it is, very little is listened to.
pub(crate) const MAX_HELLO: usize = 512;

/// The first message.
#[derive(Serialize, Deserialize)]
pub(crate) struct Hello {
    pub version: u16,
    pub token: [u8; 32],
    pub want: Want,
}

/// What a connection is for. Video has its own, so that it does not delay an alert.
#[derive(Serialize, Deserialize)]
pub(crate) enum Want {
    Control,
    Live(CameraId, Quality),
    Play(CameraId, (Moment, Moment), Quality),
    /// The hub says the samples per second, and then only listens.
    Talk(CameraId),
}

/// The answer to it.
pub(crate) type Welcome = std::result::Result<(), Problem>;

/// From the hub.
#[derive(Serialize, Deserialize)]
pub(crate) enum Down {
    Answer(u32, Response),
    News(News),
}

/// To the hub.
pub(crate) type Up = (u32, Request);

pub(crate) async fn send<W: AsyncWrite + Unpin>(to: &mut W, message: &impl Serialize) -> Result<()> {
    let mut data = postcard::to_extend(message, vec![0; 4]).map_err(Error::other)?;
    let len = data.len() - 4;
    if len > MAX {
        return Err(ErrorKind::InvalidData.into());
    }
    data[..4].copy_from_slice(&(len as u32).to_le_bytes());
    to.write_all(&data).await?;
    to.flush().await
}

pub(crate) async fn receive<T: DeserializeOwned>(from: &mut (impl AsyncRead + Unpin), max: Option<usize>) -> Result<T> {
    postcard::from_bytes(&bytes(from, max).await?).map_err(Error::other)
}

/// The next [`Up`]. The request is nothing if it is of a newer app and this hub does not know it.
pub(crate) async fn receive_up(from: &mut (impl AsyncRead + Unpin)) -> Result<(u32, Option<Request>)> {
    read_up(&bytes(from, None).await?)
}

fn read_up(data: &[u8]) -> Result<(u32, Option<Request>)> {
    let (id, request) = postcard::take_from_bytes(data).map_err(Error::other)?;
    Ok((id, postcard::from_bytes(request).ok()))
}

async fn bytes(from: &mut (impl AsyncRead + Unpin), max: Option<usize>) -> Result<Vec<u8>> {
    let len = from.read_u32_le().await? as usize;
    if len > max.unwrap_or(MAX) {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut data = Vec::new();
    // Memory is taken as it arrives, and not because somebody says how much is coming.
    from.take(len as u64).read_to_end(&mut data).await?;
    if data.len() < len {
        return Err(ErrorKind::UnexpectedEof.into());
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_of_a_newer_app_is_known_as_such() {
        let up: Up = (300, Request::Ping);
        let known = read_up(&postcard::to_allocvec(&up).unwrap()).unwrap();
        assert!(matches!(known, (300, Some(Request::Ping))));
        let newer = postcard::to_allocvec(&(301u32, 9999u32)).unwrap();
        assert!(matches!(read_up(&newer).unwrap(), (301, None)));
        assert!(read_up(&[]).is_err());
    }
}
