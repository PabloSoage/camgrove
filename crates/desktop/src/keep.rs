//! Where the settings are. They have the passwords of the cameras.

use std::path::{Path, PathBuf};

use camgrove_core::Store;

/// The store of the user, encrypted with a key that in Windows only the user can open. In others the files
/// are only for the user.
pub fn store() -> std::io::Result<Store> {
    let folder = folder();
    std::fs::create_dir_all(&folder)?;
    Ok(Store::new(folder.join("home"), key(&folder)?))
}

fn folder() -> PathBuf {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(folder) = var("CAMGROVE_FOLDER") {
        return folder;
    }
    let base = if cfg!(windows) {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME")?.join(".config")))
    };
    base.unwrap_or_default().join("camgrove")
}

#[cfg(not(windows))]
#[allow(clippy::unnecessary_wraps)]
fn key(_: &Path) -> std::io::Result<Option<[u8; 32]>> {
    Ok(None)
}

#[cfg(windows)]
fn key(folder: &Path) -> std::io::Result<Option<[u8; 32]>> {
    use std::io::{Error, ErrorKind};

    use aws_lc_rs::rand::{SecureRandom, SystemRandom};

    let file = folder.join("key");
    let bad = || Error::new(ErrorKind::InvalidData, "the key of the settings is of another user");
    match std::fs::read(&file) {
        Ok(sealed) => protect(&sealed, false).and_then(|k| k.try_into().ok()).ok_or_else(bad).map(Some),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            let mut key = [0; 32];
            SystemRandom::new().fill(&mut key).map_err(|_| bad())?;
            std::fs::write(&file, protect(&key, true).ok_or_else(bad)?)?;
            Ok(Some(key))
        }
        Err(e) => Err(e),
    }
}

/// Windows encrypts it for this user, or opens it.
#[cfg(windows)]
fn protect(data: &[u8], close: bool) -> Option<Vec<u8>> {
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CryptProtectData, CryptUnprotectData};

    let from = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() };
    let mut to = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    // SAFETY: `from` is only read, and what Windows leaves in `to` is copied and freed once.
    unsafe {
        let done = if close {
            CryptProtectData(&from, null(), null(), null(), null(), 0, &mut to)
        } else {
            CryptUnprotectData(&from, null_mut(), null(), null(), null(), 0, &mut to)
        };
        if done == 0 {
            return None;
        }
        let out = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
        LocalFree(to.pbData.cast());
        Some(out)
    }
}
