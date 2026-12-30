//! The panels that open above the smaller islands.
use super::bar::*;
use super::start::TILE;
use crate::state::*;
use crate::ui::*;
use smooth_core::config::{Count, Island, Seat};
use smooth_core::date::{span, DAY};
use smooth_core::i18n::{capital, plural, tr, weekday};
use smooth_core::usage::{seats, Plan, Window};
use smooth_core::{rect, Rect};
use smooth_platform::media::Player;
use smooth_platform::stats::Disk;
use smooth_platform::wins::Win;
use space::{GAP, PAD, PART, ROUND, ROW};

/// The name of a panel and what follows it.
const NAME: f32 = space::HEAD + GAP - space::HEAD_SLACK;
const TOP: usize = 6;
const TRANSPORT: f32 = 40.0;
/// One window among those of an app.
pub const PREVIEW: (f32, f32) = (230.0, 170.0);

pub fn size(st: &State, ctx: Ctx, w: &What) -> (f32, f32) {
    let max = ctx.h - 90.0;
    match w {
        What::Weather => (space::WIDE, PAD * 2.0 + NAME + NOW + PART + HOURS + PART + 5.0 * DAY_ROW - WEATHER_SLACK),
        What::Windows(id) => {
            let n = st.windows_on(id, ctx.monitor).len().max(1);
            let cols = n.min(4) as f32;
            let keys = if preview_player(st, id).is_some() { TRANSPORT } else { 0.0 };
            (cols * 236.0 + 14.0, (n.div_ceil(4) as f32 * 176.0 + 14.0 + keys).min(max))
        }
        What::Widget(i) => match i {
            Island::Timer => (space::WIDE, (PAD * 2.0 + NAME + super::home::timers_height(st)).min(max)),
            Island::Work | Island::Drives | Island::InUse => {
                let n = listed(st, *i);
                (space::WIDE, (PAD * 2.0 + NAME + rows_height(n) - rows_slack(n)).min(max))
            }
            Island::System => (space::WIDE, (PAD * 2.0 + NAME + system_height(st) - space::UNDER).min(max)),
            Island::Network => (space::WIDE, PAD * 2.0 + NAME + TRAFFIC + GAP + 39.0),
            Island::Ai => (space::WIDE, (PAD * 2.0 + NAME + if plans(st).next().is_none() { 210.0 } else { plans_height(st) } - limits_slack(st)).min(max).min(620.0)),
            Island::Apps => {
                let n = st.tasks_on(ctx.monitor).len().saturating_sub(ctx.apps).max(1);
                (n.min(5) as f32 * 84.0 + 2.0 * TILES, (PAD + NAME - 2.0 + n.div_ceil(5) as f32 * TILE + TILES).min(max))
            }
            _ => (300.0, 200.0),
        },
        _ => (300.0, 200.0),
    }
}

/// Around the tiles of the apps, which have a gap of their own.
const TILES: f32 = PAD - 2.0;

/// The weather right now, in the next hours, and one of the days to come.
const NOW: f32 = 48.0;
const HOURS: f32 = 78.0;
const DAY_ROW: f32 = 32.0;
const WEATHER_SLACK: f32 = space::slack(DAY_ROW, 14.0);
/// The chart of the network.
const TRAFFIC: f32 = 120.0;

/// The name of a panel, the way to its settings, and something short before that.
fn title(ui: &mut Ui, a: &mut Rect, s: &str, right: &str, (settings, act): (&str, Act)) {
    let mut h = ui.head(a, s, None);
    ui.gear(&mut h, settings, act);
    ui.right(right, h, font::SMALL, 400, ui.c.dim);
}

pub fn draw(ui: &mut Ui, w: &What) {
    let (st, c) = (ui.st, ui.c);
    let below = match w {
        What::Weather => WEATHER_SLACK,
        What::Widget(Island::Ai) => limits_slack(st),
        What::Widget(Island::System) => space::UNDER,
        What::Widget(i @ (Island::Work | Island::Drives | Island::InUse)) => rows_slack(listed(st, *i)),
        _ => 0.0,
    };
    let mut a = ui.panel_in((space::HEAD_SLACK, below));
    let i = match w {
        What::Weather => return weather(ui, a),
        What::Windows(id) => return app_windows(ui, id),
        What::Carried(h) => {
            if let Some(w) = st.wins.iter().find(|w| w.hwnd == *h) {
                preview(ui, w, ui.p.area(), false, None);
            }
            return;
        }
        What::Widget(i) => *i,
        _ => return,
    };
    match i {
        Island::Timer => {
            ui.head(&mut a, tr("Timer"), None);
            super::home::timers(ui, a);
        }
        Island::Work | Island::InUse | Island::Drives => {
            let (name, glyph, nothing) = match i {
                Island::Work => (tr("In progress"), g::COPY, tr("Nothing in progress")),
                Island::Drives => (tr("USB drives"), g::USB, tr("Nothing to unplug")),
                _ => (tr("Microphone and camera"), g::MIC, tr("Nothing is using them")),
            };
            let mut h = ui.head(&mut a, name, None);
            if i == Island::InUse {
                ui.gear(&mut h, tr("Microphone privacy"), Act::Url("ms-settings:privacy-microphone".into()));
            }
            match listed(st, i) {
                0 => ui.empty(a, glyph, nothing, ""),
                n => ui.out.body = Some((a, rows_height(n))),
            }
        }
        Island::System => {
            let mut h = ui.head(&mut a, tr("System"), None);
            ui.gear(&mut h, tr("Free up space"), Act::Url("ms-settings:storagesense".into()));
            ui.out.body = Some((a, system_height(st)));
        }
        Island::Network => {
            title(ui, &mut a, tr("Network"), if st.net.name.is_empty() { tr("Not connected") } else { &st.net.name }, (tr("Network settings"), Act::Url("ms-settings:network".into())));
            let r = a.cut_top(TRAFFIC).inset(ROW, 0.0);
            a.cut_top(GAP);
            let peak = st.traffic.iter().flat_map(|t| [t.0, t.1]).fold(64.0 * 1024.0, f32::max);
            for (k, col) in [(0, c.accent), (1, c.good)] {
                let mut h: Vec<f32> = st.traffic.iter().map(|t| if k == 0 { t.0 } else { t.1 } / peak).collect();
                while h.len() < 60 {
                    h.insert(0, 0.0);
                }
                ui.p.chart(rect(r.x, r.y + 16.0, r.w, r.h - 16.0), &h, 2.0, col, k == 0);
            }
            ui.right(&speed(peak as f64), rect(r.x, r.y, r.w, 14.0), font::TINY, 400, c.dim);
            for (r, (l, v, col)) in a.inset(ROW, 0.0).columns(2, GAP).into_iter().zip([(tr("Download"), st.stats.down, c.accent), (tr("Upload"), st.stats.up, c.good)]) {
                ui.p.circle(r.x + 4.0, r.y + 10.0, 4.0, col);
                ui.text(l, rect(r.x + 16.0, r.y, r.w - 16.0, 18.0), font::SMALL, 400, c.dim);
                ui.text(&speed(v), rect(r.x + 16.0, r.y + 20.0, r.w - 16.0, 22.0), font::TITLE, 600, c.text);
            }
        }
        Island::Ai => limits(ui, a),
        Island::Apps => {
            ui.head(&mut a, tr("More apps"), None);
            let tasks = st.tasks_on(ui.ctx.monitor);
            let rest = &tasks[ui.ctx.apps.min(tasks.len())..];
            for (n, t) in rest.iter().enumerate() {
                let r = rect(TILES + (n % 5) as f32 * 84.0, a.y - 2.0 + (n / 5) as f32 * TILE, 84.0, TILE).inset(2.0, 2.0);
                let name = st.app_name(&t.id);
                let s = ui.spot(r, &name, ROUND, Act::App(t.id.clone()));
                s.alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
                super::start::face(ui, r, &t.id, &name);
                if !t.windows.is_empty() {
                    let col = if st.alert(t) { c.warn } else { c.accent };
                    ui.p.fill(rect(r.cx() - 3.0, r.y + 49.0, 6.0, 3.0), 1.5, col);
                }
            }
        }
        _ => {}
    }
}

/// How tall a list is with one row for each, or what is said when there are none.
fn rows_height(n: usize) -> f32 {
    match n {
        0 => super::home::EMPTY,
        n => n as f32 * space::LINE,
    }
}
fn rows_slack(n: usize) -> f32 {
    if n == 0 {
        0.0
    } else {
        space::UNDER
    }
}
/// How many rows the panels have that are only a list.
fn listed(st: &State, i: Island) -> usize {
    match i {
        Island::Work => st.works().len(),
        Island::Drives => st.drives.len(),
        _ => super::home::uses(st).len(),
    }
}
fn drives(ui: &mut Ui, mut a: Rect) {
    for d in &ui.st.drives {
        disk(ui, &mut a, g::USB, d, "");
    }
}
/// A disk: how full it is, how much is free, and `more` about it. One that can be unplugged has a button for that.
fn disk(ui: &mut Ui, a: &mut Rect, glyph: char, d: &Disk, more: &str) {
    let (c, r, name) = (ui.c, Ui::next_row(a), drive_name(d.letter, &d.label));
    let free = format!("{} {}{more}", bytes(d.free), tr("free"));
    let s = ui.spot(r, &name, ROUND, Act::Url(format!("{}:\\", d.letter)));
    (s.detail, s.alt) = (free.clone(), Act::Open(What::Menu(Menu::Disk(d.letter))));
    let out = glyph == g::USB;
    let key = if out { space::KEY - space::slack(space::KEY, space::GLYPH) + space::NEXT } else { 0.0 };
    let mut end = ui.row(r, Sign::Glyph(glyph, c.text), &name, (&free, c.dim), AMOUNT + key).1;
    if out {
        ui.row_key(&mut end, g::UNPLUG, tr("Eject"), Act::Eject(d.letter));
        end.cut_right(space::NEXT);
    }
    let used = 1.0 - d.free as f32 / d.total.max(1) as f32;
    amount(ui, end, used, load_color(&c, used), load_track(&c, used));
}
/// The end of a row that says how much of something there is.
const AMOUNT: f32 = 140.0;
fn amount(ui: &Ui, mut end: Rect, v: f32, color: smooth_core::color::Color, track: smooth_core::color::Color) {
    ui.right(&percent(v), end.cut_right(40.0), font::SMALL, 400, ui.c.dim);
    ui.bar(end, v, color, track);
}
fn works(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    for w in st.works() {
        let r = Ui::next_row(&mut a);
        let says = w.at.map_or(if w.asks { tr("Needs you").to_string() } else { String::new() }, percent);
        let s = ui.spot(r, &w.name, ROUND, w.act.clone());
        s.detail = format!("{} {says}", w.more).trim().to_string();
        if w.id.is_none() && w.window != 0 {
            s.alt = Act::Open(What::Menu(Menu::App(w.app.clone())));
        }
        let mut end = ui.row(r, Sign::Picture(&w.icon()), &w.name, (&w.more, c.dim), AMOUNT).1;
        if let Some(id) = w.id {
            // A program that has ended without a word leaves it to the user.
            ui.row_key(&mut end, g::CLOSE, tr("Dismiss"), Act::ActivityEnd(id));
        }
        let (v, col) = progress(&c, w.progress);
        match w.at {
            Some(_) => amount(ui, end, v, col, c.track),
            None => ui.right(&says, end, font::SMALL, 400, col),
        }
    }
}

/// Processor, memory, disks, and the programs that use them the most.
const LOAD: f32 = 92.0;
fn system_height(st: &State) -> f32 {
    LOAD + GAP + st.stats.disks.len() as f32 * space::LINE + GAP + space::BUTTON + GAP + TOP as f32 * space::LINE
}
fn meter(ui: &Ui, r: Rect, v: f32) {
    ui.bar(r, v, load_color(&ui.c, v), load_track(&ui.c, v));
}
fn system(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let s = &st.stats;
    let [cpu, ram] = a.cut_top(LOAD).inset(ROW, 0.0).columns(2, 24.0)[..] else { return };
    a.cut_top(GAP);
    for (r, (name, v)) in [cpu, ram].iter().zip([(tr("Processor"), s.cpu), (tr("Memory"), memory(s))]) {
        ui.text(name, rect(r.x, r.y, r.w, 18.0), font::SMALL, 400, c.dim);
        ui.text(&percent(v), rect(r.x, r.y + 18.0, r.w, 32.0), font::BIG, 600, c.text);
    }
    let mut h: Vec<f32> = st.cpu.iter().copied().collect();
    while h.len() < 60 {
        h.insert(0, 0.0);
    }
    ui.p.chart(rect(cpu.x, cpu.bottom() - 34.0, cpu.w, 32.0), &h, 2.0, load_color(&c, s.cpu), true);
    ui.text(&format!("{} / {}", bytes(s.mem_used), bytes(s.mem_total)), rect(ram.x, ram.bottom() - 34.0, ram.w, 18.0), font::SMALL, 400, c.dim);
    meter(ui, rect(ram.x, ram.bottom() - 8.0, ram.w, 6.0), memory(s));
    for d in &s.disks {
        disk(ui, &mut a, g::DISK, d, &format!(" · {} {}", percent(d.busy), tr("active")));
    }
    a.cut_top(GAP);
    let by = [(tr("Processor").to_string(), !st.top_memory, Act::TopBy(false)), (tr("Memory").to_string(), st.top_memory, Act::TopBy(true))];
    ui.tabs(a.cut_top(space::BUTTON).inset(ROW, 0.0), &by);
    a.cut_top(GAP);
    let mut list = a.cut_top(TOP as f32 * space::LINE);
    for p in st.top.iter().take(TOP) {
        let (r, name) = (Ui::next_row(&mut list), st.app_name(&p.exe));
        ui.ground(r, &name, Menu::Program(p.exe.clone()));
        let mut r = ui.row(r, Sign::Picture(&IconRef::App(p.exe.clone())), &name, ("", c.dim), 128.0).1;
        // What they are sorted by stands out.
        let look = |on: bool| if on { c.text } else { c.dim };
        ui.right(&bytes(p.memory), r.cut_right(70.0), font::SMALL, 400, look(st.top_memory));
        ui.right(&share(p.cpu), r, font::SMALL, 400, look(!st.top_memory));
    }
}

/// Small loads with a digit after the point, or everything would be 0%.
fn share(v: f32) -> String {
    let p = v * 100.0;
    let s = if p < 9.95 { format!("{p:.1}%") } else { format!("{p:.0}%") };
    smooth_core::i18n::decimals(s)
}
fn weather(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(w) = &st.weather else { return };
    let town = st.cfg.weather.town.as_ref().map_or("", |t| t.name.as_str());
    title(ui, &mut a, town, sky_name(w.sky), (tr("Settings"), Act::Open(What::Settings(Page::Menus))));
    let mut h = a.cut_top(NOW).inset(ROW, 0.0);
    ui.p.text(sky_glyph(w.sky, w.day), h.cut_left(52.0).offset(-5.0, 0.0), Ui::style(36.0, 400, c.text, smooth_compose::Align::Left));
    ui.text(&degrees(st, w.temp), h.cut_left(74.0), font::BIG, 600, c.text);
    for (r, (l, v)) in h.columns(3, 4.0).into_iter().zip([(tr("Feels like"), degrees(st, w.feels)), (tr("Wind"), format!("{:.0} km/h", w.wind)), (tr("Humidity"), format!("{:.0}%", w.humidity))]) {
        ui.text(l, rect(r.x, r.cy() - 18.0, r.w, 17.0), font::SMALL, 400, c.dim);
        ui.text(&v, rect(r.x, r.cy(), r.w, 19.0), font::BODY, 400, c.text);
    }
    a.cut_top(PART);
    for (r, (h, t, s, rain)) in a.cut_top(HOURS).columns(7, 0.0).into_iter().zip(w.hours.iter().step_by(2)) {
        ui.center(&st.clock(*h as i64 * 60), rect(r.x, r.y, r.w, 16.0), font::TINY, 400, c.dim);
        ui.p.text(sky_glyph(*s, (6..21).contains(h)), rect(r.x, r.y + 18.0, r.w, 24.0), Ui::style(17.0, 400, c.text, smooth_compose::Align::Center));
        ui.center(&degrees(st, *t), rect(r.x, r.y + 43.0, r.w, 18.0), font::BODY, 400, c.text);
        ui.center(&if *rain >= 10.0 { format!("{rain:.0}%") } else { String::new() }, rect(r.x, r.y + 62.0, r.w, 14.0), font::TINY, 400, c.dim);
    }
    a.cut_top(PART);
    let (lo, hi) = w.days.iter().take(5).fold((f32::MAX, f32::MIN), |m, d| (m.0.min(d.1), m.1.max(d.2)));
    for (n, (d, l, h, s)) in w.days.iter().take(5).enumerate() {
        let mut r = a.cut_top(DAY_ROW).inset(ROW, 0.0);
        let name = if n == 0 { tr("Today").to_string() } else { capital(weekday(d.weekday())) };
        ui.text(&name, r.cut_left(108.0), font::BODY, 400, c.text);
        ui.p.text(sky_glyph(*s, true), r.cut_left(34.0), Ui::style(15.0, 400, c.text, smooth_compose::Align::Center));
        ui.right(&degrees(st, *l), r.cut_left(38.0), font::SMALL, 400, c.dim);
        ui.right(&degrees(st, *h), r.cut_right(36.0), font::SMALL, 400, c.text);
        let b = rect(r.x + 10.0, r.cy() - space::BAR / 2.0, r.w - 14.0, space::BAR);
        let k = (hi - lo).max(1.0);
        ui.p.fill(b, space::BAR / 2.0, c.track);
        ui.p.fill(rect(b.x + b.w * (l - lo) / k, b.y, (b.w * (h - l) / k).max(space::BAR), space::BAR), space::BAR / 2.0, c.dim);
    }
}
pub(super) fn sky_name(s: smooth_core::feeds::Sky) -> &'static str {
    use smooth_core::feeds::Sky::*;
    match s {
        Clear => tr("Clear"),
        Partly => tr("Partly cloudy"),
        Cloudy => tr("Cloudy"),
        Fog => tr("Fog"),
        Rain => tr("Rain"),
        Snow => tr("Snow"),
        Storm => tr("Storm"),
    }
}

/// What a limit is on, in words.
pub fn window_name(w: &Window) -> String {
    match w.length / DAY {
        _ if !w.label.is_empty() => &w.label,
        _ if w.length == 0 => tr("Limit"),
        0 | 1 => tr("Session"),
        2..=10 => tr("Week"),
        _ => tr("Month"),
    }
    .to_string()
}
/// The accounts of the panel.
fn plans(st: &State) -> impl Iterator<Item = &Plan> {
    st.accounts.iter().zip(seats(&st.cfg.ai, &st.accounts)).filter(|x| x.1 != Seat::Hidden).map(|x| x.0)
}
const HEAD: f32 = 30.0;
/// Its text and its bar take 29 of them.
const LIMIT: f32 = 44.0;
const LINE: f32 = 20.0;
/// The worst that is about to happen to an account.
fn trouble(p: &Plan, now: i64) -> Option<String> {
    let soon = p.windows.iter().filter(|w| w.used < 99.5).filter_map(|w| Some((w.runs_out(now)?, w)));
    soon.min_by_key(|s| s.0).map(|(s, w)| format!("{}: {} {}", window_name(w), tr("at this pace runs out in"), span(s)))
}
fn plan_height(p: &Plan, now: i64) -> f32 {
    let lines = trouble(p, now).is_some() as u8 + (p.spare > 0) as u8;
    HEAD + p.windows.len() as f32 * LIMIT + lines as f32 * LINE
}
/// What is empty at the end of the last account: below a line of text, or below a bar.
fn limits_slack(st: &State) -> f32 {
    plans(st).last().map_or(0.0, |p| if trouble(p, utc(st)).is_some() || p.spare > 0 { space::slack(LINE, 14.0) } else { LIMIT - 29.0 })
}
fn plans_height(st: &State) -> f32 {
    let (n, all) = plans(st).fold((0, 0.0), |(n, h), p| (n + 1, h + plan_height(p, utc(st))));
    all + PART * (n as f32 - 1.0).max(0.0)
}

fn limits(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let what = if st.cfg.ai.count == Count::Left { tr("what is left") } else { tr("what is used") };
    title(ui, &mut a, tr("AI limits"), what, (tr("Settings"), Act::Open(What::Settings(Page::Ai))));
    if plans(st).next().is_none() {
        let foot = a.cut_bottom(space::BUTTON).inset(ROW, 0.0);
        ui.empty(a, g::BOLT, tr("No numbers yet"), "");
        ui.button(foot, None, tr("Choose sources"), Kind::Normal, Act::Open(What::Settings(Page::Ai)));
        return;
    }
    ui.out.body = Some((a, plans_height(st)));
}
fn plan(ui: &mut Ui, r: Rect, p: &Plan) {
    let (st, c, now) = (ui.st, ui.c, utc(ui.st));
    let mut q = r.inset(ROW, 0.0);
    let mut h = q.cut_top(HEAD).inset(0.0, 1.0);
    h.h = space::SIGN;
    // The program of that service lends its icon, if it is here.
    let app = st.apps.iter().find(|a| a.name.eq_ignore_ascii_case(&p.maker)).or_else(|| st.apps.iter().find(|a| a.name.starts_with(&p.maker)));
    let icon = h.cut_left(space::SIGN);
    match app {
        Some(a) => ui.picture(&IconRef::App(a.id.clone()), icon),
        None => letter(ui.p, &c, &p.maker, icon),
    }
    h.cut_left(space::AFTER);
    if now - p.seen > 1800 {
        let old = format!("{} {}", tr("Last seen"), span(now - p.seen));
        let w = ui.p.measure(&old, font::SMALL, 400) + 4.0;
        ui.right(&old, h.cut_right(w), font::SMALL, 400, c.dim);
    }
    let w = ui.p.measure(&p.name, font::TITLE, 600).min(h.w) + 7.0;
    ui.text(&p.name, h.cut_left(w), font::TITLE, 600, c.text);
    if p.name != p.maker {
        ui.text(&p.maker, h, font::SMALL, 400, c.dim);
    }
    for w in &p.windows {
        let mut l = q.cut_top(LIMIT);
        let w = w.current(now);
        let v = w.used / 100.0;
        let shown = st.cfg.ai.shown(v);
        let mut t = l.cut_top(20.0);
        ui.right(&percent(shown), t.cut_right(42.0), font::BODY, 400, if v > 0.8 { load_color(&c, v) } else { c.text });
        let left = w.resets_at - now;
        let when = match left {
            _ if w.resets_at == 0 => String::new(),
            1.. => format!("↻ {}", span(left)),
            _ => tr("just reset").into(),
        };
        let long = ui.p.measure(&when, font::SMALL, 400) + 6.0;
        ui.right(&when, t.cut_right(long), font::SMALL, 400, c.dim);
        ui.text(&window_name(&w), t, font::BODY, 400, c.dim);
        let bar = rect(l.x, l.y + 5.0, l.w, space::BAR);
        ui.bar(bar, shown, load_color(&c, v), load_track(&c, v));
        // Where an even pace would be by now.
        if let Some(g) = w.gone(now) {
            let x = (bar.x + bar.w * st.cfg.ai.shown(g)).clamp(bar.x + 2.0, bar.right() - 4.0);
            // With a gap around it, or it would be lost on the full part of the bar.
            ui.p.fill(rect(x - 2.0, bar.y - 1.0, 6.0, space::BAR + 2.0), 0.0, c.solid);
            ui.p.fill(rect(x, bar.y - 2.0, 2.0, space::BAR + 4.0), 1.0, c.dim);
        }
    }
    if let Some(t) = trouble(p, now) {
        ui.text(&t, q.cut_top(LINE), font::SMALL, 400, c.warn);
    }
    if p.spare > 0 {
        ui.text(&plural(p.spare as u64, "reset left to use", "resets left to use", ["reinicio disponible", "reinicios disponibles"]), q.cut_top(LINE), font::SMALL, 400, c.dim);
    }
}

/// A preview represents the whole app. Never guess between two sessions or use the current player as a fallback.
fn preview_player<'a>(st: &'a State, id: &str) -> Option<&'a Player> {
    let mut matches = st.players_shown().filter(|p| st.player_owner(p) == Some(id));
    let p = matches.next()?;
    (matches.next().is_none() && (p.can_prev || p.can_play_pause || p.can_next)).then_some(p)
}

/// All windows of one app, as live pictures.
fn app_windows(ui: &mut Ui, id: &str) {
    let (st, c) = (ui.st, ui.c);
    let list = st.windows_on(id, ui.ctx.monitor);
    let mut area = ui.p.area();
    let player = preview_player(st, id);
    if let Some(p) = player {
        let keys = area.cut_bottom(TRANSPORT).offset(0.0, -7.0);
        super::music::transport_keys(ui, keys, p);
    }
    let rows = list.len().div_ceil(4).max(1);
    let step = ((area.h - 14.0) / rows as f32).min(176.0);
    for (n, w) in list.iter().enumerate() {
        let r = rect(10.0 + (n % 4) as f32 * 236.0, 10.0 + (n / 4) as f32 * step, PREVIEW.0, step - 6.0);
        let on = w.hwnd == st.active;
        if on {
            ui.p.fill(r, ROUND, c.track);
        }
        ui.spot(r, &w.title, ROUND, Act::Window(w.hwnd)).role = Role::Radio(on);
        preview(ui, w, r, true, player);
    }
}
/// The name of a window and what it looks like now. `closes`: with a button for that.
fn preview(ui: &mut Ui, w: &Win, r: Rect, closes: bool, player: Option<&Player>) {
    // Its name begins where the picture does, and the cross ends there.
    let mut h = rect(r.x + 8.0, r.y, r.w - 8.0, 28.0);
    let x = h.cut_right(space::SMALL);
    if closes {
        ui.icon_button(x.center(space::SMALL, space::SMALL), g::CLOSE, &format!("{} {}", tr("Close"), w.title), Act::CloseWindow(w.hwnd));
    }
    ui.text(&w.title, h, font::SMALL, 400, ui.c.text);
    let shot = rect(r.x + 8.0, r.y + 34.0, r.w - 16.0, r.h - 42.0);
    if shot.h <= 0.0 {
        return;
    }
    ui.p.fill(shot, ROUND, ui.c.card);
    if !w.minimized {
        ui.out.thumbs.push((w.hwnd, shot));
    } else if let Some(id) = ui.st.owner.get(&w.hwnd) {
        if let (Some(p), Some(t), Some(cover)) = (player, &ui.st.track, &ui.st.cover) {
            if shot.h > 24.0 && p.app.eq_ignore_ascii_case(&t.app) {
                let side = (shot.h - 16.0).min(104.0);
                ui.p.image(&cover.1, shot.center(side, side), ROUND, 1.0);
                return;
            }
        }
        ui.picture(&IconRef::App(id.clone()), shot.center(40.0, 40.0));
    }
}

pub fn body(ui: &mut Ui, w: &What) {
    let st = ui.st;
    let mut a = ui.p.area();
    if *w == What::Widget(Island::System) {
        return system(ui, a);
    }
    if *w == What::Widget(Island::Work) {
        return works(ui, a);
    }
    if *w == What::Widget(Island::Drives) {
        return drives(ui, a);
    }
    if *w == What::Widget(Island::InUse) {
        return super::home::in_use(ui, &mut a, space::SIGN);
    }
    if *w == What::Widget(Island::Ai) {
        let all: Vec<_> = plans(st).cloned().collect();
        for (n, p) in all.iter().enumerate() {
            if n > 0 {
                a.cut_top(PART);
            }
            let r = a.cut_top(plan_height(p, utc(st)));
            plan(ui, r, p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> State {
        let mut st = State::new(Default::default(), smooth_platform::util::SystemLook::default());
        st.owner.insert(1, "Player".into());
        st.wins.push(Win { hwnd: 1, title: "Other.exe".into(), aumid: "Player.Id".into(), exe: r"C:\Apps\Player.exe".into(), pid: 1, minimized: false, monitor: 1 });
        for (key, app) in [(1, "Other.exe"), (2, "player.EXE")] {
            st.players.push(Player { key, app: app.into(), of: None, playing: key == 1, can_play_pause: true, can_prev: false, can_next: false, track: None });
        }
        st
    }

    #[test]
    fn shared_executable_does_not_target_another_profile() {
        let mut st = example();
        st.owner.insert(2, "Work".into());
        st.wins.push(Win { hwnd: 2, aumid: "Work.Id".into(), ..st.wins[0].clone() });
        assert!(preview_player(&st, "Player").is_none());
        assert!(preview_player(&st, "Work").is_none());
        st.players[1].app = "Work.Id".into();
        assert!(preview_player(&st, "Player").is_none());
        assert_eq!(preview_player(&st, "Work").unwrap().key, 2);
    }

    #[test]
    fn preview_targets_the_owner_even_when_paused() {
        let mut st = example();
        assert_eq!(preview_player(&st, "Player").unwrap().key, 2);
        assert!(preview_player(&st, "Unrelated").is_none());
        for name in ["PLAYER.ID", "player", r"C:\Apps\Player.exe"] {
            st.players[1].app = name.into();
            assert_eq!(preview_player(&st, "Player").unwrap().key, 2);
        }
        st.players.pop();
        assert!(preview_player(&st, "Player").is_none());
    }

    #[test]
    fn preview_has_no_controls_for_ambiguous_or_read_only_sessions() {
        let mut st = example();
        st.players[0].app = "Player.exe".into();
        assert!(preview_player(&st, "Player").is_none());
        st.players.pop();
        st.players[0].can_play_pause = false;
        assert!(preview_player(&st, "Player").is_none());
        st.players[0].can_next = true;
        assert!(preview_player(&st, "Player").is_some());
    }

    #[test]
    fn preview_reserves_one_row_per_app_and_respects_screen_height() {
        let mut st = example();
        let mut ctx = Ctx { w: 1366.0, h: 768.0, monitor: 1, apps: 1, main: None };
        let what = What::Windows("Player".into());
        let height = size(&st, ctx, &what).1;
        let players = std::mem::take(&mut st.players);
        assert_eq!(height, size(&st, ctx, &what).1 + TRANSPORT);
        st.players = players;
        ctx.h = 300.0;
        assert_eq!(size(&st, ctx, &what).1, 210.0);
    }
}
