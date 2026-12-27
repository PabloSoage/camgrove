//! The same conversation over UDP. The cameras with a battery only have this one. Here it becomes a
//! stream of bytes in order, so that the rest does not know the difference.

use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{Error as IoError, ErrorKind};
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::net::UdpSocket;
use tokio::time::{Instant, timeout};

use crate::Error;
use crate::xml::Element;

/// Where the cameras wait for whoever wants to talk.
pub(crate) const PORT: u16 = 2015;
const HELLO: u32 = 0x2a87_cf3a;
const DATA: u32 = 0x2a87_cf10;
const ACK: u32 = 0x2a87_cf20;
const KEY: [u32; 8] =
    [0x1f2d_3c4b, 0x5a6c_7f8d, 0x3817_2e4b, 0x8271_635a, 0x863f_1a2b, 0xa5c6_f7d8, 0x8371_e1b4, 0x17f2_d3a5];
/// The largest datagram, and what fits in one.
pub(crate) const MTU: usize = 1350;
const ROOM: usize = MTU - 20;
/// The camera loses what comes when there are more than these on their way.
const WINDOW: usize = 10;
const RESEND: Duration = Duration::from_secs(1);
const RESENDS: u8 = 4;
/// So that one lost datagram is not sent again for each of the acknowledgements that miss it.
const SOON: Duration = Duration::from_millis(100);
/// Datagrams that wait for one that was lost.
const HELD: usize = 4096;
/// What waits to be read before the camera has to wait.
pub(crate) const PIPE: usize = 1 << 20;

fn word(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn xor(data: &mut [u8], id: u32) {
    let key: Vec<u8> = KEY.iter().flat_map(|k| k.wrapping_add(id).to_le_bytes()).collect();
    data.iter_mut().zip(key.iter().cycle()).for_each(|(d, k)| *d ^= k);
}

fn crc(data: &[u8]) -> u32 {
    data.iter().fold(0, |crc, b| {
        (0..8).fold(crc ^ u32::from(*b), |c, _| if c & 1 == 1 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 })
    })
}

/// So that the routers on the way do not forget the conversation.
const BEAT: Duration = Duration::from_secs(5);

/// Any number, never zero.
pub(crate) fn random() -> u32 {
    (RandomState::new().build_hasher().finish() as u32 & 0xf_ffff) + 1000
}

/// A message to start or to end.
pub(crate) fn hello(xml: &str) -> Vec<u8> {
    let id = random();
    let mut body = xml.as_bytes().to_vec();
    xor(&mut body, id);
    let mut out = Vec::with_capacity(20 + body.len());
    for n in [HELLO, body.len() as u32, 1, id, crc(&body)] {
        out.extend_from_slice(&n.to_le_bytes());
    }
    out.extend_from_slice(&body);
    out
}

/// What one says.
pub(crate) fn read_hello(data: &[u8]) -> Option<Element> {
    let (magic, len, id, sum) = (word(data, 0)?, word(data, 4)?, word(data, 12)?, word(data, 16)?);
    let mut body = data.get(20..20usize.checked_add(len as usize)?)?.to_vec();
    if magic != HELLO || crc(&body) != sum {
        return None;
    }
    xor(&mut body, id);
    Element::parse(&String::from_utf8(body).ok()?).ok()
}

/// Asks until there is an answer with that name.
async fn ask(socket: &UdpSocket, to: SocketAddr, xml: &str, name: &str) -> Result<(Element, SocketAddr), Error> {
    let message = hello(xml);
    let mut buf = vec![0; 2048];
    loop {
        socket.send_to(&message, to).await?;
        let until = Instant::now() + Duration::from_millis(500);
        while let Ok(got) = tokio::time::timeout_at(until, socket.recv_from(&mut buf)).await {
            // Windows says here that nobody was at the port of the last one.
            let Ok((len, from)) = got else { continue };
            if from.ip() == to.ip()
                && let Some(answer) = read_hello(&buf[..len]).and_then(|e| e.find(name).cloned())
            {
                return Ok((answer, from));
            }
        }
    }
}

/// An open conversation: the bytes, and the nonce if the camera has already said it.
pub(crate) async fn connect(host: &str, port: u16) -> Result<(DuplexStream, Option<String>), Error> {
    let to = tokio::net::lookup_host((host, port)).await?.find(SocketAddr::is_ipv4);
    let to = to.ok_or_else(|| Error::Connection("it has no address".into()))?;
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    let own = socket.local_addr()?.port();
    let who = format!("<P2P>\n<C2D_S>\n<to>\n<port>{own}</port>\n</to>\n</C2D_S>\n</P2P>\n");
    let (who, _) = ask(&socket, to, &who, "D2C_S_R").await?;
    let uid = who.get("uid").unwrap_or_default();
    let cid = random();
    let enter = format!(
        "<P2P>\n<C2D_C>\n<uid>{}</uid>\n<cli>\n<port>{own}</port>\n</cli>\n<cid>{cid}</cid>\n<mtu>{MTU}</mtu>\n\
         <debug>0</debug>\n<p>WIN</p>\n<lver>3</lver>\n</C2D_C>\n</P2P>\n",
        crate::xml::escape(uid)
    );
    // It goes on from the port that this answer comes from.
    let (entered, camera) = ask(&socket, to, &enter, "D2C_C_R").await?;
    if entered.number::<u32>("cid") != Some(cid) {
        return Err(Error::Protocol("an answer for somebody else".into()));
    }
    let did = entered.number::<u32>("did").ok_or_else(|| Error::Protocol("it does not say its number".into()))?;
    let (here, there) = tokio::io::duplex(PIPE);
    let bye = format!("<P2P>\n<C2D_DISC>\n<cid>{cid}</cid>\n<did>{did}</did>\n</C2D_DISC>\n</P2P>\n");
    tokio::spawn(async move {
        let link = Link::new(socket, camera, cid, did);
        if let Err(e) = link.run(there, &bye).await {
            tracing::debug!("the UDP conversation ended: {e}");
        }
    });
    Ok((here, entered.get("nc").map(str::to_owned)))
}

struct Sent {
    data: Vec<u8>,
    at: Instant,
    times: u8,
}

/// A datagram for the log: its numbers, never what is inside.
fn told(data: &[u8]) -> String {
    match word(data, 0) {
        Some(HELLO) => read_hello(data)
            .map_or("unreadable".into(), |e| e.children.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(" ")),
        _ => format!("{:08x?} of {}", (0..7).map_while(|i| word(data, i * 4)).collect::<Vec<_>>(), data.len()),
    }
}

/// One of the two ends of a conversation.
pub(crate) struct Link {
    socket: UdpSocket,
    peer: SocketAddr,
    /// What the other puts in what it sends here.
    own: u32,
    other: u32,
    /// The next that has to come, and those that came before their turn.
    next: u32,
    held: BTreeMap<u32, Vec<u8>>,
    /// The number of the next to send, and those that the other has not said that it has.
    number: u32,
    sent: BTreeMap<u32, Sent>,
    /// What to say now and then, from afar.
    pub(crate) beat: Option<String>,
    /// Loses one of each so many, for the tests.
    pub(crate) lose: Option<u32>,
    count: u32,
}

impl Link {
    pub(crate) fn new(socket: UdpSocket, peer: SocketAddr, own: u32, other: u32) -> Self {
        Self {
            socket,
            peer,
            own,
            other,
            next: 0,
            held: BTreeMap::new(),
            number: 0,
            sent: BTreeMap::new(),
            beat: None,
            lose: None,
            count: 0,
        }
    }

    async fn send(&mut self, data: &[u8]) {
        self.count = self.count.wrapping_add(1);
        tracing::trace!("-> {}", told(data));
        if self.lose.is_none_or(|n| !self.count.is_multiple_of(n)) {
            // What does not arrive is sent again: a network that is not there now may come back.
            let _ = self.socket.send_to(data, self.peer).await;
        }
    }

    /// Goes on until one of the two ends it. `bye` tells the other.
    pub(crate) async fn run(mut self, mut pipe: DuplexStream, bye: &str) -> std::io::Result<()> {
        let mut datagram = vec![0; 64 << 10];
        let mut chunk = vec![0; ROOM];
        let mut leaving = false;
        let mut tick = tokio::time::interval(Duration::from_millis(250));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut beat = tokio::time::interval(BEAT);
        beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                got = self.socket.recv_from(&mut datagram) => {
                    let (mut heard, mut ready, mut over) = (false, Vec::new(), false);
                    let mut now = got;
                    // All that has come already gets only one acknowledgement.
                    for _ in 0..64 {
                        if let Ok((len, from)) = now
                            && from == self.peer
                            && self.take(&datagram[..len], &mut ready, &mut heard).await.is_none()
                        {
                            over = true;
                            break;
                        }
                        now = match self.socket.try_recv_from(&mut datagram) {
                            Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                            other => other,
                        };
                    }
                    if heard {
                        self.acknowledge().await;
                    }
                    // What it said before leaving counts too.
                    if !ready.is_empty() && pipe.write_all(&ready).await.is_err() && !over {
                        self.send(&hello(bye)).await;
                        return Ok(());
                    }
                    if over || (leaving && self.sent.is_empty()) {
                        self.send(&hello(bye)).await;
                        return Ok(());
                    }
                }
                len = pipe.read(&mut chunk), if !leaving && self.sent.len() < WINDOW => {
                    let len = len?;
                    if len == 0 {
                        // The last that was sent has to arrive before the goodbye.
                        leaving = true;
                        if self.sent.is_empty() {
                            self.send(&hello(bye)).await;
                            return Ok(());
                        }
                        continue;
                    }
                    let mut data = Vec::with_capacity(20 + len);
                    for n in [DATA, self.other, 0, self.number, len as u32] {
                        data.extend_from_slice(&n.to_le_bytes());
                    }
                    data.extend_from_slice(&chunk[..len]);
                    self.send(&data).await;
                    self.sent.insert(self.number, Sent { data, at: Instant::now(), times: 0 });
                    self.number = self.number.wrapping_add(1);
                }
                _ = beat.tick(), if self.beat.is_some() => {
                    let still = hello(self.beat.as_deref().unwrap_or_default());
                    self.send(&still).await;
                }
                _ = tick.tick(), if !self.sent.is_empty() => {
                    let late = |s: &&mut Sent| s.at.elapsed() >= RESEND;
                    let mut again = Vec::new();
                    for s in self.sent.values_mut().filter(late) {
                        s.times += 1;
                        if s.times > RESENDS {
                            return Err(IoError::new(ErrorKind::TimedOut, "it does not say that it hears"));
                        }
                        s.at = Instant::now();
                        again.push(s.data.clone());
                    }
                    for data in again {
                        self.send(&data).await;
                    }
                }
            }
        }
    }

    /// Takes what came. Nothing if the other has ended.
    async fn take(&mut self, data: &[u8], ready: &mut Vec<u8>, heard: &mut bool) -> Option<()> {
        tracing::trace!("<- {}", told(data));
        let (Some(magic), mine) = (word(data, 0), word(data, 4) == Some(self.own)) else { return Some(()) };
        match magic {
            DATA if mine => {
                let (Some(number), Some(len)) = (word(data, 12), word(data, 16)) else { return Some(()) };
                let Some(body) = data.get(20..).and_then(|b| b.get(..len as usize)) else { return Some(()) };
                *heard = true;
                if number == self.next {
                    ready.extend_from_slice(body);
                    self.next = self.next.wrapping_add(1);
                    while let Some(body) = self.held.remove(&self.next) {
                        ready.extend_from_slice(&body);
                        self.next = self.next.wrapping_add(1);
                    }
                } else if number > self.next && (number - self.next) as usize <= HELD {
                    self.held.insert(number, body.to_vec());
                }
            }
            ACK if mine => {
                let (Some(until), Some(len)) = (word(data, 16), word(data, 24)) else { return Some(()) };
                self.sent.retain(|n, _| *n > until);
                let after = data.get(28..).and_then(|b| b.get(..len as usize)).unwrap_or_default();
                let mut again = Vec::new();
                for (i, there) in after.iter().enumerate() {
                    let number = until.wrapping_add(1 + i as u32);
                    if *there != 0 {
                        self.sent.remove(&number);
                    } else if let Some(s) = self.sent.get_mut(&number).filter(|s| s.at.elapsed() >= SOON) {
                        s.at = Instant::now();
                        again.push(s.data.clone());
                    }
                }
                for data in again {
                    self.send(&data).await;
                }
            }
            HELLO => {
                let said = read_hello(data);
                if said.is_some_and(|e| e.children.iter().any(|c| c.name.ends_with("_DISC"))) {
                    return None;
                }
            }
            _ => {}
        }
        Some(())
    }

    /// Says until where it has everything, and which of the next ones.
    async fn acknowledge(&mut self) {
        let Some(until) = self.next.checked_sub(1) else { return };
        let last = self.held.last_key_value().map_or(self.next, |(n, _)| *n);
        let after: Vec<u8> = (self.next..last).map(|n| u8::from(self.held.contains_key(&n))).collect();
        let mut data = Vec::with_capacity(28 + after.len());
        for n in [ACK, self.other, 0, 0, until, 0, after.len() as u32] {
            data.extend_from_slice(&n.to_le_bytes());
        }
        data.extend_from_slice(&after);
        self.send(&data).await;
    }
}

/// The cameras that answer a call to all the network, for a while, or until the one with that number does.
pub(crate) async fn call(network: Ipv4Addr, port: u16, wait: Duration, uid: Option<&str>) -> Vec<Ipv4Addr> {
    let mut found = Vec::new();
    let calling = async {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await.ok()?;
        socket.set_broadcast(true).ok()?;
        let own = socket.local_addr().ok()?.port();
        let who = hello(&format!("<P2P>\n<C2D_S>\n<to>\n<port>{own}</port>\n</to>\n</C2D_S>\n</P2P>\n"));
        let mut buf = [0; 2048];
        loop {
            let _ = socket.send_to(&who, (network, port)).await;
            let until = Instant::now() + Duration::from_millis(500);
            while let Ok(got) = tokio::time::timeout_at(until, socket.recv_from(&mut buf)).await {
                let Ok((len, SocketAddr::V4(from))) = got else { continue };
                let Some(said) = read_hello(&buf[..len]) else { continue };
                let Some(camera) = said.find("D2C_S_R") else { continue };
                if uid.is_some_and(|u| camera.get("uid") != Some(u)) || found.contains(from.ip()) {
                    continue;
                }
                found.push(*from.ip());
                if uid.is_some() {
                    return Some(());
                }
            }
        }
        #[allow(unreachable_code)]
        Some(())
    };
    let _ = timeout(wait, calling).await;
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_messages_are_as_the_cameras_want_them() {
        let message = hello("<P2P><C2D_S><to><port>7</port></to></C2D_S></P2P>");
        assert_eq!(&message[..4], b"\x3a\xcf\x87\x2a");
        assert_eq!(read_hello(&message).unwrap().get("port"), Some("7"));
        let mut broken = message.clone();
        *broken.last_mut().unwrap() ^= 1;
        assert!(read_hello(&broken).is_none());
        assert!(read_hello(&message[..19]).is_none());
        // The plain CRC of "123456789" is cbf43926; without its start and its end it is this one.
        assert_eq!(crc(b"123456789"), 0x2dfd_2d88);
    }
}
