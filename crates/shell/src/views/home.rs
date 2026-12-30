//! The main panel: things kept, the day.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::Align;
use smooth_core::color::Color;
use smooth_core::config::Card;
use smooth_core::date::{countdown, exact, minutes};
use smooth_core::i18n::{capital, long_date, month, tr, weekday_short};
use smooth_core::{rect, Rect};
use space::{KEY, NEXT, PAD, PART, ROW, SMALL};

const W: f32 = space::WIDE;
/// Where the rows are, from side to side.
const INNER: f32 = W - 2.0 * space::SIDE;
/// The most room for the list, which scrolls from there on: three notifications.
const LIST: f32 = 3.0 * (NOTE + TEXT);
/// Its names, and what is between them and the first row.
const NAMES: f32 = space::BUTTON + 6.0;
/// The line with the name of the month.
const MONTH: f32 = 34.0;
/// Someone who uses the microphone or the camera.
const USE: f32 = space::LINE;
/// How full the phone is, above its notifications, or the PC.
pub(super) const CHARGE: f32 = 64.0;
/// A week of the calendar, and the light on one of its days.
const DAY: f32 = 40.0;
const DAY_LIT: f32 = 36.0;

fn tabs(st: &State) -> Vec<Tab> {
    let h = &st.cfg.home;
    let on = |t: &Tab| match t {
        Tab::Stash => h.stash,
        Tab::Notes => h.notifications,
        Tab::Phone => st.phone.is_some(),
    };
    h.tabs.iter().copied().filter(on).collect()
}
/// The notifications in a tab. Those of the phone have their own while it is there, and nothing is in two of them.
pub fn whose(st: &State, t: Tab) -> Option<Whose> {
    match t {
        Tab::Stash => None,
        Tab::Notes if st.phone.is_some() => Some(Whose::Pc),
        Tab::Notes => Some(Whose::All),
        Tab::Phone => Some(Whose::Phone),
    }
}
/// What such a tab is called, and how many there are.
fn notes_name(st: &State, whose: Whose) -> String {
    let name = match whose {
        Whose::All => tr("Notifications"),
        Whose::Pc => tr("Computer"),
        Whose::Phone => tr("Phone"),
    };
    counted(name, st.unread(whose))
}
fn counted(name: &str, n: usize) -> String {
    if n > 0 {
        format!("{name}  {n}")
    } else {
        name.to_string()
    }
}
/// The tab on show; the chosen one may have been switched off.
pub fn tab(st: &State) -> Option<Tab> {
    let t = tabs(st);
    t.iter().copied().find(|x| *x == st.tab).or(t.first().copied())
}
fn weeks(st: &State) -> usize {
    if !st.month {
        return 1;
    }
    let first = smooth_core::date::Date::new(st.day.y, st.day.m, 1);
    let start = first.week_start(st.look.monday);
    ((first.days() - start.days()) as usize + first.month_len() as usize).div_ceil(7)
}
/// How tall all rows of the list are, or what is said when there are none.
fn whole_list(st: &State, sh: &Shared, t: Tab) -> f32 {
    match whose(st, t) {
        Some(whose) => list_of(st, sh, whose),
        None if rows(st, t) == 0 => EMPTY,
        None => rows(st, t) as f32 * space::LINE,
    }
}
fn notes_height(st: &State, sh: &Shared, whose: Whose) -> f32 {
    st.note_rows(whose).iter().map(|r| message(st, sh, r).tall + doing(r[0])).sum()
}

/// How tall a list is that has nothing in it, with the words that say so.
pub(super) const EMPTY: f32 = 72.0;

/// The parts there is something to show on, and how tall they are.
fn cards(st: &State, sh: &Shared) -> Vec<(Card, f32)> {
    let h = &st.cfg.home;
    let tall = |c: Card| match c {
        Card::Lists => {
            let used = uses(st).len() as f32 * USE;
            let charge = if tab(st) == Some(Tab::Phone) { CHARGE } else { 0.0 };
            tab(st).map(|t| NAMES + charge + whole_list(st, sh, t).min(LIST) + used).or((used > 0.0).then_some(used))
        }
        Card::Calendar => h.calendar.then(|| MONTH + 22.0 + weeks(st) as f32 * DAY),
    };
    h.cards.iter().filter_map(|c| Some((*c, tall(*c)?))).collect()
}

/// What is empty above the time, and at the end of the last part.
fn slack(st: &State, sh: &Shared, ctx: Ctx) -> (f32, f32) {
    let below = if super::quick::tray_height(st, ctx).is_some() {
        super::quick::TRAY_SLACK
    } else {
        match cards(st, sh).last().map(|c| c.0) {
            Some(Card::Calendar) => space::slack(DAY, DAY_LIT),
            Some(Card::Lists) if tab(st).is_none() => space::slack(USE, space::SIGN),
            Some(Card::Lists) if tab(st).is_some_and(|t| rows(st, t) > 0) => space::UNDER,
            _ => 0.0,
        }
    };
    (space::HEAD_SLACK, below)
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx) -> (f32, f32) {
    let (above, below) = slack(st, sh, ctx);
    let parts: f32 = cards(st, sh).iter().map(|c| c.1).chain(super::quick::tray_height(st, ctx)).map(|h| h + PART).sum();
    // The first one is as close to the head as in every panel.
    (W, (2.0 * PAD + space::HEAD + (space::GAP + parts - PART).max(0.0) - above - below).min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let (st, sh) = (ui.st, ui.p.shared());
    let mut a = ui.panel_in(slack(st, sh, ui.ctx));
    let mut now = ui.head(&mut a, &st.clock(minutes(st.now)), None);
    ui.gear(&mut now, tr("Date and time"), Act::Url("ms-settings:dateandtime".into()));
    ui.text(&capital(&long_date(st.today())), now, font::BODY, 400, ui.c.dim);
    for (card, tall) in cards(st, sh) {
        let r = a.cut_top(tall);
        a.cut_top(PART);
        let from = ui.out.spots.len();
        // The ground of the part, to take it by.
        ui.spot(r, "", 0.0, Act::None).glow = None;
        match card {
            Card::Lists => lists(ui, r),
            Card::Calendar => calendar(ui, r),
        }
        ui.tile(from, r, space::ROUND, Tile::Card(card));
    }
    if let Some(tall) = super::quick::tray_height(st, ui.ctx) {
        super::quick::background(ui, a.cut_top(tall));
    }
}

/// The name of a program that uses the microphone or the camera. Desktop programs are known by their path, the others by the
/// first part of their id.
pub fn user_name(st: &State, w: &str) -> String {
    st.apps.iter().find(|a| a.id.split('!').next() == Some(w) || a.target.eq_ignore_ascii_case(w)).map_or_else(|| st.app_name(w), |a| a.name.clone())
}
/// Who is listening or watching right now: what for, and their names.
pub(super) fn uses(st: &State) -> Vec<(char, Color, &'static str, String, Menu)> {
    let row = |(glyph, color, what, list, menu): (char, Color, &'static str, &Vec<String>, Menu)| {
        let mut names: Vec<String> = list.iter().map(|w| user_name(st, w)).collect();
        names.sort();
        names.dedup();
        (!names.is_empty()).then(|| (glyph, color, what, names.join(", "), menu))
    };
    let microphone = Menu::Page(tr("Microphone privacy"), "ms-settings:privacy-microphone");
    let camera = Menu::Page(tr("Camera privacy"), "ms-settings:privacy-webcam");
    let all = [(g::MIC, st.pal.warn, tr("Using the microphone"), &st.in_use.microphone, microphone), (g::CAMERA, st.pal.good, tr("Using the camera"), &st.in_use.camera, camera)];
    all.into_iter().filter_map(row).collect()
}
/// A row for each, with signs in a column this wide. The microphone can be muted there.
pub(super) fn in_use(ui: &mut Ui, a: &mut Rect, room: f32) {
    let st = ui.st;
    for (glyph, color, what, names, menu) in uses(st) {
        let r = Ui::next_row(a);
        ui.ground(r, &format!("{what}: {names}"), menu);
        let (mutes, muted) = (glyph == g::MIC && !st.sound.input.is_empty(), glyph == g::MIC && super::bar::silenced(st));
        let says = if muted { tr("Turn on") } else { tr("Mute") };
        let wide = if mutes { ui.wide(None, says) } else { 0.0 };
        let (sign, end) = ui.row(r, Sign::Room(room), &names, ("", ui.c.dim), wide);
        let (glyph, color) = if muted { (g::MIC_OFF, ui.c.bad) } else { (glyph, color) };
        ui.glyph(glyph, sign, space::GLYPH, color);
        if mutes {
            let b = ui.button(end.center(wide, space::BUTTON), None, says, Kind::Normal, Act::MuteMicrophone(!muted));
            (b.label, b.role) = (tr("Mute microphone").into(), Role::Toggle(muted));
        }
    }
}

/// How full the phone is, and what makes it ring.
fn charge(ui: &mut Ui, r: Rect) {
    let (st, mut r) = (ui.st, r.inset(ROW, 0.0));
    let Some((name, (full, charging))) = &st.phone else { return };
    let (glyph, says) = if st.phone_rings { (g::STOP, tr("Stop the ringing")) } else { (g::BELL, tr("Make it ring")) };
    let wide = ui.wide(Some(glyph), says);
    ui.button(r.cut_right(wide).center(wide, space::BUTTON), Some(glyph), says, Kind::Normal, Act::RingPhone(!st.phone_rings));
    let says = if *charging { format!("{full}% · {}", tr("Charging")) } else { format!("{full}%") };
    ui.charge(r, (*full, *charging), name, &says);
}
fn lists(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    // They stay above the notifications, which look the same but scroll.
    let Some(on) = tab(st) else { return in_use(ui, &mut a, FACE) };
    let name = |t: Tab| whose(st, t).map_or_else(|| counted(tr("Stash"), st.stash.items.len()), |w| notes_name(st, w));
    let mut head = a.cut_top(NAMES).inset(ROW, 0.0);
    head.h = space::BUTTON;
    let rows = rows(st, on);
    if rows > 0 {
        ui.row_key(&mut head, g::DELETE, tr("Clear everything"), whose(st, on).map_or(Act::StashClear, Act::NotesClear));
        head.cut_right(NEXT);
    }
    let all = tabs(st);
    if all.len() > 1 {
        let items: Vec<_> = all.iter().map(|t| (name(*t), *t == on, Act::Tab(*t))).collect();
        let from = ui.out.spots.len();
        ui.tabs(head, &items);
        for (s, t) in ui.out.spots[from..].iter_mut().zip(all) {
            let t = Tile::Tab(t);
            if st.moving.as_ref() == Some(&t) {
                ui.out.ring = Some((s.r, space::ROUND));
            }
            s.tile = Some(t);
        }
    } else {
        ui.text(&name(on), head, font::TITLE, 600, c.text);
    }
    in_use(ui, &mut a, FACE);
    if on == Tab::Phone {
        charge(ui, a.cut_top(CHARGE));
    }
    let list = a;
    if rows == 0 {
        // As far from what comes next as from the names, whatever is empty there.
        let last = cards(st, ui.p.shared()).last().is_some_and(|c| c.0 == Card::Lists) && super::quick::tray_height(st, ui.ctx).is_none();
        let below = if last { PAD } else { PART + space::slack(MONTH, 12.0) };
        let list = list.offset(0.0, (below - (NAMES - space::BUTTON) - space::slack(space::BUTTON, 12.0)) / 2.0);
        match whose(st, on) {
            Some(whose) => no_notes(ui, list, whose),
            None => ui.empty(list, g::STASH, tr("Nothing here yet"), ""),
        }
    } else {
        ui.out.body = Some((list, whole_list(st, ui.p.shared(), on)));
    }
}

/// How tall they are, or what is said when there are none.
fn list_of(st: &State, sh: &Shared, whose: Whose) -> f32 {
    match st.unread(whose) {
        0 if denied(st, whose) => 108.0,
        0 => EMPTY,
        _ => notes_height(st, sh, whose),
    }
}
/// Are there none because Windows keeps them to itself?
fn denied(st: &State, whose: Whose) -> bool {
    st.notes_denied && whose != Whose::Phone
}
fn no_notes(ui: &mut Ui, list: Rect, whose: Whose) {
    if !denied(ui.st, whose) {
        return ui.empty(list, g::BELL, tr("No notifications"), "");
    }
    ui.empty(rect(list.x, list.y, list.w, list.h - 40.0), g::BELL, tr("Windows is not sharing notifications"), "");
    let b = rect(list.cx() - 80.0, list.bottom() - 44.0, 160.0, space::BUTTON);
    ui.button(b, None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-notifications".into()));
}
/// The notifications and the stash by themselves, as they open from the bar.
fn notes_slack(st: &State, on: Tab) -> (f32, f32) {
    (space::HEAD_SLACK, if st.waiting(on) == 0 { 0.0 } else { space::UNDER })
}
/// Is the battery of the phone above them, as in the main panel?
fn charges(st: &State, on: Tab) -> bool {
    on == Tab::Phone && st.phone.is_some()
}
fn notes_list(st: &State, sh: &Shared) -> f32 {
    st.whose().map_or(st.waiting(Tab::Stash) as f32 * space::LINE, |w| list_of(st, sh, w))
}
pub fn notes_size(st: &State, sh: &Shared, ctx: Ctx) -> (f32, f32) {
    let on = st.note_tab();
    let (above, below) = notes_slack(st, on);
    let charge = if charges(st, on) { CHARGE } else { 0.0 };
    (W, (2.0 * PAD + space::HEAD + space::GAP + charge + notes_list(st, sh).min(2.0 * LIST) - above - below).min(ctx.h - 90.0))
}
pub fn draw_notes(ui: &mut Ui) {
    let st = ui.st;
    let (on, whose, all) = (st.note_tab(), st.whose(), st.note_tabs());
    let mut a = ui.panel_in(notes_slack(st, on));
    let title = match on {
        _ if all.len() > 1 => "",
        Tab::Notes => tr("Notifications"),
        Tab::Phone => tr("Phone"),
        Tab::Stash => tr("Stash"),
    };
    let mut head = ui.head(&mut a, title, None);
    if whose.is_some() {
        ui.gear(&mut head, tr("Notifications"), Act::Url("ms-settings:notifications".into()));
    }
    if st.waiting(on) > 0 {
        ui.head_key(&mut head, g::DELETE, tr("Clear everything"), whose.map_or(Act::StashClear, Act::NotesClear));
    }
    if all.len() > 1 {
        let name = |t: Tab| match t {
            Tab::Notes => tr("Computer"),
            Tab::Phone => tr("Phone"),
            Tab::Stash => tr("Stash"),
        };
        let items: Vec<_> = all.iter().map(|t| (counted(name(*t), st.waiting(*t)), *t == on, Act::NotesTab(*t))).collect();
        ui.tabs(head, &items);
    }
    ui.closes(0.0, head.right());
    if charges(st, on) {
        charge(ui, a.cut_top(CHARGE));
    }
    match whose {
        Some(whose) if st.unread(whose) == 0 => no_notes(ui, a, whose),
        _ => ui.out.body = Some((a, notes_list(st, ui.p.shared()))),
    }
}

/// One line for each timer, and one to start another.
pub(super) fn timers_height(st: &State) -> f32 {
    let gap = if st.timers.is_empty() { 0.0 } else { space::SIDE };
    st.timers.len() as f32 * space::LINE + gap + space::BUTTON
}
fn timer(ui: &mut Ui, r: Rect, t: &Timer) {
    let c = ui.c;
    // Nothing to click on but its buttons, and yet a row with a cross.
    ui.spot(r.inset(0.0, space::APART), &format!("{}: {}", tr("Timer"), exact(t.total)), 0.0, Act::None).glow = None;
    let mut a = r.inset(ROW, 0.0);
    let left = t.left().as_secs_f32();
    let ring = a.cut_left(34.0);
    ui.ring(ring, left / t.total.max(1) as f32, super::bar::timer_color(&c, t));
    if t.focus {
        ui.glyph(g::FOCUS, ring, space::MINOR, c.dim);
    }
    a.cut_left(10.0);
    let now = countdown(left.ceil() as i64);
    // The room of as many digits, so that what follows stays where it is.
    let w = ui.p.measure(&now.replace(|c: char| c.is_ascii_digit(), "0"), font::HEAD, 600).ceil() + 7.0;
    ui.text(&now, a.cut_left(w), font::HEAD, 600, if t.paused.is_some() { c.dim } else { c.text });
    ui.row_key(&mut a, g::CLOSE, tr("End"), Act::TimerStop(t.id));
    a.cut_right(4.0);
    let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
    ui.icon_button(a.cut_right(KEY).center(KEY, KEY), gl, l, Act::TimerPause(t.id));
    ui.text(&format!("/ {}", exact(t.total)), a, font::SMALL, 400, c.dim);
}
pub(super) fn timers(ui: &mut Ui, mut r: Rect) {
    let st = ui.st;
    for t in &st.timers {
        timer(ui, r.cut_top(space::LINE), t);
    }
    if !st.timers.is_empty() {
        r.cut_top(space::SIDE);
    }
    let mut a = r.cut_top(space::BUTTON).inset(ROW, 0.0);
    if !st.timers.iter().any(|t| t.focus) {
        let says = format!("{FOCUS} min");
        let s = ui.button(a.cut_right(ui.wide(Some(g::FOCUS), &says)), Some(g::FOCUS), &says, Kind::Normal, Act::Focus);
        s.label = format!("{} {FOCUS} min", tr("Do not disturb"));
        s.tip = Some(tr("Do not disturb").into());
        a.cut_right(NEXT);
    }
    for n in [15, 5] {
        let says = format!("{n} min");
        ui.button(a.cut_right(ui.wide(None, &says)), None, &says, Kind::Normal, Act::Timer(n * 60)).label = format!("{} {n} min", tr("Timer"));
        a.cut_right(NEXT);
    }
    ui.field(a, Field::Timer, tr("Timer: 10 min"), Some(g::TIMER), font::BODY);
    if let Some(s) = ui.out.spots.last_mut() {
        s.label = tr("Set a timer").into();
    }
}

fn rows(st: &State, t: Tab) -> usize {
    whose(st, t).map_or(st.stash.items.len(), |w| st.note_rows(w).len())
}
/// Who sent a notification, and how many more there are.
pub(super) const FACE: f32 = 32.0;
/// How tall a notification is that has one line of text below its title, and one more of those lines.
const NOTE: f32 = 60.0;
const TEXT: f32 = 19.0;
/// How tall the button for the older messages of a chat is, next to when the last one came.
const FOLD: f32 = space::SIGN;
/// How many messages of a chat are in the list at once.
const LAST: usize = 3;
/// What a row of the list says below its title, each with how tall it is: a single message in one line or two, those of a chat
/// in one each, the newest at the end as in the chat itself. Unfolded, all of them and in full. What can be done with it comes
/// below.
struct Message {
    lines: Vec<(String, f32)>,
    /// How many there are beyond those that are in the list at once.
    more: usize,
    /// Is there anything to unfold?
    folds: bool,
    tall: f32,
}
fn message(st: &State, sh: &Shared, row: &[&smooth_platform::notify::Note]) -> Message {
    let mut lines: Vec<&str> = vec![];
    for n in row.iter().rev() {
        match n.said.len() {
            0 => lines.push(if n.body.is_empty() { &n.app } else { &n.body }),
            _ => lines.extend(n.said.iter().map(String::as_str)),
        }
    }
    let high = |s: &str| sh.measure(s, font::BODY, 400, Some(INNER - 2.0 * ROW - FACE - space::AFTER)).1.ceil().max(TEXT);
    let more = lines.len().saturating_sub(LAST);
    let most = if lines.len() == 1 { 2.0 * TEXT } else { TEXT };
    let folds = more > 0 || lines.iter().any(|s| high(s) > most + 3.0);
    let lines: Vec<_> = if st.unfolded.contains(&chat(row[0])) {
        // Where one ends could not be seen without anything between them.
        let apart = if lines.len() > 1 { 6.0 } else { 0.0 };
        lines.into_iter().map(|s| (s.to_string(), high(s) + apart)).collect()
    } else {
        let one = |s: &str| s.replace('\n', " ");
        lines[more..].iter().map(|s| (one(s), if high(&one(s)) > TEXT + 3.0 { most } else { TEXT })).collect()
    };
    let tall = NOTE - TEXT + lines.iter().map(|l| l.1).sum::<f32>();
    Message { lines, more, folds, tall }
}
/// How to get rid of something, always at the end of its row, and before that when it came. Cuts their places off the end of `r`.
fn since(ui: &mut Ui, r: &mut Rect, at: i64, label: &str, act: Act, fold: Option<(usize, bool, Act)>) {
    ui.row_key(r, g::CLOSE, label, act);
    r.cut_right(NEXT);
    if let Some((more, open, act)) = fold {
        // It stays where it is, so that the same place folds again what it has unfolded.
        let count = if more > 0 && !open { format!("+{more}") } else { String::new() };
        let says = match more {
            _ if open => tr("Show less").to_string(),
            0 => tr("Show more").to_string(),
            n => format!("{n} {}", tr("more")),
        };
        let wide = if count.is_empty() { 0.0 } else { ui.p.measure(&count, font::SMALL, 600).ceil() + 5.0 };
        let mut b = r.cut_right(wide + space::MINOR + 2.0 * NEXT).center(wide + space::MINOR + 2.0 * NEXT, FOLD);
        ui.p.fill(b, FOLD / 2.0, ui.c.track);
        let s = ui.spot(b, &says, FOLD / 2.0, act);
        (s.role, s.tip) = (Role::Toggle(open), Some(says));
        b = b.inset(NEXT, 0.0);
        ui.text(&count, b.cut_left(wide), font::SMALL, 600, ui.c.text);
        ui.glyph(if open { g::UP } else { g::DOWN }, b, space::MINOR, ui.c.text);
        r.cut_right(NEXT);
    }
    let ago = ago(ui.st, at);
    ui.right(&ago, r.cut_right(ui.p.measure(&ago, font::SMALL, 400).ceil() + 1.0), font::SMALL, 400, ui.c.dim);
    r.cut_right(NEXT);
}
/// How much taller it is for what can be done with it.
fn doing(n: &smooth_platform::notify::Note) -> f32 {
    match super::bar::offer_height(&n.later) {
        0.0 => 0.0,
        h => h + space::SIDE + ROW,
    }
}
pub fn ago(st: &State, utc: i64) -> String {
    let s = (super::bar::utc(st) - utc).max(0);
    match s {
        0..=59 => tr("now").into(),
        60..=3599 => format!("{} min", s / 60),
        3600..=86399 => format!("{} h", s / 3600),
        _ => smooth_core::i18n::plural((s / 86400) as u64, "day", "days", ["día", "días"]),
    }
}

pub fn body(ui: &mut Ui) {
    if let Some(t) = tab(ui.st) {
        list(ui, whose(ui.st, t));
    }
}
pub fn notes_body(ui: &mut Ui) {
    list(ui, ui.st.whose());
}
/// These notifications, or else the stash.
fn list(ui: &mut Ui, whose: Option<Whose>) {
    match whose {
        Some(whose) => notes(ui, whose),
        None => kept(ui),
    }
}
/// The rows of the stash.
fn kept(ui: &mut Ui) {
    let (st, c, mut a) = (ui.st, ui.c, ui.p.area());
    for i in &st.stash.items {
        let hit = Ui::next_row(&mut a);
        let title = super::clips::title(i);
        let s = ui.spot(hit, &format!("{}: {title}", tr("Copy")), space::ROUND, Act::StashCopy(i.id));
        s.alt = Act::Open(What::Menu(Menu::Stash(i.id)));
        s.take = Some(Take::Kept(i.id));
        let (sign, mut end) = ui.row(hit, Sign::Room(FACE), &title, (&super::clips::names(i), c.dim), 100.0);
        super::clips::tile(ui, i, sign.center(FACE, FACE));
        let menu = Menu::Stash(i.id);
        let from = ui.out.spots.len();
        since(ui, &mut end, i.at, tr("Delete"), Act::StashDelete(i.id), None);
        ui.about(from, menu);
        if i.pinned {
            ui.glyph(g::PIN, end.cut_right(20.0), space::MINOR, c.dim);
        }
    }
}
/// The rows of the notifications.
fn notes(ui: &mut Ui, whose: Whose) {
    let (st, c, mut a) = (ui.st, ui.c, ui.p.area());
    for row in st.note_rows(whose) {
        let (n, m) = (row[0], message(st, ui.p.shared(), &row));
        let mut q = a.cut_top(m.tall + doing(n)).inset(0.0, space::APART);
        let first = ui.out.spots.len();
        super::bar::note_spot(ui, q, n, &m.lines.iter().map(|l| l.0.as_str()).collect::<Vec<_>>().join(". "), space::ROUND);
        let mut r = q.cut_top(m.tall - 2.0 * space::APART).inset(ROW, 0.0);
        q.cut_top(space::SIDE);
        super::bar::offer(ui, q.inset(ROW, 0.0), &n.later, Field::Answer(n.id), |b| Act::NoteAnswer(n.id, b));
        let face = r.cut_left(FACE);
        ui.sender(n, rect(face.x, face.y + space::slack(NOTE, FACE) - space::APART, FACE, FACE));
        r.cut_left(space::AFTER);
        let mut r = r.center(r.w, m.tall - NOTE + 20.0 + TEXT);
        let (mut top, from, menu) = (r.cut_top(20.0), chat(n), Menu::Told(n.id));
        // Its cross is for all of the chat.
        let (label, act) = if row.len() > 1 { (tr("Dismiss all"), Act::NotesDismiss(from.clone())) } else { (tr("Dismiss"), Act::NoteDismiss(n.id)) };
        let fold = m.folds.then(|| (m.more, st.unfolded.contains(&from), Act::NotesFold(from)));
        since(ui, &mut top, n.at, label, act, fold);
        if n.from_phone() && whose != Whose::Phone {
            ui.glyph(g::PHONE, top.cut_right(space::MINOR), space::MINOR, c.dim);
            top.cut_right(NEXT);
        }
        ui.text(&n.title, top, font::BODY, 600, c.text);
        ui.about(first, menu);
        for (line, tall) in &m.lines {
            let r = r.cut_top(*tall);
            if *tall > TEXT {
                ui.para(line, r, font::BODY, c.dim);
            } else {
                ui.text(line, r, font::BODY, 400, c.dim);
            }
        }
    }
}

fn calendar(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let monday = st.look.monday;
    let today = st.today();
    let mut head = a.cut_top(MONTH);
    head.cut_left(ROW);
    // The way to other months, for whoever has opened this one. The arrows end where the days do; the buttons around them
    // cannot be seen.
    if st.month {
        for (glyph, label, n) in [(g::RIGHT, tr("Later"), 1), (g::LEFT, tr("Earlier"), -1)] {
            ui.icon_button(head.cut_right(KEY).center(KEY, KEY), glyph, label, Act::Day(st.day.add_months(n)));
        }
    }
    if st.day != today {
        let wide = ui.wide(None, tr("Today"));
        ui.button(head.cut_right(wide).center(wide, SMALL), None, tr("Today"), Kind::Normal, Act::Day(today));
    }
    // The year only when it is another one.
    let title = if st.day.y == today.y { month(st.day.m).to_string() } else { format!("{} {}", month(st.day.m), st.day.y) };
    let w = ui.p.measure(&title, font::TITLE, 600) + 34.0;
    let mut t = head.cut_left(w);
    ui.spot(t.inset(-ROW, 3.0), tr("Whole month"), space::ROUND, Act::Month).role = Role::Toggle(st.month);
    ui.glyph(g::DOWN, t.cut_right(20.0), space::MINOR, c.dim);
    ui.text(&title, t, font::TITLE, 600, c.text);

    let first = if st.month { smooth_core::date::Date::new(st.day.y, st.day.m, 1) } else { st.day }.week_start(monday);
    let names = a.cut_top(22.0).columns(7, 4.0);
    for (i, r) in names.into_iter().enumerate() {
        ui.center(weekday_short(first.add(i as i64).weekday()).trim_end_matches('.'), r, font::SMALL, 400, c.dim);
    }
    for week in 0..weeks(st) {
        for (i, r) in a.cut_top(DAY).inset(0.0, 1.0).columns(7, 4.0).into_iter().enumerate() {
            let d = first.add((week * 7 + i) as i64);
            let on = d == st.day;
            let q = r.center(DAY_LIT, DAY_LIT);
            if on {
                ui.p.circle(q.cx(), q.cy(), DAY_LIT / 2.0, c.accent);
            }
            let col = if on {
                c.on_accent
            } else if d == today {
                c.accent
            } else if st.month && d.m != st.day.m {
                c.faint
            } else {
                c.text
            };
            ui.p.middle(&d.d.to_string(), q, Ui::style(font::BODY, if on || d == today { 600 } else { 400 }, col, Align::Center));
            ui.spot(q, &long_date(d), DAY_LIT / 2.0, Act::Day(d)).role = Role::Radio(on);
        }
    }
}

#[test]
fn unfolded_messages_are_there_in_full() {
    let mut st = State::new(Default::default(), smooth_platform::util::SystemLook::default());
    let sh = smooth_compose::Gfx::fonts().unwrap();
    let mut n = smooth_platform::notify::Note {
        id: 1,
        app: "Chat".into(),
        aumid: "chat".into(),
        title: "Ana".into(),
        body: "Hi".into(),
        at: 0,
        face: None,
        lasts: Default::default(),
        later: Default::default(),
        said: vec![],
        offer: Default::default(),
    };
    let short = message(&st, &sh, &[&n]);
    assert!(!short.folds && short.tall == NOTE);
    n.body = "A lot to say. ".repeat(40);
    let folded = message(&st, &sh, &[&n]);
    assert!(folded.folds && folded.more == 0 && folded.tall == NOTE + TEXT, "two lines of it");
    st.unfolded.insert(chat(&n));
    assert!(message(&st, &sh, &[&n]).tall > folded.tall + 5.0 * TEXT);
    n.said = (0..40).map(|k| format!("{k}")).collect();
    assert_eq!(message(&st, &sh, &[&n]).lines.len(), 40);
    st.unfolded.clear();
    let m = message(&st, &sh, &[&n]);
    assert_eq!((m.lines.len(), m.more, m.lines[2].0.as_str()), (LAST, 40 - LAST, "39"));
}
#[test]
fn everyone_who_listens_is_named() {
    let look = smooth_platform::util::SystemLook::default();
    let mut st = State::new(Default::default(), look);
    let ctx = Ctx { apps: 10, main: None, alone: false, monitor: 1, w: 1920.0, h: 1080.0 };
    let sh = smooth_compose::Gfx::fonts().unwrap();
    let quiet = size(&st, &sh, ctx).1;
    assert!(uses(&st).is_empty());
    st.apps = vec![smooth_platform::apps::App { id: "Phone_8wek!App".into(), name: "Phone".into(), ..Default::default() }];
    st.in_use.microphone = vec!["Phone_8wek".into(), r"C:\Chat\Chat.exe".into(), r"C:\Chat\Chat.exe".into()];
    st.in_use.camera = vec![r"C:\Chat\Chat.exe".into()];
    let v = uses(&st);
    assert_eq!((v[0].0, v[1].0, v.len()), (g::MIC, g::CAMERA, 2));
    assert_eq!((v[0].3.as_str(), v[1].3.as_str()), ("Chat, Phone", "Chat"));
    assert_eq!(size(&st, &sh, ctx).1, quiet + 2.0 * USE);
    // Even with nothing else in that place.
    (st.cfg.home.notifications, st.cfg.home.stash) = (false, false);
    assert!(cards(&st, &sh).contains(&(Card::Lists, 2.0 * USE)));
}
