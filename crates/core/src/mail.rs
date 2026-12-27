//! Takes the e-mails of the cameras, and turns them into alerts with their photo. A camera with a battery
//! sleeps and says nothing to who asks, but it does send an e-mail when it sees something. They come to the
//! hub and go no further: no e-mail account is needed.

use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio::time::timeout;

use crate::{CameraId, Fleet};

/// How long an e-mail can take.
const PATIENCE: Duration = Duration::from_secs(120);
const AT_ONCE: usize = 8;
const MAX_LINE: usize = 4 << 10;
const MAX_LETTER: usize = 16 << 20;
/// Wrong passwords before hanging up.
const TRIES: u8 = 3;

/// The letter box of a [`Fleet`].
pub struct Mail {
    fleet: Fleet,
    listener: TcpListener,
}

impl Mail {
    /// Listens at an address of the network of the cameras.
    pub async fn bind(fleet: Fleet, address: &str) -> std::io::Result<Self> {
        let listener = TcpListener::bind(address).await?;
        fleet.takes_mail(listener.local_addr()?.port()).map_err(std::io::Error::other)?;
        Ok(Self { fleet, listener })
    }

    /// Takes letters for ever.
    pub async fn serve(self) {
        let turns = Arc::new(Semaphore::new(AT_ONCE));
        loop {
            let Ok((stream, from)) = self.listener.accept().await else {
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            };
            let Ok(turn) = turns.clone().try_acquire_owned() else { continue };
            let fleet = self.fleet.clone();
            tokio::spawn(async move {
                let end = timeout(PATIENCE, attend(&fleet, stream)).await;
                tracing::debug!("the mail of {from} ended: {end:?}");
                drop(turn);
            });
        }
    }
}

async fn line(from: &mut BufReader<TcpStream>) -> std::io::Result<String> {
    let mut data = Vec::new();
    (&mut *from).take(MAX_LINE as u64).read_until(b'\n', &mut data).await?;
    if data.pop() != Some(b'\n') {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    Ok(String::from_utf8_lossy(&data).trim_end().to_owned())
}

/// What there is after a dot alone in its line is not of the letter.
async fn letter(from: &mut BufReader<TcpStream>) -> std::io::Result<Vec<u8>> {
    let mut data = Vec::new();
    loop {
        let start = data.len();
        let left = MAX_LETTER.saturating_sub(start) as u64;
        (&mut *from).take(left).read_until(b'\n', &mut data).await?;
        match &data[start..] {
            b".\r\n" | b".\n" => {
                data.truncate(start);
                return Ok(data);
            }
            // Also when it is too long.
            l if !l.ends_with(b"\n") => return Err(std::io::ErrorKind::InvalidData.into()),
            l if l.starts_with(b".") => drop(data.remove(start)),
            _ => {}
        }
    }
}

fn text(coded: &str) -> Option<String> {
    String::from_utf8(decode(coded.as_bytes())?).ok()
}

async fn attend(fleet: &Fleet, stream: TcpStream) -> std::io::Result<()> {
    let mut stream = BufReader::new(stream);
    let mut camera: Option<CameraId> = None;
    let mut tries = 0;
    stream.write_all(b"220 camgrove ESMTP\r\n").await?;
    loop {
        let said = line(&mut stream).await?;
        let mut words = said.split_whitespace();
        let order = words.next().unwrap_or_default().to_ascii_uppercase();
        let answer = match order.as_str() {
            "EHLO" => "250-camgrove\r\n250-SIZE 16777216\r\n250 AUTH LOGIN PLAIN",
            "HELO" | "RSET" | "NOOP" => "250 OK",
            "AUTH" => {
                let kind = words.next().unwrap_or_default().to_ascii_uppercase();
                let first = words.next().map(str::to_owned);
                let who = match kind.as_str() {
                    "PLAIN" => {
                        let all = match first {
                            Some(f) => f,
                            None => ask(&mut stream, "334 ").await?,
                        };
                        text(&all).and_then(|t| {
                            let mut parts = t.split('\0').skip(1).map(str::to_owned);
                            Some((parts.next()?, parts.next()?))
                        })
                    }
                    "LOGIN" => {
                        let user = match first {
                            Some(f) => f,
                            None => ask(&mut stream, "334 VXNlcm5hbWU6").await?,
                        };
                        let password = ask(&mut stream, "334 UGFzc3dvcmQ6").await?;
                        text(&user).zip(text(&password))
                    }
                    _ => None,
                };
                camera = who.and_then(|(user, password)| fleet.sender(&user, &password));
                if camera.is_none() {
                    tries += 1;
                    if tries >= TRIES {
                        return stream.write_all(b"421 Enough\r\n").await;
                    }
                }
                if camera.is_some() { "235 OK" } else { "535 Wrong user or password" }
            }
            "QUIT" => return stream.write_all(b"221 Bye\r\n").await,
            "MAIL" | "RCPT" | "DATA" if camera.is_none() => "530 Who are you?",
            "MAIL" | "RCPT" => "250 OK",
            "DATA" => {
                stream.write_all(b"354 Go on\r\n").await?;
                let data = letter(&mut stream).await?;
                if let Some(id) = &camera {
                    let name = fleet.name_of(id);
                    let (seen, photo) = read(&data, &name);
                    fleet.wrote(id.clone(), name, seen, photo);
                }
                "250 OK"
            }
            _ => "502 No",
        };
        stream.write_all(answer.as_bytes()).await?;
        stream.write_all(b"\r\n").await?;
    }
}

async fn ask(stream: &mut BufReader<TcpStream>, what: &str) -> std::io::Result<String> {
    stream.write_all(format!("{what}\r\n").as_bytes()).await?;
    line(stream).await
}

/// Base64, whatever the lines it is in. Nothing if it is something else.
fn decode(coded: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(coded.len() / 4 * 3);
    let (mut bits, mut have) = (0u32, 0);
    for &b in coded.iter().filter(|b| !b.is_ascii_whitespace()) {
        let digit = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        bits = bits << 6 | u32::from(digit);
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
        }
    }
    Some(out)
}

/// What the camera saw, and the photo, from its letter.
fn read(letter: &[u8], name: &str) -> (Vec<String>, Vec<u8>) {
    // The photo and the words are in parts, separated by lines that start with two dashes. What is coded
    // never has them.
    let mut parts = vec![Vec::new()];
    for line in letter.split_inclusive(|b| *b == b'\n') {
        if line.starts_with(b"--") {
            parts.push(Vec::new());
        } else if let Some(p) = parts.last_mut() {
            p.extend_from_slice(line);
        }
    }
    let (mut photo, mut words) = (Vec::new(), String::new());
    for part in &parts {
        let end = |mark: &[u8]| part.windows(mark.len()).position(|w| w == mark).map(|p| (p, p + mark.len()));
        let cut = [end(b"\r\n\r\n"), end(b"\n\n")].into_iter().flatten().min();
        let (head, body) = cut.map_or((&part[..], &[][..]), |(a, b)| (&part[..a], &part[b..]));
        let head = String::from_utf8_lossy(head);
        for line in head.lines().filter(|l| l.to_ascii_lowercase().starts_with("subject:")) {
            // =?UTF-8?B?...?=
            let coded = line.split("=?").skip(1).filter_map(|w| text(w.splitn(3, '?').nth(2)?.split('?').next()?));
            words.extend([line, "\n"]);
            coded.for_each(|w| words.push_str(&w));
        }
        let head = head.to_ascii_lowercase();
        let body = if head.contains("base64") { decode(body).unwrap_or_default() } else { body.to_vec() };
        if body.starts_with(&[0xff, 0xd8]) {
            if photo.is_empty() {
                photo = body;
            }
        } else if head.contains("text/") || !head.contains("content-type") {
            words.extend(["\n", &String::from_utf8_lossy(&body)]);
        }
    }
    // A camera may be called "Car park".
    let words = words.replace(name, " ").to_lowercase();
    let mut seen = Vec::new();
    for word in words.split(|c: char| !c.is_alphabetic()) {
        let what = match word {
            "person" | "people" | "human" => "people",
            "vehicle" | "car" => "vehicle",
            "animal" | "pet" | "dog" | "cat" => "dog_cat",
            "visitor" | "doorbell" => "visitor",
            "package" => "package",
            _ => continue,
        };
        if !seen.iter().any(|s| s == what) {
            seen.push(what.to_owned());
        }
    }
    if seen.is_empty() {
        seen.push("motion".into());
    }
    (seen, photo)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_is_read() {
        let letter = "From: Car park <a@b>\r\nSubject: =?UTF-8?B?UGVyc29uIGRldGVjdGVk?=\r\n\
            Content-Type: multipart/mixed; boundary=\"x\"\r\n\r\n--x\r\nContent-Type: text/plain\r\n\r\n\
            Car park saw a vehicle\r\n--x\r\nContent-Type: image/jpeg; name=\"a.jpg\"\r\n\
            Content-Transfer-Encoding: base64\r\n\r\n/9j/\r\n4A==\r\n--x--\r\n";
        let (seen, photo) = read(letter.as_bytes(), "Car park");
        assert_eq!(seen, ["people", "vehicle"]);
        assert_eq!(photo, [0xff, 0xd8, 0xff, 0xe0]);
        assert_eq!(read(b"", ""), (vec!["motion".to_owned()], Vec::new()));
        assert_eq!(read(b"Subject: x\n\nnothing", "").0, ["motion"]);
    }

    #[test]
    fn base64_with_and_without_padding() {
        assert_eq!(decode(b"TWFu").unwrap(), b"Man");
        assert_eq!(decode(b"TW\r\nE=").unwrap(), b"Ma");
        assert_eq!(decode(b"TQ==").unwrap(), b"M");
        assert_eq!(decode(b"T-"), None);
    }
}
