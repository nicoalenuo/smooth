//! The program: one thread that waits, hears what happened, changes the state and repaints
//! what the change touched. Between events it sleeps.
mod activities;
pub mod acts;
mod feeds;
mod network;
mod notices;
mod programs;
mod sounds;
mod timers;
mod trays;

use crate::icons::FACE;
use crate::jobs::{self, Link, Loader, Msg};
use crate::overlay::{in_the_middle, Overlay, Panel, Scene, Shown, Side, Slot};
use crate::state::*;
use crate::surface::{Place, Poke, LEAP, STEP};
use crate::views::topic;
use crate::win::{self, Call, Ev};
use acts::At;
use smooth_compose::{Bitmap, Gfx};
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Config, Edge, Glass, Hide, Island, Lang, MotionSpeed, Seat, Theme};
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::store;
use smooth_core::tasks::Progress;
use smooth_core::tray_menu::{self, Foreground, MenuFocus};
use smooth_core::usage::{self, Turn};
use smooth_core::{rect, Rect};
use smooth_motion::{Motion, Speed};
use smooth_platform as os;
use smooth_platform::{audio, band, keys, media, net, notify, phone, power, taskbar, tray, util, wins};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Things that happen at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    Minute,
    Second,
    Stats,
    /// Something the pill shows has run out.
    Pill,
    /// A list moves on under the pointer.
    Scroll,
    Windows,
    /// Is anything covering a screen?
    Look,
    /// Another window has come to the front.
    Raise,
    Cover,
    Tip,
    /// Are those still there who have told of something?
    Activities,
    /// A device has stayed away.
    Gone,
    /// The device that has just come has had time to say how full its battery is.
    Charged,
    /// Something has joined the pill, and is told now.
    Joined,
    /// The pointer left a preview.
    Unhover,
    /// Nothing has come of what was started.
    Passing,
    /// A tile is being dragged, and its list scrolls or has just changed.
    Drag,
    /// The picture of a screenshot reaches the pill.
    Land,
    /// What is being dragged hangs straight again.
    Level,
    Reveal,
    /// What is dragged from another program has rested on an app.
    Spring,
    /// Is something still being dragged somewhere?
    Carried,
    /// It has left the bar and did not come back at once, or has been in the stash for a moment.
    Astray,
    Dropped,
    /// Is the window on the pointer still wanted there?
    Haul,
    /// Icons of what is being started hop again.
    Hop,
    /// Windows that were minimised reach their icons.
    Arrive,
    /// They have been there for a moment.
    Landed,
    /// Nothing has been playing for a moment.
    Silent,
    Apps,
    Files,
    Towns,
    Rescan,
    Weather,
    Limits,
    Save,
    Restyle,
    Display,
    Trim,
    /// The second click of a double click on a tray icon did not come.
    TrayClick,
    /// Give a tray app time to take focus or finish exiting.
    TrayMenu,
    /// Is the menu of a tray icon still there?
    Kept,
}

struct TrayMenu {
    window: isize,
    pid: u32,
    input: isize,
    focus: MenuFocus,
}

/// How long a place counts as part of the bar after what was there has closed or got smaller under the pointer.
const LINGERS: Duration = Duration::from_millis(2500);
/// After this many failures the taskbar comes back while we keep trying.
const GIVE_BACK: u32 = 3;

/// How many pictures are kept. With more than that, it starts over.
const MOST_ICONS: usize = 500;

/// What must be written to disk.
#[derive(Default)]
pub struct Unsaved {
    pub config: bool,
    pub stash: bool,
}

/// Something is being started. Until its window comes, the keyboard stays where it was, and that may be
/// with us. Windows lets the new window have it only sometimes: not after the next key, and that is
/// already the release of Enter; and not if a program hands the work to a copy that is running, as browsers do.
struct Passing {
    /// Who had the keyboard at the start, and who gets it back if nothing comes.
    holder: isize,
    before: isize,
    /// The windows that were open then.
    known: Vec<isize>,
}

pub struct Services {
    pub audio: Sender<audio::Cmd>,
    pub media: Sender<media::Cmd>,
    pub net: Sender<net::Cmd>,
    pub notes: Sender<notify::Cmd>,
    pub phone: Sender<phone::Cmd>,
    pub light: Sender<power::Cmd>,
    pub stats: Sender<Option<bool>>,
    pub shots: Sender<()>,
    pub loader: Loader,
}

pub struct App {
    pub gfx: Rc<Gfx>,
    pub st: State,
    pub motion: Motion,
    pub link: Link,
    rx: Receiver<Msg>,
    host: isize,
    pub to: Services,
    pub screens: Vec<Overlay>,
    pub shown: Shown,
    pub dirty: u32,
    timers: Vec<(Tick, Instant)>,
    pub unsaved: Unsaved,
    lister: wins::Lister,
    walls: HashMap<isize, Rc<Bitmap>>,
    /// How full each limit was at the last look: account, limit, length.
    used_up: HashMap<(String, String, i64), f32>,
    // The pointer and the keyboard.
    pub hover: Option<(isize, Slot, Option<Place>)>,
    /// What an open menu belongs to.
    pub kept: Option<crate::input::Kept>,
    /// Where it is, on which input window.
    pub pointer: Option<(isize, f32, f32)>,
    /// Where the last event had it, on the desktop.
    pub last: (i32, i32),
    /// Parts of a wheel step not used yet.
    pub turned: i32,
    pub grab: crate::input::Grab,
    pub focus_tray: bool,
    /// The last key has pressed what has the focus, so the letter it makes is not for a field.
    pub key_used: bool,
    pub focus: Option<(isize, Slot, Place)>,
    /// What the place with the focus is called.
    pub focus_name: String,
    /// The panel was opened by pointing, so it leaves with the pointer and never takes the keyboard.
    pub soft: bool,
    /// Which of the parts of a button the pointer is on.
    pub part: Option<usize>,
    /// The surface whose scroll bar the pointer is on, and in which window.
    pub rail: Option<(isize, Slot)>,
    /// Whose keyboard it was before a panel took it.
    pub before: isize,
    /// The notification that is being answered, and its key.
    pub replying: Option<(u32, notify::Note)>,
    active: bool,
    tray_menu: Option<TrayMenu>,
    /// When a tray icon was last clicked, and whose it is.
    pub tray_used: Option<(Instant, u32)>,
    passing: Option<Passing>,
    // The world outside.
    /// Screens covered by something that is full screen, and those where a window reaches the bar.
    pub covered: Vec<isize>,
    reached: Vec<isize>,
    /// The screen where the pointer called the bar back.
    pub revealed: Option<isize>,
    /// Where the pointer was last at something of the bar: the screen, what there was of it, and when.
    stood: Option<(isize, Vec<Rect>, Instant)>,

    /// What Claude Code said last about its limits.
    claude: Option<usage::Plan>,
    /// Someone is dragging a window of another program.
    pub held: bool,
    /// It was let go of at the edge, so the pointer is there for that and not to call the bar. Until it has been elsewhere.
    pub dropped: bool,
    /// The app or window that something is being dragged over.
    pub spring: Option<crate::input::Over>,
    /// A timer keeps things quiet, and whether it was the one that turned do not disturb on.
    hush: Option<bool>,
    /// The alarm can be heard.
    rings: bool,
    visible: bool,
    /// The player whose sound moves the bars.
    listening: Option<String>,
    /// The last notification shown, and when.
    said: (String, Instant),
    /// What the pill has said about the computer; see `hints`.
    pub told: crate::hints::Told,
    /// How many times in a row the screens could not be set up.
    failed: u32,
    pub tray_click: Option<(usize, Instant)>,
    /// Apps being started, how many windows each had before, and how many hops are left.
    starting: Vec<(String, usize, u32)>,
    /// Apps with a window on its way to their icon.
    arriving: Vec<String>,
    /// The screen of those, whose apps are to be seen for that.
    landing: Option<isize>,
    // What waits in the pill; see `clips`.
    pub flight: Option<crate::clips::Flight>,
    pub shots: smooth_core::stash::ShotOffers,
    /// The last version of a screenshot that is being drawn on.
    pub sketch: Option<u64>,
    /// What is being dragged into another program.
    pub taking: Option<crate::clips::Taking>,
    /// When the batteries of the devices were last read.
    batteries_at: Option<Instant>,
    /// Was anything on show at the last look?
    saw: bool,
    /// What waits until somebody looks: reading the list of windows, and asking for the weather.
    list_due: bool,
    weather_due: bool,
    apps_at: Option<Instant>,
    /// How long to wait before each further look at them, the next one last.
    apps_again: Vec<u64>,
    /// The pins the order of the apps was made for.
    pins_were: Vec<String>,
    quit: bool,
}

pub fn file(name: &str) -> PathBuf {
    util::data_dir().join(name)
}

impl App {
    pub fn new() -> Result<App> {
        let _ = std::fs::create_dir_all(util::data_dir());
        let cfg = Config::load(&file("config.toml"));
        let look = util::system_look();
        win::register()?;
        let host = win::host()?;
        let (link, rx) = Link::new(host);
        let gfx = Gfx::new()?;
        gfx.shared.set_family(&cfg.look.font);
        let mut st = State::new(cfg, look);
        st.user = util::user_name();
        st.stash = store::load(&file("stash.json"));
        st.battery = power::battery();
        st.claude_ready = crate::install::claude_ready();
        st.autostart = crate::install::autostart();
        let to = Services {
            audio: audio::start(link.post(Msg::Sound), link.post(Msg::AppVolume)),
            media: media::start(link.post(Msg::Track), link.post(Msg::Players)),
            net: net::start(link.post(Msg::Net)),
            notes: notify::start(link.post(Msg::Notes)),
            phone: phone::start(link.post(Msg::Phone)),
            light: power::brightness(link.post(Msg::Screens)),
            stats: jobs::stats(&link),
            shots: jobs::shots(&link),
            loader: Loader::new(&link),
        };
        let mut a = App {
            gfx,
            st,
            motion: Motion::default(),
            link,
            rx,
            host,
            to,
            screens: vec![],
            shown: Shown::default(),
            dirty: topic::ALL,
            timers: vec![],
            unsaved: Unsaved::default(),
            lister: wins::Lister::default(),
            walls: HashMap::new(),
            used_up: HashMap::new(),
            hover: None,
            kept: None,
            pointer: None,
            last: (0, 0),
            turned: 0,
            grab: crate::input::Grab::None,
            focus_tray: false,
            key_used: false,
            focus: None,
            focus_name: String::new(),
            soft: false,
            part: None,
            rail: None,
            before: 0,
            replying: None,
            passing: None,
            active: false,
            tray_menu: None,
            tray_used: None,
            covered: vec![],
            reached: vec![],
            revealed: None,
            stood: None,
            claude: None,
            held: false,
            dropped: false,
            spring: None,
            hush: None,
            rings: false,
            visible: true,
            listening: None,
            said: (String::new(), Instant::now()),
            told: Default::default(),
            failed: 0,
            tray_click: None,
            starting: vec![],
            arriving: vec![],
            landing: None,
            flight: None,
            shots: Default::default(),
            sketch: None,
            taking: None,
            batteries_at: None,
            saw: false,
            list_due: false,
            weather_due: false,
            apps_at: None,
            apps_again: vec![],
            pins_were: vec![],
            quit: false,
        };
        a.caps_now();
        a.look();
        a.windows();
        a.build()?;
        a.take_over();
        // Everything else arrives while the bar is already there.
        wins::watch(a.link.post(Msg::Windows));
        os::privacy::watch(a.link.post(Msg::InUse));
        os::quiet::watch(a.link.post(Msg::Quiet));
        os::downloads::watch(a.link.post(Msg::Activity));
        os::downloads::files(a.link.post(Msg::Arrived));
        os::apps::watch(a.link.post(|()| Msg::AppsChanged));
        if a.st.cfg.alerts.phone {
            let _ = a.to.phone.send(phone::Cmd::On(true));
        }
        a.refresh_apps();
        a.drives_look();
        a.wallpaper();
        a.power();
        // The search can set the brightness once it is known which screens let it.
        let _ = a.to.light.send(power::Cmd::Refresh);
        let now = Instant::now();
        for t in [Tick::Minute, Tick::Weather, Tick::Limits, Tick::Look] {
            a.at(t, now);
        }
        crate::install::refresh();
        if !a.st.cfg.general.welcomed {
            a.open(What::Welcome(0), None, None);
        }
        Ok(a)
    }

    // Time.

    /// Do this at `when`; an earlier appointment is kept.
    pub fn at(&mut self, t: Tick, when: Instant) {
        match self.timers.iter_mut().find(|x| x.0 == t) {
            Some(x) => x.1 = x.1.min(when),
            None => self.timers.push((t, when)),
        }
    }
    pub fn after(&mut self, t: Tick, ms: u64) {
        self.at(t, Instant::now() + Duration::from_millis(ms));
    }
    /// Do this `ms` from now, however often it was asked for before.
    pub fn later(&mut self, t: Tick, ms: u64) {
        self.cancel(t);
        self.after(t, ms);
    }
    pub fn cancel(&mut self, t: Tick) {
        self.timers.retain(|x| x.0 != t);
    }
    pub fn waiting(&self, t: Tick) -> bool {
        self.timers.iter().any(|x| x.0 == t)
    }

    pub fn main_loop(&mut self) {
        while !self.quit {
            let next = self.settle();
            // The compositor sends what was changed from inside `GetMessageW`. Waiting in any
            // other way, however similar, leaves its changes lying around until something else happens.
            unsafe {
                let mut m = MSG::default();
                let due = next.is_some_and(|t| t <= Instant::now());
                if !due {
                    let ms = next.map_or(60_000, |t| t.saturating_duration_since(Instant::now()).as_millis().min(60_000) as u32 + 1);
                    SetTimer(Some(util::hwnd(self.host)), 1, ms, None);
                    if !GetMessageW(&mut m, None, 0, 0).as_bool() {
                        self.quit = true;
                    }
                    // Without this the key that wakes us up types nothing.
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_QUIT {
                        self.quit = true;
                    }
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            while let Some(e) = win::next() {
                self.event(e);
            }
            self.link.awake();
            while let Ok(m) = self.rx.try_recv() {
                self.message(m);
            }
            let now = Instant::now();
            let due: Vec<Tick> = self.timers.iter().filter(|t| t.1 <= now).map(|t| t.0).collect();
            for t in due {
                self.cancel(t);
                self.tick(t);
            }
        }
        self.leave();
    }

    /// Repaint what changed and find out when something happens next.
    fn settle(&mut self) -> Option<Instant> {
        self.hush();
        self.ring();
        self.check_reply();
        // Shown twice they would be a nuisance. Those we cannot read Windows has to show, and over something full screen it decides.
        os::banner::hide(self.st.cfg.alerts.in_pill && !self.st.notes_denied && !self.full());
        let now = Instant::now();
        if self.screens.iter().any(|s| s.behind.is_some_and(|t| now >= t)) {
            self.dirty |= topic::CLOCK;
        }
        if self.dirty & (topic::APPS | topic::PRIVACY | topic::TIMER | topic::MEDIA) != 0 {
            self.joined();
        }
        if self.dirty != 0 {
            self.aside();
            self.make_up();
            let dirty = std::mem::take(&mut self.dirty);
            self.refresh(dirty);
            if self.renew_tip() {
                self.refresh(0);
            }
        }
        let now = Instant::now();
        let mut next = None::<Instant>;
        for s in &mut self.screens {
            if let Some(t) = s.tick(now) {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        }
        self.timers.iter().map(|t| t.1).chain(next).min()
    }

    /// Do what was left for later while nobody could see it.
    fn make_up(&mut self) {
        let seen = self.seen();
        let new = seen && !std::mem::replace(&mut self.saw, seen);
        if !seen {
            return;
        }
        if self.list_due {
            self.windows();
        }
        if std::mem::take(&mut self.weather_due) {
            self.later(Tick::Weather, 0);
        }
        if new && !self.st.timers.is_empty() {
            self.dirty |= topic::TIMER;
        }
    }

    fn refresh(&mut self, dirty: u32) {
        let mut failed = false;
        self.st.forget_front();
        for s in &mut self.screens {
            failed |= s.refresh(&self.st, self.motion, &self.shown, dirty).is_err();
        }
        // The graphics device can be taken away at any time: a driver update, a crash, sleep.
        if failed && self.gfx.recover() {
            self.restyle();
            for s in &mut self.screens {
                let _ = s.refresh(&self.st, self.motion, &self.shown, topic::ALL);
            }
        }
        // Something else may have come under the pointer.
        if self.screens.iter().any(|s| s.flows()) {
            self.after(Tick::Scroll, 25);
        }
        let wanted: Vec<String> = self.st.wanted.borrow_mut().drain().collect();
        self.take_off();
        if !wanted.is_empty() {
            self.thin_out();
        }
        for k in wanted {
            // Remember that it is on its way, or it would be asked for with every repaint.
            if self.st.icons.borrow_mut().insert(k.clone(), None).is_none() {
                self.load_icon(k);
            }
        }
        self.check_focus();
        self.demand();
        // The bar on their own screen comes last, and that is the one that counts.
        let mut homes: Vec<_> = self.screens.iter().flat_map(|s| s.homes(&self.st)).collect();
        homes.sort_by_key(|h| h.0);
        win::homes(homes.into_iter().map(|h| (h.1, h.2)).collect());
        crate::uia::publish(self);
    }

    fn load_icon(&self, key: String) {
        let window = self.st.tasks.iter().find(|t| t.id == key).and_then(|t| t.windows.first().copied());
        self.to.loader.load(key, window);
    }
    /// Have the icons of all apps before anybody scrolls through them. That is 16 KB each, and half a second for all.
    fn load_ahead(&self) {
        if self.st.cfg.search.all_apps {
            let icons = self.st.icons.borrow();
            self.st.apps.iter().take(MOST_ICONS / 2).filter(|a| !icons.contains_key(&a.id)).for_each(|a| self.load_icon(a.id.clone()));
        }
    }

    /// Start and stop whatever costs something, depending on what is on show.
    fn demand(&mut self) {
        let bar = self.visible && self.screens.iter().any(|s| s.side == Side::Here);
        let widget = match self.shown.panel.as_ref().map(|p| &p.what) {
            Some(What::Widget(i)) => Some(*i),
            _ => None,
        };
        let measured = |i: &Island| matches!(i, Island::System | Island::Network);
        let stats = widget.is_some_and(|i| measured(&i)) || bar && self.st.cfg.bar.order.iter().any(measured);
        if stats && !self.waiting(Tick::Stats) {
            // Real numbers as soon as possible: the processor's load needs two looks.
            self.after(
                Tick::Stats,
                if self.st.cpu.len() < 2 {
                    250
                } else if widget.is_some() {
                    1000
                } else {
                    2000
                },
            );
        } else if !stats {
            self.cancel(Tick::Stats);
        }
        let seen = self.seen();
        tray::watch(seen);
        if seen {
            self.after(Tick::Look, 2000);
        }
        if self.seen() && !self.waiting(Tick::Minute) {
            self.after(Tick::Minute, 0);
        }
        // Windows does not say when a battery changes. This comes by every minute at the least.
        let batteries = bar && self.st.cfg.bar.order.contains(&Island::Batteries);
        if batteries && self.batteries_at.is_none_or(|t| t.elapsed().as_secs() >= 55) {
            self.batteries_at = Some(Instant::now());
            let _ = self.to.net.send(net::Cmd::Devices);
        }
        // The second hand: a running timer, or a song that is being looked at.
        let next = |left: Duration| {
            // Unseen, only its end matters.
            let ms = if seen { left.subsec_millis() as u64 } else { left.as_millis() as u64 } + 2;
            if seen && ms > 990 || left.is_zero() {
                1
            } else {
                ms
            }
        };
        if let Some(ms) = self.st.timers.iter().filter(|t| t.paused.is_none()).map(|t| next(t.left())).min() {
            self.after(Tick::Second, ms);
        } else if self.panel() == Some(&What::Music) && self.st.players.iter().any(|p| p.playing) {
            self.after(Tick::Second, 1000);
        }
        self.pill_due();
        let playing = self.st.track.as_ref().is_some_and(|t| t.playing);
        let dance = self.visible && playing && !self.motion.reduced && self.screens.iter().any(|s| s.has_wave());
        let player = self.st.track.as_ref().filter(|_| dance).map(|t| t.app.clone());
        if player != self.listening {
            self.listening.clone_from(&player);
            if let Some(app) = player {
                audio::listen(app, self.link.post(Msg::Levels));
            } else {
                audio::stop_listening();
                self.st.levels = [0.0; audio::BANDS];
                for s in &self.screens {
                    s.levels(&self.st.levels, Duration::from_millis(250));
                }
            }
        }
    }

    /// Look again when what the pill shows runs out.
    pub fn pill_due(&mut self) {
        let ends = [
            self.st.volume_until,
            self.st.hint.as_ref().map(|h| h.until),
            self.st.alarm.as_ref().map(|h| h.until),
            self.st.told().iter().map(|t| t.until).min(),
            self.st.sinking,
            self.st.shot.map(|s| s.until),
        ];
        if let Some(t) = ends.into_iter().flatten().min() {
            self.cancel(Tick::Pill);
            self.at(Tick::Pill, t);
        }
    }

    fn tick(&mut self, t: Tick) {
        let seen = self.seen();
        match t {
            Tick::Minute => {
                if self.seen() {
                    self.clock();
                }
            }
            Tick::Second => {
                self.timers_done();
                self.dirty |= topic::TIMER | if self.panel() == Some(&What::Music) { topic::MEDIA } else { 0 };
            }
            Tick::Stats => {
                let top = match self.shown.panel.as_ref().map(|p| &p.what) {
                    Some(What::Widget(Island::System)) => Some(self.st.top_memory),
                    _ => None,
                };
                let _ = self.to.stats.send(top);
            }
            Tick::Pill => self.pill_expires(),
            Tick::Scroll => self.scrolled(),
            Tick::Drag => self.drag_tile(),
            Tick::Land => self.land(),
            Tick::Level => self.level(),
            Tick::Windows => {
                self.windows();
                self.look_around();
            }
            Tick::Passing => {
                if let Some(p) = self.passing.take() {
                    let ours = self.screens.iter().any(|s| s.input == p.holder);
                    if ours && wins::foreground() == p.holder && self.shown.panel.is_none() && wins::exists(p.before) {
                        wins::activate(p.before);
                    }
                }
            }
            Tick::Haul => self.haul(),
            Tick::Look => {
                self.look_around();
                // What brings the bar back is reported. A program may do things its own way, so do not rely on that alone.
                if self.seen() {
                    self.after(Tick::Look, 2000);
                } else if !self.covered.is_empty() {
                    self.after(Tick::Look, 10_000);
                }
            }
            Tick::Raise => self.raise(),
            Tick::Cover => taskbar::cover_again(),
            Tick::Activities => self.activities_look(),
            Tick::Joined => self.joined(),
            Tick::Gone => self.devices_gone(),
            Tick::Charged => {
                let net = self.st.net.clone();
                self.charge_known(&net, true);
                self.low_batteries(&net);
            }
            Tick::Tip => self.show_tip(),
            Tick::Unhover => {
                if self.soft && self.kept.is_none() {
                    self.close(false);
                }
            }
            Tick::Dropped => self.still_at_edge(),
            Tick::Kept => self.tray_menu_stays(),
            // The pointer may be here before the news that the window was let go of. If that never comes, never mind.
            Tick::Reveal if std::mem::take(&mut self.held) => self.after(Tick::Reveal, 300),
            Tick::Reveal => {
                self.reveal(|a, s| a.at_edge(s));
            }
            Tick::Hop => self.hop(),
            Tick::Arrive => {
                for id in std::mem::take(&mut self.arriving) {
                    self.poke(&id, Poke::Dip);
                }
            }
            Tick::Landed => {
                // The apps do not leave from under the pointer.
                if matches!(self.hover, Some((_, Slot::Bar(Island::Apps), _))) {
                    self.after(Tick::Landed, 400);
                } else {
                    self.landing = None;
                    self.aside();
                }
            }
            Tick::Silent => self.track_now(None),
            Tick::Spring => self.sprung(),
            Tick::Astray => self.astray(),
            Tick::Carried => self.carried(wins::dragging()),
            Tick::Apps => {
                self.apps_at = None;
                self.refresh_apps();
                if let Some(ms) = self.apps_again.pop() {
                    self.after(Tick::Apps, ms);
                }
            }
            Tick::Files => {
                let q = self.st.draft(Field::Search).trim().to_string();
                if self.st.cfg.search.files && q.chars().count() >= 2 {
                    jobs::files(&self.link, q);
                }
            }
            Tick::Towns => {
                let q = self.st.draft(Field::Town).trim().to_string();
                if q.chars().count() >= 2 {
                    jobs::towns(&self.link, &q);
                }
            }
            Tick::Rescan => {
                if matches!(self.panel(), Some(What::Quick(Quick::Wifi | Quick::Bluetooth))) {
                    let _ = self.to.net.send(net::Cmd::Scan);
                    self.after(Tick::Rescan, 10_000);
                }
            }
            Tick::Weather => {
                if let Some(t) = self.st.cfg.weather.town.as_ref().filter(|_| seen) {
                    jobs::weather(&self.link, t);
                    self.after(Tick::Weather, 30 * 60_000);
                }
                self.weather_due = !seen;
            }
            Tick::Limits => jobs::limits(&self.link, &self.st.cfg.ai, self.claude.clone()),
            Tick::Save => self.save(),
            Tick::Restyle => self.restyle(),
            Tick::Display => self.rebuild(),
            Tick::Trim => {
                if self.shown.panel.is_none() {
                    self.thin_out();
                    // Previews of files are made again when somebody looks.
                    self.st.icons.borrow_mut().retain(|k, _| !k.starts_with("preview:"));
                    self.gfx.trim();
                    util::give_back();
                }
            }
            Tick::TrayClick => {
                self.tray_click = None;
                // It was left open for a second click, see `Ev::Active`.
                if self.tray_in_panel() && !self.active && !self.soft && self.tray_menu.is_none() {
                    self.close(false);
                }
            }
            Tick::TrayMenu => self.tray_foreground(true),
        }
    }

    // What the system says.

    fn event(&mut self, e: Ev) {
        match e {
            Ev::Active(h, on) => {
                if !self.screens.iter().any(|s| s.input == h) {
                    return;
                }
                self.active = on;
                if self.tray_menu.is_some() {
                    self.tray_foreground(false);
                    return;
                }
                if on {
                    return;
                }
                // What is typed now goes elsewhere.
                self.set_field(None);
                // The first click on a tray icon may bring its program forward, and the second one still needs the icon.
                if self.tray_click.is_some() && self.tray_in_panel() {
                    return;
                }
                // Clicking anywhere else closes what is open. Only what is in the middle of the screen stays next to the
                // other windows.
                if !self.soft && self.panel().is_some_and(|w| !in_the_middle(w)) {
                    self.close(false);
                } else {
                    self.close_menu();
                }
            }
            Ev::Shell(code, h) => self.shell(code, h),
            Ev::Clipboard => {
                // Only to see whether it is a screenshot.
                if self.st.cfg.alerts.shots {
                    let _ = self.to.shots.send(());
                }
            }
            Ev::Settings(what) => {
                // SPI_SETDESKWALLPAPER
                if what == 0x14 {
                    self.wallpaper();
                }
                let look = util::system_look();
                if look != self.st.look {
                    self.st.look = look;
                    self.look();
                    self.restyle();
                    self.wallpaper();
                }
                self.after(Tick::Display, 400);
            }
            Ev::Display => self.after(Tick::Display, 400),
            Ev::Resumed => {
                self.after(Tick::Display, 800);
                self.after(Tick::Minute, 0);
                self.later(Tick::Weather, 8000);
                let _ = self.to.net.send(net::Cmd::Refresh);
                let _ = self.to.phone.send(phone::Cmd::Look);
            }
            Ev::Visible(on) => {
                self.visible = on;
                if on {
                    let _ = self.to.phone.send(phone::Cmd::Look);
                }
                self.dirty |= topic::CLOCK;
            }
            Ev::Power => self.power(),
            Ev::Drive(h, letter) if h == self.host => self.drive_came(letter),
            Ev::Undrive(h) if h == self.host => self.drives_look(),
            Ev::Drive(..) | Ev::Undrive(..) => {}
            Ev::Explorer => {
                // A new taskbar knows nothing about the old one, nor about our strips.
                taskbar::cover_again();
                tray::restarted();
                for s in &mut self.screens {
                    s.forget_strip();
                }
                self.reserve();
                self.after(Tick::Cover, 1500);
            }
            Ev::Ending => self.save(),
            Ev::Limits(t) => {
                // It says so again and again while it works.
                if let Some(new) = usage::claude(&t, util::now()) {
                    let same = self.claude.as_ref().is_some_and(|c| c.windows == new.windows);
                    self.claude = Some(new);
                    if !same {
                        self.after(Tick::Limits, 0);
                    }
                }
            }
            Ev::Activity(t) => {
                if let Ok(n) = serde_json::from_str(&t) {
                    self.activity(&n);
                }
            }
            Ev::Call(Call::Quit) => self.quit(),
            Ev::Call(Call::Show) => self.open(What::Settings(Page::General), None, None),
            Ev::Drop(h, files, text) => self.dropped(h, files, text),
            Ev::Drag(h, at, good) => self.dragged(h, at, good),
            Ev::Ask(h, n, a) => self.asked(h, n, a),
            e => self.input(e),
        }
    }

    fn shell(&mut self, code: u32, h: isize) {
        const ACTIVATED: [u32; 2] = [4, 0x8004];
        const FLASH: u32 = 0x8006;
        const RENAMED: u32 = 6;
        if code == FLASH && self.pass_to(h) {
            return;
        }
        if code == FLASH {
            if h != self.st.active && self.st.attention.insert(h) {
                self.dirty |= topic::APPS;
                if let Some(id) = self.st.owner.get(&h).cloned() {
                    self.poke(&id, Poke::Hop(LEAP));
                }
            }
            return;
        }
        // Terminals and browsers do this all the time. A window that is waited for may only now get its name.
        if code == RENAMED && self.passing.is_none() && !self.seen() {
            self.list_due = true;
            return;
        }
        if ACTIVATED.contains(&code) {
            self.activated();
            self.raise();
        }
        self.after(Tick::Windows, 40);
    }
    /// Go above the windows that stay on top as well, or the pointer would not find the edge there.
    fn raise(&self) {
        for s in &self.screens {
            // A tray app's own popup must be free to appear over Quick settings.
            if !self.tray_menu.as_ref().is_some_and(|menu| menu.input == s.input) {
                s.raise();
            }
        }
    }

    /// Something was heard. Each kind has its place in one of the files next to this one.
    pub fn message(&mut self, m: Msg) {
        let st = &mut self.st;
        match m {
            Msg::Key(k) => self.key(k),
            Msg::Players(v) => self.players_heard(v),
            Msg::Track(t) => self.track_heard(t),
            Msg::Levels(v) => self.levels_heard(v),
            Msg::Sound(s) => self.sound_heard(s),
            Msg::AppVolume(of) => self.app_volume(of),
            Msg::Net(n) => self.net_heard(n),
            // While its slider is being dragged that knows better.
            Msg::Screens(_) if matches!(&self.grab, crate::input::Grab::Slide(Slide::Brightness(_), ..)) => {}
            Msg::Screens(v) => (st.screens, self.dirty) = (v, self.dirty | topic::SOUND),
            Msg::InUse(v) => {
                self.uses_change(&v);
                (self.st.in_use, self.dirty) = (v, self.dirty | topic::PRIVACY);
            }
            Msg::Activity(n) => self.activity(&n),
            Msg::Arrived(path) => self.file_arrived(path),
            Msg::Quiet(on) => self.quiet_heard(on),
            Msg::Notes(e) => self.notes(e, false),
            Msg::Phone(phone::Heard::Notes(e)) => self.notes(e, true),
            Msg::Phone(phone::Heard::Battery(name, level)) => self.phone_battery(name, level),
            Msg::Phone(phone::Heard::Found) => self.phone_rings(false),
            Msg::Shown(v) => self.banners_seen(&v),
            Msg::Unheld(key) => self.unheld(key),
            Msg::Unpressed(n) => self.unpressed(&n),
            Msg::Drive(letter, label) => self.drive_named(letter, &label),
            Msg::Drives(v) => self.drives_heard(v),
            Msg::Ejected(letter, yes) => self.ejected(letter, yes),
            Msg::Tray(e) => self.tray(e),
            Msg::Windows(c) => self.desktop_changes(c),
            Msg::Stats(s, top) => self.stats_heard(s, top),
            Msg::Snapped(s) => self.snapped(s),
            Msg::Dragged => self.drag_on(),
            Msg::Taken(yes) => self.taken(yes),
            Msg::Icon(k, p) => {
                let mut icons = st.icons.borrow_mut();
                // Whatever is still in use will be asked for again.
                let full = icons.len() > MOST_ICONS;
                if full {
                    icons.retain(|k, _| k.starts_with("tray:"));
                }
                // One that was loaded ahead is not on show yet.
                let asked = icons.insert(k, p.map(|p| Bitmap::new(p.w, p.h, p.bgra))).is_some();
                if full || asked {
                    self.dirty |= topic::ICONS;
                }
            }
            Msg::Apps(v) => self.installed(v),
            Msg::AppsChanged => self.apps_changed(1200),
            Msg::Uninstalled(_, name, Err(e)) => self.say(&format!("{}: {name}", tr("That did not work")), &e),
            Msg::Uninstalled(id, name, Ok(())) => self.uninstalled(&id, &name),
            Msg::Pins(v) => self.taskbar_pins(v),
            Msg::StartPins(v) => self.windows_start_pins(v),
            Msg::Name(exe, name) => {
                st.names.insert(exe, name);
                self.dirty |= topic::APPS | topic::STATS;
            }
            Msg::Files(q, v) => self.files_found(&q, &v),
            Msg::Settings(v) => {
                st.settings = v;
                self.refresh_search();
                self.dirty |= topic::SEARCH;
            }
            Msg::Weather(w) => self.weather_heard(w),
            Msg::Towns(name, found) => self.towns_heard(&name, found),
            Msg::Limits(accounts, found) => self.limits_heard(accounts, found),
            Msg::Wallpaper(accent, blurred) => {
                self.walls = blurred.into_iter().map(|(id, p)| (id, Bitmap::new(p.w, p.h, p.bgra))).collect();
                let accent = accent.unwrap_or(smooth_core::color::rgb(0x7aa2f7));
                if accent != st.accent || !self.walls.is_empty() {
                    st.accent = accent;
                    self.look();
                    self.restyle();
                }
            }
        }
    }
    fn desktop_changes(&mut self, c: wins::Change) {
        match c {
            wins::Change::Banner => self.banner(),
            wins::Change::Volume => self.volume_shown(None),
            wins::Change::List => self.after(Tick::Windows, 40),
            wins::Change::Held => self.held = true,
            wins::Change::Drag => {
                if self.st.cfg.home.stash && !crate::take::OURS.load(Relaxed) {
                    self.carried(true);
                }
            }
            wins::Change::Dropped => {
                self.held = false;
                self.dropped = true;
                self.cancel(Tick::Reveal);
                self.still_at_edge();
                self.after(Tick::Windows, 40);
            }
            wins::Change::Foreground => {
                self.tray_foreground(false);
                self.after(Tick::Look, 60);
                // It goes above the others only after this is said.
                self.after(Tick::Raise, 60);
                // The key does not get to us from a program with more rights than ours, and Windows answers it.
                if keys::WIN.load(Relaxed) && wins::start_menu(wins::foreground()) {
                    // It does not always close because another window comes to the front.
                    keys::escape();
                    match self.screen(self.st.monitor).map(|s| s.input) {
                        // It has come after ours.
                        Some(h) if self.panel() == Some(&What::Start) => self.take_keyboard(h),
                        _ => self.key(keys::Key::Win),
                    }
                }
            }
            wins::Change::Moved => self.after(Tick::Look, 60),
            wins::Change::Copies(h, far) => self.progress(h, far),
            wins::Change::Taskbar => {
                taskbar::cover();
                self.after(Tick::Cover, 300);
            }
        }
    }

    // The desktop around.

    /// Everything about how it looks: language, colours, motion.
    pub fn look(&mut self) {
        let (cfg, sys) = (&self.st.cfg, self.st.look);
        use smooth_core::i18n;
        i18n::set(match cfg.general.language {
            Lang::Auto => sys.lang,
            Lang::En => i18n::Lang::En,
            Lang::Es => i18n::Lang::Es,
        });
        let dark = match cfg.look.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::Auto => sys.dark,
        };
        let accent = match cfg.look.accent.as_str() {
            "windows" => sys.accent.map(|c| smooth_core::color::readable(smooth_core::color::rgb(c))),
            c => Color::parse(c),
        };
        let accent = accent.unwrap_or(self.st.accent);
        self.motion = Motion {
            speed: match cfg.look.speed {
                MotionSpeed::Relaxed => Speed::Relaxed,
                MotionSpeed::Normal => Speed::Normal,
                MotionSpeed::Snappy => Speed::Snappy,
            },
            reduced: !sys.animations,
        };
        self.st.pal = Palette::new(dark, accent, cfg.look.tint);
    }
    /// Without transparency in Windows there is nothing to blur.
    fn solid(&self) -> bool {
        !self.st.look.transparency || self.st.cfg.look.glass == Glass::Solid
    }
    fn wallpaper_glass(&self) -> bool {
        self.st.cfg.look.glass == Glass::Wallpaper || (self.st.cfg.look.glass == Glass::Live && !util::win11())
    }
    pub fn restyle(&mut self) {
        let solid = self.solid();
        let use_wall = self.wallpaper_glass();
        for s in &mut self.screens {
            let wall = self.walls.get(&s.m.id).filter(|_| use_wall);
            let _ = s.restyle(&self.st, self.motion, solid, wall);
        }
        self.dirty = topic::ALL;
    }
    pub fn wallpaper(&self) {
        let v = if self.wallpaper_glass() { self.screens.iter().map(|s| (s.m.id, s.m.x, s.m.y, s.m.w, s.m.h)).collect() } else { vec![] };
        let main = self.screens.first().map_or((0, 0), |s| (s.m.x + s.m.w / 2, s.m.y + s.m.h / 2));
        jobs::wallpaper(&self.link, main, v);
    }

    fn monitors(&self) -> Vec<util::Monitor> {
        let mut all = util::monitors();
        if !self.st.cfg.bar.all_screens {
            all.truncate(1);
        }
        all
    }
    fn build(&mut self) -> Result<()> {
        self.screens.clear();
        for m in self.monitors() {
            self.screens.push(Overlay::new(&self.gfx, &self.st, &m)?);
        }
        for s in &self.screens {
            crate::drop::accept(s.input);
        }
        self.st.monitor = self.screens.first().map_or(0, |s| s.m.id);
        self.st.main = self.st.monitor;
        let px = if self.screens.iter().any(|s| s.scale > 1.55) { 96 } else { 64 };
        if crate::icons::SIZE.swap(px, Relaxed) != px {
            self.st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
            self.load_ahead();
        }
        self.restyle();
        self.reserve();
        Ok(())
    }
    /// Screens came, went or changed size.
    fn rebuild(&mut self) {
        let same = {
            let now = self.monitors();
            now.len() == self.screens.len() && now.iter().zip(&self.screens).all(|(a, b)| *a == b.m)
        };
        if same {
            if self.gfx.recover() {
                self.restyle();
            }
            return;
        }
        self.start_over();
        let _ = self.to.light.send(power::Cmd::Refresh);
    }
    pub fn start_over(&mut self) {
        (self.shown, self.hover, self.kept, self.pointer, self.focus) = (Shown::default(), None, None, None, None);
        (self.grab, self.st.moving) = (crate::input::Grab::None, None);
        self.gfx.recover();
        if self.build().is_ok() {
            if self.failed >= GIVE_BACK {
                self.take_over();
            }
            self.failed = 0;
        } else {
            self.after(Tick::Display, 2000);
            self.failed += 1;
            if self.failed == GIVE_BACK {
                // Nothing to show, so nobody should have to do without the real one.
                keys::stop();
                tray::stop();
                taskbar::give_back(Duration::ZERO);
            }
        }
        self.wallpaper();
        self.look_around();
    }

    /// Hide the taskbar, take the keys: whatever the settings say.
    pub fn take_over(&mut self) {
        let g = &self.st.cfg.general;
        let (win, volume) = (g.win_key, g.media_keys);
        keys::WIN.store(win, Relaxed);
        keys::VOLUME.store(volume, Relaxed);
        if win || volume {
            keys::start(self.link.post(Msg::Key));
        } else {
            keys::stop();
        }
        if g.replace_taskbar {
            taskbar::hide();
            self.after(Tick::Cover, 500);
            // Better before there is a tray host of ours in between, but not at any price.
            taskbar::finish(Duration::from_millis(300));
            tray::start(self.link.post(Msg::Tray));
        } else {
            tray::stop();
            taskbar::give_back(Duration::ZERO);
            self.st.tray.clear();
            self.st.progress.clear();
            self.st.signs.clear();
        }
        self.reserve();
    }
    /// Keep maximised windows off the bar.
    fn reserve(&mut self) {
        let c = &self.st.cfg;
        let on = c.bar.reserve_space && c.bar.hide == Hide::Never && c.general.replace_taskbar;
        for s in &mut self.screens {
            s.reserve(&self.st, on);
        }
    }

    /// Step aside on screens where something covers everything.
    pub fn look_around(&mut self) {
        self.stand();
        let front = wins::foreground();
        let mut covered: Vec<isize> = vec![];
        self.reached.clear();
        for s in &self.screens {
            let reaches = |w: &wins::Win| !w.minimized && wins::reaches(w.hwnd, s.m.id, s.area(&self.st)) && !wins::behind_desktop(w.hwnd);
            if self.st.cfg.bar.hide == Hide::Covered && self.st.wins.iter().any(reaches) {
                self.reached.push(s.m.id);
            }
            // What is in front on that screen decides, not only what has the keyboard.
            let top = self.st.wins.iter().find(|w| w.monitor == s.m.id && !w.minimized).map(|w| w.hwnd);
            if [Some(front), top].into_iter().flatten().any(|h| wins::fullscreen(h) == Some(s.m.id) && !wins::behind_desktop(h)) {
                covered.push(s.m.id);
            }
        }
        if let Some(m) = self.revealed {
            // Shown by the pointer at the edge; hidden again once the pointer is elsewhere, or something has just gone full screen.
            let fresh = covered.contains(&m) && !self.covered.contains(&m);
            let near = !fresh && self.screens.iter().any(|s| s.m.id == m && (self.near(s) || self.folded(s)));
            let busy = self.panel_in_use() || self.shown.menu.is_some() || !matches!(self.grab, crate::input::Grab::None) || self.tray_shows();
            if !near && !busy {
                self.revealed = None;
                self.give_back();
            } else {
                self.after(Tick::Look, 400);
            }
        }
        self.covered = covered;
        // The settings stay next to other windows, but not on top of a video.
        if matches!(&self.shown.panel, Some(Panel { what: What::Settings(_), monitor, .. }) if self.covered.contains(monitor)) && !self.panel_in_use() {
            self.close(false);
        }
        if self.full() && self.st.toasts.iter().any(|t| !t.ours()) {
            self.st.keep_toasts(|t| t.ours());
            self.dirty |= topic::NOTES;
        }
        self.aside();
    }
    /// Is every screen covered? Notifications wait in the list then, like those of Windows.
    fn full(&self) -> bool {
        !self.screens.is_empty() && self.screens.iter().all(|s| self.covered.contains(&s.m.id))
    }
    /// Has a tray icon put a menu on the screen? The bar waits for it, though the pointer is over the menu and not the bar.
    pub fn tray_open(&self) -> bool {
        let Some((_, pid)) = self.tray_used else { return false };
        let front = wins::foreground();
        // Some programs draw their menus themselves; their ordinary windows are in the list.
        let own = || wins::shown(front) && !self.st.wins.iter().any(|w| w.hwnd == front) && wins::belongs(front, pid);
        wins::menu_open() || own()
    }
    /// The same, or it may be about to.
    fn tray_shows(&mut self) -> bool {
        let Some((at, _)) = self.tray_used else { return false };
        let open = self.tray_open();
        // Not every program is quick to show it.
        if !open && at.elapsed() > Duration::from_secs(3) {
            self.tray_used = None;
        }
        open || at.elapsed() < Duration::from_secs(1)
    }
    fn catch_up(&mut self, n: usize) {
        if self.screens[n].catch_up(&self.st, self.motion).is_err() {
            // The next repaint sees to the graphics device.
            self.dirty |= topic::ALL;
        }
    }
    /// Show as much of the bar on each screen as is wanted there.
    pub fn aside(&mut self) {
        self.stand();
        for n in 0..self.screens.len() {
            let id = self.screens[n].m.id;
            let full = self.covered.contains(&id);
            self.screens[n].keep_off(&self.st, full);
            let s = &self.screens[n];
            let away = full || self.st.cfg.bar.hide == Hide::Always || self.reached.contains(&id);
            // It does not leave from under the pointer, except for something that is full screen.
            if away && !full && s.side == Side::Here && self.revealed.is_none() && self.near(s) {
                self.revealed = Some(id);
                self.after(Tick::Look, 400);
            }
            let s = &self.screens[n];
            let panel = self.shown.panel.as_ref().filter(|p| p.monitor == id).map(|p| in_the_middle(&p.what));
            let cargo = self.shown.cargo.as_ref().is_some_and(|c| s.concerns(c)) || self.taking.as_ref().is_some_and(|t| s.touches(t.size, t.at));
            let menu = self.shown.menu.as_ref().is_some_and(|p| p.monitor == id);
            // A screenshot preview can float above the pill while the other islands stay hidden.
            let shot = panel.is_some() && self.panel() == Some(&What::Shot);
            // Nor does the pill, while it is pointed at.
            let pointed = s.side == Side::Pill && matches!(self.hover, Some((w, Slot::Bar(i), _)) if w == s.input && i.central());
            let side = Side::of(Scene {
                away,
                revealed: self.revealed == Some(id),
                used: panel == Some(false) && !shot || panel.is_none() && menu,
                middle: panel == Some(true) || cargo,
                news: pointed || shot || self.st.news(),
                notes: self.st.notifies(full),
                lands: self.landing == Some(id),
            });
            if s.side != side {
                // Out of sight the time stood still.
                if side == Side::Here && !self.waiting(Tick::Minute) {
                    self.clock();
                }
                self.catch_up(n);
                let from = self.along(&self.screens[n]);
                self.screens[n].step_aside(&self.st, self.motion, side, from);
                self.dirty |= topic::CLOCK;
            }
            if pointed {
                self.after(Tick::Look, 400);
            }
        }
    }
    /// How far the pointer is from the edge the bar is at, if it is on that screen.
    pub fn depth(&self, s: &Overlay) -> Option<i32> {
        let (x, y) = util::cursor();
        (util::monitor_at(x, y) == s.m.id).then_some(if self.st.cfg.bar.edge == Edge::Bottom { s.m.y + s.m.h - y } else { y - s.m.y })
    }
    /// Where along the bar the pointer is, if it is on that screen.
    fn along(&self, s: &Overlay) -> Option<f32> {
        let (x, y) = util::cursor();
        (util::monitor_at(x, y) == s.m.id).then(|| s.point(x - s.m.x, 0).0)
    }
    /// Bring the bar back where the pointer is, if it is `close` enough for that.
    pub fn reveal(&mut self, close: impl Fn(&App, &Overlay) -> bool) {
        let calls = |s: &&Overlay| s.side != Side::Here && !self.covered.contains(&s.m.id) && close(self, s) && s.calls(util::cursor().0 - s.m.x);
        if let Some(id) = self.screens.iter().find(calls).map(|s| s.m.id) {
            self.revealed = Some(id);
            self.look_around();
        }
    }
    pub fn at_edge(&self, s: &Overlay) -> bool {
        self.depth(s).is_some_and(|d| (d as f32) <= (6.0 * s.scale).max(4.0))
    }
    /// After a window was let go of: has the pointer left the edge?
    pub fn still_at_edge(&mut self) {
        self.dropped &= self.screens.iter().any(|s| self.at_edge(s));
        if self.dropped {
            self.after(Tick::Dropped, 250);
        }
    }
    /// Is the pointer where it keeps the bar on show: at something of it, or still at the edge that has called it?
    fn near(&self, s: &Overlay) -> bool {
        let at = util::cursor();
        // What gets smaller or closes under the pointer leaves it time to go on to something else.
        let stood = || self.stood.as_ref().is_some_and(|(id, all, when)| *id == s.m.id && when.elapsed() < LINGERS && s.within(all, at));
        self.at_edge(s) || self.depth(s).is_some() && (s.among(&self.st, at) || stood())
    }
    /// Remember what the pointer is at, before that changes.
    fn stand(&mut self) {
        let at = util::cursor();
        let Some(s) = self.screens.iter().find(|s| s.side == Side::Here && self.depth(s).is_some()) else { return };
        // The menu of a tray icon belongs to another program, which does not say where it is.
        let theirs = || (self.revealed == Some(s.m.id) && self.tray_open()).then(|| vec![s.around(at)]);
        if let Some(all) = s.ground(&self.st, at).or_else(theirs) {
            self.stood = Some((s.m.id, all, Instant::now()));
        }
    }

    /// Is the pointer still as high up as the bar, after it has folded a panel there? See `fold`.
    fn folded(&self, s: &Overlay) -> bool {
        self.before != 0 && self.panel().is_none() && wins::foreground() == s.input && self.depth(s).is_some_and(|d| d as f32 <= crate::layout::STRIP * s.scale)
    }

    /// Is the bar or a panel on show? Nothing needs the time otherwise, and `demand` starts the clock again.
    fn seen(&self) -> bool {
        self.visible && (self.shown.panel.is_some() || self.screens.iter().any(|s| s.side.shows(Island::Pill)))
    }
    /// What changes with the minute, now and at the next one.
    fn clock(&mut self) {
        self.st.now = util::local_now();
        self.dirty |= topic::CLOCK;
        self.power();
        self.later(Tick::Minute, (60 - self.st.now.rem_euclid(60)) as u64 * 1000 + 20);
    }
    fn power(&mut self) {
        let b = power::battery();
        if b != self.st.battery {
            self.st.battery = b;
            self.dirty |= topic::POWER;
        }
    }

    // Panels.

    pub fn panel(&self) -> Option<&What> {
        self.shown.panel.as_ref().map(|p| &p.what)
    }
    /// The screen to open something on when nobody said which.
    pub fn here(&self) -> isize {
        let (x, y) = util::cursor();
        let m = util::monitor_at(x, y);
        if self.screens.iter().any(|s| s.m.id == m) {
            m
        } else {
            self.st.monitor
        }
    }
    pub fn screen(&self, id: isize) -> Option<&Overlay> {
        self.screens.iter().find(|s| s.m.id == id)
    }

    /// Open a panel. `from`: what it belongs to; found out when not given.
    pub fn open(&mut self, what: What, monitor: Option<isize>, from: Option<Rect>) {
        self.clear_tray_menu();
        self.close_menu();
        self.cancel(Tick::Unhover);
        // A screen that has just lost its bar cannot show anything.
        let monitor = monitor.filter(|m| self.screen(*m).is_some()).unwrap_or_else(|| match &self.shown.panel {
            Some(p) => p.monitor,
            None => self.here(),
        });
        if let Some(n) = self.screens.iter().position(|s| s.m.id == monitor) {
            // It opens from a button, which has to be where it will be seen.
            self.catch_up(n);
        }
        let owner = crate::overlay::panel_owner(&what);
        let island = owner.unwrap_or(if matches!(what, What::Windows(_)) { Island::Apps } else { Island::Pill });
        let from = from.or_else(|| {
            let s = self.screen(monitor)?;
            if owner.is_some() {
                return s.island(island).or_else(|| s.island(Island::Pill)).or_else(|| s.island(Island::Status));
            }
            // The pill may have nothing to say, and then it is not there.
            let bar = [island, Island::Pill, Island::Status].into_iter().find_map(|i| s.surface(Slot::Bar(i)))?;
            let button = bar.page.out.spots.iter().find(|b| matches!(&b.act, Act::Toggle(w) if *w == what));
            Some(button.map_or(bar.rect, |b| b.r.offset(bar.rect.x, bar.rect.y)))
        });
        let fresh = self.panel() != Some(&what);
        let was = std::mem::take(&mut self.soft);
        self.shown.panel = Some(Panel::new(what.clone(), monitor, from.unwrap_or(rect(0.0, 0.0, 0.0, 0.0))));
        self.passing = None;
        self.shown.tip = None;
        self.st.monitor = monitor;
        self.focus = None;
        self.set_field(None);
        if fresh || was {
            self.prepare(&what);
        }
        self.dirty |= topic::VIEW;
        if let Some(h) = self.screen(monitor).map(|s| s.input) {
            self.take_keyboard(h);
        }
    }
    /// Give the keyboard to one of our windows, and remember who had it.
    pub fn take_keyboard(&mut self, h: isize) {
        let front = wins::foreground();
        if front == h {
            return;
        }
        if wins::start_menu(front) {
            // It closes now, and is not to come back.
            self.before = self.st.wins.iter().find(|w| !w.minimized).map_or(0, |w| w.hwnd);
        } else if !self.screens.iter().any(|s| s.input == front) {
            self.before = front;
        }
        win::focus(h);
    }
    /// Is there a panel, and not just one that was left open next to another window?
    pub fn panel_in_use(&self) -> bool {
        self.panel().is_some_and(|w| self.active || !in_the_middle(w))
    }
    /// Open by pointing: no keyboard, and it leaves with the pointer.
    pub fn open_soft(&mut self, what: What, monitor: isize, from: Rect) {
        self.shown.panel = Some(Panel::new(what, monitor, from));
        self.shown.tip = None;
        self.soft = true;
        self.dirty |= topic::VIEW;
    }
    /// Have ready what a panel is going to show.
    fn prepare(&mut self, w: &What) {
        if *w == What::Settings(Page::Ai) {
            self.after(Tick::Limits, 0);
        }
        let watch = matches!(w, What::Quick(Quick::Sound));
        let _ = self.to.audio.send(audio::Cmd::Watch(watch));
        match w {
            What::Start => {
                self.st.drafts.insert(Field::Search, TextBox::default());
                (self.st.results, self.st.selected, self.st.scope) = (vec![], 0, Scope::All);
                self.set_field(Some(Field::Search));
                self.refresh_apps();
                jobs::start_pins(&self.link);
                jobs::settings(&self.link);
            }
            What::Widget(Island::Drives) => self.drives_look(),
            What::Widget(Island::Notes) => {
                let _ = self.to.notes.send(notify::Cmd::Look);
                self.st.unfolded.clear();
                self.st.show_notes();
                // They are all in the list now.
                self.st.toasts.clear();
                self.dirty |= topic::NOTES;
            }
            What::Home => {
                self.st.day = self.st.today();
                self.st.now = util::local_now();
            }
            What::Quick(q) => {
                self.st.mode = power::mode();
                self.st.plans = power::plans();
                let _ = self.to.light.send(power::Cmd::Refresh);
                if matches!(q, Quick::Wifi | Quick::Bluetooth) {
                    self.forget_password();
                    self.after(Tick::Rescan, 0);
                }
            }
            What::Widget(Island::Ai) => self.after(Tick::Limits, 0),
            What::Widget(Island::System | Island::Network) => {
                self.st.top.clear();
                self.later(Tick::Stats, 0);
            }
            What::Settings(_) => {
                let c = &self.st.cfg;
                for (f, t) in [(Field::Name, &c.general.name), (Field::Font, &c.look.font)] {
                    self.st.drafts.insert(f, TextBox::new(t));
                }
                self.st.autostart = crate::install::autostart();
                self.st.claude_ready = crate::install::claude_ready();
            }
            _ => {}
        }
    }
    /// Close what is open. `back`: return the keyboard to whoever had it.
    pub fn close(&mut self, back: bool) {
        self.clear_tray_menu();
        self.close_menu();
        self.shown.tip = None;
        let Some(p) = self.shown.panel.take() else {
            if back {
                self.give_back();
            }
            return;
        };
        // Over something full screen a panel brings the bar with it. That stays as long as the pointer is there, as elsewhere.
        if self.covered.contains(&p.monitor) && self.screen(p.monitor).is_some_and(|s| s.side == Side::Here && self.near(s)) {
            self.revealed = Some(p.monitor);
            self.after(Tick::Look, 400);
        }
        self.commit_field();
        self.set_field(None);
        self.forget_password();
        if matches!(p.what, What::Welcome(_)) && !self.st.cfg.general.welcomed {
            self.set(|c| c.general.welcomed = true);
        }
        let _ = self.to.audio.send(audio::Cmd::Watch(false));
        self.focus = None;
        self.soft = false;
        self.dirty |= topic::VIEW;
        self.later(Tick::Trim, 5000);
        let mine = wins::foreground();
        if back && self.before != 0 && self.screens.iter().any(|s| s.input == mine) {
            // The window that was in front may be the one that was just closed.
            let next = || self.st.wins.iter().filter(|w| !w.minimized).map(|w| w.hwnd).find(|w| wins::exists(*w));
            if let Some(w) = Some(self.before).filter(|w| wins::exists(*w)).or_else(next) {
                wins::activate(w);
            }
        }
        self.before = 0;
    }
    /// Close a panel by its name or its button, with the bar still under the pointer. A game that gets the keyboard back takes
    /// the pointer to the middle of the screen, and the bar would go with it. So it waits until the pointer leaves the bar.
    pub fn fold(&mut self) {
        let over = |m: &isize| self.covered.contains(m) && self.screen(*m).is_some_and(|s| s.side == Side::Here && self.near(s));
        if self.shown.panel.as_ref().map(|p| p.monitor).filter(over).is_none() {
            return self.close(true);
        }
        let before = self.before;
        self.close(false);
        self.before = before;
    }
    /// The keyboard goes back to whoever had it, if it is still with us and nothing here needs it.
    fn give_back(&mut self) {
        let front = wins::foreground();
        if self.shown.panel.is_none() && self.screens.iter().any(|s| s.input == front) && wins::exists(self.before) {
            wins::activate(std::mem::take(&mut self.before));
        }
    }
    pub fn forget_password(&mut self) {
        self.st.wifi_ask = None;
        self.st.drafts.remove(&Field::WifiPassword);
    }
    pub fn close_menu(&mut self) {
        if self.shown.menu.take().is_some() {
            self.release_kept();
            self.focus = None;
            self.dirty |= topic::VIEW;
        }
    }
    pub fn open_menu(&mut self, what: What, monitor: isize, x: f32, y: f32) {
        self.clear_tray_menu();
        self.shown.tip = None;
        self.cancel(Tick::Tip);
        self.focus = None;
        self.shown.menu = Some(Panel::new(what, monitor, rect(x, y, 0.0, 0.0)));
        self.dirty |= topic::VIEW;
        if let Some(h) = self.screen(monitor).map(|s| s.input) {
            self.take_keyboard(h);
        }
    }
    /// Whether the button for this has opened what is open.
    pub fn is_open(&self, w: &What, monitor: isize) -> bool {
        self.shown.panel.as_ref().is_some_and(|p| p.monitor == monitor && p.answers(w))
    }

    // Things that happen to the user.

    // Settings and files.

    /// Change the settings and do whatever follows from the change.
    pub fn set(&mut self, f: impl FnOnce(&mut Config)) {
        let was = self.st.cfg.clone();
        f(&mut self.st.cfg);
        self.st.cfg.repair();
        let now = self.st.cfg.clone();
        if was == now {
            return;
        }
        self.unsaved.config = true;
        self.after(Tick::Save, 400);
        if was.look != now.look || was.general.language != now.general.language {
            if was.look.font != now.look.font {
                self.gfx.shared.set_family(&now.look.font);
            }
            self.look();
            if was.look.glass != now.look.glass {
                self.wallpaper();
            }
            self.after(Tick::Restyle, 25);
        }
        if was.general.size != now.general.size || was.bar.edge != now.bar.edge || was.bar.all_screens != now.bar.all_screens {
            let open = self.shown.panel.clone();
            self.start_over();
            // Stay in the settings while trying things out.
            if let Some(p) = open {
                self.open(p.what, Some(p.monitor), None);
            }
        }
        let g = |c: &Config| {
            let g = &c.general;
            (g.replace_taskbar, g.win_key, g.media_keys, c.bar.reserve_space, c.bar.hide)
        };
        if g(&was) != g(&now) {
            self.take_over();
            self.look_around();
        }
        if was.alerts.phone != now.alerts.phone {
            let _ = self.to.phone.send(phone::Cmd::On(now.alerts.phone));
        }
        if !now.alerts.shots {
            self.drop_shot();
        }
        if was.weather.town != now.weather.town {
            self.st.weather = None;
            self.st.towns.clear();
            self.later(Tick::Weather, 0);
        }
        let shown = |c: &Config| c.bar.order.contains(&Island::Ai);
        if was.ai != now.ai || shown(&was) != shown(&now) {
            self.after(Tick::Limits, 0);
        }
        if was.bar.pins != now.bar.pins {
            self.windows();
        }
        if was.bar.magnify != now.bar.magnify || was.bar.icon_size != now.bar.icon_size {
            self.after(Tick::Restyle, 0);
        }
        self.dirty = topic::ALL;
    }

    pub fn save(&mut self) {
        let u = std::mem::take(&mut self.unsaved);
        let st = &self.st;
        let mut ok = true;
        if u.config {
            ok &= st.cfg.save(&file("config.toml")).is_ok();
        }
        if u.stash {
            ok &= store::save(&file("stash.json"), &st.stash).is_ok();
        }
        if !ok {
            // The disk may be full or busy; what is not written yet is not forgotten.
            self.unsaved = u;
            self.later(Tick::Save, 30_000);
        }
    }

    pub fn quit(&mut self) {
        self.quit = true;
    }
    fn leave(&mut self) {
        self.save();
        if self.hush == Some(true) {
            os::quiet::set(false);
        }
        os::banner::hide(false);
        audio::stop_listening();
        keys::stop();
        tray::stop();
        self.screens.clear();
        taskbar::give_back(Duration::from_secs(2));
    }

    // For the parts of the program that live in other files.

    pub fn link_host(&self) -> isize {
        self.host
    }
}

/// Start the interface and stay in it until the end.
pub fn start() -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
    // Animations need it for as long as the thread runs.
    let _queue =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
    // For dragging things onto the bar.
    unsafe { windows::Win32::System::Ole::OleInitialize(None)? };
    App::new()?.main_loop();
    Ok(())
}
