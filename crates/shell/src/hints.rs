//! What has just changed on this computer, told in the pill for a moment like the volume: no sound, no list, nothing to
//! close. Windows reports all of it, so nothing here asks again and again.
use crate::app::{App, Tick};
use crate::state::*;
use crate::ui::g;
use crate::views::{bar, topic};
use smooth_core::i18n::tr;
use smooth_platform::audio::{Device, Sound};
use smooth_platform::media::Track;
use smooth_platform::net::{Bluetooth, Kind, Net};
use smooth_platform::util;
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// How long one stays.
const STAY: Duration = Duration::from_millis(2500);
/// A device that is this empty is worth a notification, one that is this full may be told again.
const EMPTY: u8 = 15;
const FILLED: u8 = 25;

/// What must be known to tell something once and not again.
#[derive(Default)]
pub struct Told {
    /// Mice and keyboards that have been in use. They fall asleep and come back all day long.
    awake: HashSet<String>,
    empty: HashSet<String>,
    offline: bool,
    caps: bool,
}

/// The output in use, if it is another one than before.
fn output<'a>(old: &Sound, new: &'a Sound) -> Option<&'a Device> {
    new.devices.iter().find(|d| d.id == new.device).filter(|_| !old.device.is_empty() && old.device != new.device)
}
/// Whether the microphone is muted now, if that has changed.
fn microphone(old: &Sound, new: &Sound) -> Option<bool> {
    (!new.input.is_empty() && old.input == new.input && old.input_muted != new.input_muted).then_some(new.input_muted)
}
/// The devices that came or went. One that was not in the list before may have been there all along.
fn devices<'a>(old: &Net, new: &'a Net, awake: &mut HashSet<String>) -> Vec<&'a Bluetooth> {
    let sleeps = |d: &Bluetooth| matches!(d.kind, Kind::Mouse | Kind::Keyboard);
    let changed = |d: &Bluetooth| old.devices.iter().any(|o| o.id == d.id && o.name == d.name && o.connected != d.connected);
    let out = new.devices.iter().filter(|d| changed(d) && (!sleeps(d) || d.connected && !awake.contains(&d.name))).collect();
    awake.extend(new.devices.iter().filter(|d| d.connected && sleeps(d)).map(|d| d.name.clone()));
    out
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
/// The next song of the same player. Going from one player to another is no news.
fn song<'a>(old: Option<&Track>, new: Option<&'a Track>) -> Option<&'a Track> {
    new.filter(|n| n.playing && !n.title.is_empty() && old.is_some_and(|o| o.app == n.app && o.title != n.title))
}

impl App {
    /// Say it, unless what it leads to is open already.
    fn hint(&mut self, glyph: char, text: &str, more: &str, act: Act) {
        let open = match (&act, self.panel()) {
            (Act::Toggle(What::Quick(_)), Some(What::Quick(_))) => true,
            (Act::Toggle(w), Some(p)) => p == w,
            _ => false,
        };
        if open || self.game {
            return;
        }
        crate::uia::announce(self, &format!("{text} {more}"));
        self.st.hint = Some(Hint { glyph, text: text.into(), more: more.into(), act, until: Instant::now() + STAY });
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
        for d in devices(&self.st.net, new, &mut self.told.awake) {
            let more = match d.battery {
                Some(b) if d.connected => format!("{b}%"),
                _ => tr(if d.connected { "Connected" } else { "Disconnected" }).into(),
            };
            self.hint(bar::device_glyph(d), &d.name, &more, Act::Toggle(What::Quick(Quick::Bluetooth)));
        }
        for (name, b) in emptied(new, &mut self.told.empty) {
            self.say(tr("Low battery"), &format!("{name}: {b}%"));
        }
        if new.online {
            self.cancel(Tick::Offline);
            if std::mem::take(&mut self.told.offline) {
                self.hint(g::GLOBE, tr("Internet is back"), "", Act::Toggle(What::Quick(Quick::Wifi)));
            }
        } else if self.st.net.online {
            // Often it is back before anybody has noticed, for example between two networks.
            self.after(Tick::Offline, 4000);
        }
    }
    pub fn still_offline(&mut self) {
        if !self.st.net.online {
            self.told.offline = true;
            self.hint(g::OFFLINE, tr("No internet"), "", Act::Toggle(What::Quick(Quick::Wifi)));
        }
    }
    pub fn song_changes(&mut self, new: Option<&Track>) {
        if let Some(t) = song(self.st.track.as_ref(), new) {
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
    fn net(list: &[(&str, Kind, bool, Option<u8>)]) -> Net {
        let devices = list.iter().map(|d| Bluetooth { name: d.0.into(), kind: d.1, connected: d.2, battery: d.3, ..Default::default() }).collect();
        Net { devices, ..Default::default() }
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
    fn what_falls_asleep_is_told_once() {
        let mut awake = HashSet::new();
        let mut step = |old: &Net, new: &Net| devices(old, new, &mut awake).len();
        let (on, off) = (net(&[("H", Kind::Headphones, true, None), ("M", Kind::Mouse, true, None)]), net(&[("H", Kind::Headphones, false, None), ("M", Kind::Mouse, false, None)]));
        assert_eq!(step(&net(&[]), &off), 0, "the first look");
        assert_eq!([step(&off, &on), step(&on, &off), step(&off, &on)], [2, 1, 1]);
    }
    #[test]
    fn a_low_battery_is_told_once_until_it_is_charged() {
        let mut told = HashSet::new();
        let mut at = |b| emptied(&net(&[("H", Kind::Headphones, true, Some(b))]), &mut told).len();
        assert_eq!([at(40), at(15), at(14), at(16), at(15), at(90), at(10)], [0, 1, 0, 0, 0, 0, 1]);
    }
    #[test]
    fn another_player_is_not_the_next_song() {
        let t = |app: &str, title: &str, playing| Track {
            app: app.into(),
            title: title.into(),
            artist: String::new(),
            cover: None,
            playing,
            position: 0.0,
            duration: 0.0,
            at: Instant::now(),
            can_seek: false,
        };
        let new = |a: &Track, b: &Track| song(Some(a), Some(b)).is_some();
        assert!(new(&t("x", "1", true), &t("x", "2", true)));
        assert!(!new(&t("x", "1", true), &t("x", "1", true)) && !new(&t("x", "1", true), &t("y", "2", true)) && !new(&t("x", "1", true), &t("x", "2", false)));
        assert!(song(None, Some(&t("x", "1", true))).is_none());
    }
}
