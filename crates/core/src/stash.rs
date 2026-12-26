//! What waits in the pill, newest first: screenshots, and the files and texts dropped on it.
use crate::color::Color;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

/// The clipboard can report the same capture more than once. Use the stash's
/// content identity, never a global cooldown that would swallow different shots.
#[derive(Default)]
pub struct ShotOffers(Option<(u64, Instant)>);

impl ShotOffers {
    pub fn accept(&mut self, id: u64, now: Instant) -> bool {
        if self.0.is_some_and(|(last, at)| last == id && now.saturating_duration_since(at) < Duration::from_millis(1250)) {
            return false;
        }
        self.0 = Some((id, now));
        true
    }

    pub fn recent(&self, now: Instant) -> bool {
        self.0.is_some_and(|(_, at)| now.saturating_duration_since(at) < Duration::from_secs(5))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum StashKind {
    Text(String),
    Files(Vec<String>),
    /// A PNG in the stash folder.
    Image(String),
}

/// What is known about a picture besides its name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub bytes: u64,
    /// Taken of the screen, and not copied from somewhere.
    pub shot: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StashItem {
    pub id: u64,
    pub at: i64,
    pub pinned: bool,
    pub kind: StashKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<Picture>,
}

impl StashItem {
    /// The picture that stands for it: itself, or the first one among copied files.
    pub fn face(&self) -> Option<&str> {
        match &self.kind {
            StashKind::Image(p) => Some(p),
            StashKind::Files(f) => f.iter().find(|f| is_picture(f)).map(String::as_str),
            _ => None,
        }
    }
    pub fn shot(&self) -> bool {
        self.picture.is_some_and(|p| p.shot)
    }
    /// The address, when the text is nothing else.
    pub fn link(&self) -> Option<&str> {
        let StashKind::Text(t) = &self.kind else { return None };
        let t = t.trim();
        ((t.starts_with("https://") || t.starts_with("http://")) && t.len() > 10 && !t.contains(char::is_whitespace)).then_some(t)
    }
    /// The colour, when the text is `#rrggbb` and nothing else.
    pub fn color(&self) -> Option<Color> {
        let StashKind::Text(t) = &self.kind else { return None };
        let t = t.trim();
        (t.len() == 7 && t.starts_with('#')).then(|| Color::parse(t)).flatten()
    }
    /// The beginning of a text in one line.
    pub fn line(&self) -> String {
        let StashKind::Text(t) = &self.kind else { return String::new() };
        // Someone may have dropped a book.
        let head: String = t.trim_start().chars().take(400).collect();
        head.split_whitespace().collect::<Vec<_>>().join(" ")
    }
    fn weight(&self) -> u64 {
        match &self.kind {
            StashKind::Image(_) => self.picture.map_or(0, |p| p.bytes),
            StashKind::Text(t) => t.len() as u64,
            _ => 0,
        }
    }
    fn is_image(&self) -> bool {
        matches!(self.kind, StashKind::Image(_))
    }
}

/// Is this file a picture, by its name?
pub fn is_picture(path: &str) -> bool {
    let end = path.rsplit(['\\', '/']).next().and_then(|n| n.rsplit_once('.')).map(|(_, e)| e.to_ascii_lowercase());
    matches!(end.as_deref(), Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "heic" | "avif" | "ico"))
}

/// Did a picture on the clipboard come from a program that takes screenshots? Windows does some of it
/// through helpers; for those `keys` counts, the seconds since the keys for a screenshot were pressed.
pub fn is_shot(program: &str, keys: Option<u64>) -> bool {
    let p = program.rsplit(['\\', '/']).next().unwrap_or("").to_ascii_lowercase();
    let p = p.strip_suffix(".exe").unwrap_or(&p);
    const TAKERS: [&str; 16] = [
        "snippingtool",
        "screenclippinghost",
        "screensketch",
        "sharex",
        "greenshot",
        "lightshot",
        "flameshot",
        "picpick",
        "snagit",
        "snipaste",
        "pixpin",
        "ksnip",
        "gyazo",
        "monosnap",
        "fscapture",
        "winsnap",
    ];
    const HELPERS: [&str; 7] = ["", "explorer", "csrss", "svchost", "dllhost", "shellexperiencehost", "applicationframehost"];
    TAKERS.iter().any(|t| p.starts_with(t)) || HELPERS.contains(&p) && keys.is_some_and(|s| s <= 60)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Stash {
    #[serde(deserialize_with = "known")]
    pub items: Vec<StashItem>,
    next: u64,
}

/// Older versions also kept codes. What cannot be read any more must not cost the rest.
fn known<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<StashItem>, D::Error> {
    let all = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(all.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect())
}

impl Stash {
    /// How many are kept, not counting pinned ones: pictures, and everything else.
    pub const PICTURES: usize = 60;
    pub const OTHERS: usize = 150;
    /// How much all of them may take.
    const PICTURE_BYTES: u64 = 400_000_000;
    const TEXT_BYTES: u64 = 1_500_000;

    /// The same thing copied again moves up. Returns image files that fell out.
    pub fn push(&mut self, kind: StashKind, at: i64, picture: Option<Picture>) -> Vec<String> {
        let mut new = match self.items.iter().position(|x| x.kind == kind) {
            Some(i) => self.items.remove(i),
            None => {
                self.next += 1;
                StashItem { id: self.next, at, pinned: false, kind, picture: None }
            }
        };
        new.at = at;
        if let Some(p) = picture {
            new.picture = Some(Picture { shot: p.shot || new.shot(), ..p });
        }
        let image = new.is_image();
        self.items.insert(0, new);
        self.trim(image)
    }
    /// Let go of the oldest ones of a kind while there are too many. The newest always stays.
    fn trim(&mut self, image: bool) -> Vec<String> {
        let (most, bytes) = if image { (Self::PICTURES, Self::PICTURE_BYTES) } else { (Self::OTHERS, Self::TEXT_BYTES) };
        let mut gone = vec![];
        loop {
            let of: Vec<usize> = (0..self.items.len()).filter(|&i| !self.items[i].pinned && self.items[i].is_image() == image).collect();
            let sum: u64 = of.iter().map(|&i| self.items[i].weight()).sum();
            match of.last() {
                Some(&last) if of.len() > 1 && (of.len() > most || sum > bytes) => gone.push(self.items.remove(last)),
                _ => return images(&gone),
            }
        }
    }
    pub fn get(&self, id: u64) -> Option<&StashItem> {
        self.items.iter().find(|i| i.id == id)
    }
    pub fn remove(&mut self, id: u64) -> Vec<String> {
        let (gone, keep) = std::mem::take(&mut self.items).into_iter().partition(|i| i.id == id);
        self.items = keep;
        images(&gone)
    }
    /// Pinned things survive.
    pub fn clear(&mut self) -> Vec<String> {
        let (keep, gone) = std::mem::take(&mut self.items).into_iter().partition(|i| i.pinned);
        self.items = keep;
        images(&gone)
    }
}

fn images(v: &[StashItem]) -> Vec<String> {
    v.iter()
        .filter_map(|i| match &i.kind {
            StashKind::Image(f) => Some(f.clone()),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_flight_per_capture_not_one_per_clipboard_message() {
        let mut offers = ShotOffers::default();
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        assert!(!offers.recent(now));
        assert!(offers.accept(1, now));
        assert!(!offers.accept(1, at(140)));
        assert!(!offers.accept(1, at(600)));
        assert!(offers.accept(2, at(610)));
        assert!(!offers.accept(2, at(700)));
        assert!(offers.accept(2, at(1910)));
        assert!(offers.recent(at(1920)));
        assert!(!offers.recent(at(6910)));
    }

    fn text(t: &str) -> StashKind {
        StashKind::Text(t.into())
    }
    fn image(n: impl std::fmt::Display) -> StashKind {
        StashKind::Image(format!("{n}.png"))
    }
    const SHOT: Picture = Picture { w: 8, h: 6, bytes: 900, shot: true };

    #[test]
    fn moves_up_and_forgets() {
        let mut s = Stash::default();
        for i in 0..Stash::OTHERS {
            assert!(s.push(text(&format!("{i}")), 2, None).is_empty());
        }
        let id = s.items[5].id;
        let again = s.items[5].kind.clone();
        s.push(again, 3, None);
        assert_eq!((s.items.len(), s.items[0].id, s.items[0].at), (Stash::OTHERS, id, 3), "the same thing, higher up");
        s.push(text("one more"), 4, None);
        assert_eq!((s.items.len(), s.items.iter().any(|i| i.kind == text("0"))), (Stash::OTHERS, false));
        s.items[0].pinned = true;
        s.clear();
        assert_eq!(s.items.len(), 1);
    }
    #[test]
    fn texts_do_not_push_pictures_out() {
        let mut s = Stash::default();
        s.push(image("a"), 1, Some(SHOT));
        for i in 0..Stash::OTHERS + 5 {
            assert!(s.push(text(&format!("{i}")), 2, None).is_empty());
        }
        let gone: Vec<_> = (0..Stash::PICTURES).flat_map(|i| s.push(image(i), 3, Some(SHOT))).collect();
        assert_eq!(gone, ["a.png"]);
    }
    #[test]
    fn big_pictures_make_room() {
        let big = Some(Picture { bytes: Stash::PICTURE_BYTES / 2, ..SHOT });
        let mut s = Stash::default();
        assert!(s.push(image(1), 1, big).is_empty() && s.push(image(2), 2, big).is_empty());
        s.items[1].pinned = true;
        assert!(s.push(image(3), 3, big).is_empty(), "what is pinned does not count");
        assert_eq!(s.push(image(4), 4, big), ["2.png"]);
        assert_eq!(s.push(image(5), 5, Some(Picture { bytes: Stash::PICTURE_BYTES * 2, ..SHOT })), ["3.png", "4.png"], "the newest stays, whatever it weighs");
    }
    #[test]
    fn a_picture_stays_a_screenshot() {
        let mut s = Stash::default();
        s.push(image(1), 1, Some(SHOT));
        s.push(image(1), 2, Some(Picture { shot: false, ..SHOT }));
        s.push(image(1), 3, None);
        assert_eq!((s.items.len(), s.items[0].picture), (1, Some(SHOT)));
    }
    #[test]
    fn knows_what_it_is() {
        let of = |k| StashItem { id: 1, at: 0, pinned: false, kind: k, picture: None };
        assert_eq!(of(text(" https://a.example/x \n")).link(), Some("https://a.example/x"));
        assert_eq!(of(text("see https://a.example/x")).link(), None);
        assert!(of(text("#7aa2f7")).color().is_some() && of(text("#7aa2f")).color().is_none() && of(text("#general")).color().is_none());
        assert_eq!(of(text("  one\r\n\ttwo  ")).line(), "one two");
        assert_eq!(of(StashKind::Files(vec!["a.txt".into(), "b.png".into()])).face(), Some("b.png"));
        assert!(is_picture(r"C:\a.b\c.PnG") && !is_picture(r"C:\a.png\c") && !is_picture("png"));
    }
    #[test]
    fn screenshots() {
        for (program, keys, is) in [
            (r"C:\Program Files\WindowsApps\Microsoft.ScreenSketch\SnippingTool\SnippingTool.exe", None, true),
            ("ShareX.exe", None, true),
            (r"C:\Windows\explorer.exe", Some(3), true),
            ("", Some(60), true),
            ("", Some(61), false),
            ("", None, false),
            // Someone pressed the keys, gave up, and copied a picture from a page.
            ("msedge.exe", Some(5), false),
        ] {
            assert_eq!(is_shot(program, keys), is, "{program}");
        }
    }
    #[test]
    fn reads_what_older_versions_wrote() {
        let s: Stash =
            serde_json::from_str(r#"{"items":[{"id":8,"at":6,"pinned":false,"kind":{"Code":{"code":"1","from":"x"}}},{"id":7,"at":5,"pinned":true,"kind":{"Image":"x.png"}}],"next":8}"#).unwrap();
        assert_eq!((s.items.len(), s.items[0].picture, s.items[0].pinned), (1, None, true));
        assert!(!serde_json::to_string(&s).unwrap().contains("picture"));
    }
}
