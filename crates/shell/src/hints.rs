//! What has just changed on this computer, told in the pill for a moment like the volume: no sound, no list, nothing to
//! close. Windows reports all of it, so nothing here asks again and again.
use crate::app::App;
use crate::overlay::{in_the_middle, Side, Slot};
use crate::state::*;
use crate::ui::g;
use crate::views::{bar, topic};
use smooth_core::config::Island;
use smooth_core::i18n::tr;
use smooth_platform::audio::{Device, Sound};
use smooth_platform::media::Track;
use smooth_platform::net::{Bluetooth, Net};
use smooth_platform::util;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// A device that is this empty is worth a notification, one that is this full may be told again.
const EMPTY: u8 = 15;
const FILLED: u8 = 25;

/// What must be known to tell something once and not again.
#[derive(Default)]
pub struct Told {
    empty: HashSet<String>,
    /// `None` until the first look.
    online: Option<bool>,
    caps: bool,
    songs: Songs,
}

/// The output in use, if it is another one than before.
fn output<'a>(old: &Sound, new: &'a Sound) -> Option<&'a Device> {
    new.devices.iter().find(|d| d.id == new.device).filter(|_| !old.device.is_empty() && old.device != new.device)
}
/// Whether the microphone is muted now, if that has changed.
fn microphone(old: &Sound, new: &Sound) -> Option<bool> {
    (!new.input.is_empty() && old.input == new.input && old.input_muted != new.input_muted).then_some(new.input_muted)
}
/// The devices that came or went. At the first look those that are there may have been there all along; later, one that
/// was not in the list is new, or Bluetooth was off.
fn devices<'a>(old: &'a Net, new: &'a Net) -> impl Iterator<Item = &'a Bluetooth> {
    new.devices.iter().filter(|d| match old.devices.iter().find(|o| o.id == d.id && o.name == d.name) {
        Some(o) => o.connected != d.connected,
        None => old.listed && d.connected,
    })
}
/// The devices whose battery has just run low.
fn emptied<'a>(new: &'a Net, told: &mut HashSet<String>) -> Vec<(&'a str, u8)> {
    let mut out = vec![];
    for (d, b) in new.devices.iter().filter(|d| d.connected).filter_map(|d| Some((d, d.battery?))) {
        if b >= FILLED {
            told.remove(&d.name);
        } else if b <= EMPTY && told.insert(d.name.clone()) {
            out.push((d.name.as_str(), b));
        }
    }
    out
}
/// What each player has played last. `None` until the first look.
#[derive(Default)]
struct Songs(Option<HashMap<String, String>>);
impl Songs {
    /// Has this song just begun? Pages play videos all the time without being asked, so it has to be from an album. Going on after a pause is no news, nor is what was already playing at the first look.
    fn begins(&mut self, new: Option<&Track>) -> bool {
        let first = self.0.is_none();
        let known = self.0.get_or_insert_default();
        match new {
            // All players are gone. Even the same song is a new one then.
            None => known.clear(),
            Some(t) if t.playing && !t.album.is_empty() && known.get(&t.app) != Some(&t.title) => {
                known.insert(t.app.clone(), t.title.clone());
                return !first;
            }
            _ => {}
        }
        false
    }
}

const GLANCE: Duration = Duration::from_secs(2);
/// How soon it goes once the pointer has left it, or the menu is closed.
const HELD: Duration = Duration::from_millis(400);

/// Until when something stays that was to be gone at `until`. `None`: it is gone.
fn extended(until: Instant, now: Instant, held: bool) -> Option<Instant> {
    match until > now {
        true => Some(until),
        false => held.then_some(now + HELD),
    }
}

impl App {
    /// How long the pill shows something that needs no answer. If it comes out only for that, it is soon gone again. With
    /// the bar on show it is in nobody's way, so it stays as long as a notification.
    pub fn glance(&self) -> Duration {
        let there = self.screens.iter().any(|s| s.side == Side::Here);
        if there {
            Duration::from_secs(self.st.look.seconds as u64)
        } else {
            GLANCE
        }
    }
    /// The rest of the bar has joined the pill: what it says stays for as long as it would have with the bar there.
    pub fn linger(&mut self) {
        let (now, whole) = (Instant::now(), Duration::from_secs(self.st.look.seconds as u64));
        let more = whole.saturating_sub(GLANCE);
        for t in [self.st.volume_until.as_mut(), self.st.hint.as_mut().map(|h| &mut h.until)].into_iter().flatten().filter(|t| **t > now) {
            *t = (*t + more).min(now + whole);
        }
    }
    /// What is said stays under the pointer, and next to an open menu. `note`: notifications, or else the pill.
    fn held(&self, note: bool) -> bool {
        let pointed = match self.hover {
            Some((_, Slot::Note(_), _)) => note,
            Some((_, Slot::Bar(Island::Pill), _)) => !note,
            _ => false,
        };
        pointed || self.shown.menu.is_some() || !self.soft && self.panel().is_some_and(|w| !in_the_middle(w))
    }
    /// The time of something in the pill or of a notification is up.
    pub fn pill_expires(&mut self) {
        let (now, held, read) = (Instant::now(), self.held(false), self.held(true));
        let replying = self.replying.as_ref().map(|r| r.0);
        let st = &mut self.st;
        let had = (st.volume_until.is_some(), st.hint.is_some(), st.toasts.len());
        st.volume_until = st.volume_until.and_then(|t| extended(t, now, held));
        st.hint = st.hint.take().and_then(|h| Some(Hint { until: extended(h.until, now, held)?, ..h }));
        st.keep_toasts(|t| extended(t.until, now, read || replying == Some(t.key)).map(|u| t.until = u).is_some());
        if had != (st.volume_until.is_some(), st.hint.is_some(), st.toasts.len()) {
            self.dirty |= topic::PILL | topic::NOTES;
        }
        self.shot_expires();
    }
    /// Say it, unless what it leads to is open already.
    fn hint(&mut self, glyph: char, text: &str, more: &str, act: Act) {
        let open = match (&act, self.panel()) {
            (Act::Toggle(What::Quick(_)), Some(What::Quick(_))) => true,
            (Act::Toggle(w), Some(p)) => p == w,
            _ => false,
        };
        if open {
            return;
        }
        crate::uia::announce(self, &format!("{text} {more}"));
        self.st.say(Hint { glyph, text: text.into(), more: more.into(), act, until: Instant::now() + self.glance() });
        self.dirty |= topic::PILL;
    }

    /// Called with what is about to replace the state.
    pub fn sound_changes(&mut self, new: &Sound) {
        let to = Act::Toggle(What::Quick(Quick::Sound));
        if let Some(muted) = microphone(&self.st.sound, new) {
            let (glyph, text) = if muted { (g::MIC_OFF, tr("Microphone muted")) } else { (g::MIC, tr("Microphone on")) };
            self.hint(glyph, text, "", to.clone());
        }
        if let Some(d) = output(&self.st.sound, new) {
            self.hint(g::SPEAKER, &d.name, tr("Output"), to);
        }
    }
    pub fn net_changes(&mut self, new: &Net) {
        let changed: Vec<_> = devices(&self.st.net, new).cloned().collect();
        for d in &changed {
            let more = match d.battery {
                Some(b) if d.connected => format!("{b}%"),
                _ => tr(if d.connected { "Connected" } else { "Disconnected" }).into(),
            };
            self.hint(bar::device_glyph(d), &d.name, &more, Act::Toggle(What::Quick(Quick::Bluetooth)));
        }
        for (name, b) in emptied(new, &mut self.told.empty) {
            self.say(tr("Low battery"), &format!("{name}: {b}%"));
        }
        if self.told.online.replace(new.online).is_some_and(|was| was != new.online) {
            let (glyph, text) = if new.online { (g::GLOBE, tr("Internet is back")) } else { (g::OFFLINE, tr("No internet")) };
            self.hint(glyph, text, "", Act::Toggle(What::Quick(Quick::Wifi)));
        }
    }
    pub fn song_changes(&mut self, new: Option<&Track>) {
        if let Some(t) = new.filter(|_| self.told.songs.begins(new)) {
            self.hint(g::MUSIC, &t.title, &t.artist, Act::Toggle(What::Music));
        }
    }
    /// A drive is there that was not. Its name comes from the drive itself, which may have to spin up first.
    pub fn drive_came(&mut self, letter: char) {
        let post = self.link.post(|(letter, label)| crate::jobs::Msg::Drive(letter, label));
        util::thread("drive", move || post((letter, util::volume_label(letter))));
    }
    pub fn drive_named(&mut self, letter: char, label: &str) {
        let name = if label.is_empty() { format!("{letter}:") } else { format!("{label} ({letter}:)") };
        self.hint(g::USB, &name, tr("Connected"), Act::Url(format!("{letter}:\\")));
    }
    /// How Caps Lock is when the program starts.
    pub fn caps_now(&mut self) {
        self.told.caps = util::caps_lock();
    }
    pub fn caps_pressed(&mut self) {
        let on = util::caps_lock();
        // The key may have been given another meaning.
        if std::mem::replace(&mut self.told.caps, on) != on {
            self.hint(g::KEYBOARD, tr(if on { "Caps Lock on" } else { "Caps Lock off" }), "", Act::None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_platform::net::Kind;
    fn net(list: &[(&str, Kind, bool, Option<u8>)]) -> Net {
        let devices = list.iter().map(|d| Bluetooth { name: d.0.into(), kind: d.1, connected: d.2, battery: d.3, ..Default::default() }).collect();
        Net { devices, listed: true, ..Default::default() }
    }
    #[test]
    fn what_is_looked_at_stays() {
        let now = Instant::now();
        let later = now + Duration::from_secs(1);
        assert_eq!([extended(later, now, false), extended(later, now, true)], [Some(later); 2]);
        assert_eq!([extended(now, now, false), extended(now, now, true)], [None, Some(now + HELD)]);
    }
    #[test]
    fn only_changes_are_told() {
        let all = vec![Device { id: "a".into(), name: "A".into() }, Device { id: "b".into(), name: "B".into() }];
        let on = |device: &str, input: &str, input_muted| Sound { device: device.into(), devices: all.clone(), input: input.into(), input_muted, ..Default::default() };
        assert!(output(&Sound::default(), &on("a", "", false)).is_none(), "the first look");
        assert!(output(&on("a", "", false), &on("a", "", false)).is_none());
        assert_eq!(output(&on("a", "", false), &on("b", "", false)).unwrap().name, "B");
        assert_eq!(microphone(&on("a", "m", false), &on("a", "m", true)), Some(true));
        assert_eq!(microphone(&on("a", "m", true), &on("a", "m", false)), Some(false));
        assert_eq!(microphone(&on("a", "m", false), &on("a", "n", true)), None, "another microphone");
    }
    #[test]
    fn devices_that_come_and_go_are_told() {
        let step = |old: &Net, new: &Net| devices(old, new).count();
        let (on, off) = (net(&[("H", Kind::Headphones, true, None), ("M", Kind::Mouse, true, None)]), net(&[("H", Kind::Headphones, false, None), ("M", Kind::Mouse, false, None)]));
        assert_eq!([step(&Net::default(), &off), step(&Net::default(), &on)], [0, 0], "the first look");
        assert_eq!([step(&net(&[]), &on), step(&net(&[]), &off), step(&on, &net(&[]))], [2, 0, 0], "Bluetooth was off");
        assert_eq!([step(&off, &on), step(&on, &on), step(&on, &off)], [2, 0, 2]);
    }
    #[test]
    fn a_low_battery_is_told_once_until_it_is_charged() {
        let mut told = HashSet::new();
        let mut at = |b| emptied(&net(&[("H", Kind::Headphones, true, Some(b))]), &mut told).len();
        assert_eq!([at(40), at(15), at(14), at(16), at(15), at(90), at(10)], [0, 1, 0, 0, 0, 0, 1]);
    }
    #[test]
    fn a_song_is_told_when_it_begins() {
        let t = |app: &str, title: &str, playing| Track {
            app: app.into(),
            title: title.into(),
            artist: String::new(),
            album: "x".into(),
            cover: None,
            playing,
            position: 0.0,
            duration: 0.0,
            at: Instant::now(),
            can_seek: false,
        };
        let told = |list: &[Option<Track>]| {
            let mut s = Songs::default();
            list.iter().map(|t| s.begins(t.as_ref())).collect::<Vec<_>>()
        };
        let (one, two) = (Some(t("x", "1", true)), Some(t("x", "2", true)));
        assert_eq!(told(&[None, one.clone(), one.clone(), two.clone()]), [false, true, false, true]);
        assert_eq!(told(&[one.clone(), one.clone(), two]), [false, false, true], "it was playing before we came");
        assert_eq!(told(&[None, Some(t("x", "1", false)), one.clone()]), [false, false, true], "a player opens before it plays");
        assert_eq!(told(&[None, one.clone(), Some(t("x", "1", false)), one.clone()]), [false, true, false, false], "a pause");
        assert_eq!(told(&[None, one.clone(), Some(t("y", "3", true)), one.clone()]), [false, true, true, false], "back to the first player");
        let video = Some(Track { album: String::new(), ..t("x", "3", true) });
        assert_eq!(told(&[None, video.clone(), one.clone(), video, one.clone()]), [false, false, true, false, false], "a video");
        assert_eq!(told(&[None, one.clone(), None, one]), [false, true, false, true]);
    }
}
