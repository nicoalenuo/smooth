//! What the phone and this PC say to each other about notifications, one line of JSON for each thing, and what the list of
//! those of the phone looks like after it.
use serde_json::{json, Value};
use std::collections::HashSet;

/// The numbers of its notifications start here. Those of Windows do not get this far.
pub const FIRST: u32 = 1 << 31;

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub key: String,
    pub app: String,
    pub title: String,
    pub text: String,
    /// Seconds since 1970, UTC.
    pub at: i64,
    /// The name of a picture, and whether it is one of a person.
    pub face: Option<(String, bool)>,
    /// Not even the phone makes a sound for it.
    pub quiet: bool,
}
impl Note {
    fn says(&self, o: &Note) -> bool {
        (&self.app, &self.title, &self.text) == (&o.app, &o.title, &o.text)
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// A PNG file, and what it is called from now on: an app, or the picture that came with a notification.
    Picture(String, Vec<u8>),
    /// One that is new or has changed.
    Note(Note),
    Gone(String),
    /// That was all there is. From now on it is news.
    Ready,
}

pub fn read(line: &str) -> Option<Said> {
    let v: Value = serde_json::from_str(line).ok()?;
    let text = |k: &str| v[k].as_str().map(str::to_string);
    if let Some(name) = text("picture") {
        return Some(Said::Picture(name, base64(v["png"].as_str()?)?));
    }
    if let Some(key) = text("gone") {
        return Some(Said::Gone(key));
    }
    if v["ready"] == true {
        return Some(Said::Ready);
    }
    Some(Said::Note(Note {
        key: text("note")?,
        app: text("app")?,
        title: text("title")?,
        text: text("text")?,
        at: v["at"].as_i64()?,
        face: text("face").map(|f| (f, v["round"] == true)),
        quiet: v["quiet"] == true,
    }))
}
pub fn dismiss(key: &str) -> String {
    json!({ "dismiss": key }).to_string()
}

fn base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut bits, mut have) = (0u32, 0);
    for c in s.trim_end_matches('=').bytes() {
        let six = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        (bits, have) = (bits << 6 | six as u32, have + 6);
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
        }
    }
    Some(out)
}

/// The notifications of the phone. They stay while it is away, and whatever is dismissed then it hears of when it is back.
#[derive(Default)]
pub struct List {
    pub notes: Vec<(u32, Note)>,
    /// Dismissed here, and the phone has not said yet that they are gone.
    dismissed: Vec<Note>,
    /// What it has told of since it is back, until that is all.
    back: Option<HashSet<String>>,
    given: u32,
}
impl List {
    /// Is there nothing left of what it tells at first?
    pub fn settled(&self) -> bool {
        self.back.is_none()
    }
    /// The phone is there, and is about to tell everything it has.
    pub fn opened(&mut self) {
        self.back = Some(HashSet::new());
    }
    /// Returns the number of the one that is news, if there is any, and what to say to the phone.
    pub fn hear(&mut self, said: Said) -> (Option<u32>, Option<String>) {
        match said {
            Said::Picture(..) => {}
            Said::Gone(key) => {
                self.notes.retain(|n| n.1.key != key);
                self.dismissed.retain(|n| n.key != key);
            }
            Said::Ready => {
                if let Some(told) = self.back.take() {
                    self.notes.retain(|n| told.contains(&n.1.key));
                    self.dismissed.retain(|n| told.contains(&n.key));
                }
            }
            Said::Note(new) => {
                if let Some(told) = &mut self.back {
                    told.insert(new.key.clone());
                }
                if let Some(k) = self.dismissed.iter().position(|d| d.key == new.key) {
                    if self.dismissed[k].says(&new) {
                        return (None, Some(dismiss(&new.key)));
                    }
                    // There is something new in it.
                    self.dismissed.remove(k);
                }
                let old = self.notes.iter_mut().find(|n| n.1.key == new.key);
                if let Some(old) = old {
                    if old.1.says(&new) {
                        old.1 = new;
                        return (None, None);
                    }
                }
                self.notes.retain(|n| n.1.key != new.key);
                // Another number: what was said about the old one does not go for this one.
                self.given = (self.given + 1) % FIRST;
                let (id, news) = (FIRST + self.given, self.back.is_none() && !new.quiet);
                self.notes.push((id, new));
                return (news.then_some(id), None);
            }
        }
        (None, None)
    }
    /// Forget these. Returns what to say to the phone, if it is there.
    pub fn dismiss(&mut self, ids: &[u32]) -> Vec<String> {
        let gone: Vec<Note> = self.notes.extract_if(.., |n| ids.contains(&n.0)).map(|n| n.1).collect();
        let say = gone.iter().map(|n| dismiss(&n.key)).collect();
        self.dismissed.extend(gone);
        say
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(key: &str, text: &str) -> Said {
        read(&json!({ "note": key, "app": "Chat", "title": "Ana", "text": text, "at": 5, "quiet": false }).to_string()).unwrap()
    }
    fn texts(l: &List) -> Vec<&str> {
        l.notes.iter().map(|n| n.1.text.as_str()).collect()
    }
    #[test]
    fn lines_of_the_phone() {
        let line = r#"{"note":"0|a|1","app":"Chat","title":"Ana","text":"Hi\nthere","face":"face 1f","round":true,"at":1700000000,"quiet":true}"#;
        let Some(Said::Note(n)) = read(line) else { panic!() };
        assert_eq!((n.key.as_str(), n.text.as_str(), n.at, n.face, n.quiet), ("0|a|1", "Hi\nthere", 1_700_000_000, Some(("face 1f".into(), true)), true));
        assert_eq!(read(r#"{"picture":"Chat","png":"iVBORw0="}"#), Some(Said::Picture("Chat".into(), vec![0x89, b'P', b'N', b'G', 0x0D])));
        assert_eq!(read(r#"{"gone":"k"}"#), Some(Said::Gone("k".into())));
        assert_eq!(read(r#"{"ready":true}"#), Some(Said::Ready));
        assert!(read(r#"{"battery":50}"#).is_none() && read("x").is_none() && read(r#"{"picture":"a","png":"*"}"#).is_none());
        assert_eq!(dismiss("a\"b"), r#"{"dismiss":"a\"b"}"#);
    }
    #[test]
    fn only_what_comes_later_is_news() {
        let mut l = List::default();
        l.opened();
        assert_eq!(l.hear(note("a", "one")), (None, None));
        l.hear(Said::Ready);
        assert_eq!(l.hear(note("a", "one")), (None, None), "nothing new in it");
        let first = l.notes[0].0;
        let news = l.hear(note("a", "two")).0.unwrap();
        assert!(news != first && news >= FIRST && texts(&l) == ["two"]);
        l.hear(Said::Gone("a".into()));
        assert!(l.notes.is_empty());
    }
    #[test]
    fn both_lists_are_the_same_after_a_while_apart() {
        let mut l = List::default();
        l.opened();
        for (k, t) in [("a", "1"), ("b", "2"), ("c", "3"), ("d", "4")] {
            l.hear(note(k, t));
        }
        l.hear(Said::Ready);
        // While the phone is away these are dismissed here, and there it is `c`.
        let (a, b) = (l.notes[0].0, l.notes[1].0);
        assert_eq!(l.dismiss(&[a, b]), [dismiss("a"), dismiss("b")]);
        l.opened();
        assert_eq!(l.hear(note("a", "1")), (None, Some(dismiss("a"))));
        assert_eq!(l.hear(note("b", "2 and more")), (None, None), "somebody has written since");
        l.hear(note("d", "4"));
        l.hear(Said::Ready);
        assert_eq!(texts(&l), ["4", "2 and more"]);
    }
}
