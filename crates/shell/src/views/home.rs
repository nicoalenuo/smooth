//! The pill's main panel: timer, things kept, the day.
use crate::state::*;
use crate::ui::*;
use smooth_compose::Align;
use smooth_core::color::Color;
use smooth_core::config::Card;
use smooth_core::date::{clock, countdown, exact, minutes};
use smooth_core::i18n::{capital, long_date, month, tr, weekday_short};
use smooth_core::{rect, Rect};
use space::{PAD, ROW, RULE};

const W: f32 = space::WIDE;
/// The list: three notifications.
const LIST: f32 = 3.0 * 62.0;
/// Someone who uses the microphone or the camera.
const USE: f32 = 46.0;
/// An event of the day.
const EVENT: f32 = 34.0;

fn tabs(st: &State) -> Vec<Tab> {
    let h = &st.cfg.home;
    let on = |t: &Tab| match t {
        Tab::Stash => h.stash,
        Tab::Notes => h.notifications,
    };
    h.tabs.iter().copied().filter(on).collect()
}
/// The tab on show; the chosen one may have been switched off.
fn tab(st: &State) -> Option<Tab> {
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
fn agenda_height(st: &State) -> f32 {
    match st.agenda(st.day).len() {
        0 => 0.0,
        n => 6.0 + n.min(4) as f32 * EVENT,
    }
}
/// What is above the list: tabs to choose from, or only its name.
fn list_head(st: &State) -> f32 {
    if tabs(st).len() > 1 {
        46.0
    } else {
        space::LABEL
    }
}

/// The parts there is something to show on, and how tall they are.
fn cards(st: &State) -> Vec<(Card, f32)> {
    let h = &st.cfg.home;
    let tall = |c: Card| match c {
        Card::Timer => h.timer.then(|| timers_height(st)),
        Card::Lists => {
            let used = uses(st).len() as f32 * USE;
            tab(st).map(|_| list_head(st) + LIST + used).or((used > 0.0).then_some(used))
        }
        Card::Calendar => h.calendar.then(|| 34.0 + 22.0 + weeks(st) as f32 * 40.0 + agenda_height(st)),
    };
    h.cards.iter().filter_map(|c| Some((*c, tall(*c)?))).collect()
}

/// The day and the time, at the top.
const NOW: f32 = 40.0;

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    (W, (2.0 * PAD + NOW + cards(st).iter().map(|c| RULE + c.1).sum::<f32>()).min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.panel();
    let mut now = a.cut_top(NOW).inset(ROW, 0.0);
    let time = st.clock(minutes(st.now));
    let w = ui.p.measure(&time, font::BIG, 600).ceil() + 4.0;
    ui.right(&time, now.cut_right(w), font::BIG, 600, c.text);
    now.cut_right(10.0);
    ui.text(&capital(&long_date(st.today())), now, font::TITLE, 600, c.text);
    for (card, tall) in cards(st) {
        ui.rule(&mut a);
        let r = a.cut_top(tall);
        let from = ui.out.spots.len();
        // The ground of the part, to take it by.
        ui.spot(r, "", 0.0, Act::None).glow = None;
        match card {
            Card::Timer => timers(ui, r),
            Card::Lists => lists(ui, r),
            Card::Calendar => calendar(ui, r),
        }
        ui.tile(from, r, space::ROUND, Tile::Card(card));
    }
}

/// Who is listening or watching right now: what for, and their names.
pub(super) fn uses(st: &State) -> Vec<(char, Color, &'static str, String)> {
    // Desktop programs are known by their path, the others by the first part of their id.
    let name = |w: &String| st.apps.iter().find(|a| a.id.split('!').next() == Some(w.as_str()) || a.target.eq_ignore_ascii_case(w)).map_or_else(|| st.app_name(w), |a| a.name.clone());
    let row = |(glyph, color, what, list): (char, Color, &'static str, &Vec<String>)| {
        let mut names: Vec<String> = list.iter().map(name).collect();
        names.sort();
        names.dedup();
        (!names.is_empty()).then(|| (glyph, color, what, names.join(", ")))
    };
    [(g::MIC, st.pal.warn, tr("Using the microphone"), &st.in_use.microphone), (g::CAMERA, st.pal.good, tr("Using the camera"), &st.in_use.camera)].into_iter().filter_map(row).collect()
}
/// They stay above the notifications, which look the same but scroll.
fn in_use(ui: &mut Ui, a: &mut Rect) {
    for (glyph, color, what, names) in uses(ui.st) {
        let mut r = a.cut_top(USE).inset(ROW, 0.0);
        ui.p.icon(glyph, r.cut_left(34.0).center(32.0, 32.0), 18.0, color);
        r.cut_left(10.0);
        ui.text(&names, rect(r.x, r.cy() - 18.0, r.w, 19.0), font::BODY, 400, ui.c.text);
        ui.text(what, rect(r.x, r.cy() + 1.0, r.w, 16.0), font::SMALL, 400, ui.c.dim);
    }
}

fn lists(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let Some(on) = tab(st) else { return in_use(ui, &mut a) };
    let name = |t: Tab| {
        let (name, n) = match t {
            Tab::Stash => (tr("Stash"), 0),
            Tab::Notes => (tr("Notifications"), st.unread()),
        };
        if n > 0 {
            format!("{name}  {n}")
        } else {
            name.to_string()
        }
    };
    let mut head = a.cut_top(list_head(st));
    let all = tabs(st);
    if all.len() > 1 {
        let items: Vec<_> = all.iter().map(|t| (name(*t), *t == on, Act::Tab(*t))).collect();
        let from = ui.out.spots.len();
        ui.segments(rect(head.x + ROW, head.y, head.w - 2.0 * ROW, space::BUTTON), &items);
        for (s, t) in ui.out.spots[from..].iter_mut().zip(all) {
            let t = Tile::Tab(t);
            if st.moving.as_ref() == Some(&t) {
                ui.out.ring = Some((s.r, CELL));
            }
            s.tile = Some(t);
        }
    } else {
        ui.label(&mut head, &name(on));
    }
    in_use(ui, &mut a);
    let list = a;
    let rows = rows(st, on);
    if rows == 0 {
        match on {
            Tab::Stash => ui.empty(list, g::STASH, tr("Nothing here yet"), tr("Screenshots and what you drop on the pill wait here")),
            Tab::Notes if st.notes_denied => {
                ui.empty(rect(list.x, list.y, list.w, list.h - 40.0), g::BELL, tr("Windows is not sharing notifications"), "");
                let b = rect(list.cx() - 80.0, list.bottom() - 44.0, 160.0, 32.0);
                ui.button(b, None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-notifications".into()));
            }
            Tab::Notes => ui.empty(list, g::BELL, tr("No notifications"), ""),
        }
    } else {
        ui.out.body = Some((list, rows as f32 * row_height(on) + 34.0));
    }
}

/// One line for each timer, and one to start another.
pub(super) fn timers_height(st: &State) -> f32 {
    let gap = if st.timers.is_empty() { 0.0 } else { space::SIDE };
    st.timers.len() as f32 * space::LINE + gap + space::BUTTON
}
fn timer(ui: &mut Ui, r: Rect, t: &Timer) {
    let c = ui.c;
    let mut a = r.inset(ROW, 0.0);
    let left = t.left().as_secs_f32();
    let ring = a.cut_left(34.0);
    ui.p.ring(ring.cx(), ring.cy(), 13.0, 3.2, left / t.total.max(1) as f32, if t.paused.is_some() { c.dim } else { c.accent }, c.track);
    a.cut_left(10.0);
    ui.text(&countdown(left.ceil() as i64), a.cut_left(86.0), font::HEAD, 600, if t.paused.is_some() { c.dim } else { c.text });
    ui.icon_button(a.cut_right(34.0).center(34.0, 34.0), g::CLOSE, tr("End"), Act::TimerStop(t.id));
    a.cut_right(4.0);
    let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
    ui.icon_button(a.cut_right(34.0).center(34.0, 34.0), gl, l, Act::TimerPause(t.id));
    let name = if t.focus { tr("Do not disturb").to_string() } else { format!("{} {}", tr("Timer"), exact(t.total)) };
    ui.text(&name, a, font::SMALL, 400, c.dim);
}
pub(super) fn timers(ui: &mut Ui, mut r: Rect) {
    let (st, c) = (ui.st, ui.c);
    for t in &st.timers {
        timer(ui, r.cut_top(space::LINE), t);
    }
    if !st.timers.is_empty() {
        r.cut_top(space::SIDE);
    }
    let mut a = r.cut_top(space::BUTTON).inset(ROW, 0.0);
    if !st.timers.iter().any(|t| t.focus) {
        let name = format!("{} {}", tr("Do not disturb"), st.cfg.home.focus_minutes);
        let w = ui.p.measure(&name, font::BODY, 400).ceil() + 46.0;
        ui.button(a.cut_right(w), Some(g::FOCUS), &name, Kind::Normal, Act::Focus);
        a.cut_right(6.0);
    }
    for n in [15, 5] {
        ui.button(a.cut_right(if n > 9 { 62.0 } else { 55.0 }), None, &format!("{n} min"), Kind::Normal, Act::Timer(n * 60)).label = format!("{} {n} min", tr("Timer"));
        a.cut_right(6.0);
    }
    ui.spot(a, tr("Set a timer"), space::ROW_ROUND, Act::Field(Field::Timer)).role = Role::Field;
    ui.p.icon(g::TIMER, a.cut_left(20.0), 15.0, c.dim);
    a.cut_left(6.0);
    ui.edit(a, Field::Timer, tr("Timer: 1h 30…"), font::BODY);
}

fn rows(st: &State, t: Tab) -> usize {
    match t {
        Tab::Stash => st.stash.items.len(),
        Tab::Notes => st.note_rows().len(),
    }
}
fn row_height(t: Tab) -> f32 {
    match t {
        Tab::Stash => 46.0,
        Tab::Notes => 62.0,
    }
}
pub fn ago(st: &State, utc: i64) -> String {
    let s = (super::bar::utc(st) - utc).max(0);
    match s {
        0..=59 => tr("now").into(),
        60..=3599 => format!("{} min", s / 60),
        3600..=86399 => format!("{} h", s / 3600),
        _ => smooth_core::i18n::plural((s / 86400) as u64, "day", "days", ["dzień", "dni", "dni"], ["día", "días"]),
    }
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = tab(st) else { return };
    let mut a = ui.p.area();
    let h = row_height(t);
    match t {
        Tab::Stash => {
            for i in &st.stash.items {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                let title = super::clips::title(i);
                let s = ui.spot(hit, &format!("{}: {title}", tr("Copy")), space::ROW_ROUND, Act::StashCopy(i.id));
                s.alt = Act::Open(What::Menu(Menu::Stash(i.id)));
                s.take = Some(i.id);
                r.cut_left(space::ROW);
                super::clips::tile(ui, i, r.cut_left(34.0).center(34.0, 34.0), space::ROW_ROUND);
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(28.0, 28.0), g::CLOSE, tr("Delete"), Act::StashDelete(i.id));
                if i.pinned {
                    ui.p.icon(g::PIN, r.cut_right(20.0), 12.0, c.dim);
                }
                ui.right(&ago(st, i.at), r.cut_right(58.0), font::SMALL, 400, c.faint);
                r.cut_right(8.0);
                ui.text(&title, r, font::BODY, 400, c.text);
            }
            ui.button(a.center(170.0, 28.0), None, tr("Clear everything"), Kind::Quiet, Act::StashClear);
        }
        Tab::Notes => {
            for (n, more) in st.note_rows() {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                ui.spot(hit, &format!("{}: {}. {}", n.app, n.title, n.body), space::ROW_ROUND, Act::NoteOpen(n.id));
                r.cut_left(space::ROW);
                ui.sender(n, r.cut_left(34.0).center(32.0, 32.0));
                r.cut_left(10.0);
                let (x, from) = (r.cut_right(30.0).center(28.0, 28.0), sent_by(n).to_string());
                let open = st.unfolded.contains(&from);
                if more > 0 && !open {
                    ui.icon_button(x, g::CLOSE, tr("Dismiss all"), Act::NotesDismiss(from.clone()));
                } else {
                    ui.icon_button(x, g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
                }
                ui.right(&ago(st, n.at), r.cut_right(58.0), font::SMALL, 400, c.faint);
                r.cut_right(8.0);
                if more > 0 {
                    // The others of this program wait behind it. It says the same while they are shown.
                    let label = if open { tr("Show less").to_string() } else { format!("{}: +{more}", n.app) };
                    let b = ui.button(r.cut_right(44.0).center(44.0, 26.0), None, &format!("+{more}"), Kind::Normal, Act::NotesFold(from));
                    (b.label, b.role) = (label, Role::Toggle(open));
                    r.cut_right(8.0);
                }
                let body = if n.body.is_empty() { n.app.clone() } else { n.body.replace('\n', " ") };
                // One line or two: both are in the middle of the row, as is everything next to them.
                let lines = ui.p.shared().measure(&body, font::SMALL, 400, Some(r.w)).1.min(32.0);
                let mut r = r.center(r.w, 20.0 + lines);
                ui.text(&n.title, r.cut_top(20.0), font::BODY, 600, c.text);
                ui.p.text(&body, r, smooth_compose::TextStyle { size: font::SMALL, weight: 400, align: Align::Left, color: c.dim, wrap: true });
            }
            ui.button(a.center(170.0, 28.0), None, tr("Clear everything"), Kind::Quiet, Act::NotesClear);
        }
    }
}

fn calendar(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let monday = st.look.monday;
    let today = st.today();
    let mut head = a.cut_top(34.0);
    // The arrows end where the days do; the buttons around them cannot be seen.
    head.cut_left(ROW);
    let step = |n: i64| Act::Day(if st.month { st.day.add_months(n as i32) } else { st.day.add(n * 7) });
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::RIGHT, tr("Later"), step(1));
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::LEFT, tr("Earlier"), step(-1));
    if st.day != today {
        ui.button(head.cut_right(68.0).inset(2.0, 3.0), None, tr("Today"), Kind::Normal, Act::Day(today));
    }
    let title = format!("{} {}", month(st.day.m), st.day.y);
    let w = ui.p.measure(&title, font::TITLE, 600) + 34.0;
    let mut t = head.cut_left(w);
    ui.spot(t.inset(-6.0, 3.0), tr("Whole month"), space::ROW_ROUND, Act::Month).role = Role::Toggle(st.month);
    ui.p.icon(g::DOWN, t.cut_right(20.0), 10.0, c.dim);
    ui.text(&title, t, font::TITLE, 600, c.text);

    let first = if st.month { smooth_core::date::Date::new(st.day.y, st.day.m, 1) } else { st.day }.week_start(monday);
    let names = a.cut_top(22.0).columns(7, 4.0);
    for (i, r) in names.into_iter().enumerate() {
        ui.center(weekday_short(first.add(i as i64).weekday()).trim_end_matches('.'), r, font::SMALL, 400, c.faint);
    }
    for week in 0..weeks(st) {
        for (i, r) in a.cut_top(40.0).inset(0.0, 1.0).columns(7, 4.0).into_iter().enumerate() {
            let d = first.add((week * 7 + i) as i64);
            let on = d == st.day;
            let q = r.center(36.0, 36.0);
            if on {
                ui.p.fill(q, space::ROUND, c.accent);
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
            ui.center(&d.d.to_string(), rect(q.x, q.y - 1.0, q.w, q.h - 4.0), font::BODY, if on || d == today { 600 } else { 400 }, col);
            for k in 0..st.agenda(d).len().min(3) {
                let n = st.agenda(d).len().min(3) as f32;
                ui.p.circle(q.cx() + (k as f32 - (n - 1.0) / 2.0) * 5.0, q.bottom() - 6.5, 1.5, if on { c.on_accent } else { c.dim });
            }
            ui.spot(q, &long_date(d), space::ROUND, Act::Day(d)).role = Role::Radio(on);
        }
    }
    a.cut_top(6.0);
    let list = st.agenda(st.day);
    for (i, (start, end, title, place)) in list.iter().take(4).enumerate() {
        let mut r = a.cut_top(EVENT).inset(ROW, 0.0);
        let all_day = end - start >= 86400 || minutes(*start) == 0 && end > start && minutes(*end) == 0;
        let past = if all_day { st.day < today } else { *end.max(start) < st.now };
        ui.p.fill(rect(r.x, r.cy() - 8.0, 3.0, 16.0), 1.5, if past { c.faint } else { c.accent });
        r.cut_left(13.0);
        let when = if all_day { tr("All day").to_string() } else { clock(minutes(*start), st.look.h24) };
        ui.text(&when, r.cut_left(62.0), font::SMALL, 400, c.dim);
        if i == 3 && list.len() > 4 {
            ui.right(&format!("+{}", list.len() - 4), r.cut_right(34.0), font::SMALL, 400, c.dim);
        }
        let w = ui.p.measure(title, font::BODY, 400).min(r.w);
        ui.text(title, r, font::BODY, 400, if past { c.dim } else { c.text });
        if !place.is_empty() && r.w - w > 60.0 {
            ui.text(place, rect(r.x + w + 10.0, r.y, r.w - w - 18.0, r.h), font::SMALL, 400, c.faint);
        }
    }
}

#[test]
fn everyone_who_listens_is_named() {
    let look = smooth_platform::util::SystemLook::default();
    let mut st = State::new(Default::default(), look);
    let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
    let quiet = size(&st, ctx).1;
    assert!(uses(&st).is_empty());
    st.apps = vec![smooth_platform::apps::App { id: "Phone_8wek!App".into(), name: "Phone".into(), ..Default::default() }];
    st.in_use.microphone = vec!["Phone_8wek".into(), r"C:\Chat\Chat.exe".into(), r"C:\Chat\Chat.exe".into()];
    st.in_use.camera = vec![r"C:\Chat\Chat.exe".into()];
    let v = uses(&st);
    assert_eq!((v[0].0, v[1].0, v.len()), (g::MIC, g::CAMERA, 2));
    assert_eq!((v[0].3.as_str(), v[1].3.as_str()), ("Chat, Phone", "Chat"));
    assert_eq!(size(&st, ctx).1, quiet + 2.0 * USE);
    // Even with nothing else in that place.
    (st.cfg.home.notifications, st.cfg.home.stash) = (false, false);
    assert!(cards(&st).contains(&(Card::Lists, 2.0 * USE)));
}
