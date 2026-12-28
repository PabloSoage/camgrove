//! The settings, in a file. With a key it is encrypted: the phone keeps the key in its secure hardware.

use std::collections::BTreeMap;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};
use camgrove_baichuan::Login;
use serde::{Deserialize, Serialize};

use crate::{Action, Alert, CameraId, Guard, Step};

/// Everything that is remembered.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// The cameras and recorders.
    pub devices: Vec<DeviceConfig>,
    /// The groups.
    pub groups: BTreeMap<String, Vec<CameraId>>,
    /// What is left out of each action.
    pub left_out: BTreeMap<Action, Vec<CameraId>>,
    /// The modes.
    pub modes: BTreeMap<String, Vec<Step>>,
    /// The guards.
    pub guards: Vec<Guard>,
    /// The phones and computers that a hub lets in.
    pub phones: Vec<Phone>,
    /// The link of the hub to use, in an app.
    pub hub: Option<String>,
    /// The certificate of a hub and its key, in DER.
    pub identity: Option<(Vec<u8>, Vec<u8>)>,
    /// Of what the passwords are made with which the cameras leave their e-mails in the hub.
    pub mail: Option<Vec<u8>>,
}

/// A device.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeviceConfig {
    /// Its identifier, which never changes.
    pub id: String,
    /// How to get in.
    pub login: Login,
    /// Its number, to reach it through the servers of its maker when it is not at its address.
    #[serde(default)]
    pub uid: Option<String>,
    /// The names of its cameras when it was last seen, for when it is not there.
    #[serde(default)]
    pub names: Vec<String>,
    /// The channels whose cameras are not wanted here. The recorder goes on with them.
    #[serde(default)]
    pub hidden: Vec<u8>,
}

/// Somebody a hub lets in.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Phone {
    /// Who.
    pub name: String,
    /// The SHA-256 of its token. The token itself is not kept.
    pub token: Vec<u8>,
}

/// Where the settings are.
#[derive(Clone)]
pub struct Store {
    path: PathBuf,
    key: Option<[u8; 32]>,
}

impl Store {
    /// A file that may not exist yet, and the key it is encrypted with.
    pub fn new(path: impl Into<PathBuf>, key: Option<[u8; 32]>) -> Self {
        Self { path: path.into(), key }
    }

    fn cipher(&self) -> io::Result<Option<RandomizedNonceKey>> {
        let key = self.key.map(|k| RandomizedNonceKey::new(&AES_256_GCM, &k));
        key.transpose().map_err(|_| ErrorKind::InvalidInput.into())
    }

    /// Reads them. A file that is not there is empty settings, but one that cannot be read is an error, so
    /// that it is not written over.
    pub fn load(&self) -> io::Result<Config> {
        match self.read(&self.path) {
            Ok(text) => Ok(serde_json::from_slice(&text)?),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e),
        }
    }

    /// Writes them, all or nothing.
    pub fn save(&self, config: &Config) -> io::Result<()> {
        self.write(&self.path, serde_json::to_vec_pretty(config)?)
    }

    fn no_updates(&self) -> PathBuf {
        self.path.with_extension("no-updates")
    }

    /// Whether the program looks for a newer one when it opens. It does, unless it was told not to.
    pub fn looks_for_updates(&self) -> bool {
        !self.no_updates().exists()
    }

    /// Changes it.
    pub fn look_for_updates(&self, on: bool) -> io::Result<()> {
        if !on {
            return self.write(&self.no_updates(), Vec::new());
        }
        match std::fs::remove_file(self.no_updates()) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    fn alert(&self, id: u64) -> PathBuf {
        self.path.with_extension("alerts").join(id.to_string())
    }

    /// Keeps an alert, with its photo once there is one.
    pub(crate) fn keep_alert(&self, alert: &Alert, photo: &[u8]) -> io::Result<()> {
        let data = postcard::to_stdvec(&(alert, photo)).map_err(|_| ErrorKind::InvalidData)?;
        self.write(&self.alert(alert.id), data)
    }

    /// An alert that is kept, and its photo.
    pub(crate) fn kept_alert(&self, id: u64) -> io::Result<(Alert, Vec<u8>)> {
        Ok(postcard::from_bytes(&self.read(&self.alert(id))?).map_err(|_| ErrorKind::InvalidData)?)
    }

    pub(crate) fn forget_alert(&self, id: u64) {
        let _ = std::fs::remove_file(self.alert(id));
    }

    /// Those that are kept, the newest at the end.
    pub(crate) fn alerts(&self) -> Vec<Alert> {
        let files = std::fs::read_dir(self.path.with_extension("alerts")).into_iter().flatten().flatten();
        let mut ids: Vec<u64> = files.filter_map(|f| f.file_name().to_str()?.parse().ok()).collect();
        ids.sort_unstable();
        ids.into_iter().filter_map(|id| Some(self.kept_alert(id).ok()?.0)).collect()
    }

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        let mut data = std::fs::read(path)?;
        if let Some(key) = self.cipher()? {
            let (nonce, secret) = data.split_at_mut_checked(NONCE_LEN).ok_or(ErrorKind::InvalidData)?;
            let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| ErrorKind::InvalidData)?;
            let len = key.open_in_place(nonce, Aad::empty(), secret).map_err(|_| ErrorKind::InvalidData)?.len();
            data.truncate(NONCE_LEN + len);
            data.drain(..NONCE_LEN);
        }
        Ok(data)
    }

    fn write(&self, path: &Path, mut data: Vec<u8>) -> io::Result<()> {
        if let Some(key) = self.cipher()? {
            let nonce = key.seal_in_place_append_tag(Aad::empty(), &mut data).map_err(|_| ErrorKind::InvalidData)?;
            data.splice(..0, nonce.as_ref().iter().copied());
        }
        if let Some(folder) = path.parent().filter(|f| !f.as_os_str().is_empty()) {
            std::fs::create_dir_all(folder)?;
        }
        let new = path.with_extension("new");
        write_private(&new, &data)?;
        std::fs::rename(&new, path)
    }
}

/// Only its owner can read it, from the moment it exists.
fn write_private(path: &Path, data: &[u8]) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(data)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypted_and_not() {
        let folder = std::env::temp_dir().join(format!("camgrove-store-{}", std::process::id()));
        for key in [None, Some([7; 32])] {
            let store = Store::new(folder.join("a/config"), key);
            assert!(store.load().unwrap().devices.is_empty());
            let login =
                Login { host: "10.0.0.9".into(), port: 9000, user: "admin".into(), password: "very secret".into() };
            let devices =
                vec![DeviceConfig { id: "a".into(), login, uid: None, names: vec!["Gate".into()], hidden: vec![] }];
            store.save(&Config { devices, ..Config::default() }).unwrap();
            assert_eq!(store.load().unwrap().devices[0].login.password, "very secret");
            let raw = std::fs::read(folder.join("a/config")).unwrap();
            let camera = CameraId { device: "a".into(), channel: 0 };
            for id in [10, 9] {
                let alert = Alert { id, camera: camera.clone(), name: "Gate".into(), seen: vec![], at: id };
                store.keep_alert(&alert, b"").unwrap();
                store.keep_alert(&alert, b"photo").unwrap();
            }
            assert_eq!(store.alerts().iter().map(|a| a.id).collect::<Vec<_>>(), [9, 10]);
            assert_eq!(store.kept_alert(9).unwrap().1, b"photo");
            store.forget_alert(9);
            assert_eq!(store.alerts().len(), 1);
            assert_eq!(raw.windows(11).any(|w| w == b"very secret"), key.is_none());
            if key.is_some() {
                assert!(Store::new(folder.join("a/config"), Some([8; 32])).load().is_err());
            }
            std::fs::remove_dir_all(&folder).unwrap();
        }
    }
}
