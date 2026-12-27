//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

use space::{GAP, PAD, ROUND};

const W: f32 = space::WIDE;
const FIELD: f32 = 42.0;
const COLS: usize = 6;
const TILE: f32 = 84.0;
/// Down to the list: the name, and the field for the search.
const TOP: f32 = PAD - space::HEAD_SLACK + space::HEAD + GAP + FIELD + GAP;
/// Below the last result.
const SLACK: f32 = space::slack(space::LINE, space::SIGN);
pub const ROWS: usize = 7;
/// Where it says that there is nothing.
const NOTHING: f32 = 110.0;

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
    let group = |h: f32| if h > 0.0 { GAP + space::LABEL + h } else { 0.0 };
    space::LABEL + pins as f32 * TILE + group(recent(st).div_ceil(2) as f32 * space::LINE) + group(if listed(st).is_empty() { 0.0 } else { apps * space::LINE })
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    // Pins, recent files and the beginning of all apps, so that it is clear there is more below.
    let list = tall(st, pinned(st).len().div_ceil(COLS).clamp(1, 3), 5.5);
    let whole = TOP + list + PAD;
    // What is found takes the place it needs.
    let whole = if searching(st) { TOP + space::BUTTON + GAP + found(st) + PAD - SLACK } else { whole };
    (W.min(ctx.w - 24.0), whole.min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let st = ui.st;
    // The list goes on down to the edge of the panel.
    let mut a = ui.panel_in((space::HEAD_SLACK, if searching(st) { SLACK } else { PAD }));
    let mut h = ui.head(&mut a, tr("Start"), None);
    // Behind a menu, so that no single click turns the computer off.
    ui.head_key(&mut h, g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power)));
    ui.gear(&mut h, tr("Windows settings"), Act::Url("ms-settings:".into()));
    let top = a.cut_top(FIELD).inset(space::ROW, 0.0);
    ui.field(top, Field::Search, tr("Search apps, files and settings"), Some(g::SEARCH), font::TITLE);
    a.cut_top(GAP);
    if searching(st) {
        return results(ui, a);
    }
    ui.out.body = Some((a, tall(st, pinned(st).len().div_ceil(COLS).max(1), listed(st).len() as f32) + PAD));
}
fn recent(st: &State) -> usize {
    if st.cfg.search.recent {
        st.recent.len().min(6)
    } else {
        0
    }
}

fn tile(ui: &mut Ui, r: Rect, id: &str) {
    let q = r.inset(2.0, 2.0);
    let name = app(ui, q, id);
    ui.picture(&IconRef::App(id.into()), rect(q.cx() - 17.0, q.y + 12.0, 34.0, 34.0));
    ui.center(&name, rect(q.x + 1.0, q.bottom() - 28.0, q.w - 2.0, 20.0), font::SMALL, 400, ui.c.text);
}
/// Makes an area start an app. Returns what the app is called.
fn app(ui: &mut Ui, r: Rect, id: &str) -> String {
    let name = ui.st.app_name(id);
    ui.spot(r, &name, ROUND, Act::Launch(id.into())).alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    name
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    ui.label(&mut a, tr("Pinned"));
    let pins = pinned(st);
    let mut rows = a.cut_top(pins.len().div_ceil(COLS).max(1) as f32 * TILE);
    let theirs = st.windows_pins().is_some();
    if pins.is_empty() {
        let why = if theirs { tr("Nothing is pinned in the Start menu of Windows") } else { tr("Right-click an app to pin it here") };
        ui.empty(rows, g::PIN, why, "");
    }
    for row in pins.chunks(COLS) {
        for (id, r) in row.iter().zip(rows.cut_top(TILE).columns(COLS, 0.0)) {
            let from = ui.out.spots.len();
            tile(ui, r, id);
            // Their order is that of Windows.
            if !theirs {
                ui.tile(from, r.inset(2.0, 2.0), ROUND, Tile::Pin(id.clone()));
            }
        }
    }
    if recent(st) > 0 {
        a.cut_top(GAP);
        ui.label(&mut a, tr("Recent"));
        let mut rows = a.cut_top(recent(st).div_ceil(2) as f32 * space::LINE);
        for row in st.recent[..recent(st)].chunks(2) {
            for ((name, path), r) in row.iter().zip(rows.cut_top(space::LINE).columns(2, 0.0)) {
                let r = r.inset(space::APART, space::APART);
                ui.spot(r, name, space::ROUND, Act::Url(path.clone())).alt = Act::Open(What::Menu(Menu::File(path.clone())));
                ui.row(r.inset(-space::APART, 0.0), Sign::Picture(&IconRef::File(path.clone())), name, ("", c.dim), 0.0);
            }
        }
    }
    // The list takes a moment after the start.
    if listed(st).is_empty() {
        return;
    }
    a.cut_top(GAP);
    ui.label(&mut a, tr("All apps"));
    for x in listed(st) {
        let r = Ui::next_row(&mut a);
        let name = app(ui, r, &x.id);
        ui.row(r, Sign::Picture(&IconRef::App(x.id.clone())), &name, ("", c.dim), 0.0);
    }
}

/// The results there is room for. With each: does a group begin there, and what its second line says.
fn lines(st: &State) -> impl Iterator<Item = (&Hit, bool, String)> {
    let shown = &st.results[..st.results.len().min(ROWS)];
    shown.iter().enumerate().map(move |(i, h)| {
        let best = i == 0;
        let begins = i < 2 || shown[i - 1].scope != h.scope;
        // The first one has no heading that says what it is.
        let sub = match h.sub.as_str() {
            "" if best => h.kind.to_string(),
            s if best => format!("{} · {s}", h.kind),
            s => s.to_string(),
        };
        (h, begins, sub)
    })
}
fn found(st: &State) -> f32 {
    if st.results.is_empty() {
        return NOTHING;
    }
    lines(st).map(|(_, begins, _)| space::LINE + if begins { GAP + space::LABEL } else { 0.0 }).sum::<f32>() - GAP
}

fn results(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let scopes = [(Scope::All, tr("All")), (Scope::Apps, tr("Apps")), (Scope::Files, tr("Files")), (Scope::Settings, tr("Settings"))];
    let scopes: Vec<_> = scopes.into_iter().filter(|s| s.0 != Scope::Files || st.cfg.search.files).map(|(s, name)| (name.to_string(), s == st.scope, Act::Scope(s))).collect();
    ui.tabs(a.cut_top(space::BUTTON).inset(space::ROW, 0.0), &scopes);
    a.cut_top(GAP);
    if st.results.is_empty() {
        ui.empty(a, g::SEARCH, tr("Nothing found"), "");
        return;
    }
    for (i, (h, begins, sub)) in lines(st).enumerate() {
        let best = i == 0;
        if begins {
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
        }
        let q = Ui::next_row(&mut a);
        if i == st.selected {
            ui.out.ring = Some((q, space::ROUND));
        }
        let menu = crate::search::menu(h).map(|m| Act::Open(What::Menu(m)));
        let s = ui.spot(q, &format!("{}. {}", h.title, h.kind), space::ROUND, Act::Result(i));
        s.role = Role::Radio(i == st.selected);
        s.alt = menu.clone().unwrap_or(Act::None);
        let switch = crate::search::switch(st, &h.act);
        // The dots end where everything else does, not the invisible button around them.
        let wide = if switch.is_some() {
            42.0
        } else if menu.is_some() {
            space::KEY - space::OUT
        } else {
            0.0
        };
        let end = ui.row(q, Sign::Picture(&h.icon), &h.title, (&sub, c.dim), wide).1;
        if let Some((on, act)) = switch {
            ui.lone_toggle(end, on, &h.title, act);
        } else if let Some(act) = menu {
            ui.icon_button(rect(end.x, end.cy() - space::KEY / 2.0, space::KEY, space::KEY), g::MORE, tr("More options"), act);
        }
    }
}
