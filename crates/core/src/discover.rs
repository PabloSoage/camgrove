//! Finds cameras in the local network, by asking who speaks their protocol.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::time::Duration;

use camgrove_baichuan::Camera;
use tokio::task::JoinSet;

/// The addresses of the cameras in the same /24 network. It takes about two seconds. Those with a battery
/// answer only over UDP, and if they are awake.
pub async fn discover() -> Vec<String> {
    let Some(own) = own_address() else { return Vec::new() };
    let [a, b, c, me] = own.octets();
    let mut asked = JoinSet::new();
    for d in (1..255).filter(|&d| d != me) {
        let address = Ipv4Addr::new(a, b, c, d);
        asked.spawn(async move { Camera::answers((address, 9000), Duration::from_secs(2)).await.then_some(address) });
    }
    let called = Camera::call(Ipv4Addr::new(a, b, c, 255), Duration::from_secs(2));
    let (asked, mut found) = tokio::join!(asked.join_all(), called);
    found.extend(asked.into_iter().flatten());
    found.sort();
    found.dedup();
    found.iter().map(Ipv4Addr::to_string).collect()
}

/// The address this computer uses to go out. Nothing is sent.
fn own_address() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if ip.is_private() => Some(ip),
        _ => None,
    }
}
