//! What has just changed on this computer, told in the pill for a moment like the volume: no sound, no list, nothing to
//! close. Windows reports all of it, so nothing here asks again and again.
use crate::app::{App, Tick};
use crate::jobs::Msg;
use crate::overlay::{in_the_middle, Slot};
use crate::state::*;
use crate::ui::g;
use crate::views::{bar, home, topic};
use smooth_core::activity::Step;
use smooth_core::arrivals::Arrivals;
use smooth_core::config::Island;
use smooth_core::i18n::tr;
use smooth_platform::apps::App as Installed;
use smooth_platform::audio::{Device, Sound};
use smooth_platform::media::Track;
use smooth_platform::net::{Bluetooth, Net};
use smooth_platform::privacy::InUse;
use smooth_platform::stats::Disk;
use smooth_platform::{drives, util};
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

/// A device that has run low may be told again once it is this full.
const FILLED: u8 = 25;

/// Something the pill shows as long as it lasts.
#[derive(Clone, Debug, PartialEq)]
enum Joined {
    /// A window that says how far it is.
    Window(isize),
    Activity(String),
    Microphone(String),
    Camera(String),
    Timer(u64),
}
impl Joined {
    /// All there is now, but for players: a song is told when it begins (`Songs`), and a video needs no words. Windows and
    /// programs often say something for a blink.
    fn all(st: &State) -> Vec<(Joined, bool)> {
        let windows = st.working().map(|(h, _)| (Joined::Window(h), true));
        let told = st.activities.iter().map(|a| (Joined::Activity(a.id.clone()), false));
        let microphone = st.in_use.microphone.iter().map(|w| (Joined::Microphone(w.clone()), true));
        let camera = st.in_use.camera.iter().map(|w| (Joined::Camera(w.clone()), true));
        let timers = st.timers.iter().map(|t| (Joined::Timer(t.id), false));
        windows.chain(told).chain(microphone).chain(camera).chain(timers).collect()
    }
    /// What the pill says about it, and what a click on that does. `None`: it is gone.
    fn says(&self, st: &State) -> Option<(Shows, String, String, Act)> {
        Some(match self {
            Joined::Window(h) => {
                let w = st.works().into_iter().find(|w| w.window == *h && w.id.is_none())?;
                (Shows::of(&w.app), w.name, w.more, w.act)
            }
            Joined::Activity(id) => {
                let a = st.activities.iter().find(|a| a.id == *id)?;
                (Shows::of(&a.app), a.name.clone(), a.more.clone(), leads(a.window, &a.opens))
            }
            Joined::Microphone(w) => (g::MIC.into(), home::user_name(st, w), tr("Using the microphone").into(), Act::None),
            Joined::Camera(w) => (g::CAMERA.into(), home::user_name(st, w), tr("Using the camera").into(), Act::None),
            Joined::Timer(id) => {
                let t = st.timers.iter().find(|t| t.id == *id)?;
                let (glyph, text) = if t.focus { (g::MOON, tr("Do not disturb")) } else { (g::TIMER, tr("Timer")) };
                (glyph.into(), text.into(), smooth_core::date::exact(t.total), Act::Toggle(What::Widget(Island::Timer)))
            }
        })
    }
}

/// Something is over: what a window was busy with, or the use of the microphone or the camera.
struct Ended {
    was: Joined,
    failed: bool,
    shows: Shows,
    text: String,
    more: String,
    /// Not before that.
    at: Instant,
}
/// What the pill says of something called `name` that has come to this.
pub fn what_became(step: Step, name: &str) -> String {
    let text = match step {
        Step::Asks => tr("{} needs you"),
        Step::Failed => tr("{} has failed"),
        _ => tr("{} is done"),
    };
    text.replace("{}", name)
}

/// What must be known to tell something once and not again.
#[derive(Default)]
pub struct Told {
    empty: HashSet<String>,
    /// `None` until the first look.
    online: Option<bool>,
    caps: bool,
    songs: Songs,
    links: Links,
    /// The device that has just come, and how full Windows believes it is: as full as it was the last time.
    came: Option<(String, Option<u8>)>,
    joined: Arrivals<Joined>,
    /// Those that have joined and wait for the pill.
    next: VecDeque<Joined>,
    ended: VecDeque<Ended>,
    /// The ids and names of all apps there have been. `None` until the first look.
    apps: Option<HashSet<String>>,
    /// The drive that is being let go of.
    ejecting: Option<Disk>,
    /// When the last file was downloaded.
    arrived: Option<Instant>,
}

/// The output in use, if it is another one than before.
fn output<'a>(old: &Sound, new: &'a Sound) -> Option<&'a Device> {
    new.devices.iter().find(|d| d.id == new.device).filter(|_| !old.device.is_empty() && old.device != new.device)
}
/// The app that has just been installed, of all in `new`. `known`: the ids and names of those there have been.
fn installed<'a>(known: &mut Option<HashSet<String>>, new: &'a [Installed]) -> Option<&'a Installed> {
    let first = known.is_none();
    let known = known.get_or_insert_default();
    // An update may give an app another id or another name, but not both.
    let came: Vec<_> = new.iter().filter(|a| !known.contains(&a.id) && !known.contains(&a.name)).collect();
    known.extend(new.iter().flat_map(|a| [a.id.clone(), a.name.clone()]));
    came.into_iter().filter(|_| !first).min_by_key(|a| a.name.chars().count())
}
/// Is another microphone in use than before? With no output known yet this is the first look.
fn input(old: &Sound, new: &Sound) -> bool {
    !old.device.is_empty() && !new.input.is_empty() && !new.input_name.is_empty() && old.input != new.input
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
/// How full a device is that has just come, if that can be told yet.
fn charge(was: Option<u8>, now: Option<u8>, waited: bool) -> Option<u8> {
    now.filter(|_| waited || was != now)
}
/// The devices whose battery has just run low.
fn emptied<'a>(new: &'a Net, told: &mut HashSet<String>) -> Vec<(&'a str, u8)> {
    let mut out = vec![];
    for (d, b) in new.devices.iter().filter(|d| d.connected && !d.charging).filter_map(|d| Some((d, d.battery?))) {
        if b >= FILLED {
            told.remove(&d.name);
        } else if b <= crate::ui::LOW && told.insert(d.name.clone()) {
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

/// How long the pill shows something that needs no answer, whether the bar is there or not.
pub const GLANCE: Duration = Duration::from_secs(2);
/// By then a device has said how full its battery is. Less than `GLANCE`, as it is told where its name is still to be seen.
const CHARGED: Duration = Duration::from_millis(1800);
/// The same for something that is done or needs the user, who may be looking elsewhere.
pub const TOLD: Duration = Duration::from_secs(6);
/// A browser says that it is done with a download, and its folder says so better, with the name of the file. The one waits this
/// long for the other.
const BETTER: Duration = Duration::from_millis(800);
/// A program that lets go of the microphone or the camera often takes it again at once.
const BACK: Duration = Duration::from_millis(1500);
/// How long the pill stays for a notification that goes into it.
const SETTLES: Duration = Duration::from_millis(700);
/// The pill waits for the next one if it follows this soon, and does not let the circles out in between.
const FOLLOWS: Duration = Duration::from_millis(1500);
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
    /// What is said stays under the pointer, and next to an open menu. `note`: notifications, or else the pill.
    fn held(&self, note: bool) -> bool {
        let pointed = match self.hover {
            Some((_, Slot::Note(_), _)) => note,
            Some((_, Slot::Bar(Island::Pill), _)) => !note,
            _ => false,
        };
        // What was dragged out of the pill may come back.
        let out = !note && self.taking.as_ref().is_some_and(|t| t.from == Island::Pill);
        pointed || out || self.shown.menu.is_some() || !self.soft && self.panel().is_some_and(|w| !in_the_middle(w))
    }
    /// The time of something in the pill or of a notification is up.
    pub fn pill_expires(&mut self) {
        let (now, held, read) = (Instant::now(), self.held(false), self.held(true));
        let replying = self.replying.as_ref().map(|r| r.0);
        let st = &mut self.st;
        let had = (st.volume_until.is_some(), st.hint.is_some(), st.alarm.is_some(), st.sinking.is_some());
        let told = st.toasts.len();
        st.sinking = st.sinking.filter(|t| *t > now);
        st.volume_until = st.volume_until.and_then(|t| extended(t, now, held));
        st.hint = st.hint.take().and_then(|h| Some(Hint { until: extended(h.until, now, held)?, ..h }));
        st.alarm = st.alarm.take().filter(|h| h.until > now);
        st.keep_toasts(|t| extended(t.until, now, read || replying == Some(t.key)).map(|u| t.until = u).is_some());
        if st.toasts.len() < told {
            let next = st.told().iter().map(|t| t.until).min().filter(|t| *t < now + FOLLOWS);
            st.sinking = Some(next.unwrap_or(now) + SETTLES);
        }
        if st.toasts.len() < told || had != (st.volume_until.is_some(), st.hint.is_some(), st.alarm.is_some(), st.sinking.is_some()) {
            self.dirty |= topic::PILL | topic::NOTES;
        }
        self.shot_expires();
        // What stays longer is not painted again for that.
        self.pill_due();
    }
    /// Say it, unless what it leads to is open already.
    pub fn hint(&mut self, shows: impl Into<Shows>, text: &str, more: &str, act: Act) {
        self.hint_for(GLANCE, shows, text, more, act);
    }
    pub fn hint_for(&mut self, time: Duration, shows: impl Into<Shows>, text: &str, more: &str, act: Act) {
        let open = match (&act, self.panel()) {
            (Act::Toggle(What::Quick(_)), Some(What::Quick(_))) => true,
            (Act::Toggle(w), Some(p)) => p == w,
            _ => false,
        };
        if open {
            return;
        }
        crate::uia::announce(self, &format!("{text} {more}"));
        self.st.say(Hint { shows: shows.into(), text: text.into(), more: more.into(), act, until: Instant::now() + time });
        self.dirty |= topic::PILL;
    }

    /// Called with what is about to replace the state.
    pub fn sound_changes(&mut self, new: &Sound) {
        let to = Act::Toggle(What::Quick(Quick::Sound));
        if let Some(muted) = microphone(&self.st.sound, new) {
            let (glyph, text) = if muted { (g::MIC_OFF, tr("Microphone muted")) } else { (g::MIC, tr("Microphone on")) };
            self.hint(glyph, text, "", to.clone());
        }
        if input(&self.st.sound, new) && !self.told.links.brought(&new.input_name, Instant::now()) {
            self.hint(g::MIC, &new.input_name, tr("Microphone"), to.clone());
        }
        if let Some(d) = output(&self.st.sound, new).filter(|d| !self.told.links.brought(&d.name, Instant::now())) {
            self.hint(g::SPEAKER, &d.name, tr("Output"), to);
        }
    }
    pub fn net_changes(&mut self, new: &Net) {
        let (came, away) = self.told.links.look(new, Instant::now());
        for d in came {
            self.device_hint(d, tr("Connected"));
            self.told.came = Some((d.name.clone(), d.battery));
            self.after(Tick::Charged, CHARGED.as_millis() as u64);
        }
        self.charge_known(new, false);
        if away {
            self.after(Tick::Gone, Links::AWAY.as_millis() as u64);
        } else {
            self.cancel(Tick::Gone);
        }
        self.low_batteries(new);
        if self.told.online.replace(new.online).is_some_and(|was| was != new.online) {
            let (glyph, text, more) = match new.name.as_str() {
                _ if !new.online => (g::OFFLINE, tr("No internet"), ""),
                "" => (g::GLOBE, tr("Internet is back"), ""),
                name => (if new.wireless { g::WIFI[4] } else { g::ETHERNET }, name, tr("Connected")),
            };
            self.hint(glyph, text, more, Act::Toggle(What::Quick(Quick::Wifi)));
        }
    }
    pub fn low_batteries(&mut self, net: &Net) {
        if self.told.came.is_some() {
            // What is known of that one is from the last time.
            return;
        }
        for (name, b) in emptied(net, &mut self.told.empty) {
            self.say(tr("Low battery"), &format!("{name}: {b}%"));
        }
    }
    /// Say how full the device is that has just come, once that is another number than before, or `waited` for long enough.
    pub fn charge_known(&mut self, net: &Net, waited: bool) {
        let Some((name, was)) = &self.told.came else { return };
        let d = net.devices.iter().find(|d| d.connected && d.name == *name);
        let told = d.and_then(|d| Some((d.clone(), charge(*was, d.battery, waited)?)));
        if !waited && told.is_none() {
            return;
        }
        self.told.came = None;
        self.cancel(Tick::Charged);
        // Something else may have been told since.
        if let Some((d, b)) = told.filter(|t| self.st.hint.as_ref().is_some_and(|h| h.text == t.0.name)) {
            self.device_hint(&d, &format!("{b}%"));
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
    /// Something a window was busy with is over. Called while its state still says what it was.
    pub fn work_ends(&mut self, window: isize, failed: bool) {
        let now = Instant::now();
        let file = !failed && self.told.arrived.is_some_and(|t| now - t < BETTER);
        if let Some(w) = self.st.works().into_iter().find(|w| w.window == window && w.id.is_none()).filter(|_| !file) {
            self.told.ended.push_back(Ended {
                was: Joined::Window(window),
                failed,
                shows: Shows::of(&w.app),
                text: what_became(if failed { Step::Failed } else { Step::Done }, &w.name),
                more: w.more,
                at: now + BETTER,
            });
            self.after(Tick::Joined, BETTER.as_millis() as u64);
        }
    }
    /// Called with who is about to use the microphone and the camera. One that no longer does, and was told, is told again.
    pub fn uses_change(&mut self, new: &InUse) {
        let now = Instant::now();
        let old = &self.st.in_use;
        let microphone = old.microphone.iter().filter(|w| !new.microphone.contains(w)).map(|w| (Joined::Microphone(w.clone()), g::MIC, w, tr("No longer uses the microphone")));
        let camera = old.camera.iter().filter(|w| !new.camera.contains(w)).map(|w| (Joined::Camera(w.clone()), g::CAMERA, w, tr("No longer uses the camera")));
        let gone = microphone.chain(camera).filter(|u| self.told.joined.knows(&u.0));
        let gone: Vec<_> = gone.map(|(was, glyph, w, more)| Ended { was, failed: false, shows: glyph.into(), text: home::user_name(&self.st, w), more: more.into(), at: now + BACK }).collect();
        if !gone.is_empty() {
            self.told.ended.extend(gone);
            self.after(Tick::Joined, BACK.as_millis() as u64);
        }
    }
    /// Do not disturb was turned on or off here, and not by a timer, which says so itself.
    pub fn quiet_hint(&mut self, on: bool) {
        self.hint(if on { g::MOON } else { g::BELL }, tr("Do not disturb"), tr(if on { "On" } else { "Off" }), Act::Toggle(What::Quick(Quick::Main)));
    }
    /// Called with all apps there are. An installer often brings several, and the one with the shortest name is what it is about.
    pub fn apps_change(&mut self, new: &[Installed]) {
        if let Some(a) = installed(&mut self.told.apps, new).cloned() {
            self.hint_for(TOLD, Shows::App(a.id.clone()), &a.name, tr("Installed"), Act::Launch(a.id));
        }
    }
    /// One that was uninstalled is new when it comes back.
    pub fn app_gone(&mut self, id: &str, name: &str) {
        self.told.apps.iter_mut().for_each(|k| k.retain(|x| x != id && x != name));
    }
    /// A browser has finished downloading a file. The newest one counts: it can be opened from the pill, or dragged from there.
    pub fn file_arrived(&mut self, path: String) {
        let Some(name) = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()) else { return };
        self.told.arrived = Some(Instant::now());
        self.told.ended.retain(|e| e.failed || !matches!(e.was, Joined::Window(_)));
        self.hint_for(TOLD, Shows::File(path.clone()), &name, tr("Downloaded"), Act::Url(path));
    }
    /// Tell what has joined the pill or is over, one after the other, and not over something else that is being told.
    pub fn joined(&mut self) {
        let (now, all) = (Instant::now(), Joined::all(&self.st));
        let (came, wait) = self.told.joined.look(&all, now);
        self.told.next.extend(came);
        if let Some(t) = wait {
            self.after(Tick::Joined, t.as_millis() as u64 + 1);
        }
        let told = self.st.hint.as_ref().filter(|h| h.until > now);
        self.told.next.retain(|j| all.iter().any(|a| a.0 == *j));
        // It was only gone for a moment.
        self.told.ended.retain(|e| matches!(e.was, Joined::Window(_)) || !all.iter().any(|a| a.0 == e.was));
        let first = self.told.ended.front().map(|e| e.at);
        let due = match (self.told.next.is_empty(), first) {
            (true, None) => return,
            (true, Some(at)) => at,
            _ => now,
        };
        if let Some(at) = told.map(|h| h.until).max(Some(due)).filter(|at| *at > now) {
            return self.at(Tick::Joined, at);
        }
        if first.is_some_and(|at| at <= now) {
            let Some(e) = self.told.ended.pop_front() else { return };
            let (act, time) = match e.was {
                // That of Explorer is gone by now.
                Joined::Window(h) => (if self.st.wins.iter().any(|w| w.hwnd == h) { Act::Window(h) } else { Act::None }, TOLD),
                _ => (Act::None, GLANCE),
            };
            self.hint_for(time, e.shows, &e.text, &e.more, act);
            return self.after(Tick::Joined, time.as_millis() as u64);
        }
        if let Some((shows, text, more, act)) = self.told.next.pop_front().and_then(|j| j.says(&self.st)) {
            self.hint(shows, &text, &more, act);
        }
        self.after(Tick::Joined, GLANCE.as_millis() as u64);
    }
    /// A drive is there that was not. Its name comes from the drive itself, which may have to spin up first.
    pub fn drive_came(&mut self, letter: char) {
        let post = self.link.post(|(letter, label)| Msg::Drive(letter, label));
        util::thread("drive", move || post((letter, util::volume_label(letter))));
        self.drives_look();
    }
    pub fn drive_named(&mut self, letter: char, label: &str) {
        self.hint(g::USB, &drive_name(letter, label), tr("Connected"), Act::Url(format!("{letter}:\\")));
    }
    /// See which drives there are that can be unplugged, and how full they are.
    pub fn drives_look(&mut self) {
        let post = self.link.post(Msg::Drives);
        util::thread("drives", move || post(drives::list()));
    }
    /// One that has gone without being let go of is told. Those that come have been told already.
    pub fn drives_heard(&mut self, new: Vec<Disk>) {
        let old = std::mem::replace(&mut self.st.drives, new);
        for d in old.iter().filter(|d| !self.st.drives.iter().any(|n| n.letter == d.letter)).cloned().collect::<Vec<_>>() {
            if self.told.ejecting.as_ref().is_none_or(|e| e.letter != d.letter) {
                self.hint(g::USB, &drive_name(d.letter, &d.label), tr("Disconnected"), Act::None);
            }
        }
        if old != self.st.drives {
            self.dirty |= topic::DRIVES;
        }
    }
    pub fn eject(&mut self, letter: char) {
        let Some(d) = self.st.drives.iter().find(|d| d.letter == letter).cloned() else { return };
        self.told.ejecting = Some(d);
        let post = self.link.post(|(letter, yes)| Msg::Ejected(letter, yes));
        util::thread("eject", move || post((letter, drives::eject(letter))));
    }
    pub fn ejected(&mut self, letter: char, yes: bool) {
        let Some(d) = self.told.ejecting.take_if(|d| d.letter == letter) else { return };
        if yes {
            // Windows may take a moment to say that it is gone.
            self.st.drives.retain(|n| n.letter != letter);
            self.dirty |= topic::DRIVES;
        }
        self.hint_for(TOLD, g::USB, &drive_name(letter, &d.label), tr(if yes { "You can unplug it now" } else { "Something still uses it" }), Act::None);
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
        let named = |device: &str, id: &str| Sound { input_name: id.into(), ..on(device, id, false) };
        assert!(input(&named("a", "m"), &named("a", "n")) && input(&named("a", ""), &named("a", "n")));
        assert!(!input(&Sound::default(), &named("a", "n")) && !input(&named("a", "n"), &named("a", "")) && !input(&named("a", "n"), &named("b", "n")));
        assert_eq!(microphone(&on("a", "m", true), &on("a", "m", false)), Some(false));
        assert_eq!(microphone(&on("a", "m", false), &on("a", "n", true)), None, "another microphone");
    }
    #[test]
    fn only_a_new_app_was_installed() {
        let app = |id: &str, name: &str| Installed { id: id.into(), name: name.into(), ..Default::default() };
        let mut known = None;
        let mut look = |v: &[Installed]| installed(&mut known, v).map(|a| a.name.clone());
        let old = app("a-1", "Paint");
        assert_eq!(look(std::slice::from_ref(&old)), None, "the first look");
        assert_eq!(look(&[old.clone(), app("b", "Editor Help"), app("c", "Editor")]).as_deref(), Some("Editor"));
        assert_eq!(look(&[app("a-2", "Paint"), app("c", "Editor 2")]), None, "updates");
        assert_eq!(look(&[old, app("b", "Editor Help")]), None, "back after a moment");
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
    fn the_battery_of_last_time_is_not_told_at_once() {
        assert_eq!(charge(Some(30), Some(30), false), None);
        assert_eq!(charge(Some(30), Some(55), false), Some(55));
        assert_eq!(charge(Some(30), Some(30), true), Some(30));
        assert_eq!((charge(None, Some(55), false), charge(None, None, true)), (Some(55), None));
        assert!(CHARGED < GLANCE);
    }
    #[test]
    fn a_low_battery_is_told_once_until_it_is_charged() {
        let mut told = HashSet::new();
        let mut at = |b| emptied(&net(&[("H", Kind::Headphones, true, Some(b))]), &mut told).len();
        assert_eq!([at(40), at(15), at(14), at(16), at(15), at(90), at(10)], [0, 1, 0, 0, 0, 0, 1]);
        let mut plugged = net(&[("P", Kind::Phone, true, Some(5))]);
        plugged.devices[0].charging = true;
        assert!(emptied(&plugged, &mut HashSet::new()).is_empty());
    }
    #[test]
    fn what_joins_the_pill_says_what_it_is() {
        let mut st = State::new(Default::default(), util::SystemLook::default());
        assert!(Joined::all(&st).is_empty());
        st.in_use.microphone = vec![r"C:\Chat\Chat.exe".into()];
        st.timers.push(Timer { id: 1, total: 600, ends: Instant::now(), paused: None, focus: false });
        (st.progress, st.owner) = ([(7, smooth_core::tasks::Progress::Going(0.2))].into(), [(7, "Files".to_string())].into());
        let news =
            smooth_core::activity::News { id: "Steam".into(), name: "Steam".into(), more: "Game".into(), step: smooth_core::activity::Step::Going(0.1), by: 0, tied: true, opens: "steam:".into() };
        smooth_core::activity::hear(&mut st.activities, &news, 0);
        let says: Vec<_> = Joined::all(&st).iter().map(|j| j.0.says(&st).unwrap()).collect();
        let words: Vec<_> = says.iter().map(|s| (s.1.as_str(), s.2.as_str())).collect();
        assert_eq!(words, [("Files", ""), ("Steam", "Game"), ("Chat", "Using the microphone"), ("Timer", &smooth_core::date::exact(600))]);
        assert!(matches!((&says[0].3, &says[1].3), (Act::Window(7), Act::Url(u)) if u == "steam:"));
        assert!(Joined::Timer(2).says(&st).is_none());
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
