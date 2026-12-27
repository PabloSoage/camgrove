//! Just enough XML: read a tree, change a value and write it again. Settings are changed in the
//! document that the camera gave, so that what camgrove does not know of comes back as it was.

use quick_xml::Reader;
use quick_xml::events::Event;

use crate::Error;

const MAX_DEPTH: usize = 32;
const MAX_ELEMENTS: usize = 20_000;

/// An element with what is inside it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Element {
    /// Its name.
    pub name: String,
    /// Its attributes.
    pub attributes: Vec<(String, String)>,
    /// Its text, without the spaces around.
    pub text: String,
    /// The elements in it.
    pub children: Vec<Element>,
}

impl Element {
    /// An empty one.
    pub fn new(name: &str) -> Self {
        Self { name: name.into(), ..Self::default() }
    }

    /// Reads a document and gives its root.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let bad = |e: &dyn std::fmt::Display| Error::Protocol(format!("XML: {e}"));
        let mut reader = Reader::from_str(text.trim_matches(['\0', ' ', '\n', '\r', '\t']));
        let mut open: Vec<Element> = Vec::new();
        let mut count = 0;
        loop {
            let event = reader.read_event().map_err(|e| bad(&e))?;
            let done = match event {
                Event::Start(ref s) | Event::Empty(ref s) => {
                    count += 1;
                    if open.len() >= MAX_DEPTH || count > MAX_ELEMENTS {
                        return Err(bad(&"too much of it"));
                    }
                    let mut e = Element::new(s.name().as_ref());
                    for a in s.attributes().flatten() {
                        let value = quick_xml::escape::unescape(&a.value).map_err(|e| bad(&e))?.into_owned();
                        e.attributes.push((a.key.as_ref().to_owned(), value));
                    }
                    if matches!(event, Event::Start(_)) {
                        open.push(e);
                        continue;
                    }
                    e
                }
                Event::End(_) => {
                    let mut e = open.pop().ok_or_else(|| bad(&"an end without a start"))?;
                    e.text = e.text.trim().to_owned();
                    e
                }
                Event::Text(t) => {
                    if let Some(e) = open.last_mut() {
                        e.text.push_str(&t);
                    }
                    continue;
                }
                Event::GeneralRef(r) => {
                    if let Some(e) = open.last_mut() {
                        let entity = format!("&{};", &*r);
                        e.text.push_str(&quick_xml::escape::unescape(&entity).map_err(|e| bad(&e))?);
                    }
                    continue;
                }
                Event::CData(t) => {
                    if let Some(e) = open.last_mut() {
                        e.text.push_str(&t);
                    }
                    continue;
                }
                Event::Eof => return Err(bad(&"it ends too soon")),
                _ => continue,
            };
            match open.last_mut() {
                Some(parent) => parent.children.push(done),
                None => return Ok(done),
            }
        }
    }

    /// The first element called `name`, at any depth.
    pub fn find(&self, name: &str) -> Option<&Element> {
        self.children.iter().find_map(|c| if c.name == name { Some(c) } else { c.find(name) })
    }

    /// The same, to change it.
    pub fn find_mut(&mut self, name: &str) -> Option<&mut Element> {
        for c in &mut self.children {
            if c.name == name {
                return Some(c);
            }
            if let Some(found) = c.find_mut(name) {
                return Some(found);
            }
        }
        None
    }

    /// Every element called `name`, at any depth.
    pub fn all<'a>(&'a self, name: &str) -> Vec<&'a Element> {
        let mut found = Vec::new();
        for c in &self.children {
            if c.name == name {
                found.push(c);
            }
            found.extend(c.all(name));
        }
        found
    }

    /// The text of the first element called `name`, unless it is empty.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.find(name).map(|e| e.text.as_str()).filter(|t| !t.is_empty())
    }

    /// The same as a number.
    pub fn number<T: std::str::FromStr>(&self, name: &str) -> Option<T> {
        self.get(name)?.parse().ok()
    }

    /// Changes the text of the first element called `name`. False if there is none.
    pub fn set(&mut self, name: &str, value: impl ToString) -> bool {
        match self.find_mut(name) {
            Some(e) => {
                e.text = value.to_string();
                true
            }
            None => false,
        }
    }

    /// Writes the document as the cameras want it.
    pub fn document(&self) -> String {
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n");
        self.write(&mut out);
        out
    }

    fn write(&self, out: &mut String) {
        out.push('<');
        out.push_str(&self.name);
        for (k, v) in &self.attributes {
            out.push_str(&format!(" {k}=\"{}\"", escape(v)));
        }
        out.push('>');
        out.push_str(&escape(&self.text));
        if !self.children.is_empty() {
            out.push('\n');
            for c in &self.children {
                c.write(out);
            }
        }
        out.push_str(&format!("</{}>\n", self.name));
    }
}

/// Text that can go inside a document.
pub fn escape(text: &str) -> std::borrow::Cow<'_, str> {
    quick_xml::escape::escape(text)
}

/// A document with one element of the version all of them have, and `inside` in it.
pub fn body(name: &str, inside: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<body>\n<{name} version=\"1.1\">\n{inside}\n</{name}>\n</body>\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMAIL: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<body>\n<EmailTask version=\"1.1\">\n\
        <channelId>0</channelId><enable>0</enable><who>a &amp; b</who><empty/></EmailTask></body>\0";

    #[test]
    fn changes_only_what_is_asked() {
        let mut doc = Element::parse(EMAIL).unwrap();
        assert_eq!(doc.number::<u8>("channelId"), Some(0));
        assert_eq!(doc.get("who"), Some("a & b"));
        assert!(doc.set("enable", 1));
        assert!(!doc.set("nothing", 1));
        let again = Element::parse(&doc.document()).unwrap();
        assert_eq!(again, doc);
        assert_eq!(again.get("enable"), Some("1"));
        assert_eq!(again.find("EmailTask").unwrap().attributes, [("version".into(), "1.1".into())]);
        assert!(doc.document().contains("a &amp; b"));
    }

    #[test]
    fn refuses_bad_documents() {
        assert!(Element::parse("").is_err());
        assert!(Element::parse("<a><b>").is_err());
        assert!(Element::parse(&"<a>".repeat(100)).is_err());
    }
}
