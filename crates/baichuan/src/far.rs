//! Reaching a camera by its number (UID), wherever it is. The servers of its maker say where it is, and
//! both ends call each other through their routers. If that cannot be, the maker's relay passes it on.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use tokio::io::DuplexStream;
use tokio::net::UdpSocket;
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout, timeout_at};

use crate::Error;
use crate::udp::{self, Link, MTU, hello, random, read_hello};
use crate::xml::Element;

/// The servers that know where the cameras are, by regions of the world.
const SERVERS: [&str; 7] = [
    "p2p1.reolink.com",
    "p2p2.reolink.com",
    "p2p3.reolink.com",
    "p2p6.reolink.com",
    "p2p7.reolink.com",
    "p2p8.reolink.com",
    "p2p9.reolink.com",
];
const PORT: u16 = 9999;
const AGAIN: Duration = Duration::from_millis(500);
/// How long each step can take.
const STEP: Duration = Duration::from_secs(6);
/// Rounds without an answer before trying the relay too.
const PATIENCE: u32 = 3;

/// Whether this is the number of a camera, and not an address: 16 capital letters and digits.
pub fn is_uid(host: &str) -> bool {
    host.len() == 16
        && host.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && host.bytes().any(|b| b.is_ascii_digit())
}

/// What somebody wrote, without what was left over. The numbers are often copied with spaces or in small letters.
pub fn tidy_host(written: &str) -> String {
    let bare: String = written.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    let number = bare.to_ascii_uppercase();
    // All start like this: a name of 16 letters is still a name.
    if number.starts_with("9527") && is_uid(&number) { number } else { written.trim().to_owned() }
}

fn address(of: &Element, name: &str) -> Option<SocketAddr> {
    let e = of.find(name)?;
    let (ip, port) = (e.number::<Ipv4Addr>("ip")?, e.number::<u16>("port")?);
    (!ip.is_unspecified() && port != 0).then(|| (ip, port).into())
}

fn place(name: &str, at: SocketAddr) -> String {
    format!("<{name}>\n<ip>{}</ip>\n<port>{}</port>\n</{name}>\n", at.ip(), at.port())
}

fn message(name: &str, inside: &str) -> Vec<u8> {
    hello(&format!("<P2P>\n<{name}>\n{inside}</{name}>\n</P2P>\n"))
}

/// Says something every half a second until what comes back is enough.
async fn until<T>(
    socket: &UdpSocket,
    mut say: impl FnMut(u32) -> Vec<(Vec<u8>, SocketAddr)>,
    mut hear: impl FnMut(&Element, SocketAddr) -> Option<Result<T, Error>>,
) -> Result<T, Error> {
    let mut buf = vec![0; 2048];
    let talk = async {
        for round in 0.. {
            for (data, to) in say(round) {
                // One of them may have no way to go, and another may.
                let _ = socket.send_to(&data, to).await;
            }
            let next = Instant::now() + AGAIN;
            while let Ok(got) = timeout_at(next, socket.recv_from(&mut buf)).await {
                let Ok((len, from)) = got else { continue };
                if let Some(enough) = read_hello(&buf[..len]).and_then(|e| hear(&e, from)) {
                    return enough;
                }
            }
        }
        Err(Error::Timeout)
    };
    timeout(STEP, talk).await.map_err(|_| Error::Timeout)?
}

async fn servers() -> Vec<SocketAddr> {
    let mut asked = JoinSet::new();
    for name in SERVERS {
        asked.spawn(async move {
            let found = timeout(Duration::from_secs(3), tokio::net::lookup_host((name, PORT))).await;
            found.ok()?.ok()?.find(SocketAddr::is_ipv4)
        });
    }
    asked.join_all().await.into_iter().flatten().collect()
}

/// The address this computer goes out with. Nothing is sent.
fn own_address(to: SocketAddr, port: u16) -> Option<SocketAddr> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect(to).ok()?;
    Some((socket.local_addr().ok()?.ip(), port).into())
}

/// An open conversation with the camera of a number: the bytes, and the nonce if it has already said it.
/// `ask` is for the tests: who to ask, instead of the servers.
pub(crate) async fn connect(uid: &str, ask: Option<SocketAddr>) -> Result<(DuplexStream, Option<String>), Error> {
    let servers = match ask {
        Some(one) => vec![one],
        None => servers().await,
    };
    if servers.is_empty() {
        return Err(Error::Connection("the servers of its maker cannot be found".into()));
    }
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;

    // Where it is looked after.
    let query = message("C2M_Q", &format!("<uid>{uid}</uid>\n<family>4</family>\n<p>WIN</p>\n"));
    let (register, relay) = until(
        &socket,
        |_| servers.iter().map(|s| (query.clone(), *s)).collect(),
        |said, from| {
            // Only of those that were asked. Each region knows its own: a no is not the last word.
            let said = said.find("M2C_Q_R").filter(|_| servers.contains(&from))?;
            Some(Ok((address(said, "reg")?, address(said, "relay"))))
        },
    )
    .await
    .map_err(|e| match e {
        Error::Timeout => Error::Connection("nobody knows a camera with that number".into()),
        e => e,
    })?;

    // The camera is told that somebody calls, and here where it is.
    let cid = random();
    let own = own_address(register, socket.local_addr()?.port());
    let call = format!(
        "<uid>{uid}</uid>\n{}{}<family>4</family>\n<p>WIN</p>\n<debug>0</debug>\n<cid>{cid}</cid>\n",
        own.map(|a| place("cli", a)).unwrap_or_default(),
        relay.map(|a| place("relay", a)).unwrap_or_default(),
    );
    let call = message("C2R_C", &call);
    let (sid, near, outside, relay) = until(
        &socket,
        |_| vec![(call.clone(), register)],
        |said, from| {
            let said = said.find("R2C_T").or_else(|| said.find("R2C_C_R")).filter(|_| from == register)?;
            if said.number::<u32>("cid").is_some_and(|c| c != cid) {
                return None;
            }
            if said.number::<i32>("rsp").is_some_and(|r| r < 0) {
                return Some(Err(Error::Connection("the camera is not connected to the internet".into())));
            }
            let relay = address(said, "relay").or(relay);
            Some(Ok((said.number::<u32>("sid")?, address(said, "dev"), address(said, "dmap"), relay)))
        },
    )
    .await?;

    // All the ways at once, and the first that answers. The relay, only if the others do not.
    let attempt = |kind: &str| {
        message("C2D_T", &format!("<sid>{sid}</sid>\n<conn>{kind}</conn>\n<cid>{cid}</cid>\n<mtu>{MTU}</mtu>\n"))
    };
    let (did, kind, camera) = until(
        &socket,
        |round| {
            let mut ways = vec![(near, "local"), (outside, "map")];
            if round >= PATIENCE {
                ways.push((relay, "relay"));
            }
            ways.into_iter().filter_map(|(to, kind)| Some((attempt(kind), to?))).collect()
        },
        |said, from| {
            let said = said.find("D2C_T")?;
            if said.number::<u32>("sid") != Some(sid) || said.number::<u32>("cid") != Some(cid) {
                return None;
            }
            let kind = said.get("conn").filter(|k| matches!(*k, "local" | "map" | "relay")).unwrap_or("map");
            Some(Ok((said.number::<u32>("did")?, kind.to_owned(), from)))
        },
    )
    .await?;
    tracing::debug!("the camera is reached by {kind}");

    let ids = format!("<sid>{sid}</sid>\n<conn>{kind}</conn>\n<cid>{cid}</cid>\n<did>{did}</did>\n");
    let accept = message("C2D_A", &format!("{ids}<mtu>{MTU}</mtu>\n"));
    let nonce = until(
        &socket,
        |_| vec![(accept.clone(), camera)],
        |said, from| {
            let said = said.find("D2C_CFM").filter(|_| from == camera)?;
            if said.number::<u32>("cid") != Some(cid) || said.number::<u32>("did") != Some(did) {
                return None;
            }
            match said.number::<i32>("rsp") {
                Some(r) if r < 0 => Some(Err(Error::Connection("the camera does not take the call".into()))),
                _ => Some(Ok(said.get("nc").map(str::to_owned))),
            }
        },
    )
    .await?;
    let done = message("C2R_CFM", &format!("{ids}<rsp>0</rsp>\n"));
    socket.send_to(&done, register).await?;

    let (here, there) = tokio::io::duplex(udp::PIPE);
    tokio::spawn(async move {
        let mut link = Link::new(socket, camera, cid, did);
        link.beat = Some(format!("<P2P>\n<C2D_HB>\n<cid>{cid}</cid>\n<did>{did}</did>\n</C2D_HB>\n</P2P>\n"));
        let bye = format!("<P2P>\n<C2D_DISC>\n<cid>{cid}</cid>\n<did>{did}</did>\n</C2D_DISC>\n</P2P>\n");
        if let Err(e) = link.run(there, &bye).await {
            tracing::debug!("the conversation from afar ended: {e}");
        }
    });
    Ok((here, nonce))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_not_an_address() {
        assert!(is_uid("95270000ABCDEFGH"));
        for other in ["192.168.1.20", "95270000abcdefgh", "ABCDEFGHABCDEFGH", "95270000ABCDEFG", "95270000ABCDEF.H"] {
            assert!(!is_uid(other), "{other}");
        }
    }

    #[test]
    fn a_number_is_understood_as_it_is_written() {
        for written in ["95270000ABCDEFGH", " 95270000abcdefgh\n", "9527 0000 ABCD EFGH", "9527-0000-abcd-efgh"] {
            assert_eq!(tidy_host(written), "95270000ABCDEFGH");
        }
        for name in ["192.168.1.20", "my-recorder-0001", "recorder00000001"] {
            assert_eq!(tidy_host(&format!(" {name} ")), name);
        }
    }

    #[tokio::test]
    #[ignore = "it needs internet"]
    async fn the_servers_of_the_maker_understand_the_question() {
        let servers = servers().await;
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await.unwrap();
        // Of no camera.
        let query = message("C2M_Q", "<uid>95270000ABCDEFGH</uid>\n<family>4</family>\n<p>WIN</p>\n");
        for s in &servers {
            socket.send_to(&query, s).await.unwrap();
        }
        let (mut buf, mut answered) = ([0; 2048], 0);
        while let Ok(got) = tokio::time::timeout(Duration::from_secs(3), socket.recv_from(&mut buf)).await {
            let (len, from) = got.unwrap();
            let said = read_hello(&buf[..len]);
            println!("{from}: {said:?}");
            answered += usize::from(said.is_some_and(|s| s.find("M2C_Q_R").is_some()));
        }
        println!("{answered} of {}", servers.len());
        assert!(answered > 0);
    }

    #[test]
    fn an_empty_place_is_none() {
        let e =
            Element::parse("<a><reg><ip>0.0.0.0</ip><port>1</port></reg><dev><ip>1.2.3.4</ip><port>5</port></dev></a>");
        let e = e.unwrap();
        assert_eq!(address(&e, "reg"), None);
        assert_eq!(address(&e, "dev"), Some(([1, 2, 3, 4], 5).into()));
    }
}
