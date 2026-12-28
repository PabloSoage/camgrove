//! Looks in GitHub for a newer release with a package for this computer, and leaves it, checked, in the
//! downloads of the user. As in Rustify, of the same author: this program never replaces itself.

use std::io::{Error, ErrorKind, Read, Result, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

pub const PAGE: &str = "https://github.com/PabloSoage/camgrove/releases/latest";
const LIST: &str = "https://api.github.com/repos/PabloSoage/camgrove/releases?per_page=30";
const LATEST: &str = "https://api.github.com/repos/PabloSoage/camgrove/releases/latest";
const REDIRECTS: usize = 5;
const MAX_LIST: u64 = 8 << 20;
const MAX_FILE: u64 = 500 << 20;

/// This computer, as the release workflow names it. Nothing if nothing is made for it.
const HERE: Option<&str> = if cfg!(all(windows, target_arch = "x86_64")) {
    Some("windows-x64")
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some("macos-arm64")
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some("linux-x64")
} else {
    None
};

/// A package of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    url: String,
    pub size: u64,
    /// What GitHub says of it: without this it is not taken.
    sha256: String,
}

/// A newer release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub version: String,
    /// What is new since this one.
    pub notes: String,
    pub package: Package,
}

struct Release {
    number: [u64; 3],
    title: String,
    body: String,
    packages: Vec<Package>,
}

/// The numbers of `v1.2.3-beta`.
fn number(text: &str) -> Option<[u64; 3]> {
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let end = text[start..].find(|c: char| !c.is_ascii_digit() && c != '.').map_or(text.len(), |e| start + e);
    let mut parts = text[start..end].split('.').filter(|p| !p.is_empty()).map(str::parse);
    let mut next = || parts.next().transpose().ok();
    let (major, minor) = (next()??, next()??);
    Some([major, minor, next()?.unwrap_or(0)])
}

/// GitHub, and nobody else.
fn trusted(url: &str) -> bool {
    let Some(host) = url.strip_prefix("https://").and_then(|r| r.split(['/', '?', '#']).next()) else { return false };
    ["github.com", "api.github.com"].contains(&host) || host.ends_with(".githubusercontent.com")
}

fn release(json: &Value) -> Option<Release> {
    if json["draft"].as_bool() == Some(true) {
        return None;
    }
    let tag = json["tag_name"].as_str()?;
    let title = json["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(tag);
    let package = |a: &Value| {
        let sha256 = a["digest"].as_str()?.strip_prefix("sha256:")?.to_ascii_lowercase();
        let url = a["browser_download_url"].as_str().filter(|u| trusted(u))?;
        let good = sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit());
        good.then(|| {
            Some(Package {
                name: a["name"].as_str()?.into(),
                url: url.into(),
                size: a["size"].as_u64().unwrap_or(0),
                sha256,
            })
        })?
    };
    Some(Release {
        number: number(tag)?,
        title: title.into(),
        body: json["body"].as_str().unwrap_or_default().trim().replace('\r', ""),
        packages: json["assets"].as_array().into_iter().flatten().filter_map(package).collect(),
    })
}

/// The newest one with a package for a computer. One without it does not count: there would be nothing to
/// install.
fn pick(mut releases: Vec<Release>, installed: [u64; 3], here: &str) -> Option<Update> {
    releases.retain(|r| r.number > installed);
    releases.sort_by_key(|r| std::cmp::Reverse(r.number));
    releases.dedup_by_key(|r| r.number);
    let mine = |r: &Release| r.packages.iter().find(|p| p.name.contains(&format!("-{here}."))).cloned();
    let (at, package) = releases.iter().enumerate().find_map(|(i, r)| Some((i, mine(r)?)))?;
    let missed = &releases[at..];
    let notes = match missed {
        [one] => one.body.clone(),
        all => all.iter().map(|r| format!("{}\n\n{}", r.title, r.body)).collect::<Vec<_>>().join("\n\n"),
    };
    let [a, b, c] = missed[0].number;
    Some(Update { version: format!("{a}.{b}.{c}"), notes, package })
}

/// The notes without the marks of their format.
pub fn plain(notes: &str) -> String {
    let lines = notes.lines().map(|l| l.trim_start_matches('#').trim().replace("**", "").replace('`', ""));
    lines.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
pub fn sample() -> Update {
    let package = Package { name: "camgrove-v9.0.0.zip".into(), url: String::new(), size: 4, sha256: String::new() };
    Update { version: "9.0.0".into(), notes: "## News\n- **Better** `things`".into(), package }
}

/// Something of GitHub. Each redirect also has to stay there.
fn get(url: &str, kind: &str) -> Result<impl Read + use<>> {
    let config = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .user_agent("camgrove-updater")
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let mut at = url.to_owned();
    for _ in 0..=REDIRECTS {
        if !trusted(&at) {
            return Err(Error::new(ErrorKind::PermissionDenied, "that is not GitHub"));
        }
        let response = agent.get(&at).header("Accept", kind).call().map_err(Error::other)?;
        let to = response.headers().get("location").and_then(|l| l.to_str().ok()).map(str::to_owned);
        match (response.status().as_u16(), to) {
            (200, _) => return Ok(response.into_body().into_reader()),
            (300..400, Some(to)) => at = to,
            (code, _) => return Err(Error::other(format!("GitHub says {code}"))),
        }
    }
    Err(Error::other("GitHub sends from one place to another"))
}

fn json(url: &str) -> Result<Value> {
    Ok(serde_json::from_reader(get(url, "application/vnd.github+json")?.take(MAX_LIST))?)
}

/// The newest release, if it is newer than this program. Waits.
pub fn check() -> Result<Option<Update>> {
    let (Some(here), Some(installed)) = (HERE, number(env!("CARGO_PKG_VERSION"))) else { return Ok(None) };
    // The list is sometimes late, and the other one hides what is not the last: both, then.
    let (list, latest) = (json(LIST), json(LATEST));
    let list = match (list, &latest) {
        (Ok(Value::Array(l)), _) => l,
        (Err(e), Err(_)) => return Err(e),
        _ => Vec::new(),
    };
    let releases = list.iter().chain(&latest).filter_map(release).collect();
    Ok(pick(releases, installed, here))
}

/// Leaves the package in a folder, if it is the one of the release. Waits.
pub fn download(package: &Package, folder: &Path, mut progress: impl FnMut(u64)) -> Result<PathBuf> {
    // Its name comes from outside.
    let safe = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
    let name: String = package.name.chars().filter(|c| safe(*c)).collect();
    let to = folder.join(name.trim_start_matches('.'));
    let part = to.with_extension("part");
    let taken = take(get(&package.url, "application/octet-stream")?, &package.sha256, &part, &mut progress);
    if let Err(e) = taken.and_then(|()| std::fs::rename(&part, &to)) {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    Ok(to)
}

fn take(from: impl Read, sha256: &str, to: &Path, progress: &mut impl FnMut(u64)) -> Result<()> {
    let (mut from, mut file) = (from.take(MAX_FILE), std::fs::File::create(to)?);
    let mut sum = aws_lc_rs::digest::Context::new(&aws_lc_rs::digest::SHA256);
    let (mut some, mut all) = (vec![0; 64 << 10], 0);
    loop {
        let n = from.read(&mut some)?;
        if n == 0 {
            break;
        }
        sum.update(&some[..n]);
        file.write_all(&some[..n])?;
        all += n as u64;
        progress(all);
    }
    file.sync_all()?;
    let got: String = sum.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect();
    if got == sha256 { Ok(()) } else { Err(Error::new(ErrorKind::InvalidData, "it is not the file of the release")) }
}

/// Where the user has the downloads.
pub fn downloads() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default();
    let folder = PathBuf::from(home).join("Downloads");
    if folder.is_dir() { folder } else { std::env::temp_dir() }
}

/// Shows a folder, or a page, with what the system has for it.
pub fn open(what: &std::ffi::OsStr) {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    if let Err(e) = std::process::Command::new(program).arg(what).spawn() {
        tracing::warn!("cannot open {}: {e}", what.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(tag: &str, assets: &[&str]) -> Release {
        let asset = |n: &&str| {
            serde_json::json!({
                "name": n, "digest": format!("sha256:{}", "A1".repeat(32)),
                "browser_download_url": format!("https://github.com/x/{n}"),
            })
        };
        let assets: Vec<_> = assets.iter().map(asset).collect();
        release(&serde_json::json!({"tag_name": tag, "body": format!("news of {tag}"), "assets": assets})).unwrap()
    }

    #[test]
    fn versions_are_numbers() {
        assert_eq!(number("v1.10.2-beta"), Some([1, 10, 2]));
        assert_eq!(number("0.3"), Some([0, 3, 0]));
        assert_eq!([number("nightly"), number("v1")], [None, None]);
        assert!(number("0.10.0") > number("0.9.9"));
    }

    #[test]
    fn the_newest_with_something_for_here() {
        let zip = "camgrove-v0.3.0-windows-x64.zip";
        let all = || {
            vec![
                json("v0.2.0", &["camgrove-v0.2.0-windows-x64.zip"]),
                json("v0.10.0", &["camgrove-android.apk"]),
                json("v0.3.0", &[zip]),
                json("v0.3.0", &[zip]),
                json("v0.1.0", &["camgrove-v0.1.0-windows-x64.zip"]),
            ]
        };
        let update = pick(all(), [0, 1, 0], "windows-x64").unwrap();
        assert_eq!((update.version.as_str(), update.package.name.as_str()), ("0.3.0", zip));
        assert!(update.notes.contains("news of v0.3.0") && update.notes.contains("news of v0.2.0"));
        assert!(!update.notes.contains("v0.1.0") && update.notes.matches("news of").count() == 2);
        assert_eq!(pick(all(), [0, 3, 0], "windows-x64"), None);
        assert_eq!(pick(all(), [0, 1, 0], "macos-arm64"), None);
        assert!(release(&serde_json::json!({"tag_name": "v9.0.0", "draft": true})).is_none());
    }

    #[test]
    fn notes_lose_their_marks() {
        assert_eq!(plain(&sample().notes), "News\n- Better things");
    }

    #[test]
    fn only_github() {
        for good in ["https://github.com/a", "https://api.github.com/a", "https://objects.githubusercontent.com/a?b"] {
            assert!(trusted(good), "{good}");
        }
        for bad in [
            "http://github.com/a",
            "https://github.com.evil.com/a",
            "https://evil.com/github.com",
            "https://github.com@evil.com/",
            "https://github.com:444/a",
            "https://evilgithubusercontent.com/",
            "https://evil.com?.githubusercontent.com",
        ] {
            assert!(!trusted(bad), "{bad}");
        }
    }

    #[test]
    fn what_is_not_the_file_is_not_left() {
        let to = std::env::temp_dir().join(format!("camgrove-update-{}", std::process::id()));
        let good = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(take(&b"abc"[..], good, &to, &mut |_| ()).is_ok());
        assert_eq!(std::fs::read(&to).unwrap(), b"abc");
        assert!(take(&b"abd"[..], good, &to, &mut |_| ()).is_err());
        std::fs::remove_file(to).unwrap();
    }

    /// With the real GitHub: `cargo test -- --ignored`.
    #[test]
    #[ignore = "it needs internet"]
    fn github_answers() {
        assert!(check().is_ok());
        let list = super::json("https://api.github.com/repos/PabloSoage/Rustify/releases?per_page=5").unwrap();
        let all = list.as_array().unwrap().iter().filter_map(release).flat_map(|r| r.packages);
        let package = all.into_iter().next().unwrap();
        let folder = std::env::temp_dir().join(format!("camgrove-github-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = download(&package, &folder, |_| ()).unwrap();
        assert!(file.metadata().unwrap().len() > 0);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
