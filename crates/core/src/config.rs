//! Settings. One TOML file; anything missing or wrong falls back to its default.
use crate::color::Color;
use crate::feeds::Town;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

macro_rules! choice {
    ($(#[$m:meta])* $n:ident { $($v:ident),+ }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $n { #[default] $($v),+ }
        impl $n { pub const ALL: &'static [$n] = &[$($n::$v),+]; }
    };
}

choice!(Edge { Bottom, Top });
choice!(
    /// Which open apps the bar of a screen shows, when there is one on every screen. `MainAndOwn`: all of them on the
    /// main one, elsewhere those with a window there. `Own`: on each those with a window there; pins stay on the main one.
    AppsOn { Everywhere, MainAndOwn, Own }
);
choice!(
    /// When the bar leaves by itself.
    Hide { Never, Covered, Always }
);
choice!(
    /// Which limit of an account stands for all of them.
    Number { Fullest, Session, Week }
);
choice!(
    /// What the numbers and rings of the AI limits stand for.
    Count { Left, Used }
);
choice!(
    /// How much of the AI limits the bar shows: only rings, one inside the other, or also words.
    Detail { Rings, Numbers, Names }
);
choice!(
    /// Where an AI account is shown.
    Seat { Bar, Panel, Hidden }
);
choice!(
    /// What the system island tells of the disk: the space that is left, or how busy the drive is.
    DiskShows { Free, Activity }
);
choice!(Glass { Live, Wallpaper, Solid });
choice!(Theme { Dark, Light, Auto });
choice!(MotionSpeed { Normal, Relaxed, Snappy });
choice!(Lang { Auto, En, Es });
choice!(Size { Normal, Small, Large, Larger });
choice!(
    /// The parts of the home panel, from the top: who uses the microphone or the camera, and the calendar.
    Card { Lists, Calendar }
);
choice!(
    /// The lists of the panel of the notifications.
    Tab { Notes, Phone, Stash }
);
choice!(
    /// The tiles of the quick settings.
    Switch { Network, Bluetooth, Airplane, Project, Cast, Power, Quiet, Microphone, Timer }
);

impl Size {
    pub fn factor(self) -> f32 {
        match self {
            Size::Small => 0.88,
            Size::Normal => 1.0,
            Size::Large => 1.14,
            Size::Larger => 1.3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Island {
    Status,
    /// The volume, a screenshot: whatever has something to say for a moment.
    Pill,
    /// Only there while something plays or could go on playing.
    Music,
    /// Only there while one runs.
    Timer,
    /// Only there while a program listens or watches.
    InUse,
    /// Only there while a program copies, downloads or does something else of which it says how far it is.
    Work,
    /// Drives on a USB port. Only there while one is.
    Drives,
    /// Only there while some are in the list.
    Notes,
    Apps,
    /// Processor, memory and disks, which used to have an island each.
    #[serde(alias = "memory", alias = "cpu", alias = "disk")]
    System,
    Network,
    Ai,
    /// Wireless devices and how full their batteries are. Only there while one is connected.
    Batteries,
}

impl Island {
    pub const ALL: &'static [Island] = &[
        Island::Status,
        Island::Music,
        Island::Pill,
        Island::InUse,
        Island::Timer,
        Island::Work,
        Island::Drives,
        Island::Notes,
        Island::Apps,
        Island::System,
        Island::Network,
        Island::Ai,
        Island::Batteries,
    ];
    /// What shares the middle of the bar, the most urgent first: what is going on, while the others tell what there is. In the order of the bar the pill stands for all of them.
    pub const MIDDLE: [Island; 5] = [Island::Pill, Island::Music, Island::InUse, Island::Timer, Island::Work];
    pub fn central(self) -> bool {
        Island::MIDDLE.contains(&self)
    }
    /// These are the bar itself; the rest can be switched off.
    pub fn fixed(self) -> bool {
        self.central() || matches!(self, Island::Apps | Island::Status)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub look: Look,
    pub bar: Bar,
    pub home: Home,
    pub quick: QuickCfg,
    pub weather: WeatherCfg,
    pub search: SearchCfg,
    pub alerts: Alerts,
    pub ai: Ai,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub language: Lang,
    pub name: String,
    pub size: Size,
    pub replace_taskbar: bool,
    pub win_key: bool,
    pub media_keys: bool,
    pub welcomed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: Theme,
    pub glass: Glass,
    /// 0.3 (clear) – 0.95 (nearly solid).
    pub tint: f32,
    /// `#rrggbb`; empty follows the wallpaper.
    pub accent: String,
    pub font: String,
    pub speed: MotionSpeed,
    pub marquee: bool,
    pub album_colour: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub edge: Edge,
    pub order: Vec<Island>,
    pub all_screens: bool,
    /// Only with a bar on every screen.
    pub apps_on: AppsOn,
    pub hide: Hide,
    /// Only while the bar never hides.
    pub reserve_space: bool,
    /// App icon size in device-independent pixels.
    pub icon_size: f32,
    pub magnify: bool,
    pub labels: bool,
    pub disk: DiskShows,
    /// App ids. `None` until the first change: then the taskbar's own pins are used.
    pub pins: Option<Vec<String>>,
    pub start_pins: Option<Vec<String>>,
    /// Persistent notification icon identities, in the order they were pinned.
    pub tray_pins: Vec<String>,
    /// All tray icons are on the bar, pinned or not.
    pub all_tray: bool,
    /// A button after the clock that hides all windows, and brings them back.
    pub show_desktop: bool,
}

impl Bar {
    /// The clock and the others go to the left of the pill, the apps to the right, unless something is on either side.
    fn part(&mut self) {
        if [self.order.first(), self.order.last()].contains(&Some(&Island::Pill)) {
            self.order.retain(|i| !matches!(i, Island::Pill | Island::Apps));
            self.order.extend([Island::Pill, Island::Apps]);
        }
    }
    /// Put these next to the clock, the first one nearest, on its far side from the pill: they come and go, and it stays where it is.
    fn beside_clock(&mut self, new: &[Island]) {
        self.order.retain(|i| !new.contains(i));
        let at = |i: Island| self.order.iter().position(|x| *x == i).unwrap_or(0);
        let (clock, pill) = (at(Island::Status), at(Island::Pill));
        for (n, i) in new.iter().enumerate() {
            self.order.insert(if clock > pill { clock + 1 + n } else { clock }, *i);
        }
    }
    pub fn toggle_tray_pin(&mut self, key: &str) {
        if self.tray_pins.iter().any(|k| k == key) {
            self.tray_pins.retain(|k| k != key);
        } else {
            self.tray_pins.push(key.to_owned());
        }
    }
}

impl Bar {
    pub const ICON_SIZE_MIN: f32 = 16.0;
    pub const ICON_SIZE_MAX: f32 = 32.0;
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub stash: bool,
    pub calendar: bool,
    /// All of them, in the order the user gave them.
    pub cards: Vec<Card>,
    /// Under a name of its own since notifications come first: the order from before was hardly ever chosen by anybody.
    #[serde(rename = "lists")]
    pub tabs: Vec<Tab>,
}

/// The tiles of the quick settings, in the order the user gave them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickCfg {
    pub tiles: Vec<Switch>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherCfg {
    pub town: Option<Town>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchCfg {
    pub files: bool,
    /// Every app below the pins in Start; without it the search still finds them.
    pub all_apps: bool,
    /// Start has the pins of the Start menu of Windows instead of `bar.start_pins`.
    pub windows_pins: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    /// Smooth shows notifications, instead of Windows. They were in the pill once.
    pub in_pill: bool,
    /// Screenshots wait in the pill for a moment, to be dragged somewhere.
    pub shots: bool,
    /// Those of the phone too, if the app for it is there.
    pub phone: bool,
    pub muted: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ai {
    /// Read what T3 Code knows.
    pub t3: bool,
    pub number: Number,
    pub count: Count,
    pub detail: Detail,
    pub warn: bool,
    /// By account. For the others see `usage::seats`.
    pub accounts: BTreeMap<String, Seat>,
}

impl Default for General {
    fn default() -> Self {
        Self { language: Lang::Auto, name: String::new(), size: Size::Normal, replace_taskbar: true, win_key: true, media_keys: true, welcomed: false }
    }
}
impl Default for Look {
    fn default() -> Self {
        Self { theme: Theme::Auto, glass: Glass::Live, tint: 0.62, accent: String::new(), font: String::new(), speed: MotionSpeed::Normal, marquee: true, album_colour: true }
    }
}
impl Default for Bar {
    fn default() -> Self {
        use Island::*;
        Self {
            edge: Edge::Bottom,
            order: vec![System, Drives, Notes, Status, Pill, Apps, Ai],
            all_screens: true,
            apps_on: AppsOn::Everywhere,
            hide: Hide::Never,
            reserve_space: true,
            icon_size: 26.0,
            magnify: true,
            labels: true,
            disk: DiskShows::Free,
            pins: None,
            start_pins: None,
            tray_pins: vec![],
            all_tray: false,
            show_desktop: false,
        }
    }
}
impl Default for Home {
    fn default() -> Self {
        Self { stash: true, calendar: true, cards: Card::ALL.to_vec(), tabs: Tab::ALL.to_vec() }
    }
}
impl Default for QuickCfg {
    fn default() -> Self {
        Self { tiles: Switch::ALL.to_vec() }
    }
}
impl Default for SearchCfg {
    fn default() -> Self {
        Self { files: true, all_apps: true, windows_pins: true }
    }
}
impl Default for Alerts {
    fn default() -> Self {
        Self { in_pill: true, shots: true, phone: false, muted: vec![] }
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self { t3: true, number: Number::Fullest, count: Count::Left, detail: Detail::Rings, warn: true, accounts: BTreeMap::new() }
    }
}
impl Ai {
    /// What to show for a limit of which this share, 0–1, is used.
    pub fn shown(&self, used: f32) -> f32 {
        match self.count {
            Count::Left => 1.0 - used,
            Count::Used => used,
        }
    }
}
/// Each of them once: first the ones that are there, in their order, then the missing ones.
fn complete<T: Copy + PartialEq>(v: &mut Vec<T>, all: &[T]) {
    for x in std::mem::take(v).into_iter().chain(all.iter().copied()) {
        if !v.contains(&x) {
            v.push(x);
        }
    }
}
impl Config {
    /// One bad value must not throw away the whole file, so each section is read on its own.
    pub fn parse(text: &str) -> Config {
        let Ok(t) = text.parse::<toml::Table>() else { return Config::default() };
        fn section<T: for<'a> Deserialize<'a> + Default + Serialize>(t: &toml::Table, k: &str) -> T {
            let Some(v) = t.get(k) else { return T::default() };
            if let Ok(x) = v.clone().try_into() {
                return x;
            }
            // Drop the keys that do not parse, and what is not known in a list, keep the rest.
            let mut good = toml::Table::new();
            for (key, val) in v.as_table().into_iter().flatten() {
                let fits = |val: &toml::Value| {
                    let mut one = toml::Table::new();
                    one.insert(key.clone(), val.clone());
                    toml::Value::Table(one).try_into::<T>().is_ok()
                };
                let mut val = val.clone();
                if let Some(list) = val.as_array_mut() {
                    list.retain(|x| fits(&toml::Value::Array(vec![x.clone()])));
                }
                if fits(&val) {
                    good.insert(key.clone(), val);
                }
            }
            toml::Value::Table(good).try_into().unwrap_or_default()
        }
        let mut c = Config {
            general: section(&t, "general"),
            look: section(&t, "look"),
            bar: section(&t, "bar"),
            home: section(&t, "home"),
            quick: section(&t, "quick"),
            weather: section(&t, "weather"),
            search: section(&t, "search"),
            alerts: section(&t, "alerts"),
            ai: section(&t, "ai"),
        };
        let order = t.get("bar").and_then(|b| b.get("order")?.as_array());
        let had = |name: &str| order.is_some_and(|o| o.iter().any(|i| i.as_str() == Some(name)));
        // They had a place in the order once.
        c.bar.show_desktop |= had("show-desktop");
        c.repair();
        // Once these were in the middle, and only the batteries could be switched off.
        if let Some(on) = t.get("bar").and_then(|b| b.get("batteries")?.as_bool()) {
            let all = [Island::Batteries, Island::Notes, Island::Drives];
            c.bar.beside_clock(&all[usize::from(!on)..]);
        }
        if had("music") {
            c.bar.part();
        }
        c
    }
    pub fn repair(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.bar.order.retain(|i| seen.insert(*i) && (*i == Island::Pill || !i.central()));
        for (must, at) in [(Island::Pill, self.bar.order.len() / 2), (Island::Status, 0), (Island::Apps, usize::MAX)] {
            if !self.bar.order.contains(&must) {
                self.bar.order.insert(at.min(self.bar.order.len()), must);
            }
        }
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.3, 0.95) } else { 0.62 };
        self.bar.icon_size = if self.bar.icon_size.is_finite() { self.bar.icon_size.clamp(Bar::ICON_SIZE_MIN, Bar::ICON_SIZE_MAX).round() } else { 26.0 };
        if !matches!(self.look.accent.as_str(), "" | "windows") && Color::parse(&self.look.accent).is_none() {
            self.look.accent.clear();
        }
        complete(&mut self.home.cards, Card::ALL);
        complete(&mut self.home.tabs, Tab::ALL);
        complete(&mut self.quick.tiles, Switch::ALL);
    }
    pub fn load(path: &Path) -> Config {
        let Some(t) = crate::store::read(path) else { return Config::default() };
        if t.parse::<toml::Table>().is_err() {
            // A slip made by hand would otherwise be lost for good with the next change.
            let _ = std::fs::copy(path, path.with_extension("broken.toml"));
        }
        Config::parse(&t)
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::store::write_atomic(path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.weather.town = Some(Town { name: "Łódź".into(), region: "PL".into(), lat: 51.7, lon: 19.4 });
        c.bar.pins = Some(vec!["a".into()]);
        c.bar.magnify = false;
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }

    #[test]
    fn tray_pins_keep_their_order() {
        let mut c = Config::default();
        assert!(c.bar.tray_pins.is_empty() && !c.bar.all_tray);
        c.bar.toggle_tray_pin("app:chat:1");
        c.bar.toggle_tray_pin("guid:2222");
        assert_eq!(c.bar.tray_pins, ["app:chat:1", "guid:2222"]);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.tray_pins, ["guid:2222"]);
    }
    #[test]
    fn one_bad_value_costs_one_value() {
        let c = Config::parse("[look]\ntint = \"lots\"\nglass = \"solid\"\n[general]\nname = \"Ola\"\nsize = \"gigantic\"\n[bar]\norder = [\"cpu\", \"cpu\"]\n");
        assert_eq!((c.look.glass, c.look.tint, c.general.name.as_str(), c.general.size), (Glass::Solid, 0.62, "Ola", Size::Normal));
        for must in [Island::Pill, Island::Apps, Island::Status] {
            assert_eq!(c.bar.order.iter().filter(|i| **i == must).count(), 1);
        }
        assert_eq!(Config::parse("not toml ["), Config::default());
    }
    #[test]
    fn every_tile_has_exactly_one_place() {
        let c = Config::parse("[home]\ncards = [\"calendar\", \"calendar\"]\nlists = [\"stash\"]\ntabs = [\"stash\", \"notes\"]\n[quick]\nwide = [\"sound\"]\ntiles = [\"cast\", \"night-light\"]\n");
        assert_eq!(c.home.cards, [Card::Calendar, Card::Lists]);
        assert_eq!(c.home.tabs, [Tab::Stash, Tab::Notes, Tab::Phone]);
        assert_eq!(Config::parse("[home]\ntabs = [\"stash\", \"notes\"]\n").home.tabs, Tab::ALL, "the old order is gone");
        assert_eq!((c.quick.tiles[0], c.quick.tiles[1], c.quick.tiles.len()), (Switch::Cast, Switch::Network, Switch::ALL.len()));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn settings_that_are_gone_do_no_harm() {
        let c = Config::parse("[home]\ntimer = false\ncards = [\"timer\", \"calendar\"]\nmedia = false\ntodo = false\ncalendar = false\n[search]\nengine = \"bing\"\nrecent = false\n");
        assert_eq!((c.home.calendar, c.search.files), (false, true));
        assert_eq!(c.home.cards, [Card::Calendar, Card::Lists]);
        // An island that is gone does not take the arrangement of the others with it.
        let c = Config::parse(
            "[bar]\norder = [\"github\", \"cpu\", \"notes\", \"apps\", \"pill\", \"tray\", \"status\"]\nall_tray = true\n[alerts]\nagents = \"all\"\nseconds = 9\n[feeds]\ngithub = \"ada\"\n",
        );
        assert!(c.bar.all_tray);
        assert_eq!(c.bar.order, [Island::System, Island::Notes, Island::Apps, Island::Pill, Island::Status]);
    }
    #[test]
    fn the_pill_gets_the_middle_once() {
        let order = |s: &str| Config::parse(&format!("[bar]\norder = [{s}]\n")).bar.order;
        let one_side = r#""music", "apps", "status", "timer", "pill""#;
        assert_eq!(order(one_side), [Island::Status, Island::Pill, Island::Apps]);
        assert_eq!(order(r#""apps", "music", "pill", "timer", "status""#), [Island::Apps, Island::Pill, Island::Status], "somebody has parted them");
        assert_eq!(order(r#""status", "apps", "pill""#), [Island::Status, Island::Apps, Island::Pill], "it was put there since");
    }
    #[test]
    fn what_had_a_place_in_the_order_is_still_there() {
        let c = Config::parse("[bar]\norder = [\"status\", \"show-desktop\", \"batteries\"]\n").bar;
        assert!(c.show_desktop && c.order.contains(&Island::Batteries));
        let c = Config::parse("[bar]\norder = [\"status\"]\n").bar;
        assert!(!c.show_desktop && !c.order.contains(&Island::Batteries));
    }
    #[test]
    fn what_was_in_the_middle_goes_next_to_the_clock() {
        use Island::*;
        let order = |s: &str| Config::parse(&format!("[bar]\n{s}\n")).bar.order;
        assert_eq!(order("order = [\"apps\", \"pill\", \"status\"]\nbatteries = true"), [Apps, Pill, Status, Batteries, Notes, Drives]);
        assert_eq!(order("order = [\"system\", \"status\", \"pill\", \"apps\"]\nbatteries = false"), [System, Drives, Notes, Status, Pill, Apps]);
        // Only once: whoever takes them off the bar since then is left alone.
        assert_eq!(order("order = [\"apps\", \"pill\", \"status\"]"), [Apps, Pill, Status]);
    }
    #[test]
    fn three_islands_became_one() {
        let c = Config::parse("[bar]\norder = [\"disk\", \"memory\", \"cpu\", \"apps\", \"pill\", \"status\"]\n");
        assert_eq!(c.bar.order, [Island::System, Island::Apps, Island::Pill, Island::Status]);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn limits_count_down_unless_told_otherwise() {
        let ai = |s: &str| Config::parse(s).ai;
        assert_eq!((ai("").shown(0.25), ai("[ai]\ncount = \"used\"\n").shown(0.25)), (0.75, 0.25));
    }
    #[test]
    fn a_broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("smooth-{}.toml", std::process::id()));
        std::fs::write(&p, "[look\ntint = 0.5").unwrap();
        assert_eq!(Config::load(&p), Config::default());
        let copy = p.with_extension("broken.toml");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "[look\ntint = 0.5");
        let _ = (std::fs::remove_file(p), std::fs::remove_file(copy));
    }
    #[test]
    fn values_are_clamped() {
        let c = Config::parse("[look]\ntint = 9.0\naccent = \"red\"\n");
        assert_eq!((c.look.tint, c.look.accent.as_str()), (0.95, ""));
        assert_eq!(Config::parse("[look]\naccent = \"windows\"\n").look.accent, "windows");
    }
}
