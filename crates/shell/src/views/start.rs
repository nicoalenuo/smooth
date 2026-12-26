//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

use space::{GAP, PAD};

/// The tiles of the pins come out square.
const W: f32 = COLS as f32 * TILE + 2.0 * (PAD + space::INSET);
const FIELD: f32 = 48.0;
const COLS: usize = 6;
const TILE: f32 = 84.0;
/// An app in the list of all of them.
const LINE: f32 = space::LINE;
const RECENT: f32 = 44.0;
/// The part below the line: who is signed in, and the buttons. They are in the middle of it.
const FOOT: f32 = 56.0;
pub const ROWS: usize = 7;
const ROW: f32 = space::LINE;
/// The first result is larger than the others.
const BEST: f32 = 58.0;
const CHIPS: f32 = 30.0;
/// Room for the most there can be: the chips, the best answer, and the others in three groups.
const FOUND: f32 = CHIPS + GAP + space::LABEL + BEST + 3.0 * (GAP + space::LABEL) + 8.0 * space::INSET + (ROWS - 1) as f32 * ROW;

/// What is pinned in Start: the same as in Windows, or the user's choice, or else the taskbar's pins.
pub fn pinned(st: &State) -> Vec<String> {
    match st.windows_pins().or(st.cfg.bar.start_pins.as_ref()) {
        Some(p) => p.clone(),
        None => st.pins().to_vec(),
    }
}
/// The apps listed below the pins.
fn listed(st: &State) -> &[smooth_platform::apps::App] {
    if st.cfg.search.all_apps {
        &st.apps
    } else {
        &[]
    }
}
fn searching(st: &State) -> bool {
    !st.draft(Field::Search).trim().is_empty()
}

/// How tall the list is with this many rows of pins and of all apps.
fn tall(st: &State, pins: usize, apps: f32) -> f32 {
    let group = |h: f32| if h > 0.0 { GAP + space::LABEL + space::group(h) } else { 0.0 };
    space::LABEL + space::group(pins as f32 * TILE) + group(recent(st).div_ceil(2) as f32 * RECENT) + group(if listed(st).is_empty() { 0.0 } else { apps * LINE })
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    // Pins, recent files and the beginning of all apps, so that it is clear there is more below.
    let list = tall(st, pinned(st).len().div_ceil(COLS).clamp(1, 3), 5.5);
    let whole = PAD + FIELD + GAP + list + FOOT;
    // Typing turns one into the other in place, so neither the results nor their number change the size.
    let whole = if searching(st) { whole.max(PAD + FIELD + GAP + FOUND + PAD) } else { whole };
    (W.min(ctx.w - 24.0), whole.min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let top = a.cut_top(FIELD);
    ui.field(top, Field::Search, tr("Search apps, files and settings"), Some(g::SEARCH), font::TITLE);
    a.cut_top(GAP);
    if searching(st) {
        return results(ui, a);
    }
    // Down to the edge of the panel, so that there is as much above the buttons as below them.
    a.h += PAD;
    let mut foot = a.cut_bottom(FOOT);
    ui.p.fill(rect(foot.x, foot.y, foot.w, 1.0), 0.0, c.line);
    ui.out.body = Some((a, tall(st, pinned(st).len().div_ceil(COLS).max(1), listed(st).len() as f32)));

    let me = foot.cut_left(260.0);
    let pic = rect(me.x, me.cy() - 15.0, 30.0, 30.0);
    ui.p.fill(pic, 15.0, c.accent);
    let name = if st.user.is_empty() { &st.cfg.general.name } else { &st.user };
    let initial: String = name.chars().next().unwrap_or('S').to_uppercase().collect();
    ui.center(&initial, pic, font::BODY, 600, c.on_accent);
    ui.text(name, rect(pic.right() + 10.0, me.y, me.w - 40.0, me.h), font::BODY, 600, c.text);
    ui.spot(rect(me.x - 4.0, me.cy() - 19.0, me.w, 38.0), tr("Account settings"), 19.0, Act::Url("ms-settings:yourinfo".into()));
    for (gl, l, act) in [
        // Behind a menu, so that no single click turns the computer off.
        (g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))),
        (g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into())),
    ] {
        let b = foot.cut_right(40.0);
        ui.icon_button(b.center(36.0, 36.0), gl, l, act).tip = Some(l.into());
    }
}
fn recent(st: &State) -> usize {
    if st.cfg.search.recent {
        st.recent.len().min(6)
    } else {
        0
    }
}

fn tile(ui: &mut Ui, r: Rect, id: &str) {
    let q = r.inset(4.0, 3.0);
    let name = app(ui, q, space::ROUND, id);
    ui.picture(&icon(ui.st, id), rect(q.cx() - 17.0, q.y + 12.0, 34.0, 34.0));
    ui.center(&name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), font::SMALL, 400, ui.c.text);
}
/// Makes an area start an app. Returns what the app is called.
fn app(ui: &mut Ui, r: Rect, round: f32, id: &str) -> String {
    let name = ui.st.app_name(id);
    ui.spot(r, &name, round, Act::Launch(id.into())).alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    name
}
fn icon(st: &State, id: &str) -> IconRef {
    IconRef::App(st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str()).into())
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    ui.label(&mut a, tr("Pinned"));
    let pins = pinned(st);
    let mut rows = ui.group(&mut a, pins.len().div_ceil(COLS).max(1) as f32 * TILE);
    let theirs = st.windows_pins().is_some();
    if pins.is_empty() {
        let why = if theirs { tr("Nothing is pinned in the Start menu of Windows") } else { tr("Right-click an app to pin it here") };
        ui.text(why, rows.inset(space::ROW, 0.0), font::BODY, 400, c.faint);
    }
    for row in pins.chunks(COLS) {
        for (id, r) in row.iter().zip(rows.cut_top(TILE).columns(COLS, 0.0)) {
            let from = ui.out.spots.len();
            tile(ui, r, id);
            // Their order is that of Windows.
            if !theirs {
                ui.tile(from, r.inset(4.0, 3.0), space::ROUND, Tile::Pin(id.clone()));
            }
        }
    }
    if recent(st) > 0 {
        a.cut_top(GAP);
        ui.label(&mut a, tr("Recent"));
        let mut rows = ui.group(&mut a, recent(st).div_ceil(2) as f32 * RECENT);
        for row in st.recent[..recent(st)].chunks(2) {
            for ((name, path), r) in row.iter().zip(rows.cut_top(RECENT).columns(2, 0.0)) {
                ui.spot(r, name, space::ROW_ROUND, Act::Url(path.clone())).alt = Act::Open(What::Menu(Menu::File(path.clone())));
                let mut r = r.inset(space::ROW, 0.0);
                ui.picture(&IconRef::File(path.clone()), r.cut_left(24.0).center(24.0, 24.0));
                r.cut_left(12.0);
                ui.text(name, r, font::BODY, 400, c.text);
            }
        }
    }
    // The list takes a moment after the start.
    if listed(st).is_empty() {
        return;
    }
    a.cut_top(GAP);
    ui.label(&mut a, tr("All apps"));
    let mut rows = ui.group(&mut a, listed(st).len() as f32 * LINE);
    for x in listed(st) {
        let r = rows.cut_top(LINE);
        let name = app(ui, r, space::ROW_ROUND, &x.id);
        let mut r = r.inset(space::ROW, 0.0);
        ui.picture(&icon(st, &x.id), r.cut_left(24.0).center(24.0, 24.0));
        r.cut_left(12.0);
        ui.text(&name, r, font::BODY, 400, c.text);
    }
}

fn results(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut chips = a.cut_top(CHIPS);
    a.cut_top(GAP);
    for (scope, name) in [(Scope::All, tr("All")), (Scope::Apps, tr("Apps")), (Scope::Files, tr("Files")), (Scope::Settings, tr("Settings"))] {
        if scope == Scope::Files && !st.cfg.search.files {
            continue;
        }
        let r = chips.cut_left(ui.p.measure(name, font::SMALL, 600).ceil() + 28.0);
        chips.cut_left(6.0);
        let on = st.scope == scope;
        ui.p.fill(r, CHIPS / 2.0, if on { c.accent } else { c.track });
        ui.center(name, r, font::SMALL, 600, if on { c.on_accent } else { c.text });
        ui.spot(r, name, CHIPS / 2.0, Act::Scope(scope)).role = Role::Radio(on);
    }
    if st.results.is_empty() {
        ui.empty(a, g::SEARCH, tr("Nothing found"), "");
        return;
    }
    let mut group = None;
    let mut rows = a;
    for (i, h) in st.results.iter().take(ROWS).enumerate() {
        let best = i == 0;
        if best || group != Some(h.scope) {
            let name = match h.scope {
                _ if best => tr("Best match"),
                Scope::All => tr("Result"),
                Scope::Apps => tr("Apps"),
                Scope::Files => tr("Files"),
                Scope::Settings => tr("Settings"),
            };
            if !best {
                a.cut_top(GAP);
            }
            ui.label(&mut a, name);
            // All of one kind that follow each other share a card.
            let more = st.results[i..].iter().take(ROWS - i).take_while(|x| x.scope == h.scope).count();
            rows = ui.group(&mut a, if best { BEST } else { more as f32 * ROW });
        }
        group = (!best).then_some(h.scope);
        let q = rows.cut_top(if best { BEST } else { ROW });
        if i == st.selected {
            ui.out.ring = Some((q, space::ROW_ROUND));
        }
        let menu = crate::search::menu(h).map(|m| Act::Open(What::Menu(m)));
        let s = ui.spot(q, &format!("{}. {}", h.title, h.kind), space::ROW_ROUND, Act::Result(i));
        s.role = Role::Radio(i == st.selected);
        s.alt = menu.clone().unwrap_or(Act::None);
        let mut r = q.inset(space::ROW, 0.0);
        let size = if best { 32.0 } else { 24.0 };
        ui.picture(&h.icon, r.cut_left(size).center(size, size));
        r.cut_left(12.0);
        if let Some((on, act)) = crate::search::switch(st, &h.act) {
            ui.toggle(r.cut_right(42.0).center(42.0, 30.0), 0.0, 12.0, on, &h.title, act);
            r.cut_right(8.0);
        }
        if let Some(act) = menu {
            ui.icon_button(r.cut_right(30.0).center(30.0, 30.0), g::MORE, tr("More options"), act);
            r.cut_right(8.0);
        }
        let sub = match h.sub.as_str() {
            "" if best => h.kind.to_string(),
            s if best => format!("{} · {s}", h.kind),
            s => s.to_string(),
        };
        let size = if best { font::TITLE } else { font::BODY };
        if sub.is_empty() {
            ui.text(&h.title, r, size, 600, c.text);
        } else {
            ui.text(&h.title, rect(r.x, r.cy() - 19.0, r.w, 20.0), size, 600, c.text);
            ui.text(&sub, rect(r.x, r.cy() + 1.0, r.w, 17.0), font::SMALL, 400, c.dim);
        }
    }
}
