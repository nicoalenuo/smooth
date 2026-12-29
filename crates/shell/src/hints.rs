//! What has just changed on this computer, told in the pill for a moment like the volume: no sound, no list, nothing to
//! close. Windows reports all of it, so nothing here asks again and again.
use crate::app::{App, Tick};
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
    links: Links,
}

/// The output in use, if it is another one than before.
fn output<'a>(old: &Sound, new: &'a Sound) -> Option<&'a Device> {
    new.devices.iter().find(|d| d.id == new.device).filter(|_| !old.device.is_empty() && old.device != new.device)
}
/// Whether the microphone is muted now, if that has changed.
fn microphone(old: &Sound, new: &Sound) -> Option<bool> {
    (!new.input.is_empty() && old.input == new.input && old.input_muted != new.input_muted).then_some(new.input_muted)
}
/// Which devices are connected, as far as it was told, and when each came. `None` until the first look: those that are
/// there then may have been there all along.
///
/// A connection often drops and comes back while it is being made, and turning Bluetooth on lists everything anew. So a
/// device that comes is told at once, but one that goes only when it has stayed away.
#[derive(Default)]
struct Links(Option<HashMap<String, Option<Instant>>>);
impl Links {
    /// How long a device has to stay away.
    const AWAY: Duration = Duration::from_secs(4);
    /// How long after a device its sound may follow.
    const SOUND: Duration = Duration::from_secs(15);

    /// Those that have come, and whether one is away that was there.
    fn look<'a>(&mut self, new: &'a Net, now: Instant) -> (Vec<&'a Bluetooth>, bool) {
        if !new.listed {
            return (vec![], false);
        }
        let on = || new.devices.iter().filter(|d| d.connected);
        let Some(known) = &mut self.0 else {
            self.0 = Some(on().map(|d| (d.name.clone(), None)).collect());
            return (vec![], false);
        };
        let came = on().filter(|d| !known.contains_key(&d.name)).collect::<Vec<_>>();
        known.extend(came.iter().map(|d| (d.name.clone(), Some(now))));
        (came, known.keys().any(|k| !on().any(|d| d.name == *k)))
    }
    /// Those that have stayed away. With Bluetooth off there is no list, and nothing to tell about each.
    fn gone<'a>(&mut self, new: &'a Net) -> Vec<&'a Bluetooth> {
        let Some(known) = &mut self.0 else { return vec![] };
        let gone = new.devices.iter().filter(|d| !d.connected && known.contains_key(&d.name)).collect();
        known.retain(|k, _| new.devices.iter().any(|d| d.connected && d.name == *k));
        gone
    }
    /// Does this output belong to a device that has just been told?
    fn brought(&self, output: &str, now: Instant) -> bool {
        self.0.iter().flatten().any(|(name, came)| output.contains(name.as_str()) && came.is_some_and(|t| now - t < Self::SOUND))
    }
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
/// How long the pill stays for a notification that goes into it.
const SETTLES: Duration = Duration::from_millis(700);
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
        let had = (st.volume_until.is_some(), st.hint.is_some(), st.sinking.is_some());
        let told = st.toasts.len();
        st.sinking = st.sinking.filter(|t| *t > now);
        st.volume_until = st.volume_until.and_then(|t| extended(t, now, held));
        st.hint = st.hint.take().and_then(|h| Some(Hint { until: extended(h.until, now, held)?, ..h }));
        st.keep_toasts(|t| extended(t.until, now, read || replying == Some(t.key)).map(|u| t.until = u).is_some());
        if st.toasts.len() < told {
            st.sinking = Some(now + SETTLES);
        }
        if st.toasts.len() < told || had != (st.volume_until.is_some(), st.hint.is_some(), st.sinking.is_some()) {
            self.dirty |= topic::PILL | topic::NOTES;
        }
        self.shot_expires();
    }
    /// Say it, unless what it leads to is open already.
    pub fn hint(&mut self, shows: impl Into<Shows>, text: &str, more: &str, act: Act) {
        let open = match (&act, self.panel()) {
            (Act::Toggle(What::Quick(_)), Some(What::Quick(_))) => true,
            (Act::Toggle(w), Some(p)) => p == w,
            _ => false,
        };
        if open {
            return;
        }
        crate::uia::announce(self, &format!("{text} {more}"));
        self.st.say(Hint { shows: shows.into(), text: text.into(), more: more.into(), act, until: Instant::now() + self.glance() });
        self.dirty |= topic::PILL;
    }

    /// Called with what is about to replace the state.
    pub fn sound_changes(&mut self, new: &Sound) {
        let to = Act::Toggle(What::Quick(Quick::Sound));
        if let Some(muted) = microphone(&self.st.sound, new) {
            let (glyph, text) = if muted { (g::MIC_OFF, tr("Microphone muted")) } else { (g::MIC, tr("Microphone on")) };
            self.hint(glyph, text, "", to.clone());
        }
        if let Some(d) = output(&self.st.sound, new).filter(|d| !self.told.links.brought(&d.name, Instant::now())) {
            self.hint(g::SPEAKER, &d.name, tr("Output"), to);
        }
    }
    pub fn net_changes(&mut self, new: &Net) {
        let (came, away) = self.told.links.look(new, Instant::now());
        for d in came {
            self.device_hint(d, &d.battery.map_or(tr("Connected").into(), |b| format!("{b}%")));
        }
        if away {
            self.after(Tick::Gone, Links::AWAY.as_millis() as u64);
        } else {
            self.cancel(Tick::Gone);
        }
        for (name, b) in emptied(new, &mut self.told.empty) {
            self.say(tr("Low battery"), &format!("{name}: {b}%"));
        }
        if self.told.online.replace(new.online).is_some_and(|was| was != new.online) {
            let (glyph, text, more) = match new.name.as_str() {
                _ if !new.online => (g::OFFLINE, tr("No internet"), ""),
                "" => (g::GLOBE, tr("Internet is back"), ""),
                name => (if new.wireless { g::WIFI[4] } else { g::ETHERNET }, name, tr("Connected")),
            };
            self.hint(glyph, text, more, Act::Toggle(What::Quick(Quick::Wifi)));
        }
    }
    pub fn devices_gone(&mut self) {
        let net = self.st.net.clone();
        for d in self.told.links.gone(&net) {
            self.device_hint(d, tr("Disconnected"));
        }
    }
    fn device_hint(&mut self, d: &Bluetooth, more: &str) {
        self.hint(bar::device_glyph(d), &d.name, more, Act::Toggle(What::Quick(Quick::Bluetooth)));
    }
    pub fn song_changes(&mut self, new: Option<&Track>) {
        if let Some(t) = new.filter(|_| self.told.songs.begins(new)) {
            self.hint(Shows::Cover, &t.title, &t.artist, Act::Toggle(What::Music));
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
        let now = Instant::now();
        let at = |on| net(&[("H", Kind::Headphones, on, None), ("M", Kind::Mouse, true, None)]);
        let (on, off, none) = (at(true), at(false), net(&[]));
        let mut l = Links::default();
        let look = |l: &mut Links, n: &Net| {
            let (came, away) = l.look(n, now);
            (came.iter().map(|d| d.name.clone()).collect::<String>(), away)
        };
        assert_eq!(look(&mut l, &Net::default()), ("".into(), false), "not looked yet");
        assert_eq!(look(&mut l, &off), ("".into(), false), "the first look");
        assert_eq!(look(&mut l, &on), ("H".into(), false));
        // It drops out while it is being connected, and Bluetooth lists everything anew.
        for n in [&off, &on, &none, &on] {
            assert_eq!(look(&mut l, n).0, "", "told already");
        }
        assert_eq!(look(&mut l, &off), ("".into(), true));
        assert_eq!(l.gone(&off).len(), 1);
        assert_eq!((l.gone(&off).len(), look(&mut l, &off).1), (0, false), "told once");
        assert_eq!(look(&mut l, &on).0, "H");
        assert_eq!((look(&mut l, &none).1, l.gone(&none).len()), (true, 0), "Bluetooth is off");
        assert_eq!(look(&mut l, &on).0, "HM");
    }
    #[test]
    fn an_output_that_a_device_brings_is_not_told_too() {
        let now = Instant::now();
        let mut l = Links::default();
        l.look(&net(&[("Old", Kind::Speaker, true, None)]), now);
        l.look(&net(&[("Old", Kind::Speaker, true, None), ("H", Kind::Headphones, true, None)]), now);
        assert!(l.brought("Headphones (H)", now + Duration::from_secs(5)));
        assert!(!l.brought("Headphones (H)", now + Duration::from_secs(60)), "chosen by the user");
        assert!(!l.brought("Speakers (Old)", now) && !l.brought("Screen", now));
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
