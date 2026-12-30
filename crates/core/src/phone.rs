//! What the phone and this PC say to each other about notifications, one line of JSON for each thing, and what the list of
//! those of the phone looks like after it.
use serde_json::{json, Value};
use std::collections::HashSet;

/// The numbers of its notifications start here. Those of Windows do not get this far.
pub const FIRST: u32 = 1 << 31;
/// The number of the one that tells of a call. There is only one at a time.
pub const CALL: u32 = FIRST;

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub key: String,
    pub app: String,
    pub title: String,
    pub text: String,
    /// All that was said in a chat and not read yet, the newest at the end. Empty if the text says it all.
    pub said: Vec<String>,
    /// Seconds since 1970, UTC.
    pub at: i64,
    /// The name of a picture, and whether it is one of a person.
    pub face: Option<(String, bool)>,
    /// Not even the phone makes a sound for it.
    pub quiet: bool,
    /// What it says where one can answer, if one can.
    pub reply: Option<String>,
}
impl Note {
    fn says(&self, o: &Note) -> bool {
        (&self.app, &self.title, &self.text, &self.said) == (&o.app, &o.title, &o.text, &o.said)
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Call {
    pub who: String,
    pub number: String,
    pub app: String,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// A PNG file, and what it is called from now on: an app, or the picture that came with a notification.
    Picture(String, Vec<u8>),
    /// One that is new or has changed.
    Note(Note),
    Gone(String),
    /// How full its battery is, in percent, and whether it is being charged.
    Battery(u8, bool),
    /// Somebody calls: who, their number, which is empty if they hide it, and the app for calls. `None`: not any more.
    Call(Option<Call>),
    /// It was making itself heard, and is quiet again.
    Found,
    /// The answer to this one has not got to its app.
    Failed(String),
    /// That was all there is. From now on it is news.
    Ready,
}

pub fn read(line: &str) -> Option<Said> {
    let v: Value = serde_json::from_str(line).ok()?;
    let text = |k: &str| v[k].as_str().map(str::to_string);
    if let Some(name) = text("picture") {
        return Some(Said::Picture(name, base64(v["png"].as_str()?).filter(|p| p.starts_with(b"\x89PNG"))?));
    }
    if let Some(key) = text("gone") {
        return Some(Said::Gone(key));
    }
    if let Some(key) = text("failed") {
        return Some(Said::Failed(key));
    }
    if let Some(b) = v["battery"].as_u64() {
        return Some(Said::Battery(b.min(100) as u8, v["charging"] == true));
    }
    if let Some(who) = text("call") {
        return Some(Said::Call(Some(Call { who, number: text("number")?, app: text("app")? })));
    }
    if v["over"] == true {
        return Some(Said::Call(None));
    }
    if v["found"] == true {
        return Some(Said::Found);
    }
    if v["ready"] == true {
        return Some(Said::Ready);
    }
    Some(Said::Note(Note {
        key: text("note")?,
        app: text("app")?,
        title: text("title")?,
        text: text("text")?,
        said: v["said"].as_array().map_or(vec![], |all| all.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()),
        at: v["at"].as_i64()?,
        face: text("face").map(|f| (f, v["round"] == true)),
        quiet: v["quiet"] == true,
        reply: text("reply"),
    }))
}
pub fn dismiss(key: &str) -> String {
    json!({ "dismiss": key }).to_string()
}
/// Do not take the call, or let it ring without a sound.
pub fn call(reject: bool) -> String {
    json!({ if reject { "reject" } else { "silence" }: true }).to_string()
}
/// Make itself heard, wherever it lies, or no longer.
pub fn ring(on: bool) -> String {
    json!({ "ring": on }).to_string()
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

/// The notifications of the phone. They go when it does, and come back with it. What was dismissed while it could not hear of
/// it, it hears then.
#[derive(Default)]
pub struct List {
    pub notes: Vec<(u32, Note)>,
    /// Dismissed here, and the phone has not said yet that they are gone.
    dismissed: Vec<Note>,
    /// What it has told of since it is back, until that is all.
    back: Option<HashSet<String>>,
    given: u32,
    /// What was there when somebody last asked.
    seen: Vec<(u32, Note)>,
}
impl List {
    /// Is there nothing left of what it tells at first?
    fn settled(&self) -> bool {
        self.back.is_none()
    }
    /// Nothing is to be shown any more.
    pub fn forget(&mut self) {
        *self = List { seen: std::mem::take(&mut self.seen), ..Default::default() };
    }
    /// Is there anything to show that was not there the last time? While it still tells what it has there is not: better all
    /// at once.
    pub fn changed(&mut self) -> bool {
        let new = self.settled() && self.notes != self.seen;
        if new {
            self.seen = self.notes.clone();
        }
        new
    }
    /// The phone is gone, with all that is on it.
    pub fn lost(&mut self) {
        self.notes.clear();
        self.back = None;
    }
    /// The phone is there, and is about to tell everything it has.
    pub fn opened(&mut self) {
        self.back = Some(HashSet::new());
    }
    /// Returns the number of the one that is news, if there is any, and what to say to the phone.
    pub fn hear(&mut self, said: Said) -> (Option<u32>, Option<String>) {
        match said {
            Said::Picture(..) | Said::Battery(..) | Said::Call(_) | Said::Found => {}
            Said::Failed(key) => {
                // It is there as before.
                if let Some(k) = self.dismissed.iter().position(|d| d.key == key) {
                    let n = self.dismissed.remove(k);
                    self.add(n);
                }
            }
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
                let news = self.back.is_none() && !new.quiet;
                // It keeps its number: somebody may be writing an answer to it.
                let id = match self.notes.iter_mut().find(|n| n.1.key == new.key) {
                    Some(old) => {
                        let same = old.1.says(&new);
                        old.1 = new;
                        (!same).then_some(old.0)
                    }
                    None => Some(self.add(new)),
                };
                return (id.filter(|_| news), None);
            }
        }
        (None, None)
    }
    fn add(&mut self, n: Note) -> u32 {
        // The first number is that of a call.
        self.given = self.given % (FIRST - 1) + 1;
        self.notes.push((FIRST + self.given, n));
        FIRST + self.given
    }
    /// What to say to the phone to answer this one. Once that is on its way, it is over like one that was dismissed.
    pub fn reply(&self, id: u32, text: &str) -> Option<String> {
        let n = &self.notes.iter().find(|n| n.0 == id)?.1;
        Some(json!({ "reply": n.key, "text": text }).to_string())
    }
    /// What the one with this key is about.
    pub fn title(&self, key: &str) -> Option<&str> {
        self.notes.iter().find(|n| n.1.key == key).map(|n| n.1.title.as_str())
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
        let chat = r#"{"note":"b","app":"Chat","title":"Ana","text":"Two","said":["One","Two"],"at":5}"#;
        assert!(matches!(read(chat), Some(Said::Note(n)) if n.said == ["One", "Two"]));
        assert_eq!(read(r#"{"picture":"Chat","png":"iVBORw0="}"#), Some(Said::Picture("Chat".into(), vec![0x89, b'P', b'N', b'G', 0x0D])));
        assert_eq!(read(r#"{"gone":"k"}"#), Some(Said::Gone("k".into())));
        assert_eq!(read(r#"{"ready":true}"#), Some(Said::Ready));
        assert_eq!([r#"{"battery":50}"#, r#"{"battery":50,"charging":true}"#].map(read), [false, true].map(|c| Some(Said::Battery(50, c))));
        assert_eq!(read(r#"{"call":"Ana","number":"099","app":"Calls"}"#), Some(Said::Call(Some(Call { who: "Ana".into(), number: "099".into(), app: "Calls".into() }))));
        assert_eq!([r#"{"over":true}"#, r#"{"found":true}"#].map(read), [Some(Said::Call(None)), Some(Said::Found)]);
        assert_eq!([call(true), call(false), ring(false)], [r#"{"reject":true}"#, r#"{"silence":true}"#, r#"{"ring":false}"#]);
        assert!(read(r#"{"weather":50}"#).is_none() && read("x").is_none() && read(r#"{"picture":"a","png":"*"}"#).is_none());
        assert!(read(r#"{"picture":"a","png":"R0lGODlh"}"#).is_none(), "only what the app sends, and nothing else that Windows could open");
        assert_eq!(dismiss("a\"b"), r#"{"dismiss":"a\"b"}"#);
    }
    #[test]
    fn only_what_comes_later_is_news() {
        let mut l = List::default();
        l.opened();
        assert_eq!(l.hear(note("a", "one")), (None, None));
        assert!(!l.changed());
        l.hear(Said::Ready);
        assert!(l.changed() && !l.changed(), "what it had at first is shown too");
        let mut off = List::default();
        off.hear(note("a", "one"));
        assert!(off.changed());
        off.forget();
        assert!(off.changed() && off.notes.is_empty());
        assert_eq!(l.hear(note("a", "one")), (None, None), "nothing new in it");
        let first = l.notes[0].0;
        let news = l.hear(note("a", "two")).0.unwrap();
        assert!(news == first && news >= FIRST && texts(&l) == ["two"]);
        l.hear(Said::Gone("a".into()));
        assert!(l.notes.is_empty());
    }
    #[test]
    fn an_answer_that_fails_brings_it_back() {
        let mut l = List::default();
        let id = l.hear(note("a", "one")).0.unwrap();
        assert_eq!(l.reply(id, "yes\nno").as_deref(), Some(r#"{"reply":"a","text":"yes\nno"}"#));
        l.dismiss(&[id]);
        assert!(l.reply(id, "yes").is_none() && l.notes.is_empty());
        l.hear(read(r#"{"failed":"a"}"#).unwrap());
        assert_eq!((texts(&l), l.title("a")), (vec!["one"], Some("Ana")));
        l.hear(note("a", "one"));
        assert_eq!(l.notes.len(), 1);
    }
    #[test]
    fn both_lists_are_the_same_after_a_while_apart() {
        let mut l = List::default();
        l.opened();
        for (k, t) in [("a", "1"), ("b", "2"), ("c", "3"), ("d", "4")] {
            l.hear(note(k, t));
        }
        l.hear(Said::Ready);
        // These are dismissed here, but it is gone before it hears of that. There it is `c`.
        let (a, b) = (l.notes[0].0, l.notes[1].0);
        assert_eq!(l.dismiss(&[a, b]), [dismiss("a"), dismiss("b")]);
        assert!(l.changed());
        l.lost();
        assert!(l.changed() && l.notes.is_empty(), "nobody reads them here while it is away");
        l.opened();
        assert_eq!(l.hear(note("a", "1")), (None, Some(dismiss("a"))));
        assert_eq!(l.hear(note("b", "2 and more")), (None, None), "somebody has written since");
        l.hear(note("d", "4"));
        l.hear(Said::Ready);
        assert_eq!(texts(&l), ["2 and more", "4"]);
    }
}
