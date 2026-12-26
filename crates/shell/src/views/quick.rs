//! Quick settings: what the status island grows into.
use super::bar::{battery_glyph, device_glyph, net_glyph, percent, tray_icons, volume_glyph};
use crate::state::*;
use crate::ui::*;
use smooth_core::color::Color;
use smooth_core::config::{Small, Wide};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::net::Kind as Device;
use smooth_platform::power::Mode;
use space::{GAP, PAD};
use std::rc::Rc;

const W: f32 = 392.0;
/// The name of a page and what follows it.
const HEAD: f32 = 36.0 + GAP;
/// A row to choose from.
const CHOICE: f32 = 44.0;
const TRAY_COLS: usize = 8;
const LINE: f32 = 24.0;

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
/// Every program that uses the microphone or the camera, by name.
fn used_by(st: &State, list: &[String]) -> String {
    // Desktop programs are known by their path, the others by the first part of their id.
    let name = |w: &String| st.apps.iter().find(|a| a.id.split('!').next() == Some(w.as_str()) || a.target.eq_ignore_ascii_case(w)).map_or_else(|| st.app_name(w), |a| a.name.clone());
    let mut names: Vec<String> = list.iter().map(name).collect();
    names.sort();
    names.dedup();
    names.join(", ")
}
/// The lines at the bottom: the battery, and who is listening or watching.
fn foot(st: &State) -> Vec<(char, Color, String)> {
    let mut v = vec![];
    if let Some(b) = &st.battery {
        let left = b.minutes.map(|m| format!(" · {}", smooth_core::date::span(m as i64 * 60))).unwrap_or_default();
        v.push((battery_glyph(b), st.pal.text, format!("{}%{left}", b.percent)));
    }
    for (glyph, color, what, list) in [(g::MIC, st.pal.warn, tr("Microphone"), &st.in_use.microphone), (g::CAMERA, st.pal.good, tr("Camera"), &st.in_use.camera)] {
        if !list.is_empty() {
            v.push((glyph, color, format!("{what}: {}", used_by(st, list))));
        }
    }
    v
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
            let tray = if n > 0.0 { space::LABEL + n * 42.0 + GAP } else { 0.0 };
            // With no lines below it, the gap after the last part goes too.
            let foot = match foot(st).len() {
                0 => -GAP,
                lines => lines as f32 * LINE,
            };
            PAD * 2.0 + 2.0 * (62.0 + GAP) + sliders * (38.0 + GAP) + 2.0 * (66.0 + GAP) + tray + foot
        }
        Quick::Wifi | Quick::Bluetooth => 440.0,
        Quick::Tray => (PAD * 2.0 + HEAD + tray(st).len().max(1) as f32 * CHOICE).min(500.0),
        Quick::Sound => (PAD * 2.0 + HEAD + sound_height(st)).min(620.0),
        Quick::Power => {
            let battery = if st.battery.is_some() { 64.0 + GAP } else { 0.0 };
            let mode = if st.mode.is_some() { space::LABEL + 40.0 + GAP } else { 0.0 };
            PAD * 2.0 + HEAD + battery + mode + space::LABEL + st.plans.len() as f32 * CHOICE + GAP + space::BUTTON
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
                ui.out.body = Some((a, n as f32 * CHOICE));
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
    let mut h = a.cut_top(36.0);
    a.cut_top(GAP);
    ui.icon_button(h.cut_left(34.0).center(32.0, 32.0), g::BACK, tr("Back"), Act::Open(What::Quick(Quick::Main)));
    h.cut_left(8.0);
    if let Some((on, act)) = switch {
        ui.toggle(h.cut_right(46.0), 0.0, 12.0, on, title, act);
    }
    ui.text(title, h, font::TITLE, 600, ui.c.text);
}

/// A wide tile: the left part switches, the arrow leads further.
#[allow(clippy::too_many_arguments)]
fn wide(ui: &mut Ui, r: Rect, glyph: char, title: &str, sub: &str, on: bool, act: Act, more: Option<Act>) {
    let c = ui.c;
    ui.p.fill(r, space::ROUND, if on { c.accent.alpha(0.24) } else { c.card });
    let s = ui.spot(r, &format!("{title}: {sub}"), space::ROUND, act);
    s.role = Role::Toggle(on);
    // As far from the side as from the top.
    let mut a = r.inset(13.0, 0.0);
    let i = a.cut_left(36.0).center(36.0, 36.0);
    ui.p.circle(i.cx(), i.cy(), 18.0, if on { c.accent } else { c.track });
    ui.p.icon(glyph, i, 16.0, if on { c.on_accent } else { c.text });
    a.cut_left(10.0);
    a.w += 5.0;
    if let Some(m) = more {
        let b = a.cut_right(22.0);
        ui.p.icon(g::RIGHT, b, 11.0, c.dim);
        ui.spot(rect(b.x - 6.0, r.y, r.right() - b.x + 6.0, r.h), &format!("{title}: {}", tr("more")), space::ROUND, m);
    }
    ui.text(title, rect(a.x, a.cy() - 18.0, a.w, 18.0), font::BODY, 600, c.text);
    ui.text(sub, rect(a.x, a.cy() + 1.0, a.w, 16.0), font::SMALL, 400, c.dim);
}

fn small(ui: &mut Ui, r: Rect, glyph: char, label: &str, on: Option<bool>, act: Act) {
    let c = ui.c;
    let lit = on == Some(true);
    ui.p.fill(r, space::ROUND, if lit { c.accent } else { c.card });
    ui.p.icon(glyph, rect(r.x, r.y + 9.0, r.w, 24.0), 17.0, if lit { c.on_accent } else { c.text });
    ui.center(label, rect(r.x + 3.0, r.bottom() - 25.0, r.w - 6.0, 16.0), font::TINY, 400, if lit { c.on_accent } else { c.dim });
    let s = ui.spot(r, label, space::ROUND, act);
    if let Some(v) = on {
        s.role = Role::Toggle(v);
    }
}

pub fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Efficiency => tr("Efficiency"),
        Mode::Balanced => tr("Balanced"),
        Mode::Performance => tr("Performance"),
    }
}

/// What a wide tile says and does.
fn wide_tile(ui: &mut Ui, r: Rect, t: Wide) {
    let st = ui.st;
    let n = &st.net;
    match t {
        Wide::Network => {
            let name = if n.name.is_empty() { tr("Not connected") } else { &n.name };
            match n.wifi {
                Some(on) if n.wireless || n.name.is_empty() => {
                    wide(ui, r, if on { net_glyph(st) } else { g::WIFI[0] }, "Wi-Fi", if on { name } else { tr("Off") }, on, Act::Wifi(!on), Some(Act::Open(What::Quick(Quick::Wifi))))
                }
                w => wide(
                    ui,
                    r,
                    net_glyph(st),
                    tr("Network"),
                    name,
                    n.online,
                    if w.is_some() { Act::Open(What::Quick(Quick::Wifi)) } else { Act::Url("ms-settings:network".into()) },
                    w.map(|_| Act::Open(What::Quick(Quick::Wifi))),
                ),
            }
        }
        Wide::Bluetooth => {
            let bt = n.bluetooth.unwrap_or(false);
            let sub = match n.devices.iter().find(|d| d.connected) {
                _ if n.bluetooth.is_none() => tr("Not available"),
                _ if !bt => tr("Off"),
                Some(d) => &d.name,
                None => tr("On"),
            };
            wide(ui, r, g::BLUETOOTH, "Bluetooth", sub, bt, Act::Bluetooth(!bt), n.bluetooth.map(|_| Act::Open(What::Quick(Quick::Bluetooth))));
        }
        Wide::Sound => {
            let out = st.sound.devices.iter().find(|d| d.id == st.sound.device);
            wide(
                ui,
                r,
                if out.is_some_and(|d| d.headphones) { g::HEADPHONES } else { g::SPEAKER },
                tr("Sound"),
                out.map_or(tr("No output"), |d| &d.name),
                !st.sound.muted && out.is_some(),
                Act::Mute,
                Some(Act::Open(What::Quick(Quick::Sound))),
            );
        }
        Wide::Power => {
            let plan = st.mode.map(mode_name).or(st.plans.iter().find(|p| p.active).map(|p| p.name.as_str())).unwrap_or("");
            let saver = st.battery.is_some_and(|b| b.saver) || st.mode == Some(Mode::Efficiency);
            wide(ui, r, if saver { g::LEAF } else { g::SPEED }, tr("Power"), plan, saver, Act::Open(What::Quick(Quick::Power)), Some(Act::Open(What::Quick(Quick::Power))));
        }
    }
}

fn main(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    for row in st.cfg.quick.wide.chunks(2) {
        for (t, r) in row.iter().zip(a.cut_top(62.0).columns(2, GAP)) {
            let from = ui.out.spots.len();
            wide_tile(ui, r, *t);
            ui.tile(from, r, space::ROUND, Tile::Wide(*t));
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
    a.cut_top(GAP);

    let label = tr("Volume mixer");
    let toggle = ui.icon_button(button, if st.mixer { g::UP } else { g::DOWN }, label, Act::Mixer);
    toggle.role = Role::Toggle(st.mixer);
    toggle.tip = Some(label.into());

    // Use the tile area so the volume control and the tray stay under the pointer.
    let mut tiles = a.cut_top(2.0 * (66.0 + GAP));
    if st.mixer {
        ui.text(label, tiles.cut_top(space::LABEL).inset(4.0, 0.0), font::SMALL, 600, c.dim);
        tiles.cut_bottom(GAP);
        ui.out.body = Some((tiles, session_height(st)));
    } else {
        shortcuts(ui, tiles);
    }
    let icons = in_menu(st, ui.ctx);
    if !icons.is_empty() {
        let mut heading = a.cut_top(space::LABEL).inset(4.0, 0.0);
        if !st.cfg.bar.all_tray {
            let label = tr("Pin icons");
            let width = ui.p.measure(label, font::BODY, 600) + 40.0;
            ui.button(heading.cut_right(width), Some(g::PIN), label, Kind::Normal, Act::Open(What::Quick(Quick::Tray)));
        }
        ui.text(tr("In the background"), heading, font::SMALL, 600, c.dim);
        for row in icons.chunks(TRAY_COLS) {
            for (i, r) in row.iter().zip(a.cut_top(42.0).columns(TRAY_COLS, 0.0)) {
                tray_icon(ui, *i, r.center(38.0, 38.0));
            }
        }
        a.cut_top(GAP);
    }
    for (glyph, color, text) in foot(st) {
        let mut line = a.cut_top(LINE);
        ui.p.icon(glyph, line.cut_left(24.0), 16.0, color);
        line.cut_left(6.0);
        ui.text(&text, line, font::SMALL, 400, c.dim);
    }
}

fn shortcuts(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let tile = |s: Small| -> (char, &'static str, Option<bool>, Act) {
        match s {
            Small::Quiet => (g::BELL, tr("Quiet"), Some(st.cfg.alerts.do_not_disturb), Act::Set(Rc::new(|c| c.alerts.do_not_disturb ^= true))),
            Small::Theme => {
                let dark = c.dark;
                let turn = Act::Set(Rc::new(move |c| c.look.theme = if dark { smooth_core::config::Theme::Light } else { smooth_core::config::Theme::Dark }));
                (g::BRUSH, if dark { tr("Dark") } else { tr("Light") }, Some(dark), turn)
            }
            Small::Screenshot => (g::PICTURE, tr("Screenshot"), None, Act::Url("ms-screenclip:".into())),
            Small::Picker => (g::PICKER, tr("Colour picker"), None, Act::ColorPicker),
            Small::NightLight => (g::NIGHT, tr("Night light"), None, Act::Url("ms-settings:nightlight".into())),
            Small::Cast => (g::CAST, tr("Cast"), None, Act::Url("ms-settings-connectabledevices:devicediscovery".into())),
            Small::Access => (g::ACCESS, tr("Accessibility"), None, Act::Url("ms-settings:easeofaccess".into())),
        }
    };
    for row in st.cfg.quick.small.chunks(4) {
        for (s, r) in row.iter().zip(a.cut_top(66.0).columns(row.len(), GAP)) {
            let (gl, l, on, act) = tile(*s);
            let from = ui.out.spots.len();
            small(ui, r, gl, l, on, act);
            ui.tile(from, r, space::ROUND, Tile::Small(*s));
        }
        a.cut_top(GAP);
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
        if st.net.blocked {
            ui.text(tr("Saved networks"), a.cut_top(space::LABEL).inset(space::ROW, 0.0), font::SMALL, 600, ui.c.dim);
        }
        let ask = st.wifi_ask.is_some() as u8 as f32 * 46.0;
        ui.out.body = Some((a, st.net.networks.len() as f32 * 48.0 + ask));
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
        ui.out.body = Some((a, st.net.devices.len() as f32 * 48.0));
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
        ui.text(tr("Mode"), a.cut_top(space::LABEL).inset(4.0, 0.0), font::SMALL, 600, c.dim);
        let items: Vec<_> = [Mode::Efficiency, Mode::Balanced, Mode::Performance].into_iter().map(|x| (mode_name(x).to_string(), x == m, Act::Mode(x))).collect();
        ui.segments(a.cut_top(40.0), &items);
        a.cut_top(GAP);
    }
    ui.text(tr("Plan"), a.cut_top(space::LABEL).inset(4.0, 0.0), font::SMALL, 600, c.dim);
    for p in &st.plans {
        let r = a.cut_top(CHOICE).inset(0.0, 2.0);
        choice(ui, r, &p.name, p.active, Act::Plan(p.id));
    }
    a.cut_top(GAP);
    ui.button(a.cut_top(space::BUTTON), None, tr("Power settings"), Kind::Normal, Act::Url("ms-settings:powersleep".into()));
}

fn choice(ui: &mut Ui, r: Rect, label: &str, on: bool, act: Act) {
    let c = ui.c;
    ui.p.fill(r, space::ROW_ROUND, if on { c.accent.alpha(0.22) } else { c.card });
    let mut a = r.inset(space::CARD, 0.0);
    if on {
        ui.p.icon(g::CHECK, a.cut_right(20.0), 13.0, c.accent);
    }
    ui.text(label, a, font::BODY, if on { 600 } else { 400 }, c.text);
    ui.spot(r, label, space::ROW_ROUND, act).role = Role::Radio(on);
}

pub fn body(ui: &mut Ui, q: Quick) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    match q {
        Quick::Tray => {
            for i in tray(st) {
                let r = a.cut_top(CHOICE).inset(0.0, 2.0);
                let key = st.tray[i].pin_key.clone();
                let label = tray_label(st, i);
                let on = st.cfg.bar.tray_pins.contains(&key);
                ui.p.fill(r, space::ROW_ROUND, c.card);
                ui.toggle(r, space::CARD, space::ROW_ROUND, on, &label, toggle_pin(key));
                let mut row = r.inset(space::CARD, 0.0);
                ui.picture(&IconRef::File(format!("tray:{i}")), row.cut_left(22.0).center(16.0, 16.0));
                row.cut_left(10.0);
                row.cut_right(54.0);
                ui.text(&label, row, font::BODY, 500, c.text);
            }
        }
        Quick::Wifi => {
            for w in &st.net.networks {
                let r = a.cut_top(48.0).inset(0.0, 2.0);
                let ask = w.secure && !w.known;
                ui.spot(r, &w.ssid, space::ROW_ROUND, if w.connected { Act::Disconnect } else { Act::Connect(w.ssid.clone(), ask) }).role = Role::Radio(w.connected);
                let mut r = r.inset(space::ROW, 0.0);
                // How strong a saved network is stays unknown.
                let bars = if st.net.blocked { 4 } else { (w.signal as usize / 25).clamp(1, 4) };
                ui.p.icon(g::WIFI[bars], r.cut_left(20.0), 16.0, if w.connected { c.accent } else { c.text });
                r.cut_left(12.0);
                if w.secure {
                    ui.p.icon(g::LOCK, r.cut_right(18.0), 11.0, c.faint);
                }
                if w.connected {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), font::BODY, 600, c.text);
                    ui.text(tr("Connected"), rect(r.x, r.y + 22.0, r.w, 16.0), font::SMALL, 400, c.dim);
                } else if st.net.failed.as_deref() == Some(&w.ssid) {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), font::BODY, 400, c.text);
                    ui.text(tr("Could not connect"), rect(r.x, r.y + 22.0, r.w, 16.0), font::SMALL, 400, c.warn);
                } else {
                    ui.text(&w.ssid, r, font::BODY, 400, c.text);
                }
                if st.wifi_ask.as_deref() == Some(&w.ssid) {
                    let mut f = a.cut_top(46.0).inset(0.0, 4.0);
                    ui.button(f.cut_right(90.0), None, tr("Connect"), Kind::Primary, Act::Submit(Field::WifiPassword));
                    f.cut_right(8.0);
                    ui.field(f, Field::WifiPassword, tr("Password"), Some(g::KEY), font::BODY);
                }
            }
        }
        Quick::Bluetooth => {
            for d in &st.net.devices {
                let mut r = a.cut_top(48.0).inset(space::ROW, 2.0);
                ui.p.icon(device_glyph(d), r.cut_left(20.0), 15.0, if d.connected { c.accent } else { c.dim });
                r.cut_left(12.0);
                let busy = st.net.linking == Some(d.id);
                // Headphones can be called from here. A mouse, a keyboard or a gamepad comes by itself.
                let sounds = matches!(d.kind, Device::Headphones | Device::Speaker);
                if sounds && !busy {
                    let label = if d.connected { tr("Disconnect") } else { tr("Connect") };
                    let w = ui.p.measure(label, font::BODY, 600).ceil() + 28.0;
                    ui.button(r.cut_right(w).center(w, 30.0), None, label, Kind::Normal, Act::Link(d.id, !d.connected)).detail = d.name.clone();
                    r.cut_right(8.0);
                }
                if let Some(b) = d.battery {
                    ui.right(&format!("{b}%"), r.cut_right(44.0), font::SMALL, 600, c.dim);
                }
                ui.text(&d.name, rect(r.x, r.y + 4.0, r.w, 20.0), font::BODY, 600, c.text);
                let (sub, col) = match d.connected {
                    true if busy => (tr("Disconnecting…"), c.dim),
                    true => (tr("Connected"), c.dim),
                    false if busy => (tr("Connecting…"), c.dim),
                    false if st.net.unreached == Some(d.id) => (tr("Could not connect"), c.warn),
                    false if sounds => (tr("Paired"), c.dim),
                    false => (tr("Connects when you switch it on"), c.dim),
                };
                ui.text(sub, rect(r.x, r.y + 22.0, r.w, 16.0), font::SMALL, 400, col);
            }
        }
        Quick::Sound => {
            ui.text(tr("Play through"), a.cut_top(space::LABEL).inset(4.0, 0.0), font::SMALL, 600, c.dim);
            for d in &st.sound.devices {
                let r = a.cut_top(CHOICE).inset(0.0, 2.0);
                choice(ui, r, &d.name, d.id == st.sound.device, Act::Output(d.id.clone()));
            }
            a.cut_top(GAP);
            ui.text(tr("Apps"), a.cut_top(space::LABEL).inset(4.0, 0.0), font::SMALL, 600, c.dim);
            sessions(ui, a);
        }
        Quick::Main if st.mixer => sessions(ui, a),
        _ => {}
    }
}

fn sound_height(st: &State) -> f32 {
    space::LABEL + st.sound.devices.len() as f32 * CHOICE + GAP + space::LABEL + session_height(st)
}
fn session_height(st: &State) -> f32 {
    st.sound.sessions.len().max(1) as f32 * 56.0
}

fn sessions(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    if st.sound.sessions.is_empty() {
        ui.text(tr("Nothing is playing"), a.cut_top(40.0).inset(4.0, 0.0), font::BODY, 400, c.faint);
    }
    for s in &st.sound.sessions {
        let mut r = a.cut_top(56.0).inset(4.0, 2.0);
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
        ui.p.fill(b, 3.0, c.track);
        ui.p.fill(rect(b.x, b.y, (b.w * v).max(6.0), 6.0), 3.0, c.accent);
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
    fn everyone_who_listens_is_named() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, lang: Default::default(), accent: None };
        let mut st = State::new(Default::default(), look);
        assert!(foot(&st).is_empty());
        st.apps = vec![smooth_platform::apps::App { id: "Phone_8wek!App".into(), name: "Phone".into(), ..Default::default() }];
        st.in_use.microphone = vec!["Phone_8wek".into(), r"C:\Chat\Chat.exe".into(), r"C:\Chat\Chat.exe".into()];
        st.in_use.camera = vec![r"C:\Chat\Chat.exe".into()];
        let lines = foot(&st);
        assert_eq!((lines[0].0, lines[1].0, lines.len()), (g::MIC, g::CAMERA, 2));
        assert!(lines[0].2.ends_with(": Chat, Phone") && lines[1].2.ends_with(": Chat"), "{lines:?}");
    }
    #[test]
    fn mixer_keeps_volume_and_tray_in_place() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, lang: Default::default(), accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let closed = size(&st, ctx, Quick::Main);
        st.mixer = true;
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(session_height(&st), 56.0);
        st.sound.sessions = vec![smooth_platform::audio::Session { exe: String::new(), volume: 0.5, muted: false, playing: true }; 10];
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(session_height(&st), 560.0);
    }
}
