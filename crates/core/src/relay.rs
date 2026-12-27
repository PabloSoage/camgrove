//! The video of a camera is asked for once, however many are looking at it. Whoever comes later starts
//! at once, with what came since the last whole picture, and does not wait for the next one.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use camgrove_baichuan::Live;
use camgrove_baichuan::Media;
use tokio::sync::mpsc;
use tokio::time::timeout;

/// Without anything for this long, it is over: whoever looks will open it again.
const SILENCE: Duration = Duration::from_secs(8);
/// How many pieces a viewer may be behind.
const BEHIND: usize = 64;
/// The most that is remembered. More than this between two whole pictures is not worth it.
const MOST: usize = 24 << 20;

struct Viewer {
    to: mpsc::Sender<Media>,
    /// It was late, and can only go on from a whole picture.
    late: bool,
}

#[derive(Default)]
struct State {
    info: Option<Media>,
    /// Since the last whole picture, without the sound.
    recent: Vec<Media>,
    bytes: usize,
    viewers: Vec<Viewer>,
    over: bool,
}

/// A video that is open. It closes when nobody looks.
#[derive(Clone)]
pub(crate) struct Relay(Arc<Mutex<State>>);

impl Relay {
    pub fn start(mut live: Live) -> Self {
        let relay = Self(Arc::default());
        let this = relay.clone();
        tokio::spawn(async move {
            while let Ok(Some(piece)) = timeout(SILENCE, live.next()).await {
                if !this.state().take(piece) {
                    break;
                }
            }
            let mut state = this.state();
            state.over = true;
            state.viewers.clear();
        });
        relay
    }

    /// Another viewer, if it is still open.
    pub fn join(&self) -> Option<mpsc::Receiver<Media>> {
        self.state().join()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    fn join(&mut self) -> Option<mpsc::Receiver<Media>> {
        if self.over {
            return None;
        }
        let (to, from) = mpsc::channel(self.recent.len() + BEHIND);
        for piece in self.info.iter().chain(&self.recent) {
            let _ = to.try_send(piece.clone());
        }
        self.viewers.push(Viewer { to, late: self.recent.is_empty() });
        Some(from)
    }

    /// Gives a piece to everybody. False when there is nobody left.
    fn take(&mut self, piece: Media) -> bool {
        let whole = matches!(piece, Media::Video { key: true, .. });
        match &piece {
            Media::Info { .. } => self.info = Some(piece.clone()),
            Media::Video { data, .. } => {
                if whole {
                    self.recent.clear();
                    self.bytes = 0;
                }
                self.bytes += data.len();
                if self.bytes > MOST {
                    self.recent.clear();
                } else if whole || !self.recent.is_empty() {
                    self.recent.push(piece.clone());
                }
            }
            _ => {}
        }
        let info = matches!(piece, Media::Info { .. });
        self.viewers.retain_mut(|v| {
            v.late &= !whole;
            if v.late && !info {
                return !v.to.is_closed();
            }
            match v.to.try_send(piece.clone()) {
                Ok(()) => true,
                Err(mpsc::error::TrySendError::Full(_)) => {
                    v.late = true;
                    true
                }
                Err(mpsc::error::TrySendError::Closed(_)) => false,
            }
        });
        self.over = self.viewers.is_empty();
        !self.over
    }
}

#[cfg(test)]
mod tests {
    use camgrove_baichuan::VideoCodec;

    use super::*;

    fn picture(n: u32) -> Media {
        Media::Video { codec: VideoCodec::H264, key: n.is_multiple_of(10), micros: n, data: vec![0; 10].into() }
    }

    fn all(from: &mut mpsc::Receiver<Media>) -> Vec<u32> {
        let next = || match from.try_recv().ok()? {
            Media::Video { micros, .. } => Some(micros),
            _ => Some(u32::MAX),
        };
        std::iter::from_fn(next).collect()
    }

    #[test]
    fn starts_in_a_whole_picture() {
        let mut state = State::default();
        let mut first = state.join().unwrap();
        assert!((5..14).all(|n| state.take(picture(n))));
        assert_eq!(all(&mut first), [10, 11, 12, 13]);
        assert!(state.take(Media::Info { width: 1, height: 1, fps: 1 }));
        let mut second = state.join().unwrap();
        assert!(state.take(picture(14)));
        assert_eq!(all(&mut second), [u32::MAX, 10, 11, 12, 13, 14]);
        // One that does not take what comes loses pictures, but starts again in a whole one.
        for n in 15..200 {
            state.take(picture(n));
            all(&mut first);
        }
        let late = all(&mut second);
        state.take(picture(200));
        assert!(late.len() < 185 && late.is_sorted());
        assert_eq!(all(&mut second), [200]);
        drop(first);
        assert!(state.take(picture(201)));
        drop(second);
        assert!(!state.take(picture(202)));
        assert!(state.join().is_none());
    }
}
