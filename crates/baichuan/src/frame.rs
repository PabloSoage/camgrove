//! Messages: a header of 20 or 24 bytes, an XML that says about what (the extension) and the body.

use bytes::{Buf, Bytes, BytesMut};

use crate::Error;

const MAGIC: u32 = 0x0abc_def0;
/// Some cameras write it like this in the pictures.
const MAGIC_REVERSED: u32 = 0x0fed_cba0;

/// No message is longer. A picture of 4K is about 2 MB.
pub const MAX_BODY: usize = 16 << 20;

/// The first message, which has only a header and asks for the nonce.
pub const CLASS_LEGACY: u16 = 0x6514;
const CLASS_SHORT: u16 = 0x6614;
/// Every other message.
pub const CLASS_MODERN: u16 = 0x6414;

/// The start of a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// What it is about: see [`crate::cmd`].
    pub cmd: u32,
    /// Bytes after the header.
    pub len: u32,
    /// The channel plus one, 250 for the whole device or 251 for events, and a number above it.
    pub id: u32,
    /// In requests, 0 or how the session is encrypted; in replies, 200 if it went well.
    pub status: u16,
    /// Which kind of header this is.
    pub class: u16,
    /// Where the body starts, after the extension.
    pub offset: u32,
}

impl Header {
    /// The byte the XOR starts from.
    pub fn xor_offset(&self) -> u8 {
        self.id as u8
    }

    fn has_offset(class: u16) -> bool {
        !matches!(class, CLASS_LEGACY | CLASS_SHORT)
    }

    /// Writes it.
    pub fn write(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&MAGIC.to_le_bytes());
        out.extend_from_slice(&self.cmd.to_le_bytes());
        out.extend_from_slice(&self.len.to_le_bytes());
        out.extend_from_slice(&self.id.to_le_bytes());
        out.extend_from_slice(&self.status.to_le_bytes());
        out.extend_from_slice(&self.class.to_le_bytes());
        if Self::has_offset(self.class) {
            out.extend_from_slice(&self.offset.to_le_bytes());
        }
    }
}

/// A message, still encrypted.
#[derive(Clone, Debug)]
pub struct Message {
    /// Its header.
    pub header: Header,
    /// The XML before the body, or nothing.
    pub extension: Bytes,
    /// An XML or raw data.
    pub body: Bytes,
}

/// Takes the next message out of what has arrived, or nothing if it is not all there yet.
pub fn decode(buf: &mut BytesMut) -> Result<Option<Message>, Error> {
    if buf.len() < 20 {
        return Ok(None);
    }
    let mut b = &buf[..];
    let magic = b.get_u32_le();
    if magic != MAGIC && magic != MAGIC_REVERSED {
        return Err(Error::Protocol(format!("not a message: starts with {magic:08x}")));
    }
    let mut header = Header {
        cmd: b.get_u32_le(),
        len: b.get_u32_le(),
        id: b.get_u32_le(),
        status: b.get_u16_le(),
        class: b.get_u16_le(),
        offset: 0,
    };
    let len = header.len as usize;
    if len > MAX_BODY {
        return Err(Error::Protocol(format!("a message of {len} bytes")));
    }
    let mut head = 20;
    if Header::has_offset(header.class) {
        if b.len() < 4 {
            return Ok(None);
        }
        header.offset = b.get_u32_le();
        head = 24;
    }
    if header.offset as usize > len {
        return Err(Error::Protocol("a body that starts after its end".into()));
    }
    if buf.len() < head + len {
        buf.reserve(head + len - buf.len());
        return Ok(None);
    }
    buf.advance(head);
    let mut data = buf.split_to(len).freeze();
    let extension = data.split_to(header.offset as usize);
    Ok(Some(Message { header, extension, body: data }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(offset: u32, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        Header { cmd: 3, len: data.len() as u32, id: 0x0102, status: 200, class: CLASS_MODERN, offset }.write(&mut out);
        out.extend_from_slice(data);
        out
    }

    #[test]
    fn arrives_byte_by_byte() {
        let mut wire = message(3, b"extbody");
        wire.extend(message(0, b"raw"));
        let mut buf = BytesMut::new();
        let mut got = Vec::new();
        for b in wire {
            buf.extend_from_slice(&[b]);
            while let Some(m) = decode(&mut buf).unwrap() {
                got.push(m);
            }
        }
        assert_eq!(got.len(), 2);
        assert_eq!((&got[0].extension[..], &got[0].body[..]), (&b"ext"[..], &b"body"[..]));
        assert_eq!((&got[1].extension[..], &got[1].body[..]), (&b""[..], &b"raw"[..]));
        assert_eq!(got[0].header.status, 200);
        assert!(buf.is_empty());
    }

    #[test]
    fn refuses_what_makes_no_sense() {
        assert!(decode(&mut BytesMut::from(&[0u8; 24][..])).is_err());
        assert!(decode(&mut BytesMut::from(&message(9, b"short")[..])).is_err());
        let mut huge = Vec::new();
        Header { cmd: 3, len: u32::MAX, id: 0, status: 0, class: CLASS_MODERN, offset: 0 }.write(&mut huge);
        assert!(decode(&mut BytesMut::from(&huge[..])).is_err());
    }
}
