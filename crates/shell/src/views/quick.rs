//! Quick settings: what the status island grows into.
use super::bar::{battery_glyph, device_glyph, net_glyph, percent, tray_icons, volume_glyph};
use crate::state::*;
use crate::ui::*;
use smooth_core::config::Switch;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::audio::Device;
use smooth_platform::power::Mode;
use space::{GAP, PAD, ROUND, ROW};
use std::rc::Rc;

const W: f32 = space::WIDE;
/// The tiles, like those of Windows: a button with its name below it.
const COLS: usize = 3;
const BUTTON: f32 = 48.0;
const TILE: f32 = BUTTON + 22.0;
/// The volume, and the brightness.
const SLIDER: f32 = 36.0;
/// The name of a page and what follows it.
const HEAD: f32 = space::HEAD + GAP;
const TRAY: f32 = 42.0;
pub(super) const TRAY_SLACK: f32 = space::slack(TRAY, 16.0);
const TRAY_COLS: usize = 8;
const LINE: f32 = 24.0;
/// Where a page says why there is no list.
const NOTHING: f32 = 72.0;
/// How loud a program is: its name, and the number at the end.
const NAME: f32 = 118.0;
/// Its picture, in a row of one line.
const SESSION: f32 = 20.0;
const LOUD: f32 = 44.0;
/// The password of a network, below it.
const ASK: f32 = 46.0;

pub(super) fn tray(st: &State) -> Vec<usize> {
    st.tray.iter().enumerate().filter(|(_, i)| i.available()).map(|(i, _)| i).collect()
}

/// Those shown in the panel of the clock: all of them, or only what the bar has no room for.
fn in_menu(st: &State, ctx: Ctx) -> Vec<usize> {
    if st.cfg.bar.all_tray {
        tray_icons(st, ctx).1
    } else {
        tray(st)
    }
}

pub(super) fn tray_label(st: &State, i: usize) -> String {
    let tip = &st.tray[i].tip;
    if tip.is_empty() && st.tray[i].of_security() {
        tr("Windows Security").to_string()
    } else if tip.is_empty() {
        tr("App in the background").to_string()
    } else {
        tip.replace(['\r', '\n'], " ")
    }
}

pub(super) fn toggle_pin(key: String) -> Act {
    Act::Set(Rc::new(move |cfg| cfg.bar.toggle_tray_pin(&key)))
}

pub(super) fn tray_icon(ui: &mut Ui, i: usize, q: Rect) {
    let tip = tray_label(ui.st, i);
    let s = ui.spot(q, &tip, ROUND, Act::Tray(i));
    s.alt = Act::TrayMenu(i);
    s.tip = Some(tip);
    ui.picture(&IconRef::File(format!("tray:{i}")), q.center(16.0, 16.0));
}
/// The line at the bottom: the battery.
pub(super) fn foot(st: &State) -> Option<(char, String)> {
    let b = st.battery.as_ref()?;
    let left = b.minutes.map(|m| format!(" · {}", smooth_core::date::span(m as i64 * 60))).unwrap_or_default();
    Some((battery_glyph(b), format!("{}%{left}", b.percent)))
}
fn brightness(st: &State, ctx: Ctx) -> Option<&smooth_platform::power::Screen> {
    st.screens.iter().find(|s| s.monitor == ctx.monitor)
}

#[test]
fn brightness_never_controls_a_different_screen() {
    let look = smooth_platform::util::SystemLook::default();
    let mut st = State::new(Default::default(), look);
    let ctx = Ctx { apps: 10, main: None, monitor: 1, w: 1920.0, h: 1080.0 };
    st.screens.push(smooth_platform::power::Screen { monitor: 2, level: 0.5 });
    assert!(brightness(&st, ctx).is_none());
    st.screens.push(smooth_platform::power::Screen { monitor: 1, level: 0.3 });
    assert_eq!(brightness(&st, ctx).unwrap().level, 0.3);
}

/// What is empty at the beginning and the end of each page.
fn slack(st: &State, q: Quick) -> (f32, f32) {
    match q {
        Quick::Main if foot(st).is_some() => (space::HEAD_SLACK, space::slack(LINE, 10.0)),
        Quick::Main => (space::HEAD_SLACK, space::slack(SLIDER, 12.0)),
        _ => (space::HEAD_SLACK, page_slack(st, q)),
    }
}
fn page_slack(st: &State, q: Quick) -> f32 {
    match q {
        Quick::Wifi if networks_height(st) > 0.0 => match &st.wifi_ask {
            Some(ask) if st.net.networks.last().is_some_and(|w| w.ssid == *ask) => space::slack(ASK, space::BUTTON),
            _ => space::UNDER,
        },
        Quick::Bluetooth if devices_height(st) > 0.0 => space::UNDER,
        Quick::Sound if !st.sound.sessions.is_empty() => space::UNDER,
        Quick::Power if !plans(st).is_empty() => space::UNDER,
        Quick::Power if st.mode.is_some() => 0.0,
        Quick::Power => space::slack(BATTERY, 38.0),
        // Why there is nothing stands in the middle of its place.
        _ => 0.0,
    }
}
/// How tall the list of a page is, and the page at the most. From there on it scrolls.
fn list(st: &State, q: Quick) -> Option<(f32, f32)> {
    match q {
        Quick::Wifi => Some((networks_height(st), 480.0)),
        Quick::Bluetooth => Some((devices_height(st), 480.0)),
        Quick::Sound => Some((sound_height(st), 620.0)),
        Quick::Main | Quick::Power | Quick::Timer => None,
    }
}
/// Windows does not tell which networks there are.
fn hidden(st: &State) -> bool {
    st.net.wifi == Some(true) && st.net.blocked && st.net.networks.is_empty()
}
fn nothing(st: &State, q: Quick) -> f32 {
    NOTHING + if q == Quick::Wifi && hidden(st) { 26.0 } else { 0.0 }
}
const BATTERY: f32 = 64.0;

pub fn size(st: &State, ctx: Ctx, q: Quick) -> (f32, f32) {
    let (above, below) = slack(st, q);
    let whole = PAD * 2.0 - above - below;
    let h = match q {
        Quick::Main => {
            let sliders = 1.0 + brightness(st, ctx).is_some() as u8 as f32;
            let foot = if foot(st).is_some() { GAP + LINE } else { 0.0 };
            let tiles = st.cfg.quick.tiles.len().div_ceil(COLS) as f32 * (TILE + GAP);
            whole + HEAD + tiles + sliders * SLIDER + foot
        }
        Quick::Wifi | Quick::Bluetooth | Quick::Sound => {
            let (list, most) = list(st, q).unwrap_or_default();
            (whole + HEAD + if list > 0.0 { list } else { nothing(st, q) }).min(most)
        }
        Quick::Power => {
            let battery = st.battery.as_ref().map(|_| BATTERY);
            let mode = st.mode.map(|_| space::BUTTON);
            let plans = (!plans(st).is_empty()).then_some(space::LABEL + st.plans.len() as f32 * space::CHOICE);
            // There is a gap after each of them but the last.
            whole + HEAD - GAP + [battery, mode, plans].iter().flatten().map(|h| h + GAP).sum::<f32>()
        }
        Quick::Timer => whole + HEAD + super::home::timers_height(st),
    };
    (W, h.min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui, q: Quick) {
    let a = ui.panel_in(slack(ui.st, q));
    match q {
        Quick::Main => main(ui, a),
        Quick::Wifi => wifi(ui, a),
        Quick::Bluetooth => bluetooth(ui, a),
        Quick::Sound => {
            let mut a = a;
            head(ui, &mut a, tr("Sound"), None, (tr("Sound settings"), "ms-settings:sound"));
            ui.out.body = Some((a, sound_height(ui.st)));
        }
        Quick::Power => power(ui, a),
        Quick::Timer => {
            let mut a = a;
            ui.head(&mut a, tr("Timer"), Some(Act::Open(What::Quick(Quick::Main))));
            super::home::timers(ui, a);
        }
    }
}

/// The name of a page, the way back, and that to the page of Windows for all that is not on it. `switch`: whether what it
/// is about is on, and what changes that.
fn head(ui: &mut Ui, a: &mut Rect, title: &str, switch: Option<(bool, Act)>, (settings, page): (&str, &str)) {
    let mut h = ui.head(a, title, Some(Act::Open(What::Quick(Quick::Main))));
    ui.gear(&mut h, settings, Act::Url(page.into()));
    if let Some((on, act)) = switch {
        ui.head_toggle(&mut h, on, title, act);
    }
}

pub fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Efficiency => tr("Efficiency"),
        Mode::Balanced => tr("Balanced"),
        Mode::Performance => tr("Performance"),
    }
}

/// What a tile shows and does.
struct Face<'a> {
    glyph: char,
    title: &'a str,
    /// Below the button: its name, or what it is connected to.
    label: &'a str,
    /// How it is at the moment, in words.
    now: &'a str,
    /// `None`: it only opens something.
    on: Option<bool>,
    act: Act,
    /// Where the arrow leads.
    more: Option<Act>,
}
fn face(st: &State, t: Switch) -> Face<'_> {
    let n = &st.net;
    let page = |q| Act::Open(What::Quick(q));
    let url = |u: &str| Act::Url(u.into());
    let state = |on: Option<bool>| on.map_or(tr("Not available"), |on| if on { tr("On") } else { tr("Off") });
    let opens = |glyph, title, act| Face { glyph, title, label: title, now: "", on: None, act, more: None };
    match t {
        Switch::Network => {
            let name = if n.name.is_empty() { tr("Not connected") } else { &n.name };
            let more = n.wifi.map(|_| page(Quick::Wifi));
            match n.wifi {
                Some(on) if n.wireless || n.name.is_empty() => {
                    let label = if on && !n.name.is_empty() { &n.name } else { "Wi-Fi" };
                    Face { glyph: if on { net_glyph(st) } else { g::WIFI[0] }, title: "Wi-Fi", label, now: if on { name } else { tr("Off") }, on: Some(on), act: Act::Wifi(!on), more }
                }
                w => Face {
                    glyph: net_glyph(st),
                    title: tr("Network"),
                    label: if n.name.is_empty() { tr("Network") } else { &n.name },
                    now: name,
                    on: Some(n.online),
                    act: if w.is_some() { page(Quick::Wifi) } else { url("ms-settings:network") },
                    more,
                },
            }
        }
        Switch::Bluetooth => {
            let on = n.bluetooth == Some(true);
            let device = n.devices.iter().find(|d| on && d.connected).map(|d| d.name.as_str());
            Face {
                glyph: g::BLUETOOTH,
                title: "Bluetooth",
                label: device.unwrap_or("Bluetooth"),
                now: device.unwrap_or(state(n.bluetooth)),
                on: Some(on),
                act: Act::Bluetooth(!on),
                more: n.bluetooth.map(|_| page(Quick::Bluetooth)),
            }
        }
        Switch::Airplane => {
            let on = n.airplane();
            let act = on.map_or(url("ms-settings:network-airplanemode"), |on| Act::Airplane(!on));
            Face { glyph: g::AIRPLANE, title: tr("Airplane mode"), label: tr("Airplane mode"), now: state(on), on: Some(on == Some(true)), act, more: None }
        }
        Switch::Project => opens(g::PROJECT, tr("Project"), url("DisplaySwitch.exe")),
        Switch::Cast => opens(g::CAST, tr("Cast"), url("ms-settings-connectabledevices:devicediscovery")),
        Switch::Power => {
            let plan = st.mode.map(mode_name).or(st.plans.iter().find(|p| p.active).map(|p| p.name.as_str())).unwrap_or("");
            let saver = st.battery.is_some_and(|b| b.saver) || st.mode == Some(Mode::Efficiency);
            Face { now: plan, on: Some(saver), more: Some(page(Quick::Power)), ..opens(if saver { g::LEAF } else { g::SPEED }, tr("Power"), page(Quick::Power)) }
        }
        Switch::Microphone => {
            let (there, muted) = (!st.sound.input.is_empty(), st.sound.input_muted);
            let act = if there { Act::MuteMicrophone(!muted) } else { url("ms-settings:sound") };
            Face { now: state(there.then_some(muted)), on: Some(there && muted), ..opens(if muted { g::MIC_OFF } else { g::MIC }, tr("Mute microphone"), act) }
        }
        Switch::Quiet => {
            let on = st.quiet;
            Face { now: state(Some(on)), on: Some(on), ..opens(g::BELL, tr("Do not disturb"), Act::Quiet(!on)) }
        }
        Switch::Timer => Face { more: Some(page(Quick::Timer)), ..opens(g::TIMER, tr("Timer"), page(Quick::Timer)) },
    }
}
/// What the right button brings on a tile.
fn menu(st: &State, t: Switch) -> Menu {
    match t {
        Switch::Network => Menu::network(st),
        Switch::Bluetooth => Menu::bluetooth(),
        Switch::Airplane => Menu::Page(tr("Network"), "ms-settings:network-airplanemode"),
        Switch::Project | Switch::Cast => Menu::display(),
        Switch::Power => Menu::power(),
        Switch::Microphone => Menu::sound(),
        Switch::Quiet => Menu::notifications(),
        Switch::Timer => Menu::Clock,
    }
}
/// The button switches, its arrow leads further.
fn tile(ui: &mut Ui, r: Rect, t: Switch) {
    let (c, f) = (ui.c, face(ui.st, t));
    let lit = f.on == Some(true);
    let ink = if lit { c.on_accent } else { c.text };
    let mut b = rect(r.x, r.y, r.w, BUTTON);
    ui.p.fill(b, space::ROUND, if lit { c.accent } else { c.track });
    let says = if f.now.is_empty() { f.title.to_string() } else { format!("{}: {}", f.title, f.now) };
    let s = ui.spot(b, &says, space::ROUND, f.act);
    s.role = f.on.map_or(Role::Button, Role::Toggle);
    s.tip = Some(says);
    if let Some(m) = f.more {
        let arrow = b.cut_right(40.0);
        ui.p.fill(rect(arrow.x, arrow.y + 12.0, 1.0, arrow.h - 24.0), 0.0, ink.alpha(0.2));
        ui.glyph(g::RIGHT, arrow, space::MINOR, ink);
        let label = format!("{}: {}", f.title, tr("more"));
        let s = ui.spot(arrow, &label, space::ROUND, m);
        s.tip = Some(label);
    }
    ui.glyph(f.glyph, b, space::MAJOR, ink);
    ui.center(f.label, rect(r.x, r.y + BUTTON + 4.0, r.w, 16.0), font::SMALL, 400, c.text);
}

fn main(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut h = ui.head(&mut a, tr("Quick settings"), None);
    ui.gear(&mut h, tr("Windows settings"), Act::Url("ms-settings:".into()));
    for row in st.cfg.quick.tiles.chunks(COLS) {
        for (t, r) in row.iter().zip(a.cut_top(TILE).inset(ROW, 0.0).columns(COLS, GAP)) {
            let from = ui.out.spots.len();
            tile(ui, r, *t);
            ui.about(from, menu(st, *t));
            ui.tile(from, r, space::ROUND, Tile::Switch(*t));
        }
        a.cut_top(GAP);
    }
    // The sign of a slider, the slider, and what is behind it.
    let split = |mut r: Rect| {
        let (sign, more) = (r.cut_left(SLIDER), r.cut_right(SLIDER));
        (sign, r.inset(6.0, 0.0), more)
    };
    if let Some(s) = brightness(st, ui.ctx) {
        let (sign, r, _) = split(a.cut_top(SLIDER));
        ui.glyph(g::SUN, sign, space::GLYPH, c.dim);
        let from = ui.out.spots.len();
        ui.slider(r, s.level, tr("Brightness"), Slide::Brightness(s.monitor));
        ui.about(from, Menu::display());
    }
    let from = ui.out.spots.len();
    let (sign, r, button) = split(a.cut_top(SLIDER));
    ui.slider(r, if st.sound.muted { 0.0 } else { st.sound.volume }, tr("Volume"), Slide::Volume);
    let label = if st.sound.muted { tr("Unmute") } else { tr("Mute") };
    ui.icon_button(sign.center(space::KEY, space::KEY), volume_glyph(st), label, Act::Mute).role = Role::Toggle(st.sound.muted);
    ui.icon_button(button.center(space::KEY, space::KEY), g::RIGHT, tr("Sound"), Act::Open(What::Quick(Quick::Sound)));
    ui.about(from, Menu::sound());
    if let Some((glyph, text)) = foot(st) {
        a.cut_top(GAP);
        let mut line = a.cut_top(LINE).inset(ROW, 0.0);
        ui.glyph(glyph, line.cut_left(space::SIGN), space::GLYPH, c.text);
        line.cut_left(space::AFTER);
        ui.text(&text, line, font::SMALL, 400, c.dim);
    }
}

/// The tray icons that are not on the bar, and how tall they are with their heading; nothing if there are none.
pub(super) fn tray_height(st: &State, ctx: Ctx) -> Option<f32> {
    let n = in_menu(st, ctx).len().div_ceil(TRAY_COLS) as f32;
    (n > 0.0).then_some(space::LABEL + n * TRAY)
}
pub(super) fn background(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    ui.label(&mut a, tr("In the background"));
    for row in in_menu(st, ui.ctx).chunks(TRAY_COLS) {
        for (i, r) in row.iter().zip(a.cut_top(TRAY).columns(TRAY_COLS, 0.0)) {
            tray_icon(ui, *i, r.center(38.0, 38.0));
        }
    }
}

fn wifi(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.wifi.unwrap_or(false);
    head(ui, &mut a, "Wi-Fi", st.net.wifi.map(|on| (on, Act::Wifi(!on))), (tr("Network settings"), "ms-settings:network-wifi"));
    if !on {
        ui.empty(a, g::WIFI[0], tr("Wi-Fi is off"), "");
    } else if st.net.blocked && st.net.networks.is_empty() {
        ui.empty(a, g::PLACE, tr("Windows hides the network list"), tr("Allow location access for desktop apps"));
    } else if st.net.networks.is_empty() {
        ui.empty(a, g::WIFI[4], tr("Looking for networks…"), "");
    } else {
        ui.out.body = Some((a, networks_height(st)));
    }
}

fn bluetooth(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.bluetooth.unwrap_or(false);
    head(ui, &mut a, "Bluetooth", st.net.bluetooth.map(|on| (on, Act::Bluetooth(!on))), (tr("Bluetooth settings"), "ms-settings:bluetooth"));
    if !on {
        ui.empty(a, g::BLUETOOTH, tr("Bluetooth is off"), "");
    } else if st.net.devices.is_empty() {
        ui.empty(a, g::BLUETOOTH, tr("No paired devices"), "");
    } else {
        ui.out.body = Some((a, devices_height(st)));
    }
}

/// The plans, unless choosing the mode is enough: with the usual plan it is.
fn plans(st: &State) -> &[smooth_platform::power::Plan] {
    let usual = st.plans.iter().any(|p| p.active && p.id == smooth_platform::power::BALANCED);
    if usual && st.mode.is_some() {
        &[]
    } else {
        &st.plans
    }
}
fn power(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    head(ui, &mut a, tr("Power"), None, (tr("Power settings"), "ms-settings:powersleep"));
    if let Some(b) = &st.battery {
        let mut r = a.cut_top(BATTERY).inset(ROW, 0.0);
        a.cut_top(GAP);
        let ring = r.cut_left(44.0);
        let col = if b.percent <= 15 && !b.plugged { c.bad } else { c.good };
        ui.p.ring(ring.cx(), ring.cy(), 18.0, 4.5, b.percent as f32 / 100.0, col, c.track);
        r.cut_left(12.0);
        ui.text(&format!("{}%", b.percent), rect(r.x, r.cy() - 21.0, r.w, 22.0), font::TITLE, 600, c.text);
        let sub = if b.charging {
            tr("Charging").to_string()
        } else if b.plugged {
            tr("Plugged in").to_string()
        } else {
            b.minutes.map_or(tr("On battery").to_string(), |m| smooth_core::date::span(m as i64 * 60))
        };
        ui.text(&sub, rect(r.x, r.cy() + 2.0, r.w, 18.0), font::SMALL, 400, c.dim);
    }
    if let Some(m) = st.mode {
        let items: Vec<_> = [Mode::Efficiency, Mode::Balanced, Mode::Performance].into_iter().map(|x| (mode_name(x).to_string(), x == m, Act::Mode(x))).collect();
        ui.segments(a.cut_top(space::BUTTON).inset(ROW, 0.0), &items);
        a.cut_top(GAP);
    }
    if !plans(st).is_empty() {
        ui.label(&mut a, tr("Plan"));
        for p in plans(st) {
            choice(ui, a.cut_top(space::CHOICE).inset(0.0, space::APART), None, &p.name, p.active, Act::Plan(p.id));
        }
    }
}

/// A row of a list in which something is in use: its name stands out, and its sign is lit. Returns the place at its end,
/// which is `end` wide.
fn item(ui: &Ui, r: Rect, glyph: Option<char>, name: &str, sub: (&str, smooth_core::color::Color), on: bool, end: f32) -> Rect {
    let (look, lit) = if on { ((600, ui.c.text), ui.c.accent) } else { ((400, ui.c.dim), ui.c.dim) };
    ui.row_in(look, r, glyph.map_or(Sign::None, |g| Sign::Glyph(g, lit)), name, sub, end).1
}
fn choice(ui: &mut Ui, r: Rect, glyph: Option<char>, label: &str, on: bool, act: Act) {
    item(ui, r, glyph, label, ("", ui.c.dim), on, 0.0);
    ui.spot(r, label, space::ROUND, act).role = Role::Radio(on);
}
/// What there is to say about a network, if anything. That it is in use one can see.
fn network_sub(st: &State, w: &smooth_platform::net::Wifi) -> &'static str {
    if !w.connected && st.net.failed.as_deref() == Some(&w.ssid) {
        tr("Could not connect")
    } else {
        ""
    }
}

/// The list of networks, or nothing if there is none to show.
fn networks_height(st: &State) -> f32 {
    if !st.net.wifi.unwrap_or(false) || st.net.networks.is_empty() {
        return 0.0;
    }
    let label = if st.net.blocked { space::LABEL } else { 0.0 };
    let ask = if st.wifi_ask.is_some() { ASK } else { 0.0 };
    label + st.net.networks.len() as f32 * space::LINE + ask
}
fn devices_height(st: &State) -> f32 {
    if !st.net.bluetooth.unwrap_or(false) || st.net.devices.is_empty() {
        return 0.0;
    }
    st.net.devices.len() as f32 * space::LINE
}

pub fn body(ui: &mut Ui, q: Quick) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    match q {
        Quick::Wifi => {
            if st.net.blocked {
                ui.label(&mut a, tr("Saved networks"));
            }
            for w in &st.net.networks {
                let r = Ui::next_row(&mut a);
                let ask = w.secure && !w.known;
                let s = ui.spot(r, &w.ssid, space::ROUND, if w.connected { Act::Disconnect } else { Act::Connect(w.ssid.clone(), ask) });
                (s.role, s.alt) = (Role::Radio(w.connected), Act::Open(What::Menu(Menu::Wifi(w.ssid.clone()))));
                // How strong a saved network is stays unknown.
                let bars = if st.net.blocked { 4 } else { (w.signal as usize / 25).clamp(1, 4) };
                let sub = (network_sub(st, w), c.warn);
                let end = item(ui, r, Some(g::WIFI[bars]), &w.ssid, sub, w.connected, if w.secure { 12.0 } else { 0.0 });
                if w.secure {
                    ui.glyph(g::LOCK, end, space::MINOR, c.dim);
                }
                if st.wifi_ask.as_deref() == Some(&w.ssid) {
                    let mut f = a.cut_top(ASK).inset(space::ROW, (ASK - space::BUTTON) / 2.0);
                    ui.button(f.cut_right(90.0), None, tr("Connect"), Kind::Primary, Act::Submit(Field::WifiPassword));
                    f.cut_right(space::NEXT);
                    ui.field(f, Field::WifiPassword, tr("Password"), Some(g::KEY), font::BODY);
                }
            }
        }
        Quick::Bluetooth => {
            for d in &st.net.devices {
                let r = Ui::next_row(&mut a);
                let busy = st.net.linking == Some(d.id);
                let sounds = d.sounds();
                if sounds && !busy {
                    let s = ui.spot(r, &d.name, space::ROUND, Act::Link(d.id, !d.connected));
                    (s.role, s.alt) = (Role::Radio(d.connected), Act::Open(What::Menu(Menu::bluetooth())));
                } else {
                    ui.ground(r, &d.name, Menu::bluetooth());
                }
                let (sub, col) = match d.connected {
                    true if busy => (tr("Disconnecting…"), c.dim),
                    false if busy => (tr("Connecting…"), c.dim),
                    false if st.net.unreached == Some(d.id) => (tr("Could not connect"), c.warn),
                    // Its name stands out if it is connected.
                    _ => ("", c.dim),
                };
                let phone = st.phone.as_ref().is_some_and(|p| p.0 == d.name);
                let wide = [(d.battery.is_some(), 36.0), (d.charging, space::MINOR), (phone, space::BUTTON)].iter().filter(|w| w.0).map(|w| w.1).sum();
                let mut end = item(ui, r, Some(device_glyph(d)), &d.name, (sub, col), d.connected, wide);
                if phone {
                    let (glyph, says) = if st.phone_rings { (g::STOP, tr("Stop the ringing")) } else { (g::BELL, tr("Make it ring")) };
                    ui.icon_button(end.cut_right(space::BUTTON).center(space::BUTTON, space::BUTTON), glyph, says, Act::RingPhone(!st.phone_rings));
                }
                if let Some(b) = d.battery {
                    ui.right(&format!("{b}%"), end, font::SMALL, 400, c.dim);
                }
                if d.charging {
                    ui.glyph(g::BOLT, end.cut_left(space::MINOR), space::MINOR, c.dim);
                }
            }
        }
        Quick::Sound => sound(ui, a),
        _ => {}
    }
}

/// The name of a list, the sign of what is in it, its devices, the one in use, and what chooses another.
type End<'a> = (&'static str, char, &'a [Device], &'a str, fn(String) -> Act);
/// What sound comes out of and goes into.
fn ends(st: &State) -> impl Iterator<Item = End<'_>> {
    let s = &st.sound;
    let all: [End; 2] = [(tr("Output"), g::SPEAKER, &s.devices, &s.device, Act::Output), (tr("Input"), g::MIC, &s.inputs, &s.input, Act::Input)];
    all.into_iter().filter(|e| !e.2.is_empty())
}
fn sound_height(st: &State) -> f32 {
    ends(st).map(|e| space::LABEL + e.2.len() as f32 * space::CHOICE + GAP).sum::<f32>() + space::LABEL + session_height(st)
}
fn sound(ui: &mut Ui, mut a: Rect) {
    for (name, glyph, devices, used, act) in ends(ui.st) {
        ui.label(&mut a, name);
        for d in devices {
            choice(ui, a.cut_top(space::CHOICE).inset(0.0, space::APART), Some(glyph), &d.name, d.id == used, act(d.id.clone()));
        }
        a.cut_top(GAP);
    }
    ui.label(&mut a, tr("Apps"));
    sessions(ui, a);
}
fn session_height(st: &State) -> f32 {
    if st.sound.sessions.is_empty() {
        NOTHING
    } else {
        st.sound.sessions.len() as f32 * space::CHOICE
    }
}

fn sessions(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    if st.sound.sessions.is_empty() {
        ui.empty(a, g::SPEAKER, tr("Nothing is playing"), "");
    }
    // How loud each program is.
    let page = Menu::Page(tr("Sound"), "ms-settings:apps-volume");
    for s in &st.sound.sessions {
        let all = a.cut_top(space::CHOICE);
        let mut r = all.inset(space::ROW, 0.0);
        let name = if s.exe.is_empty() { tr("System sounds").to_string() } else { st.app_name(&s.exe) };
        let from = ui.out.spots.len();
        ui.ground(all, &name, page.clone());
        let sign = r.cut_left(space::SIGN);
        r.cut_left(space::AFTER);
        if s.exe.is_empty() {
            ui.glyph(g::VOLUME[3], sign, space::GLYPH, c.dim);
        } else {
            ui.picture(&IconRef::App(s.exe.clone()), sign.center(SESSION, SESSION));
        }
        ui.text(&name, r.cut_left(NAME), font::BODY, 400, if s.muted { c.dim } else { c.text });
        // The number also mutes it, and then a sign stands there.
        let loud = r.cut_right(LOUD);
        if s.muted {
            ui.glyph(g::MUTE, rect(loud.right() - 16.0, loud.y, 16.0, loud.h), space::GLYPH, c.dim);
        } else {
            ui.right(&percent(s.volume), loud, font::SMALL, 400, c.dim);
        }
        let label = format!("{} {name}", if s.muted { tr("Unmute") } else { tr("Mute") });
        let mute = ui.spot(loud.center(LOUD + 2.0 * space::NEXT, space::SMALL), &label, ROUND, Act::MuteApp(s.exe.clone(), !s.muted));
        (mute.role, mute.tip) = (Role::Toggle(s.muted), Some(label));
        ui.slider(r.inset(space::NEXT, 0.0), if s.muted { 0.0 } else { s.volume }, &name, Slide::App(s.exe.clone()));
        ui.about(from, page.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_on_the_bar_leave_the_menu_unless_they_do_not_fit() {
        let look = smooth_platform::util::SystemLook::default();
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, main: None, monitor: 1, w: 1920.0, h: 1080.0 };
        assert!(tray_height(&st, ctx).is_none());
        for i in 0..30 {
            let mut icon = smooth_platform::tray::Icon::default();
            icon.pin_key = format!("app:chat:{i}");
            icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
            st.tray.push(icon);
        }
        st.cfg.bar.toggle_tray_pin("app:chat:7");
        assert_eq!(in_menu(&st, ctx).len(), 30);
        st.cfg.bar.all_tray = true;
        let (on_bar, rest) = tray_icons(&st, ctx);
        assert_eq!((on_bar[0], on_bar.len() + rest.len()), (7, 30));
        assert!(!rest.is_empty() && in_menu(&st, ctx) == rest);
        st.tray.truncate(3);
        assert_eq!(tray_icons(&st, ctx), (vec![0, 1, 2], vec![]));
        assert!(tray_height(&st, ctx).is_none());
    }
    #[test]
    fn the_sound_takes_what_it_needs_up_to_a_limit() {
        let look = smooth_platform::util::SystemLook::default();
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, main: None, monitor: 1, w: 1920.0, h: 1080.0 };
        let one = size(&st, ctx, Quick::Sound).1;
        assert_eq!(session_height(&st), NOTHING);
        let device = |id: &str| Device { id: id.into(), name: id.into() };
        st.sound.inputs = vec![device("a"), device("b")];
        assert_eq!(size(&st, ctx, Quick::Sound).1, one + space::LABEL + 2.0 * space::CHOICE + GAP);
        st.sound.sessions = vec![smooth_platform::audio::Session { exe: String::new(), volume: 0.5, muted: false, playing: true }; 20];
        assert_eq!(size(&st, ctx, Quick::Sound).1, 620.0);
        assert_eq!(session_height(&st), 20.0 * space::CHOICE);
    }
}
