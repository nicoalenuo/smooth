//! Quick settings: what the status island grows into.
use super::bar::{battery_glyph, device_glyph, net_glyph, percent, tray_icons, volume_glyph};
use crate::state::*;
use crate::ui::*;
use smooth_core::config::Switch;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::audio::Device;
use smooth_platform::net::Kind as Sort;
use smooth_platform::power::Mode;
use space::{GAP, PAD};
use std::rc::Rc;

const W: f32 = space::WIDE;
/// The tiles, like those of Windows: a button with its name below it.
const COLS: usize = 3;
const BUTTON: f32 = 48.0;
const TILE: f32 = BUTTON + 22.0;
/// The name of a page and what follows it.
const HEAD: f32 = space::HEAD + GAP;
const TRAY: f32 = 42.0;
const TRAY_COLS: usize = 8;
const LINE: f32 = 24.0;
/// Where a page says why there is no list.
const NOTHING: f32 = 130.0;
/// The parts of the sound below the volume scroll when they are taller than this.
const SOUND: f32 = 440.0;
/// The password of a network, below it.
const ASK: f32 = 46.0;

fn tray(st: &State) -> Vec<usize> {
    st.tray.iter().enumerate().filter(|(_, i)| i.available()).map(|(i, _)| i).collect()
}

/// Those shown here: all of them, or only what the bar has no room for.
fn in_menu(st: &State, ctx: Ctx) -> Vec<usize> {
    if st.cfg.bar.all_tray {
        tray_icons(st, ctx).1
    } else {
        tray(st)
    }
}

fn tray_label(st: &State, i: usize) -> String {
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
    let s = ui.spot(q, &tip, 11.0, Act::Tray(i));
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
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, lang: Default::default(), accent: None };
    let mut st = State::new(Default::default(), look);
    let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
    st.screens.push(smooth_platform::power::Screen { monitor: 2, level: 0.5 });
    assert!(brightness(&st, ctx).is_none());
    st.screens.push(smooth_platform::power::Screen { monitor: 1, level: 0.3 });
    assert_eq!(brightness(&st, ctx).unwrap().level, 0.3);
}

pub fn size(st: &State, ctx: Ctx, q: Quick) -> (f32, f32) {
    let h = match q {
        Quick::Main => {
            let sliders = 1.0 + brightness(st, ctx).is_some() as u8 as f32;
            let n = in_menu(st, ctx).len().div_ceil(TRAY_COLS) as f32;
            let tray = if n > 0.0 { space::LABEL + space::group(n * TRAY) + GAP } else { 0.0 };
            // With no line below it, the gap after the last part goes too.
            let foot = if foot(st).is_some() { LINE } else { -GAP };
            let tiles = st.cfg.quick.tiles.len().div_ceil(COLS) as f32 * (TILE + GAP);
            PAD * 2.0 + tiles + sliders * (38.0 + GAP) + mixer_height(st, ctx) + tray + foot
        }
        Quick::Wifi | Quick::Bluetooth => {
            let list = if q == Quick::Wifi { networks_height(st) } else { devices_height(st) };
            (PAD * 2.0 + HEAD + if list > 0.0 { list } else { NOTHING } + GAP + space::BUTTON).min(480.0)
        }
        Quick::Tray => (PAD * 2.0 + HEAD + space::group(tray(st).len().max(1) as f32 * space::LINE)).min(500.0),
        Quick::Sound => (PAD * 2.0 + HEAD + sound_height(st)).min(620.0),
        Quick::Power => {
            let battery = if st.battery.is_some() { 64.0 + GAP } else { 0.0 };
            let mode = if st.mode.is_some() { space::LABEL + space::BUTTON + GAP } else { 0.0 };
            PAD * 2.0 + HEAD + battery + mode + space::LABEL + space::group(st.plans.len() as f32 * space::LINE) + GAP + space::BUTTON
        }
    };
    (W, h.min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui, q: Quick) {
    let a = ui.p.area().inset(PAD, PAD);
    match q {
        Quick::Main => main(ui, a),
        Quick::Tray => {
            let mut a = a;
            head(ui, &mut a, tr("Show on the bar"), None);
            let n = tray(ui.st).len();
            if n == 0 {
                ui.center(tr("No tray icons"), a, font::BODY, 400, ui.c.dim);
            } else {
                ui.out.body = Some((a, space::group(n as f32 * space::LINE)));
            }
        }
        Quick::Wifi => wifi(ui, a),
        Quick::Bluetooth => bluetooth(ui, a),
        Quick::Sound => {
            let mut a = a;
            head(ui, &mut a, tr("Sound"), None);
            let st = ui.st;
            ui.out.body = Some((a, sound_height(st)));
        }
        Quick::Power => power(ui, a),
    }
}

fn head(ui: &mut Ui, a: &mut Rect, title: &str, switch: Option<(bool, Act)>) {
    let h = ui.head(a, title, Some(Act::Open(What::Quick(Quick::Main))));
    if let Some((on, act)) = switch {
        ui.toggle(rect(h.right() - 46.0, h.y, 46.0, h.h), 0.0, 12.0, on, title, act);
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
        Switch::Quiet => {
            let on = st.cfg.alerts.do_not_disturb;
            Face { now: state(Some(on)), on: Some(on), ..opens(g::BELL, tr("Do not disturb"), Act::Set(Rc::new(|c| c.alerts.do_not_disturb ^= true))) }
        }
    }
}
/// The button switches, its arrow leads further.
fn tile(ui: &mut Ui, r: Rect, t: Switch) {
    let (c, f) = (ui.c, face(ui.st, t));
    let lit = f.on == Some(true);
    let ink = if lit { c.on_accent } else { c.text };
    let mut b = rect(r.x, r.y, r.w, BUTTON);
    ui.p.fill(b, space::ROUND, if lit { c.accent } else { c.card });
    let says = if f.now.is_empty() { f.title.to_string() } else { format!("{}: {}", f.title, f.now) };
    let s = ui.spot(b, &says, space::ROUND, f.act);
    s.role = f.on.map_or(Role::Button, Role::Toggle);
    s.tip = Some(says);
    if let Some(m) = f.more {
        let arrow = b.cut_right(40.0);
        ui.p.fill(rect(arrow.x, arrow.y + 12.0, 1.0, arrow.h - 24.0), 0.0, ink.alpha(0.2));
        ui.p.icon(g::RIGHT, arrow, 11.0, ink);
        ui.spot(arrow, &format!("{}: {}", f.title, tr("more")), space::ROUND, m);
    }
    ui.p.icon(f.glyph, b, 18.0, ink);
    ui.center(f.label, rect(r.x, r.y + BUTTON + 4.0, r.w, 16.0), font::SMALL, 400, c.text);
}

fn main(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    for row in st.cfg.quick.tiles.chunks(COLS) {
        for (t, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, GAP)) {
            let from = ui.out.spots.len();
            tile(ui, r, *t);
            ui.tile(from, r, space::ROUND, Tile::Switch(*t));
        }
        a.cut_top(GAP);
    }
    if let Some(s) = brightness(st, ui.ctx) {
        ui.slider(a.cut_top(38.0), s.level, Some(g::SUN), tr("Brightness"), Slide::Brightness(s.monitor));
        a.cut_top(GAP);
    }
    let mut volume = a.cut_top(38.0);
    let button = volume.cut_right(38.0);
    volume.cut_right(6.0);
    ui.slider(volume, if st.sound.muted { 0.0 } else { st.sound.volume }, Some(volume_glyph(st)), tr("Volume"), Slide::Volume);
    // The sign in it mutes.
    let label = if st.sound.muted { tr("Unmute") } else { tr("Mute") };
    let mute = ui.spot(rect(volume.x, volume.y, volume.h, volume.h), label, volume.h / 2.0, Act::Mute);
    mute.role = Role::Toggle(st.sound.muted);
    mute.tip = Some(label.into());
    a.cut_top(GAP);

    let label = tr("Sound");
    let toggle = ui.icon_button(button, if st.mixer { g::UP } else { g::DOWN }, label, Act::Mixer);
    toggle.role = Role::Toggle(st.mixer);
    toggle.tip = Some(label.into());

    if st.mixer {
        let mut all = a.cut_top(mixer_height(st, ui.ctx));
        all.cut_bottom(GAP);
        ui.out.body = Some((all, sound_height(st)));
    }
    let icons = in_menu(st, ui.ctx);
    if !icons.is_empty() {
        let mut heading = a.cut_top(space::LABEL);
        if !st.cfg.bar.all_tray {
            let label = tr("Pin icons");
            let width = ui.p.measure(label, font::BODY, 600) + 40.0;
            ui.button(heading.cut_right(width).inset(0.0, 2.0).offset(0.0, -3.0), Some(g::PIN), label, Kind::Normal, Act::Open(What::Quick(Quick::Tray)));
        }
        ui.label(&mut heading, tr("In the background"));
        let mut rows = ui.group(&mut a, icons.len().div_ceil(TRAY_COLS) as f32 * TRAY);
        for row in icons.chunks(TRAY_COLS) {
            for (i, r) in row.iter().zip(rows.cut_top(TRAY).columns(TRAY_COLS, 0.0)) {
                tray_icon(ui, *i, r.center(38.0, 38.0));
            }
        }
        a.cut_top(GAP);
    }
    if let Some((glyph, text)) = foot(st) {
        let mut line = a.cut_top(LINE).inset(space::ROW, 0.0);
        ui.p.icon(glyph, line.cut_left(24.0), 16.0, c.text);
        line.cut_left(6.0);
        ui.text(&text, line, font::SMALL, 400, c.dim);
    }
}

/// Outputs, inputs and the programs that play something, below the volume.
fn mixer_height(st: &State, ctx: Ctx) -> f32 {
    if st.mixer {
        // The other parts need their place on a low screen too.
        sound_height(st).min((ctx.h - 560.0).clamp(160.0, SOUND)) + GAP
    } else {
        0.0
    }
}

fn wifi(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.wifi.unwrap_or(false);
    head(ui, &mut a, "Wi-Fi", st.net.wifi.map(|on| (on, Act::Wifi(!on))));
    let foot = a.cut_bottom(space::BUTTON);
    ui.button(foot, None, tr("Network settings"), Kind::Normal, Act::Url("ms-settings:network-wifi".into()));
    a.cut_bottom(GAP);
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
    head(ui, &mut a, "Bluetooth", st.net.bluetooth.map(|on| (on, Act::Bluetooth(!on))));
    let foot = a.cut_bottom(space::BUTTON);
    ui.button(foot, Some(g::ADD), tr("Devices"), Kind::Normal, Act::Url("ms-settings:bluetooth".into()));
    a.cut_bottom(GAP);
    if !on {
        ui.empty(a, g::BLUETOOTH, tr("Bluetooth is off"), "");
    } else if st.net.devices.is_empty() {
        ui.empty(a, g::BLUETOOTH, tr("No paired devices"), "");
    } else {
        ui.out.body = Some((a, devices_height(st)));
    }
}

fn power(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    head(ui, &mut a, tr("Power"), None);
    if let Some(b) = &st.battery {
        let mut r = a.cut_top(64.0);
        a.cut_top(GAP);
        ui.card(r);
        r = r.inset(space::CARD, 0.0);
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
            b.minutes.map_or(tr("On battery").to_string(), |m| format!("{} {}", smooth_core::date::span(m as i64 * 60), tr("left")))
        };
        ui.text(&sub, rect(r.x, r.cy() + 2.0, r.w, 18.0), font::SMALL, 400, c.dim);
    }
    if let Some(m) = st.mode {
        ui.label(&mut a, tr("Mode"));
        let items: Vec<_> = [Mode::Efficiency, Mode::Balanced, Mode::Performance].into_iter().map(|x| (mode_name(x).to_string(), x == m, Act::Mode(x))).collect();
        ui.segments(a.cut_top(space::BUTTON), &items);
        a.cut_top(GAP);
    }
    ui.label(&mut a, tr("Plan"));
    let mut rows = ui.group(&mut a, st.plans.len() as f32 * space::LINE);
    for p in &st.plans {
        choice(ui, rows.cut_top(space::LINE), &p.name, p.active, Act::Plan(p.id));
    }
    a.cut_top(GAP);
    ui.button(a.cut_top(space::BUTTON), None, tr("Power settings"), Kind::Normal, Act::Url("ms-settings:powersleep".into()));
}

fn choice(ui: &mut Ui, r: Rect, label: &str, on: bool, act: Act) {
    let c = ui.c;
    let mut a = r.inset(space::ROW, 0.0);
    if on {
        ui.chosen(r);
        ui.p.icon(g::CHECK, a.cut_right(20.0), 13.0, c.accent);
    }
    ui.text(label, a, font::BODY, if on { 600 } else { 400 }, c.text);
    ui.spot(r, label, space::ROW_ROUND, act).role = Role::Radio(on);
}
/// A name and what there is to say about it.
fn two_lines(ui: &Ui, r: Rect, name: &str, sub: &str, color: smooth_core::color::Color) {
    ui.text(name, rect(r.x, r.cy() - 19.0, r.w, 20.0), font::BODY, 600, ui.c.text);
    ui.text(sub, rect(r.x, r.cy() + 1.0, r.w, 17.0), font::SMALL, 400, color);
}

/// The list of networks, or nothing if there is none to show.
fn networks_height(st: &State) -> f32 {
    if !st.net.wifi.unwrap_or(false) || st.net.networks.is_empty() {
        return 0.0;
    }
    let label = if st.net.blocked { space::LABEL } else { 0.0 };
    let ask = if st.wifi_ask.is_some() { ASK } else { 0.0 };
    label + space::group(st.net.networks.len() as f32 * space::LINES + ask)
}
fn devices_height(st: &State) -> f32 {
    if !st.net.bluetooth.unwrap_or(false) || st.net.devices.is_empty() {
        return 0.0;
    }
    space::group(st.net.devices.len() as f32 * space::LINES)
}

pub fn body(ui: &mut Ui, q: Quick) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    match q {
        Quick::Tray => {
            let list = tray(st);
            let mut a = ui.group(&mut a, list.len() as f32 * space::LINE);
            for i in list {
                let r = a.cut_top(space::LINE);
                let key = st.tray[i].pin_key.clone();
                let label = tray_label(st, i);
                let on = st.cfg.bar.tray_pins.contains(&key);
                ui.toggle(r, space::ROW, space::ROW_ROUND, on, &label, toggle_pin(key));
                let mut row = r.inset(space::ROW, 0.0);
                ui.picture(&IconRef::File(format!("tray:{i}")), row.cut_left(24.0).center(16.0, 16.0));
                row.cut_left(12.0);
                row.cut_right(54.0);
                ui.text(&label, row, font::BODY, 400, c.text);
            }
        }
        Quick::Wifi => {
            if st.net.blocked {
                ui.label(&mut a, tr("Saved networks"));
            }
            let mut a = a.inset(space::INSET, 0.0);
            ui.card(rect(a.x - space::INSET, a.y, a.w + 2.0 * space::INSET, a.h));
            a.cut_top(space::INSET);
            for w in &st.net.networks {
                let r = a.cut_top(space::LINES);
                let ask = w.secure && !w.known;
                if w.connected {
                    ui.chosen(r);
                }
                ui.spot(r, &w.ssid, space::ROW_ROUND, if w.connected { Act::Disconnect } else { Act::Connect(w.ssid.clone(), ask) }).role = Role::Radio(w.connected);
                let mut r = r.inset(space::ROW, 0.0);
                // How strong a saved network is stays unknown.
                let bars = if st.net.blocked { 4 } else { (w.signal as usize / 25).clamp(1, 4) };
                ui.p.icon(g::WIFI[bars], r.cut_left(24.0), 16.0, if w.connected { c.accent } else { c.text });
                r.cut_left(12.0);
                if w.secure {
                    ui.p.icon(g::LOCK, r.cut_right(18.0), 11.0, c.faint);
                }
                if w.connected {
                    two_lines(ui, r, &w.ssid, tr("Connected"), c.dim);
                } else if st.net.failed.as_deref() == Some(&w.ssid) {
                    two_lines(ui, r, &w.ssid, tr("Could not connect"), c.warn);
                } else {
                    ui.text(&w.ssid, r, font::BODY, 400, c.text);
                }
                if st.wifi_ask.as_deref() == Some(&w.ssid) {
                    let mut f = a.cut_top(ASK).inset(space::ROW, 5.0);
                    ui.button(f.cut_right(90.0), None, tr("Connect"), Kind::Primary, Act::Submit(Field::WifiPassword));
                    f.cut_right(8.0);
                    ui.field(f, Field::WifiPassword, tr("Password"), Some(g::KEY), font::BODY);
                }
            }
        }
        Quick::Bluetooth => {
            let mut a = ui.group(&mut a, st.net.devices.len() as f32 * space::LINES);
            for d in &st.net.devices {
                let r = a.cut_top(space::LINES);
                if d.connected {
                    ui.chosen(r);
                }
                let mut r = r.inset(space::ROW, 0.0);
                ui.p.icon(device_glyph(d), r.cut_left(24.0), 16.0, if d.connected { c.accent } else { c.text });
                r.cut_left(12.0);
                let busy = st.net.linking == Some(d.id);
                // Headphones can be called from here. A mouse, a keyboard or a gamepad comes by itself.
                let sounds = matches!(d.kind, Sort::Headphones | Sort::Speaker);
                if sounds && !busy {
                    let label = if d.connected { tr("Disconnect") } else { tr("Connect") };
                    let w = ui.p.measure(label, font::BODY, 600).ceil() + 28.0;
                    ui.button(r.cut_right(w).center(w, 30.0), None, label, Kind::Normal, Act::Link(d.id, !d.connected)).detail = d.name.clone();
                    r.cut_right(8.0);
                }
                if let Some(b) = d.battery {
                    ui.right(&format!("{b}%"), r.cut_right(44.0), font::SMALL, 600, c.dim);
                }
                let (sub, col) = match d.connected {
                    true if busy => (tr("Disconnecting…"), c.dim),
                    true => (tr("Connected"), c.dim),
                    false if busy => (tr("Connecting…"), c.dim),
                    false if st.net.unreached == Some(d.id) => (tr("Could not connect"), c.warn),
                    false if sounds => (tr("Paired"), c.dim),
                    false => (tr("Connects when you switch it on"), c.dim),
                };
                two_lines(ui, r, &d.name, sub, col);
            }
        }
        Quick::Sound => sound(ui, a),
        Quick::Main if st.mixer => sound(ui, a),
        _ => {}
    }
}

/// The name of a list, its devices, the one in use, and what chooses another.
type End<'a> = (&'static str, &'a [Device], &'a str, fn(String) -> Act);
/// What sound comes out of and goes into.
fn ends(st: &State) -> impl Iterator<Item = End<'_>> {
    let s = &st.sound;
    let all: [End; 2] = [(tr("Output"), &s.devices, &s.device, Act::Output), (tr("Input"), &s.inputs, &s.input, Act::Input)];
    all.into_iter().filter(|e| !e.1.is_empty())
}
fn sound_height(st: &State) -> f32 {
    ends(st).map(|e| space::LABEL + space::group(e.1.len() as f32 * space::LINE) + GAP).sum::<f32>() + space::LABEL + session_height(st)
}
fn sound(ui: &mut Ui, mut a: Rect) {
    for (name, devices, used, act) in ends(ui.st) {
        ui.label(&mut a, name);
        let mut rows = ui.group(&mut a, devices.len() as f32 * space::LINE);
        for d in devices {
            choice(ui, rows.cut_top(space::LINE), &d.name, d.id == used, act(d.id.clone()));
        }
        a.cut_top(GAP);
    }
    ui.label(&mut a, tr("Apps"));
    sessions(ui, a);
}
fn session_height(st: &State) -> f32 {
    space::group(st.sound.sessions.len().max(1) as f32 * space::LINES)
}

fn sessions(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.group(&mut a, st.sound.sessions.len().max(1) as f32 * space::LINES);
    if st.sound.sessions.is_empty() {
        ui.text(tr("Nothing is playing"), a.inset(space::ROW, 0.0), font::BODY, 400, c.faint);
    }
    for s in &st.sound.sessions {
        let mut r = a.cut_top(space::LINES).inset(space::ROW, 4.0);
        let name = if s.exe.is_empty() { tr("System sounds").to_string() } else { st.app_name(&s.exe) };
        let i = r.cut_left(32.0).center(30.0, 30.0);
        if s.exe.is_empty() {
            ui.p.icon(g::SPEAKER, i, 18.0, c.dim);
        } else {
            ui.picture(&IconRef::App(s.exe.clone()), i);
        }
        ui.spot(i, &format!("{} {name}", if s.muted { tr("Unmute") } else { tr("Mute") }), 9.0, Act::MuteApp(s.exe.clone(), !s.muted)).role = Role::Toggle(s.muted);
        r.cut_left(12.0);
        let mut top = r.cut_top(24.0);
        ui.right(&if s.muted { tr("Muted").to_string() } else { percent(s.volume) }, top.cut_right(64.0), font::SMALL, 400, c.dim);
        ui.text(&name, top, font::SMALL, 600, c.text);
        let line = r.cut_top(18.0);
        let v = if s.muted { 0.0 } else { s.volume };
        let b = rect(line.x, line.cy() - 3.0, line.w, 6.0);
        ui.bar(line, v, c.accent, c.track);
        ui.p.circle(b.x + 6.0 + (b.w - 12.0) * v, b.cy(), 7.0, c.accent.mix(c.text, 0.35));
        let s = ui.spot(line, &name, 0.0, Act::Slide(Slide::App(s.exe.clone())));
        s.role = Role::Slider;
        s.glow = None;
        s.value = v;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_on_the_bar_leave_the_menu_unless_they_do_not_fit() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, lang: Default::default(), accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let empty = size(&st, ctx, Quick::Main);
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
        assert_eq!(size(&st, ctx, Quick::Main), empty);
    }
    #[test]
    fn the_sound_takes_what_it_needs_up_to_a_limit() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, lang: Default::default(), accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let closed = size(&st, ctx, Quick::Main).1;
        st.mixer = true;
        let one = size(&st, ctx, Quick::Main).1;
        assert!(one > closed);
        assert_eq!(session_height(&st), space::group(space::LINES));
        let device = |id: &str| Device { id: id.into(), name: id.into() };
        st.sound.inputs = vec![device("a"), device("b")];
        assert_eq!(size(&st, ctx, Quick::Main).1, one + space::LABEL + space::group(2.0 * space::LINE) + GAP);
        st.sound.sessions = vec![smooth_platform::audio::Session { exe: String::new(), volume: 0.5, muted: false, playing: true }; 10];
        assert_eq!(size(&st, ctx, Quick::Main).1, closed + SOUND + GAP);
        assert_eq!(session_height(&st), space::group(10.0 * space::LINES));
    }
}
