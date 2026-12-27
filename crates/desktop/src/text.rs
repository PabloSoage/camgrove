//! The words, in the language of the user. They are those of the Android app: they are written only once.

use std::collections::HashMap;
use std::sync::OnceLock;

const ENGLISH: &str = include_str!("../../../android/app/src/main/res/values/strings.xml");
const SPANISH: &str = include_str!("../../../android/app/src/main/res/values-es/strings.xml");

fn read(file: &str) -> impl Iterator<Item = (&str, String)> {
    file.lines().filter_map(|line| {
        let (name, rest) = line.trim().strip_prefix("<string name=\"")?.split_once('"')?;
        let text = rest.split_once('>')?.1.strip_suffix("</string>")?;
        let text = text.replace("\\'", "'").replace("\\\"", "\"").replace("&lt;", "<").replace("&gt;", ">");
        Some((name, text.replace("&amp;", "&")))
    })
}

/// The text with this name. If there is none, the name itself, so that something is seen.
pub fn t(name: &str) -> &str {
    static TEXTS: OnceLock<HashMap<&str, String>> = OnceLock::new();
    let texts = TEXTS.get_or_init(|| {
        let spanish = sys_locale::get_locale().is_some_and(|l| l.starts_with("es"));
        read(ENGLISH).chain(read(if spanish { SPANISH } else { "" })).collect()
    });
    texts.get(name).map_or(name, String::as_str)
}

/// With something in its place.
pub fn with(name: &str, what: &[&str]) -> String {
    let mut text = t(name).to_owned();
    for (i, w) in what.iter().enumerate() {
        for mark in ["s", "d"] {
            text = text.replace(&format!("%{}${mark}", i + 1), w);
        }
    }
    text
}

/// The name in the files of a word of the core.
pub fn word(kind: &str, name: &str) -> String {
    let name = match (kind, name) {
        ("seen" | "kind", "dog_cat") => "animal",
        ("problem", "account_device") => "account",
        ("choice", "blackAndWhite") => "black",
        ("choice", "keepOff") => "close",
        ("choice", "lownoise") => "low_noise",
        ("choice", "anti-smearing") => "no_blur",
        (_, n) => n,
    };
    let key = format!("{kind}_{name}");
    let text = t(&key);
    if text == key { name.to_owned() } else { text.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_is_in_both_languages() {
        let (english, spanish): (HashMap<_, _>, HashMap<_, _>) = (read(ENGLISH).collect(), read(SPANISH).collect());
        assert!(english.len() > 200);
        for (name, text) in &english {
            if *name != "app_name" {
                let other = spanish.get(name).unwrap_or_else(|| panic!("{name} is not in Spanish"));
                assert_eq!(text.matches('%').count(), other.matches('%').count(), "{name}");
            }
        }
        assert_eq!(spanish["already_added"], "Ya añadida");
    }
}
