//! The bar: the islands and the pill at rest.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::Align;
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Ai, Count, Detail, DiskShows, Island};
use smooth_core::date::{countdown, minutes, Date};
use smooth_core::feeds::Sky;
use smooth_core::i18n::{plural, tr, weekday_short};
use smooth_core::tasks::Progress;
use smooth_core::toast::Offer;
use smooth_core::{rect, Rect};
use std::rc::Rc;

/// Every island is as tall as the others, the pill included.
pub const H: f32 = 40.0;
/// How tall the pill is for as long as it tells what has just happened.
const TALL: f32 = 60.0;
pub const SLOT: f32 = 42.0;
/// How wide the bar below an app is that shows how far something is.
const FAR: f32 = 28.0;
/// What is before the first button of the clock's island, and after the last.
const END: f32 = 6.0;
/// What is before the first word of an island and after the last: as much as above and below its capitals. Between a sign
/// and the words there is `space::GAP`.
const EDGE: f32 = 15.0;
/// How large the sign is with which the pill begins.
const SIGN: f32 = space::GLYPH;
/// The button for the desktop is the end of its island, so that what is before it is hardly further from there than without.
const DESKTOP: f32 = 12.0;
/// How far the buttons of a notification are from its edge.
const AROUND: f32 = 14.0;
/// How wide it is at least when it can be answered.
const REPLY: f32 = 360.0;
/// How tall a notification is, without its buttons.
const TOAST: f32 = 62.0;
/// How tall the number is that says how much is in the stash.
const BUBBLE: f32 = 18.0;
/// The sprite of the mark, among those of the apps.
const START: &str = "start:";
/// The picture of what has just happened, such as a screenshot.
const SHOT_H: f32 = 44.0;
/// How much the pill grows on either side, and in height, for what is right there to be kept.
const WIDER: f32 = 32.0;
const TALLER: f32 = 16.0;
pub const SHOT_ROUND: f32 = SHOT_H * space::ICON;
/// How far the cover of another player looks out from behind.
const PEEK: f32 = 16.0;

/// Lays things out from left to right. Without a painter it only measures.
struct Flow<'u, 'a, 'p> {
    ui: Option<&'u mut Ui<'a, 'p>>,
    sh: &'u Shared,
    c: Palette,
    x: f32,
    h: f32,
}
impl<'a, 'p> Flow<'_, 'a, 'p> {
    fn add(&mut self, w: f32, f: impl FnOnce(&mut Ui<'a, 'p>, Rect)) {
        let r = rect(self.x, 0.0, w, self.h);
        if let Some(ui) = &mut self.ui {
            f(ui, r);
        }
        self.x += w;
    }
    /// What is before a picture, a ring or a button at an end, and after it: as much as above and below it.
    fn lead(&mut self, wide: f32) {
        self.gap((self.h - wide) / 2.0);
    }
    fn gap(&mut self, w: f32) {
        self.x += w;
    }
    fn text(&mut self, s: &str, size: f32, weight: u16, col: Color) {
        self.sized(s, s, size, weight, col);
    }
    /// Text in the space `like` would take, so that the island does not twitch with every digit.
    fn sized(&mut self, s: &str, like: &str, size: f32, weight: u16, col: Color) {
        let w = self.sh.measure(s, size, weight, None).0.max(self.sh.measure(like, size, weight, None).0).ceil() + 1.0;
        self.add(w, |ui, r| ui.text(s, r, size, weight, col));
    }
    /// A sign in as much room as is seen of it: some are half as wide as others, and what is between them is to be the same.
    fn icon(&mut self, glyph: char, size: f32, col: Color) {
        let (more, whole) = Ui::drawn(glyph);
        let (w, off) = self.sh.ink(whole, size * more);
        self.add(w.ceil(), |ui, r| ui.glyph(glyph, r.offset(-off, 0.0), size, col));
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> (f32, f32) {
    if circle(ctx, i) {
        return (H, H);
    }
    let h = if i == Island::Pill && matches!(st.pill(), Pill::Hint | Pill::Alarm | Pill::Shot) { TALL } else { H };
    let mut f = Flow { ui: None, sh, c: st.pal, x: 0.0, h };
    island(&mut f, st, ctx, i);
    let open = opens(st, i);
    (f.x.ceil() + 2.0 * WIDER * open, h + TALLER * open)
}
/// How far the pill opens up for what is dragged towards it.
fn opens(st: &State, i: Island) -> f32 {
    st.catching.filter(|_| i == Island::Pill).map_or(0.0, |c| c.open)
}
/// Something else has the middle, so this one is only a circle. The batteries never are, or one could not see all of them.
pub fn circle(ctx: Ctx, i: Island) -> bool {
    i.central() && i != Island::Batteries && ctx.main.is_some_and(|m| m != i)
}
/// The second circle stands for all that is left, if there is more: what that is.
pub fn more(st: &State, ctx: Ctx, i: Island) -> Option<Vec<Island>> {
    let all = st.circles(ctx.main);
    (circle(ctx, i) && all.len() > 2 && all[1] == i).then(|| all[1..].to_vec())
}
/// One of those in the menu that lists them: its sign, and what its circle would say and do.
pub(super) fn waiting(st: &State, ctx: Ctx, i: Island) -> Option<(char, String, Act)> {
    let (says, act) = whole(st, Ctx { main: None, ..ctx }, i)?;
    let glyph = match i {
        Island::Music => g::MUSIC,
        Island::InUse => super::home::uses(st).first()?.0,
        Island::Timer => g::TIMER,
        Island::Drives => g::USB,
        Island::Notes => g::BELL,
        _ => g::SPEED,
    };
    Some((glyph, says, act))
}
fn note_height(t: &Toast) -> f32 {
    TOAST + offer_height(&t.note.offer)
}
/// How much taller a notification is for its field and buttons.
pub(super) fn offer_height(o: &Offer) -> f32 {
    let rows = o.field.is_some() as u8 + !o.buttons.is_empty() as u8;
    rows as f32 * (space::BUTTON + space::SIDE) + if rows > 0 { space::ROW - space::SIDE } else { 0.0 }
}
/// The field, and below it the buttons: side by side and equally wide, as Windows has them.
pub(super) fn offer(ui: &mut Ui, mut a: Rect, o: &Offer, f: Field, press: impl Fn(String) -> Act) {
    if let Some(hint) = &o.field {
        let mut r = a.cut_top(space::BUTTON);
        if let Some(s) = o.send.as_ref().filter(|s| !s.is_empty()) {
            let w = ui.p.measure(s, font::BODY, 600).clamp(40.0, 110.0).ceil() + 28.0;
            ui.button(r.cut_right(w), None, s, Kind::Primary, Act::Submit(f));
            r.cut_right(space::SIDE);
        }
        ui.field(r, f, hint, None, font::BODY);
        a.cut_top(space::SIDE);
    }
    if !o.buttons.is_empty() {
        for (r, b) in a.cut_top(space::BUTTON).columns(o.buttons.len(), space::SIDE).into_iter().zip(&o.buttons) {
            ui.button(r, None, b, Kind::Normal, press(b.clone()));
        }
    }
}
pub fn note_size(st: &State, sh: &Shared, t: &Toast) -> (f32, f32) {
    let mut f = Flow { ui: None, sh, c: st.pal, x: 0.0, h: TOAST };
    note(&mut f, t);
    (f.x.ceil(), note_height(t))
}
/// A notification, below the bar.
pub fn draw_note(ui: &mut Ui, key: u32) {
    let Some(t) = ui.st.told_by(key) else { return };
    let (a, c) = (ui.p.area(), ui.c);
    note_spot(ui, a, &t.note, &t.note.body, super::radius(&What::Note(key), a.h));
    let sh = ui.p.shared();
    note(&mut Flow { ui: Some(ui), sh, c, x: 0.0, h: TOAST }, t);
}
/// All of a notification can be clicked, if that leads anywhere.
pub(super) fn note_spot(ui: &mut Ui, r: Rect, n: &smooth_platform::notify::Note, says: &str, round: f32) {
    let opens = ui.st.opens(n);
    let s = ui.spot(r, &format!("{}: {}. {says}", n.app, n.title), round, if opens { Act::NoteOpen(n.id) } else { Act::None });
    if !opens {
        s.glow = None;
    }
}
pub fn draw(ui: &mut Ui, i: Island) {
    let (st, ctx, c, h) = (ui.st, ui.ctx, ui.c, ui.p.area().h);
    let sh = ui.p.shared();
    if let Some(whole) = whole(st, ctx, i) {
        let a = ui.p.area();
        let s = ui.spot(a, &whole.0, super::radius(&What::Island(i), a.h), whole.1);
        s.detail = detail(st, i);
        s.take = match st.pill() {
            Pill::Shot if i == Island::Pill => st.shot.map(|s| Take::Kept(s.id)),
            Pill::Hint if i == Island::Pill => st.hint.as_ref().and_then(|h| if let Shows::File(p) = &h.shows { Some(Take::File(p.clone())) } else { None }),
            _ => None,
        };
        // Without words on it, or without all of them, it says them when pointed at.
        s.tip = match i {
            Island::Work | Island::Drives => Some(s.detail.clone()),
            _ if circle(ctx, i) || i == Island::InUse => Some(s.label.clone()),
            Island::System | Island::Batteries => Some(s.detail.clone()),
            Island::Ai if st.cfg.ai.detail != Detail::Names => Some(s.detail.clone()),
            Island::Music if music(&mut Flow { ui: None, sh, c, x: 0.0, h }, st) => Some(s.label.clone()),
            _ => None,
        };
    }
    // In the middle of the place it has made.
    let x = (WIDER * opens(st, i)).round();
    island(&mut Flow { ui: Some(ui), sh, c, x, h }, st, ctx, i);
}

/// What the icons in the corner stand for.
fn net_says(st: &State) -> String {
    let n = &st.net;
    if n.name.is_empty() {
        tr("Not connected").into()
    } else if n.online {
        n.name.clone()
    } else {
        format!("{} · {}", n.name, tr("No internet"))
    }
}
fn sound_says(st: &State) -> String {
    let s = &st.sound;
    let name = s.devices.iter().find(|d| d.id == s.device).map_or(tr("Sound"), |d| d.name.as_str());
    if s.muted {
        format!("{name} · {}", tr("Muted"))
    } else {
        format!("{name}: {}", percent(s.volume))
    }
}
/// What has a sign on the bar only while it is on: the sign, what it stands for, and its menu.
fn switched(st: &State) -> Vec<(char, String, Menu)> {
    let devices: Vec<&str> = st.net.devices.iter().filter(|d| d.connected).map(|d| d.name.as_str()).collect();
    let bluetooth = if devices.is_empty() { "Bluetooth".to_string() } else { devices.join(", ") };
    let all = [
        (st.net.bluetooth == Some(true), g::BLUETOOTH, bluetooth, Menu::bluetooth()),
        (!st.sound.input.is_empty() && st.sound.input_muted, g::MIC_OFF, tr("Microphone muted").to_string(), Menu::sound()),
        (st.quiet, g::FOCUS, tr("Do not disturb").to_string(), Menu::notifications()),
    ];
    all.into_iter().filter(|s| s.0).map(|(_, glyph, says, menu)| (glyph, says, menu)).collect()
}
fn battery_says(st: &State) -> String {
    let text = super::quick::foot(st).map_or(String::new(), |f| f.1);
    if st.battery.as_ref().is_some_and(|b| b.charging) {
        format!("{text} · {}", tr("Charging"))
    } else {
        text
    }
}
fn weather_says(st: &State, w: &smooth_core::feeds::Weather) -> String {
    let town = st.cfg.weather.town.as_ref().map_or(String::new(), |t| format!("{}: ", t.name));
    format!("{town}{} · {} {}", super::widgets::sky_name(w.sky), tr("Feels like"), degrees(st, w.feels))
}
/// Shares a button out among the things on it, which end at `cuts`; the last one has the rest.
fn parts(r: Rect, cuts: &[f32], says: Vec<(String, Menu)>) -> Vec<Part> {
    let mut x = r.x;
    let ends = cuts.iter().copied().chain([r.right()]);
    let place = |(end, (says, menu))| {
        let from = std::mem::replace(&mut x, end);
        Part { r: rect(from, r.y, end - from, r.h), says, menu }
    };
    ends.zip(says).map(place).collect()
}

/// What an island says, in words.
fn detail(st: &State, i: Island) -> String {
    let s = &st.stats;
    match i {
        Island::System => {
            let disk = s.disks.first().map(|d| match st.cfg.bar.disk {
                DiskShows::Free => format!(", {}: {} {}", d.letter, bytes(d.free), tr("free")),
                DiskShows::Activity => format!(", {}: {} {}", d.letter, percent(d.busy), tr("active")),
            });
            format!("{} {}, {} {}{}", tr("Processor"), percent(s.cpu), tr("Memory"), percent(memory(s)), disk.unwrap_or_default())
        }
        Island::Network => format!("{} {}, {} {}", tr("Download"), speed(s.down), tr("Upload"), speed(s.up)),
        Island::Ai => {
            let all: Vec<_> = on_bar(st).map(|(p, w)| format!("{} {}", p.name, percent(st.cfg.ai.shown(w.used / 100.0)))).collect();
            let what = if st.cfg.ai.count == Count::Left && !all.is_empty() { format!("{} ", tr("Left:")) } else { String::new() };
            what + &all.join(", ")
        }
        Island::InUse if silenced(st) => tr("Microphone muted").to_string(),
        Island::Work => st.works().iter().map(|w| format!("{} {}", w.name, w.at.map_or(w.more.clone(), percent)).trim_end().to_string()).collect::<Vec<_>>().join(", "),
        Island::Drives => st.drives.iter().map(|d| drive_name(d.letter, &d.label)).collect::<Vec<_>>().join(", "),
        Island::Batteries => st.charged().map(|(d, b)| format!("{} {b}%", d.name)).collect::<Vec<_>>().join(", "),
        _ => String::new(),
    }
}

/// Islands that are one big button: what they are called and what they open.
fn whole(st: &State, ctx: Ctx, i: Island) -> Option<(String, Act)> {
    if let Some(all) = more(st, ctx, i) {
        return Some((format!("{} {}", all.len(), tr("more")), Act::Open(What::Menu(Menu::Waiting(all)))));
    }
    let w = |s: &'static str| Some((tr(s).to_string(), Act::Toggle(What::Widget(i))));
    match i {
        Island::Pill => Some(match st.pill() {
            Pill::Shot => (tr("Screenshot").into(), Act::Open(What::Shot)),
            Pill::Idle => (tr("Home").to_string(), Act::Toggle(What::Home)),
            Pill::Catch => (tr("Stash").to_string(), Act::Toggle(What::Home)),
            Pill::Volume => (tr("Sound").to_string(), Act::Toggle(What::Quick(Quick::Sound))),
            Pill::Hint => st.hint.as_ref().map(|h| (format!("{} {}", h.text, h.more), h.act.clone()))?,
            Pill::Alarm => st.alarm.as_ref().map(|h| (format!("{} {}", h.text, h.more), h.act.clone()))?,
        }),
        Island::Music => Some((st.track.as_ref().map(|t| if t.artist.is_empty() { t.title.clone() } else { format!("{} – {}", t.title, t.artist) })?, Act::Toggle(What::Music))),
        Island::Timer => Some((if st.timer()?.focus { tr("Do not disturb") } else { tr("Timer") }.to_string(), Act::Toggle(What::Widget(i)))),
        Island::InUse => {
            let all = super::home::uses(st);
            let says = all.iter().map(|u| format!("{}: {}", u.2, u.3)).collect::<Vec<_>>().join(" · ");
            // Only a microphone can be silenced from here.
            let act = match all.first()? {
                u if u.0 == g::MIC && !st.sound.input.is_empty() => Act::MuteMicrophone(!st.sound.input_muted),
                u => Act::Open(What::Menu(u.4.clone())),
            };
            Some((says, act))
        }
        Island::Work => w("In progress"),
        Island::Drives => w("USB drives"),
        Island::Notes => w("Notifications"),
        Island::System => w("System"),
        Island::Network => w("Network"),
        Island::Ai => w("AI limits"),
        Island::Batteries => Some((tr("Device batteries").to_string(), Act::Toggle(What::Quick(Quick::Bluetooth)))),
        Island::Status | Island::Apps => None,
    }
}

/// The AI accounts on the bar, each with the limit that stands for it.
fn on_bar(st: &State) -> impl Iterator<Item = (&smooth_core::usage::Plan, smooth_core::usage::Window)> {
    let seats = smooth_core::usage::seats(&st.cfg.ai, &st.accounts);
    st.accounts.iter().zip(seats).filter(|x| x.1 == smooth_core::config::Seat::Bar).filter_map(|(p, _)| Some((p, p.main(st.cfg.ai.number, utc(st))?)))
}

/// How much of the memory is in use, 0–1.
pub fn memory(s: &smooth_platform::stats::Stats) -> f32 {
    s.mem_used as f32 / s.mem_total.max(1) as f32
}
pub fn percent(v: f32) -> String {
    format!("{}%", (v.clamp(0.0, 1.0) * 100.0).round() as u32)
}
pub fn load_color(c: &Palette, v: f32) -> Color {
    if v > 0.92 {
        c.bad
    } else if v > 0.8 {
        c.warn
    } else {
        c.text
    }
}
/// The empty part next to it. That is all there is to see of a limit with nothing left, so it has to say so.
pub fn load_track(c: &Palette, v: f32) -> Color {
    if v > 0.8 {
        load_color(c, v).alpha(0.3)
    } else {
        c.track
    }
}
/// How far a limit is used, in words.
pub fn limit(ai: &Ai, used: f32) -> String {
    let p = percent(ai.shown(used / 100.0));
    match ai.count {
        Count::Left => tr("{} left").replace("{}", &p),
        Count::Used => p,
    }
}
pub fn speed(v: f64) -> String {
    format!("{}/s", bytes(v as u64))
}

/// How busy something is: what it is called, and a number that has a colour only when it is high.
fn load(f: &mut Flow, name: &str, v: f32) {
    let c = f.c;
    f.text(name, font::BODY, 400, c.dim);
    f.gap(6.0);
    f.sized(&percent(v), "88%", font::BODY, 600, load_color(&c, v));
}

pub fn sky_glyph(s: Sky, day: bool) -> &'static str {
    match s {
        Sky::Clear if day => "☀️",
        Sky::Clear => "🌙",
        Sky::Partly if day => "⛅",
        Sky::Partly | Sky::Cloudy => "☁️",
        Sky::Fog => "🌫️",
        Sky::Rain => "🌧️",
        Sky::Snow => "🌨️",
        Sky::Storm => "⛈️",
    }
}
pub fn degrees(st: &State, t: f32) -> String {
    let t = if st.look.fahrenheit { t * 1.8 + 32.0 } else { t };
    format!("{}°", t.round() as i32)
}
pub fn net_glyph(st: &State) -> char {
    let n = &st.net;
    if n.name.is_empty() {
        g::OFFLINE
    } else if n.wireless {
        g::WIFI[n.bars.min(4) as usize]
    } else {
        g::ETHERNET
    }
}
pub fn device_glyph(d: &smooth_platform::net::Bluetooth) -> char {
    use smooth_platform::net::Kind;
    match d.kind {
        Kind::Headphones => g::HEADPHONES,
        Kind::Speaker => g::SPEAKER,
        Kind::Gamepad => g::GAMEPAD,
        Kind::Mouse => g::MOUSE,
        Kind::Keyboard => g::KEYBOARD,
        Kind::Phone => g::PHONE,
        Kind::Other => g::BLUETOOTH,
    }
}
pub fn volume_glyph(st: &State) -> char {
    let s = &st.sound;
    match (s.volume * 100.0) as u32 {
        _ if s.muted => g::MUTE,
        0 => g::VOLUME[0],
        1..=33 => g::VOLUME[1],
        34..=66 => g::VOLUME[2],
        _ => g::VOLUME[3],
    }
}
pub fn battery_glyph(b: &smooth_platform::power::Battery) -> char {
    let i = (b.percent as usize + 5) / 10;
    if b.plugged {
        g::CHARGING[i.min(10)]
    } else {
        g::BATTERY[i.min(10)]
    }
}

/// The tray icons that belong on the bar: those with a place there, and those there is no room for.
pub(super) fn tray_icons(st: &State, ctx: Ctx) -> (Vec<usize>, Vec<usize>) {
    let mut icons: Vec<usize> = st.cfg.bar.tray_pins.iter().filter_map(|key| st.tray.iter().position(|t| t.available() && t.pin_key == *key)).collect();
    if st.cfg.bar.all_tray {
        let others: Vec<usize> = (0..st.tray.len()).filter(|i| st.tray[*i].available() && !icons.contains(i)).collect();
        icons.extend(others);
    }
    let slots = ((ctx.w * 0.18 / 32.0) as usize).max(2);
    let rest = if icons.len() > slots { icons.split_off(slots - 1) } else { vec![] };
    (icons, rest)
}

fn tray(f: &mut Flow, st: &State, ctx: Ctx) {
    let from = f.x;
    let (icons, rest) = tray_icons(st, ctx);
    for i in icons {
        f.add(32.0, |ui, r| super::quick::tray_icon(ui, i, r.center(32.0 - space::APART, 32.0)));
    }
    if !rest.is_empty() {
        f.add(36.0, |ui, r| {
            let q = r.center(36.0 - space::APART, 32.0);
            ui.center(&format!("+{}", rest.len()), q, font::SMALL, 600, ui.c.dim);
            ui.spot(q, tr("In the background"), space::ROUND, Act::Open(What::Home));
        });
    }
    if f.x > from {
        f.add(9.0, |ui, r| ui.p.fill(r.center(1.0, 16.0), 0.0, ui.c.line));
    }
}

fn island(f: &mut Flow, st: &State, ctx: Ctx, i: Island) {
    let c = f.c;
    if circle(ctx, i) {
        return f.add(H, |ui, r| round(ui, r, i));
    }
    let day = Date::of(st.now);
    match i {
        Island::Pill => return pill(f, st),
        Island::Music => {
            music(f, st);
            return;
        }
        Island::Apps => return apps(f, st, ctx),
        Island::InUse => return in_use(f, st),
        Island::Timer => return timer(f, st),
        Island::Work => return work(f, st),
        Island::Drives => return drives(f, st),
        Island::Notes => return notes(f, st),
        Island::Batteries => return batteries(f, st, ctx.main == Some(i)),
        Island::Status => {
            f.gap(END);
            // What comes and goes is at the end, and what is always there stays together.
            tray(f, st, ctx);
            let chunk = |f: &mut Flow, label: &str, detail: String, says: Vec<(String, Menu)>, act: Act, draw: &mut dyn FnMut(&mut Flow, &mut Vec<f32>)| {
                let from = f.x;
                let mut cuts = vec![];
                // The clickable area goes under what is drawn, so reserve it first.
                f.gap(9.0);
                draw(f, &mut cuts);
                f.gap(9.0);
                let r = rect(from, 4.0, f.x - from, f.h - 8.0).inset(space::APART / 2.0, 0.0);
                if let Some(ui) = &mut f.ui {
                    let s = ui.spot(r, label, 16.0, act);
                    s.detail = detail;
                    s.parts = parts(r, &cuts, says);
                }
            };
            // Between two things on a button.
            let between = |f: &mut Flow, cuts: &mut Vec<f32>, w: f32| {
                cuts.push(f.x + w / 2.0);
                f.gap(w);
            };
            if let Some(w) = &st.weather {
                chunk(f, tr("Weather"), degrees(st, w.temp), vec![(weather_says(st, w), Menu::Bar)], Act::Toggle(What::Weather), &mut |f, _| {
                    f.text(sky_glyph(w.sky, w.day), 14.0, 400, c.text);
                    f.gap(5.0);
                    f.text(&degrees(st, w.temp), font::BODY, 600, c.text);
                });
            }
            let now = format!("{}, {}", if st.net.name.is_empty() { tr("Not connected") } else { &st.net.name }, percent(st.sound.volume));
            let on = switched(st);
            let says = [(net_says(st), Menu::network(st)), (sound_says(st), Menu::sound())]
                .into_iter()
                .chain(on.iter().map(|s| (s.1.clone(), s.2.clone())))
                .chain([(battery_says(st), Menu::power())])
                .collect();
            chunk(f, tr("Quick settings"), now, says, Act::Toggle(What::Quick(Quick::Main)), &mut |f, cuts| {
                f.icon(net_glyph(st), SIGN, if st.net.online { c.text } else { c.dim });
                between(f, cuts, space::AFTER);
                f.icon(volume_glyph(st), SIGN, if st.sound.muted { c.dim } else { c.text });
                for (glyph, ..) in &on {
                    between(f, cuts, space::AFTER);
                    f.icon(*glyph, SIGN, c.text);
                }
                if let Some(b) = &st.battery {
                    between(f, cuts, space::AFTER);
                    f.icon(battery_glyph(b), SIGN, if b.percent <= 10 && !b.plugged { c.bad } else { c.text });
                    f.gap(5.0);
                    f.sized(&format!("{}%", b.percent), "88%", font::SMALL, 400, c.dim);
                }
            });
            let now = smooth_core::i18n::long_date(day) + ", " + &st.clock(minutes(st.now));
            // Only for what the panel behind it shows.
            let kept = Some(st.stash.items.len()).filter(|n| st.cfg.home.stash && *n > 0);
            let date = smooth_core::i18n::capital(&smooth_core::i18n::long_date(day));
            let says = [(date, Menu::Clock)].into_iter().chain(kept.map(|n| (format!("{}: {n}", tr("Stash")), Menu::Clock))).collect();
            chunk(f, tr("Home"), now, says, Act::Toggle(What::Home), &mut |f, cuts| {
                // As wide as its digits can be, but no wider in the hours that have only one.
                let time = st.clock(minutes(st.now));
                f.sized(&time, &time.replace(|c: char| c.is_ascii_digit(), "0"), font::BODY, 600, c.text);
                f.gap(7.0);
                f.text(&format!("{} {}", weekday_short(day.weekday()), day.d), font::BODY, 400, c.dim);
                if let Some(n) = kept {
                    let n = if n > 99 { "99+".into() } else { n.to_string() };
                    between(f, cuts, 7.0);
                    // Always round, only longer with more than two digits.
                    let w = (f.sh.measure(&n, font::TINY, 600, None).0 + 6.0).max(BUBBLE).ceil();
                    let h = if n.len() > 2 { BUBBLE } else { w };
                    f.add(w, |ui, r| {
                        let r = r.center(w, h);
                        ui.p.fill(r, h / 2.0, c.track);
                        ui.p.middle(&n, r, Ui::style(font::TINY, 600, c.text, Align::Center));
                    });
                }
            });
            if st.cfg.bar.show_desktop {
                // Nothing to see until it is pointed at, like that of Windows.
                f.add(DESKTOP, |ui, r| {
                    let label = tr("Show desktop");
                    ui.spot(r, label, 0.0, Act::ShowDesktop).tip = Some(label.into());
                });
            } else {
                f.gap(END);
            }
            return;
        }
        _ => {}
    }
    f.gap(EDGE);
    match i {
        Island::System => {
            let s = &st.stats;
            for (name, v) in [("CPU", s.cpu), ("RAM", memory(s))] {
                load(f, name, v);
                f.gap(14.0);
            }
            let d = st.stats.disks.first().cloned().unwrap_or_default();
            let name = format!("{}:", d.letter);
            match st.cfg.bar.disk {
                DiskShows::Free => {
                    let v = if d.total > 0 { 1.0 - d.free as f32 / d.total as f32 } else { 0.0 };
                    f.text(&name, font::BODY, 400, c.dim);
                    f.gap(6.0);
                    f.text(&bytes(d.free), font::BODY, 600, load_color(&c, v));
                }
                DiskShows::Activity => load(f, &name, d.busy),
            }
        }
        Island::Network => {
            for (glyph, v) in [('↓', st.stats.down), ('↑', st.stats.up)] {
                f.text(&glyph.to_string(), font::BODY, 400, c.dim);
                f.gap(4.0);
                f.sized(&speed(v), "88.8 MB/s", font::BODY, 600, c.text);
                f.gap(if glyph == '↓' { 8.0 } else { 0.0 });
            }
        }
        Island::Ai => {
            let mut any = false;
            let cfg = &st.cfg.ai;
            if cfg.detail == Detail::Rings && on_bar(st).next().is_some() {
                // One small thing, quiet until a limit is nearly used up. The rest is a click away.
                f.x = (f.h - 24.0) / 2.0;
                f.add(24.0, |ui, r| {
                    for (i, (_, w)) in on_bar(st).take(3).enumerate() {
                        let v = w.used / 100.0;
                        ui.p.ring(r.cx(), r.cy(), 10.6 - 3.7 * i as f32, 2.3, cfg.shown(v), if v > 0.8 { load_color(&c, v) } else { c.dim }, load_track(&c, v));
                    }
                });
                f.x += (f.h - 24.0) / 2.0;
                return;
            }
            for (p, w) in on_bar(st) {
                let v = w.used / 100.0;
                let shown = cfg.shown(v);
                f.gap(if any { 12.0 } else { 0.0 });
                any = true;
                f.add(20.0, |ui, r| ui.p.ring(r.cx(), r.cy(), 8.5, 3.0, shown, load_color(&c, v), load_track(&c, v)));
                f.gap(7.0);
                if cfg.detail == Detail::Names {
                    f.text(&p.name, font::SMALL, 400, c.dim);
                    f.gap(5.0);
                }
                f.sized(&percent(shown), "88%", font::BODY, 600, c.text);
            }
            if !any {
                f.icon(g::BOLT, SIGN, c.dim);
                f.gap(7.0);
                f.text(tr("AI limits"), font::SMALL, 400, c.dim);
            }
        }
        _ => {}
    }
    f.gap(EDGE);
}

/// Seconds since 1970 in UTC; the state keeps local time.
pub fn utc(_: &State) -> i64 {
    smooth_platform::util::now()
}

fn apps(f: &mut Flow, st: &State, ctx: Ctx) {
    let c = f.c;
    let icon = st.cfg.bar.icon_size;
    f.gap(5.0);
    f.add(SLOT, |ui, r| {
        let a = r.center(36.0, 32.0);
        ui.out.sprites.push(Sprite { key: START.into(), r: a.center(icon, icon), draw: Drawn::Mark, magnify: true });
        let s = ui.spot(a, tr("Start"), 11.0, Act::Toggle(What::Start));
        s.alt = Act::Open(What::Menu(Menu::Power));
        s.pic = Some(START.into());
    });
    let tasks = st.tasks_on(ctx.monitor);
    let n = tasks.len().min(ctx.apps);
    for t in &tasks[..n] {
        f.add(SLOT, |ui, r| {
            let name = st.app_name(&t.id);
            let on = t.windows.contains(&st.active);
            let alert = st.alert(t);
            let open = if t.windows.is_empty() { String::new() } else { format!(", {}", plural(t.windows.len() as u64, "window", "windows", ["ventana", "ventanas"])) };
            let s = ui.spot(r.center(38.0, 34.0), &format!("{name}{open}"), 11.0, Act::App(t.id.clone()));
            s.alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
            s.tip = Some(name.clone());
            s.drag = Some(t.id.clone());
            s.pic = s.drag.clone();
            let far = Progress::of(t.windows.iter().filter_map(|w| st.progress.get(w).copied()));
            s.detail = far.and_then(Progress::value).map_or(String::new(), |v| format!("{:.0}%", v * 100.0));
            let icon = rect(r.cx() - icon / 2.0, r.cy() - icon / 2.0 - 1.0, icon, icon);
            let draw = match ui.st.icon(&t.id) {
                Some(b) => Drawn::Icon(b, 1.0),
                None => Drawn::Letter(name),
            };
            // Of several windows the one that spoke last.
            let sign = st.signs.iter().rev().find(|s| t.windows.contains(&s.0));
            let draw = sign.map_or(draw.clone(), |s| Drawn::Signed(Rc::new(draw), s.1.clone()));
            ui.out.sprites.push(Sprite { key: t.id.clone(), r: icon, draw, magnify: true });
            if let Some(p) = far {
                let (v, col) = progress(&c, p);
                let all = rect(r.cx() - FAR / 2.0, r.bottom() - 6.0, FAR, 3.4);
                let done = (all.w * v).max(all.h);
                ui.out.sprites.push(Sprite { key: format!("dot:{}", t.id), r: rect(all.x, all.y, done, all.h), draw: Drawn::Dot(col), magnify: false });
                let rest = all.w - done - 1.5;
                if rest >= all.h {
                    ui.out.sprites.push(Sprite { key: format!("rest:{}", t.id), r: rect(all.right() - rest, all.y, rest, all.h), draw: Drawn::Dot(c.track), magnify: false });
                }
            } else if !t.windows.is_empty() {
                let w = if on {
                    16.0
                } else if t.windows.len() > 1 {
                    9.0
                } else {
                    4.0
                };
                let col = if alert {
                    c.warn
                } else if on {
                    c.accent
                } else {
                    c.faint
                };
                ui.out.sprites.push(Sprite { key: format!("dot:{}", t.id), r: rect(r.cx() - w / 2.0, r.bottom() - 6.0, w, 3.4), draw: Drawn::Dot(col), magnify: false });
            }
        });
    }
    if n < tasks.len() {
        f.add(SLOT, |ui, r| {
            let alert = tasks[n..].iter().any(|t| st.alert(t));
            ui.glyph(g::MORE, r, SIGN, if alert { c.warn } else { c.dim });
            ui.spot(r.center(36.0, 32.0), tr("More apps"), space::ROUND, Act::Toggle(What::Widget(Island::Apps)));
        });
    }
    f.gap(5.0);
}

pub fn greeting(st: &State) -> String {
    let hello = match minutes(st.now) / 60 {
        5..=11 => tr("Good morning"),
        12..=17 => tr("Good afternoon"),
        18..=22 => tr("Good evening"),
        _ => tr("Good night"),
    };
    let name = if st.cfg.general.name.is_empty() { st.user.split(' ').next().unwrap_or("") } else { &st.cfg.general.name };
    if name.is_empty() {
        hello.into()
    } else {
        format!("{hello}, {name}")
    }
}
/// The colour of an album cover, if that is wanted and there is one.
pub fn cover_color(st: &State, cover: Option<&Cover>) -> Color {
    cover.and_then(|c| c.2).filter(|_| st.cfg.look.album_colour).unwrap_or(st.pal.accent)
}
pub fn music_color(st: &State) -> Color {
    cover_color(st, st.cover.as_ref())
}
/// How far something is, and the colour for that.
pub fn progress(c: &Palette, p: Progress) -> (f32, Color) {
    match p {
        Progress::Busy => (1.0, c.accent.alpha(0.5)),
        Progress::Going(v) => (v, c.accent),
        Progress::Paused(v) => (v, c.warn),
        Progress::Failed(v) => (v, c.bad),
    }
}
/// Two lines of text in the pill.
fn lines(r: Rect) -> (Rect, Rect) {
    (rect(r.x, r.cy() - 17.0, r.w, 18.0), rect(r.x, r.cy(), r.w, 16.0))
}
/// What there is to see of an island that is a circle.
fn round(ui: &mut Ui, r: Rect, i: Island) {
    let (st, c) = (ui.st, ui.c);
    let count = |ui: &Ui, s: &str| ui.p.middle(s, r, Ui::style(font::BODY, 600, c.text, Align::Center));
    match i {
        _ if more(st, ui.ctx, i).is_some_and(|all| {
            count(ui, &format!("+{}", all.len()));
            true
        }) => {}
        Island::Music => cover(ui, r.center(26.0, 26.0)),
        Island::InUse => listeners(ui, r),
        Island::Timer => {
            if let Some(t) = st.timer() {
                dial(ui, r, t);
            }
        }
        Island::Work => {
            if let Some(w) = st.works().first() {
                gauge(ui, r, w);
            }
        }
        Island::Drives => ui.glyph(g::USB, r, space::GLYPH, c.text),
        Island::Notes => newest(ui, r),
        _ => ui.glyph(volume_glyph(st), r, SIGN, c.text),
    }
}
/// Who the newest notification is from, and how many there are. The number is above, as the app may be in the corner below.
/// The phone stands for its own when there are no others.
fn newest(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(n) = st.notes.first() else { return };
    let picture = r.center(22.0, 22.0).offset(-3.0, 2.0);
    if st.unread(Whose::Pc) == 0 {
        ui.glyph(g::PHONE, picture, space::GLYPH, c.text);
    } else {
        ui.sender(n, picture);
    }
    let count = st.unread(Whose::All).min(99).to_string();
    // Always round, also with two digits.
    let d = (ui.p.measure(&count, font::TINY, 600).ceil() + 4.0).max(COUNT);
    // Well inside the circle, which would not look round with something at its edge.
    let at = rect(r.cx() + 14.0 - d, r.cy() - 14.0, d, d);
    let edge = at.inset(-1.0, -1.0);
    ui.p.fill(edge, edge.h / 2.0, c.solid);
    ui.p.fill(at, d / 2.0, c.accent);
    ui.p.middle(&count, at, Ui::style(font::TINY, 600, c.on_accent, Align::Center));
}
/// How tall that number is.
const COUNT: f32 = 14.0;
/// The cover of the song on the bar, or the app that plays it.
fn cover(ui: &mut Ui, r: Rect) {
    match (&ui.st.cover, &ui.st.track) {
        (Some(k), _) => ui.p.image(&k.1, r, r.h * space::ICON, 1.0),
        (_, Some(t)) => ui.picture(&IconRef::App(t.app.clone()), r),
        _ => {}
    }
}
/// The ring of a timer, with its sign.
fn dial(ui: &mut Ui, r: Rect, t: &Timer) {
    let c = ui.c;
    ui.p.ring(r.cx(), r.cy(), 12.0, space::RING, t.left().as_secs_f32() / t.total.max(1) as f32, timer_color(&c, t), c.track);
    ui.glyph(if t.focus { g::FOCUS } else { g::TIMER }, r, space::MINOR, c.dim);
}
/// How far something is, around the picture of its app.
fn gauge(ui: &mut Ui, r: Rect, w: &Work) {
    let (v, col) = progress(&ui.c, w.progress);
    ui.p.ring(r.cx(), r.cy(), 12.0, space::RING, v, col, ui.c.track);
    ui.picture(&w.icon(), r.center(14.0, 14.0));
}
/// Does somebody listen without hearing anything?
fn silenced(st: &State) -> bool {
    !st.in_use.microphone.is_empty() && st.sound.input_muted
}
/// The signs of the microphone and of the camera, as far as somebody uses them.
fn listeners(ui: &mut Ui, r: Rect) {
    let all = super::home::uses(ui.st);
    let (n, size) = (all.len() as f32, if all.len() > 1 { space::MINOR } else { space::GLYPH });
    for (k, (glyph, color, ..)) in all.into_iter().enumerate() {
        let at = r.offset((k as f32 - (n - 1.0) / 2.0) * BESIDE, 0.0);
        match glyph {
            g::MIC if silenced(ui.st) => ui.glyph(g::MIC_OFF, at, size, ui.c.bad),
            _ => ui.glyph(glyph, at, size, color),
        }
    }
}
/// How far apart two of those are.
const BESIDE: f32 = 16.0;
/// Who uses the microphone or the camera.
fn in_use(f: &mut Flow, st: &State) {
    let (c, all) = (f.c, super::home::uses(st));
    let mut names: Vec<&str> = all.iter().map(|u| u.3.as_str()).collect();
    names.dedup();
    let names = names.join(", ");
    f.gap(EDGE);
    f.add(BESIDE * all.len() as f32, listeners);
    f.gap(space::GAP);
    let w = f.sh.measure(&names, font::BODY, 600, None).0.min(170.0).ceil() + 1.0;
    f.add(w, |ui, r| ui.text(&names, r, font::BODY, 600, c.text));
    f.gap(EDGE);
}
/// Every device with a ring that says how full it is, and in `full` with the number as well.
fn batteries(f: &mut Flow, st: &State, full: bool) {
    let c = f.c;
    f.lead(28.0);
    for (n, (d, b)) in st.charged().enumerate() {
        f.gap(match n {
            0 => 0.0,
            _ if full => space::AFTER,
            _ => 7.0,
        });
        let col = match b {
            0..=15 => c.bad,
            16..=30 => c.warn,
            _ => c.good,
        };
        f.add(28.0, |ui, r| {
            ui.p.ring(r.cx(), r.cy(), 12.0, space::RING, b as f32 / 100.0, col, c.track);
            ui.glyph(device_glyph(d), r, space::MINOR, c.text);
        });
        if full {
            f.gap(7.0);
            f.sized(&format!("{b}%"), "88%", font::BODY, 600, c.text);
        }
    }
    if full {
        f.gap(EDGE);
    } else {
        f.lead(28.0);
    }
}
/// What is being copied, downloaded or the like: how far the first is, whose it is, and how many more there are. When nobody
/// knows how far, whose it is comes first.
fn work(f: &mut Flow, st: &State) {
    let (c, all) = (f.c, st.works());
    let Some(first) = all.first() else { return };
    f.lead(28.0);
    f.add(28.0, |ui, r| gauge(ui, r, first));
    f.gap(7.0);
    let quiet = match first.at {
        Some(v) => {
            f.sized(&percent(v), "88%", font::BODY, 600, c.text);
            &first.name
        }
        None => {
            f.text(&first.name, font::BODY, 600, c.text);
            &first.more
        }
    };
    if !quiet.is_empty() {
        f.gap(8.0);
        let w = f.sh.measure(quiet, font::SMALL, 400, None).0.min(130.0).ceil() + 1.0;
        f.add(w, |ui, r| ui.text(quiet, r, font::SMALL, 400, c.dim));
    }
    if all.len() > 1 {
        f.gap(6.0);
        f.text(&format!("+{}", all.len() - 1), font::SMALL, 600, c.dim);
    }
    f.gap(EDGE);
}
/// The drives that can be unplugged: the name of the first, and how many more there are.
fn drives(f: &mut Flow, st: &State) {
    let (c, Some(d)) = (f.c, st.drives.first()) else { return };
    f.gap(EDGE);
    f.add(BESIDE, |ui, r| ui.glyph(g::USB, r, space::GLYPH, c.text));
    f.gap(space::GAP);
    let name = drive_name(d.letter, &d.label);
    let w = f.sh.measure(&name, font::BODY, 600, None).0.min(170.0).ceil() + 1.0;
    f.add(w, |ui, r| ui.text(&name, r, font::BODY, 600, c.text));
    if st.drives.len() > 1 {
        f.gap(6.0);
        f.text(&format!("+{}", st.drives.len() - 1), font::SMALL, 600, c.dim);
    }
    f.gap(EDGE);
}
/// What waits in the list: the newest if it is alone, or else how many there are. When both the PC and the phone have some, how
/// many each has.
fn notes(f: &mut Flow, st: &State) {
    let (c, Some(n)) = (f.c, st.notes.first()) else { return };
    let (pc, phone) = (st.unread(Whose::Pc), st.unread(Whose::Phone));
    if pc > 0 && phone > 0 {
        f.gap(EDGE);
        for (k, (glyph, n)) in [(g::COMPUTER, pc), (g::PHONE, phone)].into_iter().enumerate() {
            f.gap(if k > 0 { space::AFTER } else { 0.0 });
            f.icon(glyph, space::GLYPH, c.text);
            f.gap(7.0);
            f.text(&n.to_string(), font::BODY, 600, c.text);
        }
        return f.gap(EDGE);
    }
    f.gap(space::GAP);
    if phone > 0 {
        f.icon(g::PHONE, space::MINOR, c.dim);
        f.gap(space::NEXT);
    }
    f.add(26.0, |ui, r| ui.sender(n, r.center(26.0, 26.0)));
    f.gap(space::GAP);
    let count = plural((pc + phone) as u64, "notification", "notifications", ["notificación", "notificaciones"]);
    let alone = pc + phone == 1 && !n.title.is_empty();
    let title = if alone { &n.title } else { &count };
    let w = f.sh.measure(title, font::BODY, 600, None).0.min(140.0).ceil() + 1.0;
    f.add(w, |ui, r| ui.text(title, r, font::BODY, 600, c.text));
    if alone && !n.body.is_empty() {
        let body = n.body.replace('\n', " ");
        f.gap(8.0);
        let w = f.sh.measure(&body, font::SMALL, 400, None).0.min(90.0).ceil() + 1.0;
        f.add(w, |ui, r| ui.text(&body, r, font::SMALL, 400, c.dim));
    }
    f.gap(EDGE);
}
/// What has just happened: a picture, and next to it what it is and more about that.
fn news(f: &mut Flow, wide: f32, picture: impl FnOnce(&mut Ui, Rect), title: &str, more: &str) {
    let c = f.c;
    f.lead(SHOT_H);
    f.add(wide, |ui, r| picture(ui, r.center(wide, SHOT_H)));
    f.gap(space::AFTER);
    let w = f.sh.measure(title, font::BODY, 600, None).0.max(f.sh.measure(more, font::SMALL, 400, None).0).min(200.0).ceil() + 2.0;
    f.add(w, |ui, r| {
        let (top, below) = if more.is_empty() { (r, r) } else { lines(r) };
        ui.text(title, top, font::BODY, 600, c.text);
        ui.text(more, below, font::SMALL, 400, c.dim);
    });
    f.gap(EDGE);
}

/// Where the picture of a screenshot sits in the pill.
pub fn shot_place(st: &State) -> Option<Rect> {
    let p = st.stash.get(st.shot?.id)?.picture?;
    let w = (SHOT_H * p.w as f32 / p.h.max(1) as f32).clamp(SHOT_H, 80.0).round();
    let around = (TALL - SHOT_H) / 2.0;
    Some(rect(around, around, w, SHOT_H))
}

/// The colour of the ring around a timer. It has another one in the last minute.
pub fn timer_color(c: &Palette, t: &Timer) -> Color {
    match t.left().as_secs() {
        _ if t.paused.is_some() => c.dim,
        0..=59 => c.warn,
        _ => c.accent,
    }
}
/// The ring of the timer that ends first, what is left of it, and how many more there are.
fn timer(f: &mut Flow, st: &State) {
    let (c, Some(t)) = (f.c, st.timer()) else { return };
    let left = t.left().as_secs_f32();
    f.lead(28.0);
    f.add(28.0, |ui, r| dial(ui, r, t));
    f.gap(7.0);
    // The room of as many digits as there are now, so that what follows stays close.
    let now = countdown(left.ceil() as i64);
    f.sized(&now, &now.replace(|c: char| c.is_ascii_digit(), "0"), font::BODY, 600, if t.paused.is_some() { c.dim } else { c.text });
    if st.timers.len() > 1 {
        f.gap(6.0);
        f.text(&format!("+{}", st.timers.len() - 1), font::SMALL, 600, c.dim);
    }
    f.gap(6.0);
    f.add(space::KEY, |ui, r| {
        let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
        ui.icon_button(r.center(space::KEY, space::KEY), gl, l, Act::TimerPause(t.id)).glow = Some(space::KEY / 2.0);
    });
    f.lead(space::KEY);
}

/// How large the cover of the song is, and those of the other players, the nearest first.
const COVER: f32 = 28.0;
const BEHIND: [f32; 2] = [24.0, 20.0];
/// A cover hides the one `behind` it, if there is any, though it may be a see-through icon. A dark edge keeps them apart.
fn on_top(ui: &mut Ui, q: Rect, behind: Option<&f32>) {
    let Some(h) = behind else { return };
    let edge = q.inset(-1.5, -1.5);
    ui.p.clip(rect(q.cx(), q.cy() - h / 2.0, edge.right() - q.cx(), *h));
    ui.p.fill(edge, edge.h * space::ICON, ui.c.solid);
    ui.p.unclip();
}
/// How wide the music may become.
pub const LONGEST: f32 = 300.0;
/// The music, which has an island of its own so that nothing else ever takes its place: the title, and below it who it
/// is by. Says whether something of that is cut off.
fn music(f: &mut Flow, st: &State) -> bool {
    let c = f.c;
    let Some(t) = &st.track else { return false };
    // Further in than what is round, or its corners would be too close to the end of the island.
    f.gap(space::GAP);
    // The covers of the other players look out from behind this one, so that one can tell there are more.
    let others = super::music::others(st);
    let more = others.len().min(BEHIND.len());
    let behind = &BEHIND[..more];
    f.add(COVER + more as f32 * PEEK, |ui, r| {
        let main = rect(r.x, r.cy() - COVER / 2.0, COVER, COVER);
        for (n, (p, t)) in others[..more].iter().enumerate().rev() {
            let side = behind[n];
            let q = rect(main.right() + (n + 1) as f32 * PEEK - side, main.cy() - side / 2.0, side, side);
            on_top(ui, q, behind.get(n + 1));
            match st.covers.get(&p.key) {
                Some(k) => ui.p.image(&k.1, q, q.h * space::ICON, 1.0),
                None => {
                    ui.p.fill(q, q.h * space::ICON, c.track);
                    // In the middle of what the one before it leaves to be seen.
                    let from = main.right() + n as f32 * PEEK;
                    ui.picture(&IconRef::App(st.player_owner(p).unwrap_or(&t.app).into()), rect(from, q.y, q.right() - from, q.h).center(12.0, 12.0));
                }
            }
        }
        on_top(ui, main, behind.first());
        cover(ui, main);
    });
    if others.len() > more {
        // Those whose cover has no place here.
        f.gap(6.0);
        f.text(&format!("+{}", others.len() - more), font::SMALL, 600, c.dim);
    }
    f.gap(10.0);
    let whole = f.sh.measure(&t.title, font::BODY, 600, None).0.max(f.sh.measure(&t.artist, font::SMALL, 400, None).0).ceil() + 2.0;
    // The bars, the button and what is around them.
    let after = 12.0 + 26.0 + 6.0 + space::KEY + (f.h - space::KEY) / 2.0;
    let room = LONGEST - f.x - after;
    f.add(whole.min(room), |ui, r| {
        let (top, below) = if t.artist.is_empty() { (r, None) } else { (lines(r).0, Some(lines(r).1)) };
        let full = ui.p.measure(&t.title, font::BODY, 600);
        let style = Ui::style(font::BODY, 600, c.text, Align::Left);
        if full > r.w && st.cfg.look.marquee && st.look.animations {
            ui.out.marquee = Some((top, t.title.clone(), style));
        } else {
            ui.p.text(&t.title, top, style);
        }
        if let Some(below) = below {
            ui.text(&t.artist, below, font::SMALL, 400, c.dim);
        }
    });
    f.gap(12.0);
    f.add(26.0, |ui, r| ui.out.wave = Some((r.center(26.0, 20.0), music_color(st))));
    f.gap(6.0);
    f.add(space::KEY, |ui, r| {
        let (gl, l) = if t.playing { (g::PAUSE, tr("Pause")) } else { (g::PLAY, tr("Play")) };
        ui.icon_button(r.center(space::KEY, space::KEY), gl, l, Act::Media(smooth_platform::media::Cmd::Toggle)).glow = Some(space::KEY / 2.0);
    });
    f.lead(space::KEY);
    whole > room
}

/// How loud it is, or one app.
fn volume(f: &mut Flow, st: &State) {
    let c = f.c;
    let v = match &st.volume_of {
        Some(of) => of.1,
        None if st.sound.muted => 0.0,
        None => st.sound.volume,
    };
    let number = f.sh.measure("100%", font::BODY, 600, None).0.ceil() + 1.0;
    match &st.volume_of {
        Some((id, _)) => {
            f.lead(20.0);
            f.add(20.0, |ui, r| ui.picture(&IconRef::App(id.clone()), r.center(20.0, 20.0)));
        }
        None => {
            f.lead(SIGN);
            f.icon(volume_glyph(st), SIGN, c.text);
        }
    }
    f.gap(space::GAP);
    f.add(130.0, |ui, r| {
        let slide = st.volume_of.as_ref().map_or(Slide::Volume, |of| Slide::Shown(of.0.clone()));
        ui.slider(r, v, tr("Volume"), slide)
    });
    f.gap(space::GAP);
    f.add(number, |ui, r| ui.right(&percent(v), r, font::BODY, 600, c.text));
    f.gap(EDGE);
}

/// One notification.
fn note(f: &mut Flow, t: &Toast) {
    let (c, Toast { key, note: n, .. }) = (f.c, t);
    let offer = &n.offer;
    let buttons = &offer.buttons;
    f.h = TOAST;
    f.lead(32.0);
    f.add(32.0, |ui, r| match smooth_core::color::Color::parse(&n.body) {
        _ if !n.aumid.is_empty() || n.face.is_some() => ui.sender(n, r.center(34.0, 34.0)),
        Some(picked) => ui.p.fill(r.center(30.0, 30.0), 30.0 * space::ICON, picked),
        None if n.app == smooth_core::APP => super::welcome::mark(ui, r.center(26.0, 26.0)),
        None => ui.glyph(g::BELL, r, space::MAJOR, c.dim),
    });
    f.gap(space::GAP);
    let body = n.body.replace('\n', " · ");
    // A small sign says that it is one of the phone.
    let sign = if n.from_phone() { space::MINOR + 4.0 } else { 0.0 };
    let w = f.sh.measure(&n.title, font::BODY, 600, None).0.max(sign + f.sh.measure(&body, font::SMALL, 400, None).0).clamp(150.0, 330.0).ceil() + 2.0;
    let widest = buttons.iter().map(|b| f.sh.measure(b, font::BODY, 400, None).0).fold(0.0, f32::max).min(150.0).ceil() + 20.0;
    let count = buttons.len() as f32;
    let all = if count > 0.0 { count * widest + (count - 1.0) * space::SIDE + 2.0 * AROUND } else { 0.0 };
    let all = if offer.field.is_some() { all.max(REPLY) } else { all };
    // The cross ends where the buttons do.
    let (before, after) = (space::NEXT, AROUND - space::OUT);
    let w = w.max(all - f.x - before - space::KEY - after);
    f.add(w, |ui, r| {
        ui.text(if n.title.is_empty() { &n.app } else { &n.title }, rect(r.x, 11.0, r.w, 20.0), font::BODY, 600, c.text);
        if sign > 0.0 {
            ui.glyph(g::PHONE, rect(r.x, 31.0, space::MINOR, 18.0), space::MINOR, c.dim);
        }
        ui.text(if body.is_empty() { &n.app } else { &body }, rect(r.x + sign, 31.0, r.w - sign, 18.0), font::SMALL, 400, c.dim);
    });
    f.gap(before);
    f.add(space::KEY, |ui, r| {
        ui.icon_button(r.center(space::KEY, space::KEY), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
    });
    f.gap(after);
    let w = f.x - 2.0 * AROUND;
    if let Some(ui) = &mut f.ui {
        self::offer(ui, rect(AROUND, TOAST, w, 2.0 * (space::BUTTON + space::SIDE)), &n.offer, Field::Reply(*key), |b| Act::NoteButton(*key, b));
    }
}
fn pill(f: &mut Flow, st: &State) {
    let c = f.c;
    match st.pill() {
        Pill::Idle => {
            f.gap(EDGE);
            f.add(8.0, |ui, r| ui.p.circle(r.cx(), r.cy(), 3.5, c.accent));
            f.gap(space::GAP);
            f.text(&greeting(st), font::BODY, 600, c.text);
            f.gap(EDGE);
        }
        Pill::Catch => {
            let Some(to) = st.catching else { return };
            let (ink, text) = if to.takes { (c.accent, tr("Let go to keep it")) } else { (c.text, tr("Stash")) };
            f.gap(EDGE);
            f.icon(g::STASH, SIGN, ink);
            f.gap(space::GAP);
            f.text(text, font::BODY, 600, c.text);
            if to.count > 1 {
                f.gap(space::GAP);
                f.text(&super::clips::several(to.count), font::BODY, 400, c.dim);
            }
            f.gap(EDGE);
        }
        Pill::Shot => {
            let Some((shot, item, place)) = st.shot.and_then(|s| Some((s, st.stash.get(s.id)?, shot_place(st)?))) else { return };
            let picture = |ui: &mut Ui, r: Rect| {
                match item.face().and_then(|p| st.icon(&format!("{}{p}", crate::icons::BIG))) {
                    Some(b) if !shot.away => {
                        ui.p.image(&b, r, SHOT_ROUND, 1.0);
                        ui.p.stroke(r, SHOT_ROUND, 1.0, c.line);
                    }
                    // Its place, until it is there.
                    _ => ui.p.fill(r, SHOT_ROUND, c.track),
                }
            };
            news(f, place.w, picture, tr("Screenshot"), tr("Drag it anywhere"));
        }
        Pill::Volume => volume(f, st),
        says @ (Pill::Hint | Pill::Alarm) => {
            let rings = says == Pill::Alarm;
            let Some(h) = (if rings { &st.alarm } else { &st.hint }) else { return };
            let picture = |ui: &mut Ui, r: Rect| {
                let glyph = match &h.shows {
                    Shows::Glyph(glyph) => *glyph,
                    Shows::App(id) => return ui.picture(&IconRef::App(id.clone()), r),
                    Shows::File(path) => return ui.picture(&IconRef::File(path.clone()), r),
                    Shows::Cover => match &st.cover {
                        Some(cover) => return ui.p.image(&cover.1, r, SHOT_ROUND, 1.0),
                        None => g::MUSIC,
                    },
                    Shows::Kept(id) => match st.stash.get(*id) {
                        Some(i) => return super::clips::tile(ui, i, r),
                        None => g::STASH,
                    },
                };
                ui.p.fill(r, SHOT_ROUND, c.track);
                ui.glyph(glyph, r, space::MAJOR, c.text);
            };
            news(f, SHOT_H, picture, &h.text, &h.more);
            if rings {
                // All of the pill stops it; this says so.
                f.add(space::BUTTON, |ui, r| {
                    let r = r.center(space::BUTTON, space::BUTTON);
                    ui.p.fill(r, r.h / 2.0, c.track);
                    ui.glyph(g::CLOSE, r, space::GLYPH, c.text);
                });
                f.gap(EDGE);
            }
        }
    }
}

#[test]
fn every_icon_on_a_button_speaks_for_itself() {
    let r = rect(10.0, 4.0, 60.0, 32.0);
    let part = |r, says: &str, menu| Part { r, says: says.into(), menu };
    let v = parts(r, &[30.0], vec![("net".into(), Menu::display()), ("sound".into(), Menu::sound()), ("no battery".into(), Menu::power())]);
    assert_eq!(v, [part(rect(10.0, 4.0, 20.0, 32.0), "net", Menu::display()), part(rect(30.0, 4.0, 40.0, 32.0), "sound", Menu::sound())]);
    assert_eq!(parts(r, &[], vec![("all of it".into(), Menu::Clock)]), [part(r, "all of it", Menu::Clock)]);
}
