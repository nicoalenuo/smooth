//! Everything the interface can show, and everything it can ask for.
use smooth_compose::Bitmap;
use smooth_core::activity::{Activity, Step};
use smooth_core::color::{Color, Palette};
use smooth_core::config::{AppsOn, Card, Config, Island, Switch};
use smooth_core::date::Date;
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Town, Weather};
use smooth_core::stash::Stash;
use smooth_core::tasks::{Progress, Task};
use smooth_core::usage::Plan;
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub use smooth_core::config::Tab;

/// The cover of what is playing, as it came, as it is drawn, and its colour.
pub type Cover = (Arc<Pixels>, Rc<Bitmap>, Option<Color>);

/// Something that can be shown in a piece of glass.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Island(Island),
    Home,
    /// Everything that is playing, and nothing else.
    Music,
    Start,
    /// The screenshot that was just taken.
    Shot,
    Quick(Quick),
    Widget(Island),
    Weather,
    /// The windows of one app.
    Windows(String),
    /// One of them, taken from there by the pointer.
    Carried(isize),
    /// A notification below the pill, by its key.
    Note(u32),
    Menu(Menu),
    Tip(String),
    Settings(Page),
    Welcome(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quick {
    Main,
    Wifi,
    Bluetooth,
    Sound,
    Power,
    Timer,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Menu {
    App(String),
    StartApp(String),
    /// Asks first: many uninstallers do not.
    Uninstall(String),
    File(String),
    Bar,
    Power,
    Stash(u64),
    /// The one in the preview, which has buttons for most of it.
    Shot(u64),
    /// A program that may have nothing but its icon in the notification area.
    Tray(Option<u32>, String),
    /// One of those below, opened on the bar: what the bar itself has comes after it.
    OnBar(Box<Menu>),
    /// What the last circle next to the pill stands for.
    Waiting(Vec<Island>),
    /// Nothing but the page of the Windows settings with this name and address.
    Page(&'static str, &'static str),
    /// One network, by its name.
    Wifi(String),
    Clock,
    /// What a player plays, by the key of the player.
    Track(u64),
    System,
    /// By its letter.
    Disk(char),
    /// Something that runs, by its path.
    Program(String),
    /// A notification, by its number.
    Told(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Look,
    Bar,
    Menus,
    Alerts,
    Ai,
    About,
}
impl Page {
    pub const ALL: [Page; 7] = [Page::General, Page::Look, Page::Bar, Page::Menus, Page::Alerts, Page::Ai, Page::About];
}

/// Something the user can drag to another place among its like.
#[derive(Clone, Debug, PartialEq)]
pub enum Tile {
    /// An island, by its row in the settings.
    Island(Island),
    Switch(Switch),
    /// An app pinned in Start.
    Pin(String),
    /// A part of the home panel.
    Card(Card),
    Tab(Tab),
}
impl Tile {
    pub fn like(&self, o: &Tile) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(o)
    }
}

/// How many minutes the button in the panel of the clock keeps the notifications quiet.
pub const FOCUS: i64 = 25;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    Search,
    Timer,
    WifiPassword,
    Town,
    /// The answer to the notification with this key.
    Reply(u32),
    /// The answer to the one with this number in the list.
    Answer(u32),
    Name,
    Font,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Slide {
    Volume,
    Brightness(isize),
    App(String),
    /// The app whose volume the pill shows, by its id.
    Shown(String),
    /// The place in what one of the players plays.
    Player(u64),
    Tint,
    IconSize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

/// A change to the settings.
pub type Change = Rc<dyn Fn(&mut Config)>;

/// What happens when something is clicked.
#[derive(Clone)]
pub enum Act {
    None,
    Open(What),
    Toggle(What),
    Close,
    App(String),
    Windows(String),
    Launch(String),
    Admin(String),
    NewWindow(String),
    Pin(String),
    Unpin(String),
    StartPin(String, bool),
    Uninstall(String),
    CloseApp(String),
    EndTask(String),
    EndProcess(u32),
    Window(isize),
    CloseWindow(isize),
    /// Hide all windows, or bring them back.
    ShowDesktop,
    Media(os::media::Cmd),
    /// Go to the program of the player with this number.
    Player(u64),
    Timer(i64),
    Focus,
    /// Ask for a new timer in the panel of the clock, or stop asking.
    /// Both with the number of the timer.
    TimerPause(u64),
    TimerStop(u64),
    /// Show no more of what a program has told, by its id.
    ActivityEnd(String),
    /// Let go of the drive with this letter.
    Eject(char),
    AlarmStop,
    StashCopy(u64),
    StashPin(u64),
    StashDelete(u64),
    StashClear,
    /// Draw on a picture.
    Edit(String),
    NoteOpen(u32),
    /// Press this button of the notification.
    NoteButton(u32, String),
    /// The same with one that is only in the list any more.
    NoteAnswer(u32, String),
    NoteDismiss(u32),
    /// Everything of one chat.
    NotesDismiss(Chat),
    /// Show all of that, or only the newest again.
    NotesFold(Chat),
    NotesClear(Whose),
    NotesTab(Tab),
    Day(Date),
    Field(Field),
    Submit(Field),
    Slide(Slide),
    Result(usize),
    /// Find only things of this kind.
    Scope(Scope),
    /// Whether the programs in the system panel are listed by memory, or else by processor.
    TopBy(bool),
    Session(Session),
    Wifi(bool),
    Bluetooth(bool),
    Airplane(bool),
    Connect(String, bool),
    Disconnect,
    /// Windows no longer knows this network, by the name of its profile.
    Forget(String),
    Output(String),
    Input(String),
    Mute,
    MuteMicrophone(bool),
    /// How loud everything is, and how bright all screens are, 0–1.
    Volume(f32),
    Brightness(f32),
    Quiet(bool),
    MuteApp(String, bool),
    Mode(os::power::Mode),
    Plan(u128),
    Tray(usize),
    TrayMenu(usize),
    Url(String),
    Setting(smooth_core::catalog::Go),
    /// Connect or disconnect a Bluetooth device.
    Link(windows::core::GUID, bool),
    /// Make the phone heard so that one can find it, or no longer.
    RingPhone(bool),
    Reveal(String),
    Copy(String),
    Town(Town),
    Set(Change),
    Autostart(bool),
    ClaudeSetup,
    Quit,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IconRef {
    Glyph(char),
    App(String),
    File(String),
}

/// What the search looks for, and what kind of thing a result is. `All`: neither of the others, such as a sum.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    All,
    Apps,
    Files,
    Settings,
}

#[derive(Clone)]
pub struct Hit {
    pub title: String,
    pub sub: String,
    pub icon: IconRef,
    pub act: Act,
    pub kind: &'static str,
    pub scope: Scope,
    pub score: i32,
}

#[derive(Clone, Debug)]
pub struct Timer {
    pub id: u64,
    pub total: i64,
    pub ends: Instant,
    pub paused: Option<Duration>,
    pub focus: bool,
}
impl Timer {
    pub fn left(&self) -> Duration {
        self.paused.unwrap_or_else(|| self.ends.saturating_duration_since(Instant::now()))
    }
}

/// How many notifications are shown at a time.
const MOST: usize = 5;
const HOUR: Duration = Duration::from_secs(3600);

/// A notification on show for a few seconds.
#[derive(Clone, Debug)]
pub struct Toast {
    /// Unlike the number of the note, no other has it.
    pub key: u32,
    pub note: os::notify::Note,
    /// How long it stays, and until when that is.
    pub time: Duration,
    pub until: Instant,
    /// Since when Windows has it on show too, out of sight. It is one at a time there.
    pub up: Option<Instant>,
}
impl Toast {
    /// Said by Smooth itself and not by another program.
    pub fn ours(&self) -> bool {
        self.note.id == 0 && self.note.aumid.is_empty()
    }
}

/// The picture of something that has just happened.
#[derive(Clone, Debug, PartialEq)]
pub enum Shows {
    Glyph(char),
    /// The cover of the song on the bar.
    Cover,
    /// Something in the stash, by its number.
    Kept(u64),
    App(String),
    /// A file, which can be dragged from there.
    File(String),
}
/// What can be dragged into other programs.
#[derive(Clone, Debug, PartialEq)]
pub enum Take {
    /// Something in the stash, by its number.
    Kept(u64),
    File(String),
}
impl Shows {
    /// The picture of an app, if it has one.
    pub fn of(app: &str) -> Shows {
        if app.is_empty() {
            Shows::Glyph(crate::ui::g::SPEED)
        } else {
            Shows::App(app.into())
        }
    }
}
impl From<char> for Shows {
    fn from(glyph: char) -> Shows {
        Shows::Glyph(glyph)
    }
}

/// Which notifications: those of this PC or those of the phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    Pc,
    Phone,
}
impl Whose {
    pub fn has(self, n: &os::notify::Note) -> bool {
        (self == Whose::Phone) == n.from_phone()
    }
}

/// Something that has just changed on this computer.
#[derive(Clone)]
pub struct Hint {
    pub shows: Shows,
    pub text: String,
    /// Said more quietly; often nothing.
    pub more: String,
    pub act: Act,
    pub until: Instant,
}

/// A screenshot the pill has on offer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub id: u64,
    pub until: Instant,
    /// Its picture is still on the way there.
    pub away: bool,
}

/// What is dragged towards the pill and can be kept.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Catch {
    /// How far the pill opens up for it: 0 for far away, 1 for right there.
    pub open: f32,
    /// It is close enough that letting go keeps it.
    pub takes: bool,
    /// How many things that are.
    pub count: usize,
}

/// What the pill is showing while closed. Of what it says for a moment that is always the newest.
#[derive(Clone, Debug, PartialEq)]
pub enum Pill {
    /// The place for what is being dragged there.
    Catch,
    Volume,
    Hint,
    Alarm,
    Shot,
    Idle,
}

/// How the search for a town by name is going.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TownSearch {
    /// Not started, or here are the towns.
    Done,
    Looking,
    Nothing,
    Failed,
}

/// Something in progress: what a window shows on its button, or what a program has told.
#[derive(Clone)]
pub struct Work {
    pub name: String,
    pub more: String,
    pub progress: Progress,
    /// How far it is, if anybody knows.
    pub at: Option<f32>,
    pub asks: bool,
    /// Whose picture it has; nothing for none.
    pub app: String,
    /// Its window, or 0, and what a click does.
    pub window: isize,
    pub act: Act,
    /// What it is called among those that programs have told, if the user may take it away.
    pub id: Option<String>,
}
/// `Backup (E:)`, or only the letter.
pub fn drive_name(letter: char, label: &str) -> String {
    if label.is_empty() {
        format!("{} {letter}:", smooth_core::i18n::tr("Disk"))
    } else {
        format!("{label} ({letter}:)")
    }
}

/// Where a click leads on what a program has told.
pub fn leads(window: isize, opens: &str) -> Act {
    match window {
        _ if !opens.is_empty() => Act::Url(opens.into()),
        0 => Act::None,
        h => Act::Window(h),
    }
}
impl Work {
    pub fn icon(&self) -> IconRef {
        if self.app.is_empty() {
            IconRef::Glyph(crate::ui::g::SPEED)
        } else {
            IconRef::App(self.app.clone())
        }
    }
}

pub struct State {
    pub cfg: Config,
    pub look: os::util::SystemLook,
    /// Do not disturb is on in Windows.
    pub quiet: bool,
    pub pal: Palette,
    /// Taken from the wallpaper.
    pub accent: Color,
    /// Local time in seconds.
    pub now: i64,
    pub user: String,

    pub apps: Vec<os::apps::App>,
    /// What the Settings app of Windows has; empty until Start opens for the first time.
    pub settings: Vec<os::settings::Setting>,
    pub wins: Vec<os::wins::Win>,
    /// Window → app id.
    pub owner: HashMap<isize, String>,
    pub names: HashMap<String, String>,
    pub active: isize,
    pub attention: HashSet<isize>,
    /// What windows are busy with, and the small pictures programs put on their icons, the newest last.
    pub progress: HashMap<isize, Progress>,
    /// What programs have told that they are busy with.
    pub activities: Vec<Activity>,
    pub signs: Vec<(isize, Rc<Bitmap>)>,
    pub tasks: Vec<Task>,
    pub order: Vec<String>,
    pub taskbar_pins: Vec<String>,
    /// The same pins as Windows keeps them.
    pub shortcuts: Vec<smooth_core::tasks::Shortcut>,
    /// What is pinned in the Start menu of Windows: as it is there, and as the apps are called here. `None`: unknown.
    pub start_shortcuts: Vec<smooth_core::tasks::Shortcut>,
    pub start_pins: Option<Vec<String>>,
    pub icons: RefCell<HashMap<String, Option<Rc<Bitmap>>>>,
    pub wanted: RefCell<HashSet<String>>,

    pub track: Option<os::media::Track>,
    pub players: Vec<os::media::Player>,
    /// Players that are only a helper of another one, and of which.
    pub joined: HashMap<u64, u64>,
    pub cover: Option<Cover>,
    /// The covers of all players.
    pub covers: HashMap<u64, Cover>,
    pub levels: [f32; os::audio::BANDS],
    pub sound: os::audio::Sound,
    /// Whether Wi-Fi and Bluetooth were on before airplane mode.
    pub grounded: (Option<bool>, Option<bool>),
    pub net: os::net::Net,
    pub battery: Option<os::power::Battery>,
    pub screens: Vec<os::power::Screen>,
    pub mode: Option<os::power::Mode>,
    pub plans: Vec<os::power::Plan>,
    pub in_use: os::privacy::InUse,
    /// The phone that is there, how full its battery is and whether it is being charged. Windows does not know.
    pub phone: Option<(String, (u8, bool))>,
    /// It makes itself heard so that one can find it.
    pub phone_rings: bool,
    /// Those that can be unplugged.
    pub drives: Vec<os::stats::Disk>,
    /// What the user has turned to among what goes on.
    pub front: Option<Island>,

    pub stats: os::stats::Stats,
    pub cpu: VecDeque<f32>,
    pub traffic: VecDeque<(f32, f32)>,
    pub top: Vec<os::stats::Process>,
    pub top_memory: bool,

    pub notes: Vec<os::notify::Note>,
    pub notes_denied: bool,
    /// Chats of which everything is in the list, not only the newest.
    pub unfolded: HashSet<Chat>,
    /// The notifications on show, the oldest first. Those after the first few wait for a place.
    pub toasts: Vec<Toast>,
    toasted: u32,
    pub shot: Option<Shot>,
    /// Until when one is on its way into the pill, which stays out for it.
    pub sinking: Option<Instant>,
    pub volume_until: Option<Instant>,
    /// The app whose volume that is, and how loud it is; `None`: all of it.
    pub volume_of: Option<(String, f32)>,
    pub hint: Option<Hint>,
    /// A timer that is done, until the user stops it.
    pub alarm: Option<Hint>,
    pub tray: Vec<os::tray::Icon>,

    pub weather: Option<Weather>,
    pub towns: Vec<Town>,
    pub town_search: TownSearch,
    pub stash: Stash,
    pub accounts: Vec<Plan>,
    pub found: crate::jobs::Found,
    /// The desktop behind a view that is drawn into a file.
    pub wallpaper: Option<Rc<Bitmap>>,
    /// In the order they were started.
    pub timers: Vec<Timer>,

    // The interface itself.
    /// The list that was chosen last in the panel of the notifications.
    pub notes_tab: Tab,
    pub day: Date,
    pub catching: Option<Catch>,
    /// Something is being dragged somewhere, so the pill feels it from afar.
    pub carried: bool,
    pub drafts: BTreeMap<Field, TextBox>,
    pub field: Option<Field>,
    pub results: Vec<Hit>,
    pub scope: Scope,
    /// The tile that is being dragged.
    pub moving: Option<Tile>,
    /// Which of them is chosen.
    pub selected: usize,
    pub wifi_ask: Option<String>,
    pub monitor: isize,
    /// The main one of the screens with a bar.
    pub main: isize,
    pub claude_ready: bool,
    pub autostart: bool,
}

/// What belongs together: a program, and the title it gives. Those that people write in name the chat there.
pub type Chat = (String, String);
pub fn chat(n: &os::notify::Note) -> Chat {
    (if n.aumid.is_empty() { &n.app } else { &n.aumid }.clone(), n.title.clone())
}

impl State {
    pub fn new(cfg: Config, look: os::util::SystemLook) -> State {
        let accent = smooth_core::color::rgb(0x7aa2f7);
        let now = os::util::local_now();
        State {
            pal: Palette::new(true, accent, cfg.look.tint),
            cfg,
            look,
            quiet: false,
            accent,
            now,
            user: String::new(),
            apps: vec![],
            settings: vec![],
            wins: vec![],
            owner: Default::default(),
            names: Default::default(),
            active: 0,
            attention: Default::default(),
            progress: Default::default(),
            activities: vec![],
            signs: vec![],
            tasks: vec![],
            order: vec![],
            taskbar_pins: vec![],
            shortcuts: vec![],
            start_shortcuts: vec![],
            start_pins: None,
            icons: Default::default(),
            wanted: Default::default(),
            track: None,
            players: vec![],
            joined: Default::default(),
            cover: None,
            covers: Default::default(),
            levels: Default::default(),
            sound: Default::default(),
            grounded: (None, None),
            net: Default::default(),
            battery: None,
            screens: vec![],
            mode: None,
            plans: vec![],
            in_use: Default::default(),
            phone: None,
            phone_rings: false,
            drives: vec![],
            front: None,
            stats: Default::default(),
            cpu: Default::default(),
            traffic: Default::default(),
            top: vec![],
            top_memory: false,
            notes: vec![],
            notes_denied: false,
            unfolded: Default::default(),
            toasts: vec![],
            toasted: 0,
            shot: None,
            sinking: None,
            volume_until: None,
            volume_of: None,
            hint: None,
            alarm: None,
            tray: vec![],
            weather: None,
            towns: vec![],
            town_search: TownSearch::Done,
            stash: Default::default(),
            accounts: vec![],
            found: Default::default(),
            wallpaper: None,
            timers: vec![],
            notes_tab: Tab::Notes,
            day: Date::of(now),
            catching: None,
            carried: false,
            drafts: Default::default(),
            field: None,
            results: vec![],
            scope: Scope::All,
            moving: None,
            selected: 0,
            wifi_ask: None,
            monitor: 0,
            main: 0,
            claude_ready: false,
            autostart: false,
        }
    }
    pub fn today(&self) -> Date {
        Date::of(self.now)
    }
    pub fn clock(&self, minutes: i64) -> String {
        smooth_core::date::clock(minutes, self.look.h24)
    }
    pub fn draft(&self, f: Field) -> &str {
        self.drafts.get(&f).map_or("", |t| t.text.as_str())
    }
    /// The picture for an app or file, or nothing yet; a missing one is asked for.
    pub fn icon(&self, key: &str) -> Option<Rc<Bitmap>> {
        let icons = self.icons.borrow();
        match icons.get(key) {
            Some(i) => i.clone(),
            None => {
                self.wanted.borrow_mut().insert(key.to_string());
                None
            }
        }
    }
    /// How loud or bright something is that the wheel changes too, and whether it is silent.
    pub fn level(&self, s: &Slide) -> Option<(f32, bool)> {
        match s {
            Slide::Volume => Some((self.sound.volume, self.sound.muted)),
            Slide::App(exe) => self.sound.sessions.iter().find(|x| x.exe == *exe).map(|x| (x.volume, x.muted)),
            Slide::Brightness(m) => self.screens.iter().find(|x| x.monitor == *m).map(|x| (x.level, false)),
            _ => None,
        }
    }
    /// The app behind a notification. Some programs send theirs under a name of their own.
    pub fn sender(&self, n: &os::notify::Note) -> String {
        let (id, name) = (&n.aumid, &n.app);
        let under = |a: &str| id.strip_prefix(a).is_some_and(|r| r.starts_with('.'));
        let app = self.apps.iter().find(|a| a.id == *id).or_else(|| self.apps.iter().filter(|a| under(&a.id)).max_by_key(|a| a.id.len()));
        app.or_else(|| self.apps.iter().find(|a| !name.is_empty() && a.name == *name)).map_or(id, |a| &a.id).clone()
    }
    /// Does a click on it lead anywhere? One of the phone only opens an app that is on this PC as well.
    pub fn opens(&self, n: &os::notify::Note) -> bool {
        !n.from_phone() || self.app(&self.sender(n)).is_some()
    }
    pub fn app_name(&self, id: &str) -> String {
        if let Some(name) = id.strip_prefix(os::phone::FROM) {
            return name.into();
        }
        if let Some(a) = self.app(id) {
            return a.name.clone();
        }
        self.names.get(id).cloned().unwrap_or_else(|| os::util::file_stem(id))
    }
    /// The name of the app a window belongs to.
    pub fn window_app(&self, window: isize) -> String {
        self.owner.get(&window).map_or(String::new(), |id| self.app_name(id))
    }
    /// Where the sound of an app may come from: its files, and folders with a `\` at the end.
    pub fn programs_of(&self, id: &str) -> Vec<String> {
        let mut out: Vec<String> = self.wins.iter().filter(|w| self.owner.get(&w.hwnd).is_some_and(|o| o == id)).map(|w| w.exe.clone()).collect();
        out.push(id.into());
        if let Some(a) = self.app(id) {
            out.push(a.target.clone());
            if !a.place.is_empty() {
                out.push(format!("{}\\", a.place.trim_end_matches('\\')));
            }
        }
        out.retain(|p| p.contains(":\\"));
        out
    }
    pub fn app(&self, id: &str) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.id == id)
    }
    /// The players there are to show. Not those that only help another one.
    pub fn players_shown(&self) -> impl Iterator<Item = &os::media::Player> {
        self.players.iter().filter(|p| !self.joined.contains_key(&p.key))
    }
    /// The window a player plays in, as far as one can tell: of several the one named after the song, as browsers
    /// do for the page in front, or else the one used last.
    pub fn player_window(&self, p: &os::media::Player) -> Option<isize> {
        let owner = self.player_owner(p);
        let named = |w: &os::wins::Win| p.app.eq_ignore_ascii_case(&w.aumid) || w.exe.rsplit('\\').next().is_some_and(|f| f.eq_ignore_ascii_case(&p.app));
        let mine = |w: &&os::wins::Win| if owner.is_some() { self.owner.get(&w.hwnd).map(String::as_str) == owner } else { !p.app.is_empty() && named(w) };
        let title = p.track.as_ref().map(|t| t.title.to_lowercase()).filter(|t| !t.is_empty());
        let says = |w: &&os::wins::Win| title.as_ref().is_some_and(|t| w.title.to_lowercase().contains(t));
        let all = || self.wins.iter().filter(mine);
        all().find(says).or_else(|| all().next()).map(|w| w.hwnd)
    }
    /// The app a player belongs to, if its windows tell.
    pub fn player_owner(&self, p: &os::media::Player) -> Option<&str> {
        let windows = self.wins.iter().filter_map(|w| Some((self.owner.get(&w.hwnd)?.as_str(), w.aumid.as_str(), w.exe.as_str())));
        smooth_core::tasks::media_owner(&p.app, windows)
    }
    /// Find out which players are helpers of others. Says which of that is new.
    pub fn join_players(&mut self) -> Vec<(u64, u64)> {
        let there = |k: &u64| self.players.iter().any(|p| p.key == *k);
        let whole = |p: &os::media::Player| {
            let by = p.of.as_ref()?;
            let app = self.wins.iter().find(|w| w.exe.eq_ignore_ascii_case(by)).and_then(|w| self.owner.get(&w.hwnd))?;
            self.players.iter().find(|q| q.key != p.key && q.of.is_none() && self.player_owner(q) == Some(app)).map(|q| (p.key, q.key))
        };
        let new: Vec<_> = self.players.iter().filter(|p| !self.joined.get(&p.key).is_some_and(there)).filter_map(whole).collect();
        self.joined.extend(new.iter().copied());
        // Its window may be closed by now, but it stays what it was.
        let keys: Vec<u64> = self.players.iter().map(|p| p.key).collect();
        self.joined.retain(|a, b| keys.contains(a) && keys.contains(b));
        new
    }
    pub fn pins(&self) -> &[String] {
        self.cfg.bar.pins.as_deref().unwrap_or(&self.taskbar_pins)
    }
    /// The pins of the Start menu of Windows, if those are the ones to show.
    pub fn windows_pins(&self) -> Option<&Vec<String>> {
        self.start_pins.as_ref().filter(|_| self.cfg.search.windows_pins)
    }
    /// Whether the bar of a screen leaves out what is on the others.
    fn own_only(&self, monitor: isize) -> bool {
        let b = &self.cfg.bar;
        b.all_screens && (b.apps_on == AppsOn::Own || b.apps_on == AppsOn::MainAndOwn && monitor != self.main)
    }
    /// The app buttons of one screen.
    pub fn tasks_on(&self, monitor: isize) -> Vec<Task> {
        if !self.own_only(monitor) {
            return self.tasks.clone();
        }
        smooth_core::tasks::only(&self.tasks, monitor == self.main, |h| self.wins.iter().any(|w| w.hwnd == h && w.monitor == monitor))
    }
    /// The windows an app button of that screen stands for, front to back. If they are all elsewhere, those.
    pub fn windows_on(&self, id: &str, monitor: isize) -> Vec<&os::wins::Win> {
        let all: Vec<_> = self.wins.iter().filter(|w| self.owner.get(&w.hwnd).is_some_and(|o| o == id)).collect();
        let own: Vec<_> = all.iter().copied().filter(|w| w.monitor == monitor).collect();
        if own.is_empty() || !self.own_only(monitor) {
            all
        } else {
            own
        }
    }
    /// Show a notification below those that are there. `usual`: how long, if it does not say so itself.
    pub fn toast(&mut self, note: os::notify::Note, usual: Duration) {
        use smooth_core::toast::Lasts;
        self.toasted = (self.toasted + 1) % 1000;
        let time = match note.lasts {
            Lasts::Usual => usual,
            // As with Windows.
            Lasts::Long => Duration::from_secs(25).max(usual),
            Lasts::Stays => HOUR * 24,
        };
        self.toasts.push(Toast { key: self.toasted, note, time, until: Instant::now() + time, up: None });
    }
    /// Keep only some of them. The time of those that have not had a place yet starts when they get one.
    pub fn keep_toasts(&mut self, keep: impl FnMut(&mut Toast) -> bool) {
        let now = Instant::now();
        self.toasts.iter_mut().skip(MOST).for_each(|t| t.until = now + t.time);
        self.toasts.retain_mut(keep);
    }
    /// Those that have a place.
    pub fn told(&self) -> &[Toast] {
        &self.toasts[..self.toasts.len().min(MOST)]
    }
    pub fn told_by(&self, key: u32) -> Option<&Toast> {
        self.toasts.iter().find(|t| t.key == key)
    }
    /// Show how loud it is, instead of what the pill has said before. `of`: an app and how loud that is, or everything.
    pub fn say_volume(&mut self, of: Option<(String, f32)>, until: Instant) {
        self.hint = None;
        (self.volume_of, self.volume_until) = (of, Some(until));
    }
    pub fn say(&mut self, h: Hint) {
        self.volume_until = None;
        self.hint = Some(h);
    }
    /// Offer a screenshot. Something newer comes before it, but it is there again for the rest of its time.
    pub fn say_shot(&mut self, s: Shot) {
        (self.volume_until, self.hint) = (None, None);
        self.shot = Some(s);
    }
    /// What it says goes when App::pill_expires takes it away and not by the clock, or it would be gone for a moment each time that
    /// it gets to stay longer.
    pub fn pill(&self) -> Pill {
        if self.catching.is_some() {
            Pill::Catch
        } else if self.volume_until.is_some() {
            Pill::Volume
        } else if self.hint.is_some() {
            Pill::Hint
        } else if self.alarm.is_some() {
            Pill::Alarm
        } else if self.shot.is_some() {
            Pill::Shot
        } else {
            Pill::Idle
        }
    }
    /// Has the pill something to say that is worth coming out for?
    pub fn news(&self) -> bool {
        self.pill() != Pill::Idle
    }
    /// Are there notifications to show? Those of other programs are not shown over something full screen.
    pub fn notifies(&self, full: bool) -> bool {
        self.toasts.iter().any(|t| !full || t.ours()) || self.sinking.is_some()
    }
    /// The timer that ends first; one that is paused only if no other runs.
    pub fn timer(&self) -> Option<&Timer> {
        self.timers.iter().min_by_key(|t| (t.paused.is_some(), t.left()))
    }
    /// The windows that say how far something is.
    pub fn working(&self) -> impl Iterator<Item = (isize, Progress)> + '_ {
        self.progress.iter().filter(|(h, p)| p.value().is_some() && self.owner.contains_key(h)).map(|(h, p)| (*h, *p))
    }
    /// All that is in progress: first what waits for the user, then what will be done first, and at the end what nobody knows
    /// how long it takes.
    pub fn works(&self) -> Vec<Work> {
        let windows = self.working().map(|(h, p)| {
            let name = self.window_app(h);
            // Some windows only repeat their name there, or how far they are.
            let told = |t: &&str| *t != name && !t.starts_with(|c: char| c.is_ascii_digit());
            let more = self.wins.iter().find(|w| w.hwnd == h).map(|w| w.title.as_str()).filter(told).unwrap_or("").to_string();
            Work { more, progress: p, at: p.value(), asks: false, app: self.owner.get(&h).cloned().unwrap_or_default(), window: h, act: Act::Window(h), id: None, name }
        });
        let told = self.activities.iter().map(|a| Work {
            name: a.name.clone(),
            more: a.more.clone(),
            progress: a.progress(),
            at: if let Step::Going(v) = a.step { Some(v) } else { None },
            asks: a.step == Step::Asks,
            app: a.app.clone(),
            window: a.window,
            act: leads(a.window, &a.opens),
            // Steam and the like take away their own.
            id: a.opens.is_empty().then(|| a.id.clone()),
        });
        let mut all: Vec<_> = windows.chain(told).collect();
        let left = |w: &Work| (!w.asks, w.at.is_none(), !matches!(w.progress, Progress::Going(_)), 1.0 - w.at.unwrap_or(0.0));
        all.sort_by(|a, b| left(a).partial_cmp(&left(b)).unwrap_or(std::cmp::Ordering::Equal).then_with(|| (a.window, &a.id).cmp(&(b.window, &b.id))));
        all
    }
    /// Does a program want the user?
    pub fn alert(&self, t: &Task) -> bool {
        t.windows.iter().any(|w| self.attention.contains(w))
    }
    /// These notifications, the newest first.
    pub fn notes_of(&self, whose: Whose) -> impl Iterator<Item = &os::notify::Note> {
        self.notes.iter().filter(move |n| whose.has(n))
    }
    /// How many things are in a list of the panel of the notifications.
    pub fn waiting(&self, t: Tab) -> usize {
        match self.whose_in(t) {
            Some(whose) => self.unread(whose),
            None if self.cfg.home.stash => self.stash.items.len(),
            None => 0,
        }
    }
    fn whose_in(&self, t: Tab) -> Option<Whose> {
        match t {
            Tab::Notes => Some(Whose::Pc),
            Tab::Phone => Some(Whose::Phone),
            Tab::Stash => None,
        }
    }
    /// The lists that panel has: those with something in them, and both kinds of notifications while the phone is there.
    pub fn note_tabs(&self) -> Vec<Tab> {
        let on = |t: &Tab| self.waiting(*t) > 0 || self.phone.is_some() && *t != Tab::Stash;
        self.cfg.home.tabs.iter().copied().filter(on).collect()
    }
    /// The one it shows: what was chosen, or else the first there is.
    pub fn note_tab(&self) -> Tab {
        let all = self.note_tabs();
        all.iter().copied().find(|t| *t == self.notes_tab).or(all.first().copied()).unwrap_or(Tab::Notes)
    }
    /// The panel of the notifications opens where there are some.
    pub fn show_notes(&mut self) {
        if self.waiting(self.notes_tab) == 0 {
            self.notes_tab = self.cfg.home.tabs.iter().copied().find(|t| self.waiting(*t) > 0).unwrap_or(Tab::Notes);
        }
    }
    /// The notifications in it, unless it is the stash.
    pub fn whose(&self) -> Option<Whose> {
        self.whose_in(self.note_tab())
    }
    pub fn unread(&self, whose: Whose) -> usize {
        self.notes_of(whose).count()
    }
    /// What the middle of the bar is for right now: what the user has turned to, or else the most urgent, and then the others in
    /// their order. The pill is there while it has something to say, and comes before all of them.
    pub fn ongoing(&self) -> Vec<Island> {
        let on = |i: &Island| match i {
            Island::Pill => self.pill() != Pill::Idle,
            Island::Music => self.track.is_some(),
            Island::InUse => !self.in_use.microphone.is_empty() || !self.in_use.camera.is_empty(),
            Island::Timer => !self.timers.is_empty(),
            Island::Work => !self.activities.is_empty() || self.working().next().is_some(),
            _ => false,
        };
        let mut all: Vec<_> = Island::MIDDLE.into_iter().filter(on).collect();
        let rest = usize::from(all.first() == Some(&Island::Pill));
        if let Some(n) = all[rest..].iter().position(|i| Some(*i) == self.front) {
            all[rest..].rotate_left(n);
        }
        all
    }
    /// Go `by` things further among what goes on. `false`: there is nothing else, or the pill has something to say.
    pub fn turn(&mut self, by: i32) -> bool {
        let all = self.ongoing();
        let can = all.len() > 1 && all[0] != Island::Pill;
        if can {
            self.front = Some(all[by.rem_euclid(all.len() as i32) as usize]);
        }
        can
    }
    /// What is over has no place to come back to.
    pub fn forget_front(&mut self) {
        let all = self.ongoing();
        self.front = self.front.filter(|i| all.contains(i));
    }
    /// What waits in circles next to the one that is there in full. What the pill says for a moment takes it in, and so does a notification
    /// on its way there: all of it goes into one piece.
    pub fn circles(&self, main: Option<Island>, alone: bool) -> Vec<Island> {
        let said = main == Some(Island::Pill) && self.news();
        if said && !alone && self.pill() == Pill::Volume && self.sinking.is_none() {
            // It changes often and says little, so they stay where they are, without the one that has made room for it.
            return self.ongoing().into_iter().skip(2).collect();
        }
        if said || self.sinking.is_some() {
            return vec![];
        }
        self.ongoing().into_iter().filter(|i| Some(*i) != main).collect()
    }
    /// Does an island have a place once the bar comes back? `body`: what had the middle when it went, which turns into what has it now.
    /// The circles of that time may have none, and would only come to go again.
    pub fn comes(&self, i: Island, body: Option<Island>, alone: bool) -> bool {
        let main = self.ongoing().first().copied();
        !i.central() || Some(i) == body || Some(i) == main || self.circles(main, alone).contains(&i)
    }
    /// The devices in use that tell how full their battery is.
    pub fn charged(&self) -> impl Iterator<Item = (&os::net::Bluetooth, u8)> {
        self.net.devices.iter().filter(|d| d.connected).filter_map(|d| Some((d, d.battery?)))
    }
    /// The list of notifications: what is in each row, the newest first.
    pub fn note_rows(&self, whose: Whose) -> Vec<Vec<&os::notify::Note>> {
        let mut out: Vec<(Chat, Vec<_>)> = vec![];
        for n in self.notes_of(whose) {
            let from = chat(n);
            match out.iter_mut().find(|r| r.0 == from) {
                Some(r) => r.1.push(n),
                None => out.push((from, vec![n])),
            }
        }
        out.into_iter().map(|r| r.1).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_timer_that_ends_first_is_on_the_bar() {
        let mut st = State::new(Config::default(), os::util::SystemLook::default());
        assert!(st.timer().is_none());
        let now = Instant::now();
        let secs = std::time::Duration::from_secs;
        for (id, s, paused) in [(1, 600, None), (2, 300, None), (3, 5, Some(secs(5)))] {
            st.timers.push(Timer { id, total: 900, ends: now + secs(s), paused, focus: false });
        }
        assert_eq!(st.timer().map(|t| t.id), Some(2));
        st.timers.retain(|t| t.paused.is_some());
        assert_eq!(st.timer().map(|t| t.id), Some(3));
    }
    #[test]
    fn what_is_done_first_comes_first() {
        let mut st = State::new(Config::default(), os::util::SystemLook::default());
        st.progress = [(1, Progress::Going(0.2)), (2, Progress::Going(0.9)), (3, Progress::Paused(0.95)), (4, Progress::Busy), (5, Progress::Going(0.5))].into();
        assert!(st.works().is_empty(), "nobody knows whose windows these are");
        st.owner = (1..5).map(|h| (h, "x".to_string())).collect();
        assert_eq!(st.works().iter().map(|w| w.window).collect::<Vec<_>>(), [2, 1, 3]);
        for args in [["Backup", ""], ["Build", "asks"], ["Upload", "95"]] {
            smooth_core::activity::hear(&mut st.activities, &smooth_core::activity::typed(&args.map(String::from), 0).unwrap(), 0);
        }
        assert_eq!(st.works().iter().map(|w| w.name.as_str()).collect::<Vec<_>>(), ["Build", "Upload", "x", "x", "x", "Backup"]);
        assert_eq!(st.ongoing(), [Island::Work]);
    }
    #[test]
    fn one_of_the_phone_only_opens_what_is_here_too() {
        let mut st = State::new(Config::default(), os::util::SystemLook::default());
        st.apps = vec![os::apps::App { id: "chat".into(), name: "Chat".into(), ..Default::default() }];
        let from = |id, app: &str| os::notify::Note {
            id,
            app: app.into(),
            aumid: format!("{}{app}", os::phone::FROM),
            title: "x".into(),
            body: String::new(),
            at: 0,
            face: None,
            lasts: Default::default(),
            offer: Default::default(),
            later: Default::default(),
            said: vec![],
        };
        let phone = smooth_core::phone::FIRST + 1;
        assert_eq!([(phone, "Chat"), (phone, "Bank"), (7, "Bank")].map(|(id, app)| st.opens(&from(id, app))), [true, false, true]);
    }
    #[test]
    fn only_notifications_wait_until_nothing_is_full_screen() {
        let mut st = State::new(Config::default(), os::util::SystemLook::default());
        let soon = Instant::now() + std::time::Duration::from_secs(60);
        assert!(!st.news() && !st.notifies(false));
        let note = |id, aumid: &str| os::notify::Note {
            id,
            app: "x".into(),
            aumid: aumid.into(),
            title: "x".into(),
            body: String::new(),
            at: 0,
            face: None,
            lasts: Default::default(),
            offer: Default::default(),
            later: Default::default(),
            said: vec![],
        };
        for n in [note(7, "chat"), note(7, ""), note(0, "tray")] {
            st.toasts.clear();
            st.toast(n, HOUR);
            assert!(st.notifies(false) && !st.notifies(true) && !st.news());
        }
        st.toasts.clear();
        st.toast(note(0, ""), HOUR);
        assert!(st.notifies(true), "Smooth's own");
        st.toasts.clear();
        st.volume_until = Some(soon);
        assert!(st.news());
        st.volume_until = None;
        st.hint = Some(Hint { shows: ' '.into(), text: "x".into(), more: String::new(), act: Act::None, until: soon });
        assert!(st.news());
    }
    #[test]
    fn the_pill_says_the_newest() {
        let mut st = State::new(Config::default(), os::util::SystemLook::default());
        let soon = Instant::now() + HOUR;
        let hint = || Hint { shows: ' '.into(), text: "x".into(), more: String::new(), act: Act::None, until: soon };
        let shot = Shot { id: 1, until: soon, away: false };
        st.say_volume(None, soon);
        assert_eq!(st.pill(), Pill::Volume);
        st.say(hint());
        assert_eq!(st.pill(), Pill::Hint);
        st.say_volume(None, soon);
        assert_eq!(st.pill(), Pill::Volume);
        st.say_shot(shot);
        assert_eq!(st.pill(), Pill::Shot);
        st.say(hint());
        assert_eq!(st.pill(), Pill::Hint);
        st.say(Hint { until: Instant::now(), ..hint() });
        assert_eq!(st.pill(), Pill::Hint, "until it is taken away, as it may get to stay longer");
        st.hint = None;
        assert_eq!(st.pill(), Pill::Shot, "back again, unlike what only said something");
        st.alarm = Some(hint());
        assert!(st.pill() == Pill::Alarm && st.news());
        st.say_volume(None, soon);
        assert_eq!(st.pill(), Pill::Volume);
        st.volume_until = None;
        assert_eq!(st.pill(), Pill::Alarm, "it goes on until it is stopped");
    }
    #[test]
    fn a_notification_on_its_way_takes_the_circles_in() {
        let mut st = State::new(Config::default(), os::util::SystemLook::default());
        st.in_use.camera = vec!["x".into()];
        st.timers = vec![Timer { id: 1, total: 60, ends: Instant::now() + HOUR, paused: None, focus: false }];
        assert_eq!(st.circles(Some(Island::InUse), false), [Island::Timer]);
        st.say_volume(None, Instant::now() + HOUR);
        assert_eq!(st.circles(Some(Island::Pill), false), [Island::Timer], "the volume leaves them alone");
        assert!(st.circles(Some(Island::Pill), true).is_empty(), "but does not bring them along");
        let comes = |st: &State, alone| [Island::InUse, Island::Timer, Island::Apps].map(|i| st.comes(i, Some(Island::InUse), alone));
        assert_eq!((comes(&st, true), comes(&st, false)), ([true, false, true], [true; 3]), "a hidden one stays where it is");
        st.volume_until = None;
        st.sinking = Some(Instant::now() + HOUR);
        assert!(st.circles(Some(Island::InUse), false).is_empty());
    }
    #[test]
    fn a_notification_without_a_place_waits_for_one() {
        let mut st = State::new(Config::default(), os::util::SystemLook::default());
        for id in 1..=MOST as u32 + 1 {
            let note = os::notify::Note {
                id,
                app: "x".into(),
                aumid: "x".into(),
                title: "x".into(),
                body: String::new(),
                at: 0,
                face: None,
                lasts: Default::default(),
                offer: Default::default(),
                later: Default::default(),
                said: vec![],
            };
            st.toast(note, HOUR);
        }
        let (first, last) = (st.toasts[0].key, st.toasts[MOST].key);
        assert!(st.told().len() == MOST && st.told().iter().all(|t| t.key != last));
        let over = Instant::now();
        st.toasts.iter_mut().for_each(|t| t.until = over);
        st.keep_toasts(|t| t.key != first);
        assert_eq!(st.told().last().map(|t| t.key), Some(last));
        assert!(st.toasts[MOST - 1].until > over + HOUR / 2 && st.toasts[0].until == over, "only the time of the last one starts now");
    }
    #[test]
    fn a_second_screen_shows_what_is_on_it() {
        let mut st = State::new(Config::default(), os::util::SystemLook::default());
        st.main = 1;
        for (hwnd, id, monitor) in [(10, "a", 1), (11, "a", 2), (12, "b", 1)] {
            st.wins.push(os::wins::Win { hwnd, title: "x".into(), aumid: id.into(), exe: String::new(), pid: 1, minimized: false, monitor });
            st.owner.insert(hwnd, id.into());
        }
        let task = |id: &str, windows: &[isize], pinned| Task { id: id.into(), windows: windows.to_vec(), pinned };
        st.tasks = vec![task("pin", &[], true), task("a", &[10, 11], false), task("b", &[12], false)];
        let shown = |st: &State, m| st.tasks_on(m).iter().map(|t| format!("{}{}", t.id, t.windows.len())).collect::<Vec<_>>().join(" ");
        let windows = |st: &State, id, m| st.windows_on(id, m).iter().map(|w| w.hwnd).collect::<Vec<_>>();
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "pin0 a2 b1".into()));
        st.cfg.bar.apps_on = AppsOn::MainAndOwn;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "a1".into()));
        assert_eq!((windows(&st, "a", 1), windows(&st, "a", 2)), (vec![10, 11], vec![11]));
        assert_eq!(windows(&st, "b", 2), [12], "better the one elsewhere than a second one");
        st.cfg.bar.apps_on = AppsOn::Own;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a1 b1".into(), "a1".into()));
        // With a single bar nothing may go missing.
        st.cfg.bar.all_screens = false;
        assert_eq!(shown(&st, 1), "pin0 a2 b1");
    }
    #[test]
    fn a_chat_with_much_to_say_takes_one_row() {
        let mut st = State::new(Config::default(), os::util::SystemLook::default());
        let note = |id, app: &str, aumid: &str, title: &str| os::notify::Note {
            id,
            app: app.into(),
            aumid: aumid.into(),
            title: title.into(),
            body: String::new(),
            at: 0,
            face: None,
            lasts: Default::default(),
            offer: Default::default(),
            later: Default::default(),
            said: vec![],
        };
        st.notes = vec![note(5, "Chat", "chat", "Ann"), note(4, "Mail", "", "Ann"), note(3, "Chat", "chat", "Bob"), note(2, "Chat", "chat", "Ann"), note(1, "Other", "", "")];
        let mut theirs = note(smooth_core::phone::FIRST + 1, "Chat", "phone:Chat", "Ann");
        theirs.at += 1;
        let rows: Vec<Vec<u32>> = st.note_rows(Whose::Pc).iter().map(|r| r.iter().map(|n| n.id).collect()).collect();
        st.notes.push(theirs);
        assert_eq!([Whose::Phone, Whose::Pc].map(|w| st.note_rows(w).len()), [1, rows.len()], "the phone has a list of its own as well");
        assert_eq!(st.note_tab(), Tab::Notes);
        st.notes_tab = Tab::Phone;
        assert_eq!(st.note_tab(), Tab::Phone);
        st.notes.retain(|n| !n.from_phone());
        assert_eq!(st.note_tab(), Tab::Notes, "there are no others");
        st.phone = Some(("Galaxy".into(), (64, true)));
        assert_eq!(st.note_tab(), Tab::Phone, "its battery is there");
        st.show_notes();
        assert_eq!(st.note_tab(), Tab::Notes, "but it opens where there are some");
        (st.phone, st.notes_tab) = (None, Tab::Stash);
        assert_eq!((st.note_tab(), st.note_tabs()), (Tab::Notes, vec![Tab::Notes]), "an empty stash is not there");
        st.stash.push(smooth_core::stash::StashKind::Text("a".into()), 0, None);
        assert_eq!((st.whose(), st.note_tabs()), (None, vec![Tab::Notes, Tab::Stash]));
        assert_eq!(rows, [vec![5, 2], vec![4], vec![3], vec![1]]);
    }
    #[test]
    fn the_wheel_changes_levels_but_no_song() {
        let mut st = State::new(Config::default(), os::util::SystemLook::default());
        (st.sound.volume, st.sound.muted) = (0.4, true);
        assert_eq!(st.level(&Slide::Volume), Some((0.4, true)));
        assert_eq!(st.level(&Slide::Brightness(1)), None, "a screen that cannot");
        st.screens.push(os::power::Screen { monitor: 1, level: 0.5 });
        assert_eq!(st.level(&Slide::Brightness(1)), Some((0.5, false)));
        assert_eq!((st.level(&Slide::Player(1)), st.level(&Slide::Tint)), (None, None));
    }
    #[test]
    fn the_wheel_goes_round_what_goes_on() {
        let mut st = State::new(Config::default(), os::util::SystemLook::default());
        assert!(!st.turn(1), "nothing goes on");
        st.in_use.microphone = vec!["chat".into()];
        assert!(!st.turn(1) && st.ongoing() == [Island::InUse]);
        st.timers = vec![Timer { id: 1, total: 60, ends: Instant::now() + HOUR, paused: None, focus: false }];
        st.owner = [(1, "x".to_string())].into();
        st.progress = [(1, Progress::Going(0.5))].into();
        assert!(st.turn(1) && st.ongoing() == [Island::Timer, Island::Work, Island::InUse]);
        assert!(st.turn(-2) && st.ongoing() == [Island::Work, Island::InUse, Island::Timer]);
        // The news come first, and nothing turns meanwhile.
        st.volume_until = Some(Instant::now() + HOUR);
        assert!(!st.turn(1) && st.ongoing() == [Island::Pill, Island::Work, Island::InUse, Island::Timer]);
        st.volume_until = None;
        st.progress.clear();
        st.forget_front();
        assert!(st.front.is_none() && st.ongoing() == [Island::InUse, Island::Timer]);
    }
}
