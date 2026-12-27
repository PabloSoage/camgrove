//! What the cameras call encryption. It is theirs and cannot be changed from here: a XOR with a fixed
//! key until the login, and AES-128-CFB with a fixed IV and a key made of the password after it. It
//! keeps nobody out who can record the network, which is why camgrove has a hub to be used from outside.

use aes::Aes128;
use cfb_mode::cipher::{AsyncStreamCipher, KeyIvInit};
use md5::{Digest, Md5};

const XML_KEY: [u8; 8] = [0x1F, 0x2D, 0x3C, 0x4B, 0x5A, 0x69, 0x78, 0xFF];
const IV: &[u8; 16] = b"0123456789abcdef";

/// The XOR of the messages before the login. It undoes itself.
pub fn xor(data: &mut [u8], offset: u8) {
    for (i, b) in data.iter_mut().enumerate() {
        *b ^= XML_KEY[(usize::from(offset) + i) % 8] ^ offset;
    }
}

/// The first 31 digits of the MD5 of `text`, in capitals: how names and passwords travel.
pub fn md5_31(text: &str) -> String {
    let mut hex: String = Md5::digest(text).iter().map(|b| format!("{b:02X}")).collect();
    hex.truncate(31);
    hex
}

/// The key of a session.
#[derive(Clone)]
pub struct SessionKey([u8; 16]);

impl SessionKey {
    /// The key both sides reach from the nonce of the camera and the password.
    pub fn new(nonce: &str, password: &str) -> Self {
        let digest = md5_31(&format!("{nonce}-{password}"));
        let mut key = [0; 16];
        key.copy_from_slice(&digest.as_bytes()[..16]);
        Self(key)
    }

    /// Encrypts in place. Every piece starts again from the same IV.
    pub fn encrypt(&self, data: &mut [u8]) {
        cfb_mode::Encryptor::<Aes128>::new(&self.0.into(), IV.into()).encrypt(data);
    }

    /// Decrypts in place.
    pub fn decrypt(&self, data: &mut [u8]) {
        cfb_mode::Decryptor::<Aes128>::new(&self.0.into(), IV.into()).decrypt(data);
    }
}

impl std::fmt::Debug for SessionKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SessionKey(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xor_undoes_itself() {
        let mut data = b"<?xml version=\"1.0\"?>".to_vec();
        xor(&mut data, 250);
        assert_ne!(&data[..5], b"<?xml");
        xor(&mut data, 250);
        assert_eq!(&data[..5], b"<?xml");
        // The start of an XML with offset 0, by hand: '<' ^ 1F, '?' ^ 2D.
        let mut start = *b"<?";
        xor(&mut start, 0);
        assert_eq!(start, [0x23, 0x12]);
    }

    #[test]
    fn md5_as_the_cameras_write_it() {
        // MD5 of "admin" is 21232f297a57a5a743894a0e4a801fc3.
        assert_eq!(md5_31("admin"), "21232F297A57A5A743894A0E4A801FC");
    }

    #[test]
    fn aes_goes_and_comes() {
        let key = SessionKey::new("nonce", "password");
        for len in [0, 1, 15, 16, 17, 1000] {
            let plain: Vec<u8> = (0..len).map(|i| i as u8).collect();
            let mut data = plain.clone();
            key.encrypt(&mut data);
            key.decrypt(&mut data);
            assert_eq!(data, plain);
        }
    }
}
