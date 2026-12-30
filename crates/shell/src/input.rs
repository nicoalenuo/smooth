//! The mouse and the keyboard.
use crate::app::acts::At;
use crate::app::{App, Tick};
use crate::overlay::{Cargo, Panel, Side, Slot, REACH};
use crate::state::*;
use crate::surface::{Place, Poke};
use crate::ui::{Role, Spot};
use crate::uia::Ask;
use crate::views::{self, topic};
use crate::win::{self, Button, Ev};
use smooth_core::config::{Bar, Card, Island};
use smooth_core::edit::{Move, TextBox};
use smooth_core::i18n::tr;
use smooth_core::layout::{drop_index, move_item, move_to};
use smooth_core::Rect;
use smooth_platform::{audio, clipboard, keys, taskbar, util, wins};
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Which of the things on a button is at `x`, for a button with several; `r` is where it is.
fn part_of(s: &Spot, r: Rect, x: f32) -> Option<usize> {
    s.parts.iter().position(|p| x - r.x + s.r.x < p.r.right())
}

/// What the held mouse button is doing. Screens are given by their input window.
pub enum Grab {
    None,
    /// Pressed on a place; it counts when released on the same one.
    Press {
        win: isize,
        slot: Slot,
        place: Place,
        label: String,
        button: Button,
        x: f32,
        y: f32,
        drag: Option<String>,
        take: Option<Take>,
        tile: Option<Tile>,
    },
    /// The slider and its box.
    Slide(Slide, Rect),
    Text(Field, Slot),
    /// An app being moved along the bar.
    App(String, isize),
    Island(Island),
    /// A tile on its way to another place among its like.
    Tile {
        win: isize,
        slot: Slot,
        tile: Tile,
    },
    /// A scroll bar, and how far from its upper end it is held.
    Scroll {
        win: isize,
        slot: Slot,
        hold: f32,
    },
    /// A window hanging on the pointer by its picture.
    Window,
}

/// What something from another program is dragged over: an app, the screen and its place there, or a window of one.
#[derive(Clone, PartialEq)]
pub enum Over {
    App(String, isize, Rect),
    Window(isize),
}
/// How long it has to rest there, in milliseconds.
const SPRING: u64 = 400;

/// What a menu belongs to. It stays lit until the menu is gone, wherever the pointer is.
pub struct Kept {
    at: (isize, Slot, Option<Place>),
    /// The menu is that of a tray icon, so another program shows it. Has it been seen yet?
    tray: Option<bool>,
}

/// Pointer travel that turns a click into a drag.
const APP_DRAG: f32 = 5.0;
const ISLAND_DRAG: f32 = 9.0;
const TAKE_DRAG: f32 = 6.0;
const TILE_DRAG: f32 = 6.0;
/// This close to the end of a list a tile makes it scroll.
const EDGE: f32 = 32.0;
/// A click on a preview may be a hurried one.
const WINDOW_DRAG: f32 = 14.0;
/// How far one notch of the wheel scrolls.
const NOTCH: f32 = 92.0;

impl App {
    fn index(&self, win: isize) -> Option<usize> {
        self.screens.iter().position(|s| s.input == win)
    }

    pub fn input(&mut self, e: Ev) {
        match e {
            Ev::Move(h, x, y) => self.moved(h, x, y),
            Ev::Leave(h) => {
                if self.dropped {
                    self.still_at_edge();
                }
                if matches!(self.grab, Grab::None) {
                    if let Some(n) = self.index(h) {
                        self.point(n, None);
                    }
                }
            }
            Ev::Press(h, b, x, y) => self.press(h, b, x, y),
            Ev::Release(h, b, x, y) => self.release(h, b, x, y),
            // Letting go ourselves also reports this, perhaps after the next press.
            Ev::Lost if !win::captured() => self.let_go(),
            Ev::Wheel(h, d, x, y) => self.wheel(h, d, x, y),
            Ev::Key(k) => self.key_down(k),
            Ev::Char(c) => self.typed(c),
            _ => {}
        }
    }

    // The mouse.

    /// The pointer moved on screen `n`; if the bar is away, see whether it is being called.
    fn at_the_edge(&mut self, n: usize) {
        // What is full screen has the edge to itself: a video has buttons there, and in a game the
        // pointer goes anywhere without being seen.
        // Nor is it called from the notifications, which reach far into the screen.
        let s = &self.screens[n];
        if s.side == Side::Here || !self.at_edge(s) || !s.calls(self.last.0 - s.m.x) || self.waiting(Tick::Reveal) || self.covered.contains(&s.m.id) {
            return;
        }
        if self.dropped {
            // From here on Windows tells when it leaves.
            return self.cancel(Tick::Dropped);
        }
        self.after(Tick::Reveal, 30);
    }
    fn moved(&mut self, h: isize, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        let pos = (self.screens[n].m.x + x, self.screens[n].m.y + y);
        self.last = pos;
        if matches!(self.grab, Grab::Window) {
            return self.haul();
        }
        self.at_the_edge(n);
        let (x, y) = self.screens[n].point(x, y);
        match &self.grab {
            Grab::None => self.point(n, Some((x, y))),
            Grab::Press { slot, place, x: px, y: py, take: Some(take), button: Button::Left, .. } => {
                if (x - px).hypot(y - py) > TAKE_DRAG {
                    let (take, slot, place, scale) = (take.clone(), *slot, *place, self.screens[n].scale);
                    self.grab = Grab::None;
                    self.squeeze(n, slot, false);
                    self.feel(n, slot, place, None);
                    self.point(n, None);
                    self.take_out(take, scale);
                }
            }
            Grab::Press { slot, place, x: px, y: py, tile: Some(tile), button: Button::Left, .. } if (x - px).hypot(y - py) > TILE_DRAG => {
                // A tab goes sideways. Pulled up or down, it takes the whole card along.
                let tile = if matches!(tile, Tile::Tab(_)) && (y - py).abs() > (x - px).abs() { Tile::Card(Card::Lists) } else { tile.clone() };
                let (slot, place) = (*slot, *place);
                self.squeeze(n, slot, false);
                self.feel(n, slot, place, None);
                self.point(n, None);
                self.grab = Grab::Tile { win: h, slot, tile: tile.clone() };
                self.st.moving = Some(tile);
                self.drag_tile();
                self.dirty |= topic::VIEW;
            }
            Grab::Press { slot, place, x: px, y: py, drag, button, .. } => {
                let far = (x - px).hypot(y - py);
                if *button != Button::Left {
                    return;
                }
                match (slot, drag.clone()) {
                    (Slot::Bar(Island::Apps), Some(key)) if far > APP_DRAG => {
                        let place = *place;
                        self.hide_tip();
                        self.feel(n, Slot::Bar(Island::Apps), place, None);
                        self.grab = Grab::App(key, h);
                        self.drag_app(n, x);
                    }
                    (Slot::Bar(i), None) if far > ISLAND_DRAG && !i.central() && self.shown.panel.is_none() => {
                        let i = *i;
                        let place = *place;
                        self.hide_tip();
                        self.squeeze(n, Slot::Bar(i), false);
                        self.feel(n, Slot::Bar(i), place, None);
                        self.grab = Grab::Island(i);
                        self.drag_island(n, i, x);
                    }
                    (Slot::Pop, None) if far > WINDOW_DRAG && matches!(self.panel(), Some(What::Windows(_))) => {
                        let (place, px, py) = (*place, *px, *py);
                        let Some((Act::Window(win), r)) = self.screens[n].spot(Slot::Pop, place).map(|(s, r)| (s.act.clone(), r)) else { return };
                        let home = self.screens[n].nest(&self.st).unwrap_or_default();
                        self.feel(n, Slot::Pop, place, None);
                        self.close(false);
                        self.point(n, None);
                        // An earlier press does not count.
                        util::pressed(VK_ESCAPE);
                        self.grab = Grab::Window;
                        self.shown.cargo = Some(Cargo { win, at: self.last, grip: (px - r.x, py - r.y), home, to: None });
                        self.haul();
                    }
                    _ => {}
                }
            }
            Grab::Slide(s, r) => {
                let (s, r) = (s.clone(), *r);
                self.slide(&s, r, x);
            }
            Grab::Text(f, slot) => {
                let (f, slot) = (*f, *slot);
                self.place_caret(n, slot, f, x, true);
            }
            Grab::App(..) => self.drag_app(n, x),
            Grab::Island(i) => {
                let i = *i;
                self.drag_island(n, i, x);
            }
            Grab::Tile { .. } => self.drag_tile(),
            Grab::Scroll { win, slot, hold } => {
                let (win, slot, hold) = (*win, *slot, *hold);
                self.drag_scroll(win, slot, hold, y);
            }
            Grab::Window => {}
        }
    }

    /// Take hold of a scroll bar. Next to its mark the list goes there at once.
    fn grab_scroll(&mut self, n: usize, slot: Slot, y: f32) {
        let Some(s) = self.screens[n].surface(slot) else { return };
        let (win, hold) = (self.screens[n].input, s.page.hold(y - s.rect.y));
        win::capture(Some(win));
        self.grab = Grab::Scroll { win, slot, hold };
        self.drag_scroll(win, slot, hold, y);
    }
    fn drag_scroll(&mut self, win: isize, slot: Slot, hold: f32, y: f32) {
        let Some(n) = self.index(win) else { return };
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            let what = s.what.clone();
            s.page.scroll_to(cx, &what, y - s.rect.y - hold)
        });
    }
    /// A scroll bar can be seen while the pointer is on it.
    fn light_rail(&mut self, n: usize, at: Option<(f32, f32)>) {
        let win = self.screens[n].input;
        let on = at.and_then(|(x, y)| {
            let (slot, _) = self.under(n, x, y)?;
            let s = self.screens[n].surface(slot)?;
            s.page.on_rail(x - s.rect.x, y - s.rect.y).then_some((win, slot))
        });
        let was = std::mem::replace(&mut self.rail, on);
        if was == on {
            return;
        }
        for (r, lit) in [(was, false), (on, true)] {
            if let Some((n, slot)) = r.and_then(|(w, slot)| Some((self.index(w)?, slot))) {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.light(cx, lit));
            }
        }
    }

    /// The window on the pointer follows it, and where it would go is marked.
    pub fn haul(&mut self) {
        let Some(mut c) = self.shown.cargo else { return };
        // The keyboard belongs to another program, so nobody tells us about its keys.
        self.later(Tick::Haul, 60);
        if util::pressed(VK_ESCAPE) || !wins::exists(c.win) {
            win::capture(None);
            return self.let_go();
        }
        c.at = self.last;
        let (x, y) = c.at;
        let glass = |s: &crate::overlay::Overlay| {
            let (x, y) = s.point(x - s.m.x, y - s.m.y);
            s.hit(&self.st, x, y).is_some()
        };
        let back = c.home.contains(x as f32, y as f32) || self.screens.iter().any(glass);
        c.to = if back { None } else { wins::landing(c.win, x, y) };
        self.shown.cargo = Some(c);
        if self.dirty == 0 {
            // Nothing else has changed, so there is no need to look at everything.
            self.aside();
            for s in &mut self.screens {
                if s.haul(&self.st, self.motion, Some(&c), 0).is_err() {
                    self.dirty |= topic::VIEW;
                }
            }
        }
    }
    fn drop_window(&mut self) {
        self.dirty |= topic::VIEW;
        let Some((win, to)) = self.shown.cargo.take().and_then(|c| Some((c.win, c.to?))) else { return };
        if wins::move_to(win, &to) {
            wins::front(win);
            self.after(Tick::Windows, 200);
        } else {
            self.say(tr("This window stays where it is"), tr("It runs as administrator, so Windows does not let others move it."));
        }
    }

    /// The pointer is at a point of screen `n`, or has left it.
    pub fn point(&mut self, n: usize, at: Option<(f32, f32)>) {
        self.light_rail(n, at);
        let win = self.screens[n].input;
        let hit = at.and_then(|(x, y)| self.under(n, x, y)).map(|(s, p)| (win, s, p));
        self.pointer = at.map(|(x, y)| (win, x, y));
        let over_apps = matches!(hit, Some((_, Slot::Bar(Island::Apps), _)));
        if hit == self.hover {
            if let (true, Some((x, _))) = (over_apps, at) {
                self.screens[n].lens_to(x);
            }
            if self.part_at(n) != self.part {
                self.previews(n);
            }
            return;
        }
        let was = std::mem::replace(&mut self.hover, hit);
        // Another surface than before: that one loses its highlight.
        if let Some(w) = was.filter(|w| hit.is_none_or(|h| (h.0, h.1) != (w.0, w.1)) && self.kept.as_ref().is_none_or(|k| k.at != *w)) {
            self.unlight(w);
        }
        if let Some((_, slot, place)) = hit {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, place));
            if was.is_none_or(|w| (w.0, w.1) != (win, slot)) {
                self.screens[n].lift(&self.st, slot, true, self.motion);
            }
            if over_apps && !matches!(was, Some((w, Slot::Bar(Island::Apps), _)) if w == win) {
                self.screens[n].magnify(at.map(|a| a.0), self.motion);
            }
        }
        let spot = hit.and_then(|(_, s, p)| self.screens[n].spot(s, p?)).map(|(s, _)| s.clone());
        win::text_cursor(spot.as_ref().is_some_and(|s| s.role == Role::Field));
        self.previews(n);
    }

    /// What answers to the pointer at a point: while a menu is open nothing but the menu.
    fn under(&self, n: usize, x: f32, y: f32) -> Option<(Slot, Option<Place>)> {
        let busy = self.shown.menu.is_some() || self.kept.is_some();
        self.screens[n].hit(&self.st, x, y).filter(|h| !busy || h.0 == Slot::Menu)
    }
    fn unlight(&mut self, (w, slot, _): (isize, Slot, Option<Place>)) {
        let Some(n) = self.index(w) else { return };
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, None));
        self.screens[n].lift(&self.st, slot, false, self.motion);
        if slot == Slot::Bar(Island::Apps) {
            self.screens[n].magnify(None, self.motion);
        }
    }
    /// The menu of this tray icon is about to come.
    pub fn keep_tray(&mut self, i: usize) {
        let lit = self.hover.filter(|(w, slot, p)| {
            let spot = self.index(*w).zip(*p).and_then(|(n, p)| self.screens[n].spot(*slot, p));
            matches!(spot, Some((s, _)) if matches!(s.alt, Act::TrayMenu(k) if k == i))
        });
        if let Some(at) = lit {
            self.kept = Some(Kept { at, tray: Some(false) });
            self.later(Tick::Kept, 150);
        }
    }
    /// Nobody tells when the menu of another program is gone.
    pub fn tray_menu_stays(&mut self) {
        let Some(was) = self.kept.as_ref().and_then(|k| k.tray) else { return };
        let open = self.tray_open();

        let soon = self.tray_used.is_some_and(|u| u.0.elapsed() < Duration::from_secs(1));
        if open || !was && soon {
            if let Some(k) = &mut self.kept {
                k.tray = Some(was || open);
            }
            return self.later(Tick::Kept, 150);
        }
        self.release_kept();
        self.scrolled();
    }
    /// The menu is gone, and what it belonged to is like everything else again.
    pub fn release_kept(&mut self) {
        self.cancel(Tick::Kept);
        let Some(k) = self.kept.take() else { return };
        if self.soft {
            // What had opened by pointing waited for the menu.
            self.after(Tick::Unhover, 260);
        }
        if self.hover != Some(k.at) {
            self.unlight(k.at);
        }
    }

    /// The part of a button that the pointer is on, for those that have some.
    fn part_at(&self, n: usize) -> Option<usize> {
        let ((_, slot, place), (_, x, _)) = (self.hover?, self.pointer?);
        let (s, r) = self.screens[n].spot(slot, place?)?;
        part_of(s, r, x)
    }
    /// What there is to say about the thing under the pointer, and where that is.
    fn words(&self, n: usize) -> Option<(String, Rect)> {
        let (_, slot, place) = self.hover?;
        let (s, r) = self.screens[n].spot(slot, place?)?;
        let (text, at) = match self.part_at(n) {
            Some(i) => (&s.parts[i].says, s.parts[i].r.offset(r.x - s.r.x, r.y - s.r.y)),
            None => (s.tip.as_ref()?, r),
        };
        (!text.is_empty()).then(|| (text.clone(), at))
    }
    /// What the bubble says may change while it is there.
    pub fn renew_tip(&mut self) -> bool {
        let Some(n) = self.shown.tip.as_ref().and(self.hover).and_then(|h| self.index(h.0)) else { return false };
        let (Some((text, from)), Some(tip)) = (self.words(n), &mut self.shown.tip) else { return false };
        let what = What::Tip(text);
        let new = tip.what != what;
        if new {
            (tip.what, tip.from) = (what, from);
        }
        new
    }

    /// Tooltips, and pictures of an app's windows when pointing at it.
    fn previews(&mut self, n: usize) {
        let hit = self.hover;
        let act = hit.and_then(|(_, s, p)| self.screens[n].spot(s, p?)).map(|(s, _)| s.act.clone());
        let speaks = self.words(n).is_some();
        self.part = self.part_at(n);
        // From one thing to the next without waiting.
        let reading = self.shown.tip.is_some();
        self.hide_tip();
        // Whoever has just called the bar is still looking for something, not pointing at it.
        let calling = self.revealed.is_some() && self.screens.iter().any(|s| self.at_edge(s));
        let rest = if reading {
            60
        } else if calling {
            1000
        } else {
            450
        };
        let windows = match &act {
            Some(Act::App(id)) if matches!(hit, Some((_, Slot::Bar(_), _))) => self.st.tasks.iter().find(|t| t.id == *id).filter(|t| !t.windows.is_empty()).map(|t| t.id.clone()),
            _ => None,
        };
        if self.soft {
            let over_it = matches!(hit, Some((_, s, _)) if s == Slot::Pop || matches!(s, Slot::Bar(i) if self.shown.panel.as_ref().and_then(|p| p.island) == Some(i)));
            match (&windows, self.panel()) {
                (Some(a), Some(What::Windows(b))) if a == b => self.cancel(Tick::Unhover),
                // From one app to the next without waiting.
                (Some(_), Some(What::Windows(_))) => {
                    self.cancel(Tick::Unhover);
                    self.after(Tick::Tip, 60);
                }
                _ if over_it => self.cancel(Tick::Unhover),
                _ => self.after(Tick::Unhover, 260),
            }
            if windows.is_none() && speaks {
                self.after(Tick::Tip, rest);
            }
        } else if self.shown.panel.is_none() && matches!(act, Some(Act::Open(What::Shot))) {
            // Long enough for a pointer that only passes by.
            self.after(Tick::Tip, 140);
        } else if windows.is_some() && self.shown.panel.is_none() || windows.is_none() && speaks {
            self.after(Tick::Tip, rest);
        }
    }
    fn hide_tip(&mut self) {
        self.cancel(Tick::Tip);
        if self.shown.tip.take().is_some() {
            self.dirty |= topic::VIEW;
        }
    }
    /// The pointer has rested on something long enough.
    pub fn show_tip(&mut self) {
        let Some((win, slot, Some(place))) = self.hover else { return };
        let Some(n) = self.index(win) else { return };
        if !matches!(self.grab, Grab::None) || self.shown.menu.is_some() {
            return;
        }
        let Some((s, r)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
        let mon = self.screens[n].m.id;
        if let (Act::App(id), Slot::Bar(_)) = (&s.act, slot) {
            if self.st.tasks.iter().any(|t| t.id == *id && !t.windows.is_empty()) {
                if self.soft || self.shown.panel.is_none() {
                    self.open_soft(What::Windows(id.clone()), mon, r);
                }
                return;
            }
        }
        if matches!(s.act, Act::Open(What::Shot)) && self.shown.panel.is_none() {
            return self.open_soft(What::Shot, mon, r);
        }
        // An open panel is where the bubble of the bar would be.
        if self.shown.panel.is_some() && !self.soft && self.is_island(n, slot) {
            return;
        }
        if let Some((t, r)) = self.words(n) {
            // What is said about something in it leaves it open.
            if self.soft && slot != Slot::Pop {
                self.close(false);
            }
            self.shown.tip = Some(Panel::new(What::Tip(t), mon, r));
            self.dirty |= topic::VIEW;
        }
    }

    fn press(&mut self, h: isize, button: Button, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        if matches!(self.grab, Grab::Window) {
            // Any other button means "never mind".
            win::capture(None);
            return self.let_go();
        }
        let (x, y) = self.screens[n].point(x, y);
        if self.shown.menu.is_none() {
            // A menu of another program does not outlast a click anywhere else.
            self.release_kept();
        }
        self.point(n, Some((x, y)));
        self.hide_tip();
        self.show_focus(None);
        let hit = self.screens[n].hit(&self.st, x, y);
        if self.shown.menu.is_some() && !matches!(hit, Some((Slot::Menu, _))) {
            self.close_menu();
            // The menu was in the way of whatever is under it: this click only closed it. But the bar goes from one thing
            // to the next, and the right button asks for the menu of something else.
            let on_bar = button == Button::Left && hit.is_some_and(|h| self.is_island(n, h.0));
            if !on_bar && button != Button::Right {
                return;
            }
            self.point(n, Some((x, y)));
            self.hide_tip();
        }
        let Some((slot, place)) = hit else { return };
        if slot == Slot::Sheet {
            // The user may be coming back to it from another window.
            self.take_keyboard(h);
        }
        if button == Button::Left && self.rail == Some((h, slot)) {
            return self.grab_scroll(n, slot, y);
        }
        let Some((spot, r)) = place.and_then(|p| self.screens[n].spot(slot, p)).map(|(s, r)| (s.clone(), r)) else {
            // Between two things the right button is about all of it.
            match self.menu_at(n, slot, None, x) {
                Act::Open(m) if button == Button::Right => {
                    self.open_menu(m, self.screens[n].m.id, x, y);
                    self.kept = Some(Kept { at: (h, slot, None), tray: None });
                }
                _ => self.set_field(self.home_field()),
            }
            return;
        };
        let place = place.unwrap();
        // A tray right-click hands focus over on release, after the click is confirmed.
        if button != Button::Right || !matches!(spot.alt, Act::TrayMenu(_)) {
            self.resume_tray_input(h);
        }
        // Using a panel that opened by itself makes it stay, and gives it the keyboard.
        if self.soft && button == Button::Left && matches!(spot.act, Act::Field(f) if !matches!(f, Field::Reply(_))) {
            self.keep_open(h);
        }
        win::capture(Some(h));
        self.grab = match (&spot.act, button) {
            (Act::Slide(s), Button::Left) => {
                self.slide(s, r, x);
                Grab::Slide(s.clone(), r)
            }
            (Act::Field(f), Button::Left) => {
                self.set_field(Some(*f));
                self.place_caret(n, slot, *f, x, win::held(VK_SHIFT));
                Grab::Text(*f, slot)
            }
            _ => {
                if matches!(spot.act, Act::None) {
                    // The ground of a card is as good as an empty place.
                    self.set_field(self.home_field());
                }
                if button == Button::Left && (matches!(slot, Slot::Bar(_)) || matches!(slot, Slot::Note(_)) && !matches!(spot.act, Act::None)) {
                    self.squeeze(n, slot, true);
                }
                self.feel(n, slot, place, Some((x, y)));
                Grab::Press { win: h, slot, place, label: spot.label.clone(), button, x, y, drag: spot.drag.clone(), take: spot.take.clone(), tile: spot.tile.clone() }
            }
        };
    }
    /// What was pressed gives way and lights up at that point; `None` when it is let go.
    fn feel(&mut self, n: usize, slot: Slot, place: Place, at: Option<(f32, f32)>) {
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            s.page.press(cx, place, at.map(|(x, y)| (x - s.rect.x, y - s.rect.y)))?;
            match s.page.spot(place).and_then(|p| p.pic.as_ref()) {
                Some(key) => s.page.poke(cx, key, if at.is_some() { Poke::Down } else { Poke::Up }),
                None => Ok(()),
            }
        });
    }
    /// A panel that has grown out of an island takes its place, but is not the bar.
    fn is_island(&self, n: usize, slot: Slot) -> bool {
        matches!(slot, Slot::Bar(_)) && matches!(self.screens[n].surface(slot).map(|s| &s.what), Some(What::Island(_)))
    }
    /// What the right button brings at `x`: the menu of the thing itself, or else of what this piece of glass is about.
    fn menu_at(&self, n: usize, slot: Slot, spot: Option<(&Spot, Rect)>, x: f32) -> Act {
        let part = spot.and_then(|(s, r)| Some(&s.parts[part_of(s, r, x)?]));
        let menu = match (part, spot) {
            (Some(p), _) => Some(p.menu.clone()),
            (_, Some((s, _))) if !matches!(s.alt, Act::None) => return s.alt.clone(),
            // Text is not what is around it.
            (_, Some((s, _))) if s.role == Role::Field => None,
            _ => self.screens[n].surface(slot).and_then(|s| Menu::of(&self.st, &s.what)),
        };
        let on_bar = |m| if m == Menu::Bar || !self.is_island(n, slot) { m } else { Menu::OnBar(Box::new(m)) };
        menu.map_or(Act::None, |m| Act::Open(What::Menu(on_bar(m))))
    }
    /// The glass gives way a little under the finger.
    fn squeeze(&mut self, n: usize, slot: Slot, down: bool) {
        let on = if down { self.motion.feedback() } else { self.motion.bounce() };
        let island = self.screens[n].surface(slot).is_some_and(|s| matches!(s.what, What::Island(_) | What::Note(_)) && s.what != What::Island(Island::Apps));
        // Letting go always counts, whatever the island has become since.
        if !down || island && !self.motion.reduced {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |_, s| s.glass.press(down, on));
        }
    }

    fn release(&mut self, h: isize, button: Button, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        if matches!(self.grab, Grab::Window) {
            self.moved(h, x, y);
        }
        let (x, y) = self.screens[n].point(x, y);
        let monitor = self.screens[n].m.id;
        let grab = std::mem::replace(&mut self.grab, Grab::None);
        win::capture(None);
        match grab {
            Grab::Press { win, slot, place, label, button: b, .. } if win == h && b == button => {
                self.squeeze(n, slot, false);
                self.feel(n, slot, place, None);
                let hit = self.screens[n].hit(&self.st, x, y);
                let Some((spot, from)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
                // The page may have changed in the meantime; then this is a different button.
                if hit != Some((slot, Some(place))) || spot.label != label {
                    return;
                }
                let at = At { monitor, slot, from, x, y };
                match button {
                    Button::Left => self.act(spot.act, at),
                    Button::Right => {
                        // The menu is about this one, so it should be the chosen one too.
                        if let Act::Result(i) = spot.act {
                            self.st.selected = i;
                            self.dirty |= topic::SEARCH;
                        }
                        let act = match &spot.alt {
                            Act::TrayMenu(i) if win::held(VK_SHIFT) => {
                                let Some(icon) = self.st.tray.get(*i) else { return };
                                let pid = smooth_platform::tray::owner_pid(icon);
                                let end = (pid != 0 && !wins::is_shell(pid)).then_some(pid);
                                // With all of them on the bar there is nothing to pin.
                                if end.is_none() && self.st.cfg.bar.all_tray {
                                    spot.alt.clone()
                                } else {
                                    Act::Open(What::Menu(Menu::Tray(end, icon.pin_key.clone())))
                                }
                            }
                            _ => self.menu_at(n, slot, Some((&spot, from)), x),
                        };
                        self.act(act, at);
                    }
                    Button::Middle => {
                        let about = self.screens[n].surface(slot).map(|s| &s.what);
                        if let Some(act) = middle(&self.st, about, &spot.act, &spot.alt) {
                            self.act(act, at);
                        }
                    }
                }
                if self.shown.menu.is_some() && slot != Slot::Menu {
                    self.kept = Some(Kept { at: (h, slot, Some(place)), tray: None });
                }
            }
            Grab::Press { slot, place, .. } => {
                self.squeeze(n, slot, false);
                self.feel(n, slot, place, None);
            }
            Grab::Slide(s, ..) => self.slide_end(&s),
            Grab::App(id, _) => self.drop_app(n, &id),
            Grab::Island(..) => {
                self.shown.held = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Tile { .. } => self.drop_tile(),
            Grab::Window => self.drop_window(),
            _ => {}
        }
        // What was pressed may have taken the bar off this screen.
        if let Some(n) = self.screens.iter().position(|s| s.m.id == monitor) {
            self.point(n, Some((x, y)));
        }
    }
    /// The button was released where we could not see it.
    pub fn let_go(&mut self) {
        match std::mem::replace(&mut self.grab, Grab::None) {
            Grab::None => {}
            Grab::Press { win, slot, place, .. } => {
                if let Some(n) = self.index(win) {
                    self.squeeze(n, slot, false);
                    self.feel(n, slot, place, None);
                }
            }
            Grab::Slide(s, ..) => self.slide_end(&s),
            Grab::App(id, win) => {
                if let Some(n) = self.index(win) {
                    self.drop_app(n, &id);
                }
            }
            Grab::Island(..) => {
                self.shown.held = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Tile { .. } => self.drop_tile(),
            Grab::Window => {
                self.shown.cargo = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Text(..) | Grab::Scroll { .. } => {}
        }
    }

    fn slide(&mut self, s: &Slide, r: Rect, x: f32) {
        self.slide_to(s, ((x - r.x) / r.w).clamp(0.0, 1.0));
    }
    pub fn slide_to(&mut self, s: &Slide, v: f32) {
        match s {
            Slide::Volume => {
                if self.st.sound.muted && v > 0.0 {
                    let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                }
                (self.st.sound.volume, self.st.sound.muted) = (v, false);
                self.sound(audio::Cmd::Volume(v));
            }
            Slide::App(exe) => {
                for x in self.st.sound.sessions.iter_mut().filter(|x| x.exe == *exe) {
                    x.volume = v;
                }
                self.sound(audio::Cmd::Session(exe.clone(), v));
            }
            Slide::Shown(id) => {
                let Some(of) = self.st.volume_of.as_mut().filter(|of| of.0 == *id) else { return };
                let steps = ((v - of.1) * 100.0).round();
                if steps != 0.0 {
                    of.1 = (of.1 + steps / 100.0).clamp(0.0, 1.0);
                    let places = self.st.programs_of(id);
                    let _ = self.to.audio.send(audio::Cmd::SessionStep(id.clone(), places, steps as i32));
                    self.dirty |= topic::SOUND | topic::PILL;
                }
            }
            Slide::Brightness(m) => {
                for x in self.st.screens.iter_mut().filter(|x| x.monitor == *m) {
                    x.level = v;
                }
                let _ = self.to.light.send(smooth_platform::power::Cmd::Set(*m, v));
                self.dirty |= topic::SOUND;
            }
            Slide::Player(key) => {
                if let Some(t) = self.st.players.iter_mut().find(|p| p.key == *key).and_then(|p| p.track.as_mut()) {
                    (t.position, t.at) = (t.duration * v as f64, Instant::now());
                    self.dirty |= topic::PLAYERS;
                }
            }
            Slide::Tint => self.set(|c| c.look.tint = 0.3 + 0.65 * v),
            Slide::IconSize => self.set(|c| c.bar.icon_size = (Bar::ICON_SIZE_MIN + (Bar::ICON_SIZE_MAX - Bar::ICON_SIZE_MIN) * v).round()),
        }
    }
    fn slide_end(&mut self, s: &Slide) {
        // A song is moved once, when the finger lifts.
        if let Slide::Player(key) = s {
            if let Some(t) = self.st.players.iter().find(|p| p.key == *key).and_then(|p| p.track.as_ref()) {
                let _ = self.to.media.send(smooth_platform::media::Cmd::Jump(*key, t.position));
            }
        }
    }

    fn drag_app(&mut self, n: usize, x: f32) {
        let Grab::App(id, _) = &self.grab else { return };
        let id = id.clone();
        let scale = self.screens[n].scale;
        let _ = self.screens[n].with(&self.st, self.motion, Slot::Bar(Island::Apps), |_, s| {
            s.page.held = Some(id.clone());
            s.page.carry(&id, x - s.rect.x, scale)
        });
        // The others make room.
        let Some(s) = self.screens[n].surface(Slot::Bar(Island::Apps)) else { return };
        let centres: Vec<(String, f32)> = s.page.out.spots.iter().filter_map(|p| Some((p.drag.clone()?, p.r.cx() + s.rect.x))).collect();
        let Some(from) = centres.iter().position(|c| c.0 == id) else { return };
        let to = drop_index(&centres.iter().map(|c| c.1).collect::<Vec<_>>(), from, x);
        if to != from {
            let place = |st: &State, k: &str| st.order.iter().position(|o| o == k);
            if let (Some(a), Some(b)) = (place(&self.st, &id), place(&self.st, &centres[to].0)) {
                move_item(&mut self.st.order, a, b);
                self.windows();
            }
        }
    }
    fn drop_app(&mut self, n: usize, _id: &str) {
        let _ = self.screens[n].with(&self.st, self.motion, Slot::Bar(Island::Apps), |_, s| s.page.held = None);
        self.dirty |= topic::APPS;
        let pins: Vec<String> = self.st.order.iter().filter(|o| self.st.pins().contains(o)).cloned().collect();
        if pins != self.st.pins() {
            self.set(|c| c.bar.pins = Some(pins));
        }
    }
    fn drag_island(&mut self, n: usize, i: Island, x: f32) {
        self.shown.held = Some((i, x));
        self.dirty |= topic::VIEW;
        // The first island to the right of the pointer comes after it.
        let next = self.screens[n].bar.iter().filter(|b| b.0 != i && b.1.rect.cx() > x).min_by(|a, b| a.1.rect.x.total_cmp(&b.1.rect.x)).map(|b| if b.0.central() { Island::Pill } else { b.0 });
        let mut order = self.st.cfg.bar.order.clone();
        order.retain(|o| *o != i);
        let at = next.and_then(|k| order.iter().position(|o| *o == k)).unwrap_or(order.len());
        order.insert(at, i);
        if order != self.st.cfg.bar.order {
            self.set(|c| c.bar.order = order);
        }
    }
    /// The tile that is held takes the place of the one under the pointer.
    pub fn drag_tile(&mut self) {
        let Grab::Tile { win, slot, tile } = &self.grab else { return };
        let (win, slot, tile) = (*win, *slot, tile.clone());
        let Some(n) = self.index(win) else { return };
        if self.dirty & topic::VIEW != 0 {
            // What is on the page is still where it was before the last move.
            return self.after(Tick::Drag, 15);
        }
        let (x, y) = self.screens[n].point(self.last.0 - self.screens[n].m.x, self.last.1 - self.screens[n].m.y);
        let Some(s) = self.screens[n].surface(slot) else { return };
        let (x, y) = (x - s.rect.x, y - s.rect.y);
        let tiles = s.page.tiles(&tile);
        let Some(from) = tiles.iter().position(|t| t.0 == tile) else { return };
        let to = match tile {
            Tile::Island(_) | Tile::Card(_) => drop_index(&tiles.iter().map(|t| t.1.cy()).collect::<Vec<_>>(), from, y),
            Tile::Tab(_) => drop_index(&tiles.iter().map(|t| t.1.cx()).collect::<Vec<_>>(), from, x),
            // These stand in rows and are all of one size.
            Tile::Switch(_) | Tile::Pin(_) => tiles.iter().position(|t| t.1.contains(x, y)).unwrap_or(from),
        };
        let by = match s.page.out.body {
            Some((a, _)) if matches!(tile, Tile::Island(_) | Tile::Pin(_)) && y < a.y + EDGE => -9.0,
            Some((a, _)) if matches!(tile, Tile::Island(_) | Tile::Pin(_)) && y > a.bottom() - EDGE => 9.0,
            _ => 0.0,
        };
        if by != 0.0 {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
                let what = s.what.clone();
                s.page.scroll(cx, &what, by)
            });
            // It goes on for as long as the pointer stays there.
            self.after(Tick::Drag, 16);
        }
        if to != from {
            self.arrange(&tile, &tiles[to].0);
        }
    }
    fn arrange(&mut self, what: &Tile, other: &Tile) {
        match (what, other) {
            (Tile::Island(a), Tile::Island(b)) => self.set(|c| move_to(&mut c.bar.order, a, b)),
            (Tile::Switch(a), Tile::Switch(b)) => self.set(|c| move_to(&mut c.quick.tiles, a, b)),
            (Tile::Card(a), Tile::Card(b)) => self.set(|c| move_to(&mut c.home.cards, a, b)),
            (Tile::Tab(a), Tile::Tab(b)) => self.set(|c| move_to(&mut c.home.tabs, a, b)),
            (Tile::Pin(a), Tile::Pin(b)) => {
                let mut v = crate::views::start::pinned(&self.st);
                move_to(&mut v, a, b);
                self.set(|c| c.bar.start_pins = Some(v));
            }
            _ => {}
        }
    }
    fn drop_tile(&mut self) {
        self.cancel(Tick::Drag);
        self.st.moving = None;
        self.dirty |= topic::VIEW;
    }

    fn wheel(&mut self, h: isize, delta: i32, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        let (x, y) = self.screens[n].point(x, y);
        let Some((slot, place)) = self.screens[n].hit(&self.st, x, y) else { return };
        // What a menu belongs to stays where it is.
        if self.shown.menu.is_some() && slot != Slot::Menu {
            return;
        }
        let app = match place.and_then(|p| self.screens[n].spot(slot, p)).map(|s| &s.0.act) {
            Some(Act::App(id)) if slot == Slot::Bar(Island::Apps) => Some(id.clone()),
            _ => None,
        };
        let island = match self.screens[n].surface(slot).map(|s| &s.what) {
            Some(What::Island(i)) => Some(*i),
            _ => None,
        };
        // On a list that is longer than its panel the wheel is for the list.
        let still = island.is_none() && self.screens[n].surface(slot).is_some_and(|s| !s.page.scrolls());
        let slide = match place.filter(|_| still).and_then(|p| self.screens[n].spot(slot, p)).map(|s| &s.0.act) {
            Some(Act::Slide(s)) => self.st.level(s).map(|l| (s.clone(), l)),
            _ => None,
        };
        if island.is_some_and(Island::central) {
            // One notch is one thing further.
            self.turned += delta;
            let steps = self.turned / 120;
            self.turned -= steps * 120;
            if steps != 0 && self.st.turn(-steps) {
                self.hide_tip();
                self.dirty |= topic::PILL;
            }
            return;
        }
        if app.is_some() || slide.is_some() || island == Some(Island::Status) {
            // Fine wheels send many small steps.
            self.turned += delta;
            let steps = self.turned / 60;
            if steps != 0 {
                self.turned -= steps * 60;
                match (app, slide) {
                    (Some(id), _) => {
                        let places = self.st.programs_of(&id);
                        let _ = self.to.audio.send(audio::Cmd::SessionStep(id, places, steps));
                    }
                    // Turning it down does not bring back a sound that is off.
                    (_, Some((_, (_, true)))) if steps < 0 => {}
                    (_, Some((s, (v, _)))) => self.slide_to(&s, (v + steps as f32 / 100.0).clamp(0.0, 1.0)),
                    _ => self.volume(steps),
                }
            }
            return;
        }
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            let what = s.what.clone();
            s.page.scroll(cx, &what, -delta as f32 / 120.0 * NOTCH)
        });
        self.hover = None;
        self.point(n, Some((x, y)));
        self.scrolled();
    }
    /// See what is under the pointer now, for as long as the list below it moves.
    pub fn scrolled(&mut self) {
        let Some((h, x, y)) = self.pointer else { return };
        let Some(n) = self.index(h) else { return };
        if matches!(self.grab, Grab::None) {
            self.point(n, Some((x, y)));
        }
        let moving = self.hover.and_then(|(_, slot, _)| self.screens[n].surface(slot)).is_some_and(|s| s.page.moving());
        if moving {
            self.after(Tick::Scroll, 25);
        }
    }
    /// Louder or quieter, and show how much.
    pub fn volume(&mut self, steps: i32) {
        let _ = self.to.audio.send(audio::Cmd::Step(steps));
        self.st.sound.volume = (self.st.sound.volume + steps as f32 / 100.0).clamp(0.0, 1.0);
        if steps > 0 {
            self.st.sound.muted = false;
        }
        self.volume_shown(None);
    }
    /// `of`: an app and how loud it is, or else everything.
    pub fn volume_shown(&mut self, of: Option<(String, f32)>) {
        self.st.say_volume(of, Instant::now() + crate::hints::GLANCE);
        self.dirty |= topic::SOUND | topic::PILL;
    }

    // Text.

    /// The field that has the caret when nothing else does.
    fn home_field(&self) -> Option<Field> {
        matches!(self.panel(), Some(What::Start)).then_some(Field::Search)
    }
    pub fn set_field(&mut self, f: Option<Field>) {
        if self.st.field == f {
            return;
        }
        if let Some(Field::Reply(key)) = f {
            if !self.begin_reply(key) {
                return;
            }
        }
        self.commit_field();
        self.st.field = f;
        if let Some(f) = f {
            self.st.drafts.entry(f).or_default();
        }
        self.dirty |= topic::EDIT;
    }
    fn place_caret(&mut self, n: usize, slot: Slot, f: Field, x: f32, select: bool) {
        let Some((left, size)) = self.screens[n].surface(slot).and_then(|s| s.page.edit(f).map(|(r, q)| (r.x + s.rect.x, q))) else { return };
        let sh = self.gfx.shared.clone();
        let Some(t) = self.st.drafts.get_mut(&f) else { return };
        let shown = if f == Field::WifiPassword { "•".repeat(t.len()) } else { t.text.clone() };
        t.place(sh.char_at(&shown, size, 400, x - left), select);
        self.dirty |= topic::EDIT;
    }
    /// Typing into a field; `true` when it changed the text.
    fn edit_key(&mut self, f: Field, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
        let host = self.link_host();
        let t = self.st.drafts.entry(f).or_default();
        let before = t.text.clone();
        match k {
            VK_LEFT => t.go(if ctrl { Move::WordLeft } else { Move::Left }, shift),
            VK_RIGHT => t.go(if ctrl { Move::WordRight } else { Move::Right }, shift),
            VK_HOME => t.go(Move::Start, shift),
            VK_END => t.go(Move::End, shift),
            VK_BACK => t.delete(if ctrl { Move::WordLeft } else { Move::Left }),
            VK_DELETE => t.delete(if ctrl { Move::WordRight } else { Move::Right }),
            VK_A if ctrl => t.select_all(),
            VK_C | VK_X | VK_INSERT if ctrl => {
                let s = t.selected();
                // A password is never copied out.
                if !s.is_empty() && f != Field::WifiPassword {
                    clipboard::write(host, &clipboard::Clip::Text(s));
                    if k == VK_X {
                        t.insert("");
                    }
                }
            }
            VK_V if ctrl => {
                if let Some(clipboard::Clip::Text(s)) = clipboard::read(host) {
                    t.insert(&s);
                }
            }
            _ => return false,
        }
        self.dirty |= topic::EDIT;
        self.st.drafts[&f].text != before
    }
    pub fn typed(&mut self, c: char) {
        if self.key_used || c.is_control() || win::held(VK_CONTROL) && !win::held(VK_MENU) {
            return;
        }
        if self.shown.menu.is_some() {
            return;
        }
        if self.st.field.is_none() {
            self.set_field(self.home_field());
        }
        let Some(f) = self.st.field else { return };
        self.show_focus(None);
        self.st.drafts.entry(f).or_default().insert(c.encode_utf8(&mut [0; 4]));
        self.dirty |= topic::EDIT;
        self.edited(f);
    }
    /// The text of a field is different now.
    pub fn edited(&mut self, f: Field) {
        match f {
            Field::Search => {
                (self.st.results, self.st.selected) = (crate::search::typed(&self.st, self.st.draft(f)), 0);
                self.later(Tick::Files, 120);
                self.dirty |= topic::SEARCH;
            }
            Field::Town => {
                // What was found for another name is of no use.
                self.st.towns.clear();
                let long = self.st.draft(f).trim().chars().count() >= 2;
                self.st.town_search = if long { TownSearch::Looking } else { TownSearch::Done };
                self.later(Tick::Towns, 350);
            }
            _ => {}
        }
    }

    // The keyboard.

    fn key_down(&mut self, k: u16) {
        let k = VIRTUAL_KEY(k);
        self.key_used = false;
        let (ctrl, shift) = (win::held(VK_CONTROL), win::held(VK_SHIFT));
        if let (Some(f @ Field::Reply(_)), None) = (self.st.field, &self.shown.menu) {
            // A notification is not a panel: there is nothing in it to go to.
            match k {
                VK_ESCAPE => self.set_field(None),
                VK_RETURN => self.submit(f),
                _ => drop(self.edit_key(f, k, ctrl, shift)),
            }
            return;
        }
        if self.shown.panel.is_none() && self.shown.menu.is_none() {
            return;
        }
        let menu = self.shown.menu.is_some();
        let searching = self.panel() == Some(&What::Start) && !self.st.draft(Field::Search).trim().is_empty();
        match k {
            VK_ESCAPE if menu => return self.close_menu(),
            VK_ESCAPE => {
                match self.st.field {
                    Some(f) if !self.st.draft(f).is_empty() && f == Field::Search => {
                        self.st.drafts.insert(f, TextBox::default());
                        self.dirty |= topic::EDIT;
                        self.edited(f);
                    }
                    Some(Field::WifiPassword) => {
                        self.set_field(None);
                        self.forget_password();
                        self.dirty |= topic::VIEW;
                    }
                    _ => self.close(true),
                }
                return;
            }
            VK_TAB => return self.step(if shift { -1 } else { 1 }),
            VK_UP | VK_DOWN if menu => return self.step(if k == VK_UP { -1 } else { 1 }),
            VK_UP | VK_DOWN if searching && self.focus.is_none() => {
                let n = self.st.results.len().min(crate::views::start::ROWS);
                if n > 0 {
                    self.st.selected = (self.st.selected + if k == VK_UP { n - 1 } else { 1 }) % n;
                    self.dirty |= topic::SEARCH;
                }
                return;
            }
            VK_RETURN if self.focus.is_none() => {
                if searching {
                    let hit = self.st.results.get(self.st.selected).cloned();
                    if let Some(h) = hit {
                        let admin = match &h.act {
                            Act::Launch(id) if ctrl && !smooth_core::tasks::is_link(id) => Some(Act::Admin(id.clone())),
                            _ => None,
                        };
                        self.act(admin.unwrap_or(h.act), self.keyboard());
                    }
                } else if let Some(f) = self.st.field {
                    self.submit(f);
                } else if let Some(What::Welcome(n)) = self.panel() {
                    let next = if *n < 2 { Act::Open(What::Welcome(n + 1)) } else { Act::Close };
                    self.act(next, self.keyboard());
                }
                return;
            }
            VK_RETURN | VK_SPACE if self.focus.is_some() => {
                self.key_used = true;
                return self.press_focus(false);
            }
            VK_APPS | VK_F10 if (k == VK_APPS || shift) && !menu => return self.press_focus(true),
            _ => {}
        }
        if let (Some(f), None) = (self.st.field, self.focus) {
            if self.edit_key(f, k, ctrl, shift) {
                self.edited(f);
            }
            if !matches!(k, VK_UP | VK_DOWN) {
                return;
            }
        }
        match k {
            VK_LEFT | VK_RIGHT if self.nudge(if k == VK_LEFT { -0.05 } else { 0.05 }) => {}
            VK_LEFT => self.go(-1.0, 0.0),
            VK_RIGHT => self.go(1.0, 0.0),
            VK_UP => self.go(0.0, -1.0),
            VK_DOWN => self.go(0.0, 1.0),
            _ => {}
        }
    }
    /// An action started from the keyboard happens on the open panel.
    pub fn keyboard(&self) -> At {
        let monitor = self.shown.panel.as_ref().map_or(self.st.monitor, |p| p.monitor);
        let r = self.screens.iter().find(|s| s.m.id == monitor).and_then(|s| s.island(Island::Pill).or_else(|| s.island(Island::Status))).unwrap_or_default();
        At { monitor, slot: Slot::Pop, from: r, x: r.cx(), y: r.y }
    }
    /// The surface that has the keyboard.
    pub fn front(&self) -> Option<(usize, Slot)> {
        let p = self.shown.menu.as_ref().or(self.shown.panel.as_ref())?;
        let n = self.screens.iter().position(|s| s.m.id == p.monitor)?;
        let slot = [Slot::Menu, Slot::Sheet, Slot::Pop].into_iter().find(|s| self.screens[n].surface(*s).is_some());
        Some((n, slot.or_else(|| crate::overlay::grows_from(&self.st, p).map(Slot::Bar))?))
    }
    /// Move the focus along the reading order.
    fn step(&mut self, by: isize) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let all = s.page.order();
        if all.is_empty() {
            return;
        }
        let now = self.focus.filter(|f| f.1 == slot).and_then(|f| all.iter().position(|p| *p == f.2));
        let next = match now {
            Some(i) => (i as isize + by).rem_euclid(all.len() as isize) as usize,
            None if by < 0 => all.len() - 1,
            // From a field to what comes after it.
            None => {
                let field = self.st.field.and_then(|f| all.iter().position(|p| matches!(s.page.spot(*p).map(|s| &s.act), Some(Act::Field(g)) if *g == f)));
                field.map_or(0, |i| (i + 1) % all.len())
            }
        };
        self.focus_on(n, slot, all[next]);
    }
    /// Move the focus to the nearest place in a direction.
    fn go(&mut self, dx: f32, dy: f32) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let all: Vec<(Place, Rect)> = s.page.order().into_iter().filter_map(|p| Some((p, s.page.place(p)?))).collect();
        let here = match self.focus.filter(|f| f.1 == slot).and_then(|f| s.page.place(f.2)) {
            Some(r) => r,
            None => match self.st.field.and_then(|f| s.page.edit(f)) {
                Some((r, _)) => r,
                None => return self.step(1),
            },
        };
        let best = all
            .into_iter()
            .filter_map(|(p, r)| {
                let (ox, oy) = (r.cx() - here.cx(), r.cy() - here.cy());
                let (along, across) = if dx != 0.0 { (ox * dx, (oy.abs() - (r.h + here.h) / 2.0).max(0.0)) } else { (oy * dy, (ox.abs() - (r.w + here.w) / 2.0).max(0.0)) };
                let edge = if dx != 0.0 { along - (r.w + here.w) / 2.0 } else { along - (r.h + here.h) / 2.0 };
                (edge > -4.0 && along > 1.0).then(|| (p, edge.max(0.0) + across * 3.0 + if dx != 0.0 { oy.abs() } else { ox.abs() } * 0.2))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((p, _)) = best {
            self.focus_on(n, slot, p);
        }
    }
    fn focus_on(&mut self, n: usize, slot: Slot, p: Place) {
        let act = self.screens[n].spot(slot, p).map(|s| s.0.act.clone());
        if let Some(Act::Field(f)) = act {
            // A field shows its own caret.
            self.show_focus(None);
            self.set_field(Some(f));
            return;
        }
        if self.st.field.is_some() && self.st.field != self.home_field() {
            self.set_field(None);
        }
        self.show_focus(Some((self.screens[n].input, slot, p)));
    }
    pub fn show_focus(&mut self, f: Option<(isize, Slot, Place)>) {
        if f.is_none() && self.focus.is_none() {
            return;
        }
        if let Some((w, slot, _)) = self.focus.filter(|o| f.is_none_or(|n| (n.0, n.1) != (o.0, o.1))) {
            if let Some(n) = self.index(w) {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.focus(cx, &s.what.clone(), None));
            }
        }
        self.focus = f;
        if let Some((w, slot, p)) = f {
            if let Some(n) = self.index(w) {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.focus(cx, &s.what.clone(), Some(p)));
                self.focus_name = self.screens[n].spot(slot, p).map(|s| s.0.label.clone()).unwrap_or_default();
            }
        }
        crate::uia::focused(self);
    }
    fn press_focus(&mut self, menu: bool) {
        let Some((w, slot, p)) = self.focus else { return };
        let Some(n) = self.index(w) else { return };
        let Some((s, r)) = self.screens[n].spot(slot, p).map(|(s, r)| (s.clone(), r)) else { return };
        // Shift+F10 opens the normal menu, never the Shift+right click action (End task).
        let act = if menu { self.menu_at(n, slot, Some((&s, r)), r.cx()) } else { s.act };
        let (x, y) = if matches!(act, Act::Tray(_) | Act::TrayMenu(_)) { r.center_point() } else { (r.x, r.bottom()) };
        self.act(act, At { monitor: self.screens[n].m.id, slot, from: r, x, y });
    }
    /// Arrow keys on a slider change it.
    fn nudge(&mut self, by: f32) -> bool {
        let Some((w, slot, p)) = self.focus else { return false };
        let Some(n) = self.index(w) else { return false };
        let Some((Act::Slide(s), v)) = self.screens[n].spot(slot, p).map(|(s, _)| (s.act.clone(), s.value)) else { return false };
        self.slide_to(&s, (v + by).clamp(0.0, 1.0));
        self.slide_end(&s);
        true
    }
    /// After repainting: places have new numbers or are gone, and pages may be new.
    pub fn check_focus(&mut self) {
        // A list changed under its chrome: a place kept by number would be another control.
        let swapped: Vec<(isize, Slot)> = self.screens.iter_mut().flat_map(|s| s.swapped().into_iter().map(move |slot| (s.input, slot))).collect();
        if let Some((w, slot, p)) = self.focus.filter(|f| swapped.contains(&(f.0, f.1))) {
            // The tab that was pressed is still there, and the keyboard goes on from it.
            let name = self.index(w).and_then(|n| self.screens[n].spot(slot, p)).map(|s| s.0.label.as_str());
            if name != Some(self.focus_name.as_str()) {
                self.show_focus(None);
            }
        }
        if self.hover.is_some_and(|h| swapped.contains(&(h.0, h.1))) {
            self.hover = None;
        }
        if let Some((w, slot, place)) = self.kept.as_ref().map(|k| k.at) {
            if swapped.contains(&(w, slot)) {
                // Its number may be that of something else now.
                self.kept.as_mut().unwrap().at.2 = None;
            } else if let Some(n) = self.index(w) {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, place));
            }
        }
        if std::mem::take(&mut self.focus_tray) && self.panel() == Some(&What::Home) && self.shown.menu.is_none() {
            if let Some((n, slot)) = self.front() {
                let p = self.screens[n].surface(slot).and_then(|s| first_tray(s.page.order().into_iter().filter_map(|p| Some((p, &s.page.spot(p)?.act)))));
                if let Some(p) = p {
                    self.focus_on(n, slot, p);
                }
            }
        } else if let Some((w, slot, p)) = self.focus {
            let there = self.index(w).is_some_and(|n| self.screens[n].spot(slot, p).is_some());
            self.show_focus(there.then_some((w, slot, p)));
        }
        if let (Some((w, x, y)), Grab::None) = (self.pointer, &self.grab) {
            if let Some(n) = self.index(w) {
                let over = self.hover;
                let hit = self.under(n, x, y).map(|(s, p)| (w, s, p));
                if hit == over {
                    if let Some((_, slot, place)) = over {
                        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, place));
                    }
                } else {
                    self.point(n, Some((x, y)));
                }
            }
        }
        if let Some(f) = self.st.field {
            let here = self.hover.and_then(|h| self.index(h.0)).unwrap_or(0);
            let note = || matches!(f, Field::Reply(_)).then(|| Some((here, self.screens.get(here)?.answers(f)?))).flatten();
            if let Some((n, slot)) = note().or_else(|| self.front()) {
                let s = &self.screens[n];
                if let Some(r) = s.surface(slot).and_then(|f| Some(f.page.caret()?.offset(f.rect.x, f.rect.y))) {
                    let r = crate::surface::px(r, s.scale);
                    win::caret(s.input, r.x as i32, r.y as i32, r.h as i32);
                }
            }
        }
    }

    // Keys pressed anywhere, from the hook.

    pub fn key(&mut self, k: keys::Key) {
        use keys::Key;
        let toggle = |a: &mut App, w: What| {
            if a.panel() == Some(&w) && !a.soft {
                a.close(true)
            } else {
                a.open(w, Some(a.here()), None)
            }
        };
        match k {
            Key::Win => {
                if self.panel_in_use() && !self.soft && self.panel() != Some(&What::Start) {
                    self.close(true)
                } else {
                    toggle(self, What::Start)
                }
            }
            Key::Search => toggle(self, What::Start),
            Key::Quick => toggle(self, What::Quick(Quick::Main)),
            Key::Sound => toggle(self, What::Quick(Quick::Sound)),
            Key::Notes => {
                // From the other list of the same panel it only goes to this one.
                let other = self.panel() == Some(&What::Home) && views::home::tab(&self.st) != Some(Tab::Notes);
                self.act(Act::Tab(Tab::Notes), self.keyboard());
                if !other {
                    toggle(self, What::Home)
                }
            }
            Key::Tray => {
                self.open(What::Home, Some(self.here()), None);
                // The icons only have places once the panel has been painted.
                self.focus_tray = true;
            }
            Key::App(n, new) => {
                // Counted along the bar of the main screen, whatever the others show.
                let at = At { monitor: self.st.main, ..self.keyboard() };
                if let Some(id) = self.st.tasks_on(at.monitor).get(n).map(|t| t.id.clone()) {
                    if new {
                        self.act(Act::NewWindow(id), at);
                    } else {
                        // The same key again goes to the next window.
                        self.app(&id, at.monitor);
                    }
                }
            }
            Key::Caps => self.caps_pressed(),
            Key::Native(k, shift) => self.native(VIRTUAL_KEY(k), shift),
            Key::VolumeUp => self.volume(2),
            Key::VolumeDown => self.volume(-2),
            Key::Mute => {
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.st.sound.muted ^= true;
                self.volume_shown(None);
            }
        }
    }
    /// What Windows does with Win and a letter. Only asked for when Windows did not get to see the keys.
    fn native(&mut self, k: VIRTUAL_KEY, shift: bool) {
        let program = match k {
            VK_L => return util::session::lock(),
            VK_UP | VK_DOWN => return wins::resize(wins::foreground(), k == VK_UP),
            VK_D | VK_M => return self.show_desktop(),
            VK_R => {
                self.close(false);
                return util::thread("run", taskbar::run_dialog);
            }
            VK_S if shift => "ms-screenclip:",
            VK_G => "ms-gamebar:",
            VK_I => "ms-settings:",
            VK_P => "DisplaySwitch.exe",
            VK_E => "explorer.exe",
            _ => return,
        };
        self.away(Duration::ZERO, move || util::open(program));
    }
    /// Put a panel that opened by itself under the user's control.
    fn keep_open(&mut self, h: isize) {
        self.soft = false;
        self.cancel(Tick::Unhover);
        self.take_keyboard(h);
    }

    // Dragging from other programs.

    pub fn dragged(&mut self, h: isize, at: Option<(i32, i32)>, count: usize) {
        let Some(n) = self.index(h) else { return };
        // What comes from the stash is not wanted back, and the panel it was in looks after itself.
        let ours = crate::take::OURS.load(Relaxed);
        let Some((x, y)) = at else {
            self.over(None);
            crate::drop::TAKES.store(false, Relaxed);
            // From one island to the next it leaves for a moment.
            self.after(Tick::Astray, 200);
            if !ours || matches!(self.panel(), Some(What::Windows(_))) {
                self.after(Tick::Unhover, 350);
            }
            return;
        };
        if !ours {
            self.last = (self.screens[n].m.x + x, self.screens[n].m.y + y);
            self.at_the_edge(n);
        }
        let (x, y) = self.screens[n].point(x, y);
        let hit = self.screens[n].hit(&self.st, x, y);
        self.cancel(Tick::Astray);
        let stash = count > 0 && self.st.cfg.home.stash;
        // The pill turns into the stash, and opens up the closer it gets.
        let close = self.screens[n].catcher(&self.st).filter(|_| stash && self.shown.panel.is_none()).map(|r| closeness(r, x, y)).filter(|k| *k > 0.0);
        let spot = hit.and_then(|(slot, p)| self.screens[n].spot(slot, p?)).map(|(s, r)| (s.act.clone(), r));
        // An app only opens the way to its windows.
        let passes = matches!(spot, Some((Act::App(_) | Act::Window(_), _)));
        // Over one it does not begin, but goes on: the apps move with the size of the pill.
        let close = close.filter(|_| !passes || self.st.catching.is_some());
        // In steps, as it is painted anew with each.
        self.catching(close.map(|k| Catch { open: (k * 8.0).floor() / 8.0, takes: k >= CATCHES && !passes, count }));
        // The list itself takes it as well.
        let listed = hit.and_then(|(s, _)| self.screens[n].surface(s)).is_some_and(|s| s.what == What::Home);
        crate::drop::TAKES.store(stash && (listed || self.st.catching.is_some_and(|c| c.takes)), Relaxed);
        self.cancel(Tick::Unhover);
        self.over(spot.and_then(|(act, r)| match act {
            Act::App(id) => Some(Over::App(id, self.screens[n].m.id, r)),
            Act::Window(w) => Some(Over::Window(w)),
            _ => None,
        }));
    }
    fn catching(&mut self, c: Option<Catch>) {
        if self.st.catching != c {
            (self.st.catching, self.dirty) = (c, self.dirty | topic::PILL);
        }
    }
    /// Something is dragged anywhere on the desktop, or no longer. Nobody tells when it ends, so look at the button.
    pub fn carried(&mut self, on: bool) {
        if on {
            self.later(Tick::Carried, 80);
            // The bar comes to meet it: whoever drags something does not want to look for the edge.
            self.reveal(|a, s| a.depth(s).is_some_and(|d| (d as f32) < MEETS * s.scale));
        }
        if std::mem::replace(&mut self.st.carried, on) != on {
            self.dirty |= topic::PILL;
        }
    }
    /// The pill is itself again.
    pub fn astray(&mut self) {
        self.catching(None);
    }
    /// Windows tells where it is again and again, also when it rests.
    fn over(&mut self, o: Option<Over>) {
        if self.spring == o {
            return;
        }
        self.cancel(Tick::Spring);
        if o.is_some() {
            self.after(Tick::Spring, SPRING);
        }
        self.spring = o;
    }
    /// It has rested there: bring the window forward, so that it can be dropped in it. Several are shown to choose from.
    pub fn sprung(&mut self) {
        match self.spring.clone() {
            Some(Over::App(id, monitor, r)) => match self.windows_of(&id, monitor)[..] {
                [] => {}
                [w] => self.bring(w),
                _ => self.open_soft(What::Windows(id), monitor, r),
            },
            Some(Over::Window(w)) => self.bring(w),
            None => {}
        }
    }
    fn bring(&mut self, w: isize) {
        self.close(false);
        wins::activate(w);
    }
    pub fn dropped(&mut self, _h: isize, files: Vec<String>, text: Option<String>) {
        use smooth_core::stash::StashKind;
        crate::drop::TAKES.store(false, Relaxed);
        let kind = if files.is_empty() { text.filter(|t| !t.trim().is_empty()).map(StashKind::Text) } else { Some(StashKind::Files(files)) };
        self.after(Tick::Astray, 0);
        if let Some(k) = kind {
            self.keep(k);
            if let Some((id, name)) = self.st.stash.items.first().map(|i| (i.id, views::clips::title(i))) {
                // The pill says so, and leads to it.
                self.st.tab = Tab::Stash;
                self.hint(Shows::Kept(id), tr("Kept"), &name, Act::Toggle(What::Home));
            }
        }
        self.after(Tick::Unhover, 1200);
    }
    /// Asked for by a screen reader.
    pub fn asked(&mut self, h: isize, id: usize, what: Ask) {
        let Some((slot, place)) = crate::uia::decode(id) else { return };
        let Some(n) = self.index(h) else { return };
        let Some((s, r)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
        match (what, &s.act) {
            (Ask::Focus, _) => self.focus_on(n, slot, place),
            (Ask::Value(v), Act::Slide(x)) => {
                self.slide_to(x, v);
                self.slide_end(x);
            }
            (Ask::Text(t), Act::Field(f)) => {
                self.set_field(Some(*f));
                self.st.drafts.insert(*f, TextBox::new(&t));
                self.dirty |= topic::EDIT;
                self.edited(*f);
            }
            _ => self.act(s.act, At { monitor: self.screens[n].m.id, slot, from: r, x: r.x, y: r.bottom() }),
        }
    }
}

/// How far from the edge the bar comes for what is dragged. Less than what keeps it there, see `near`.
const MEETS: f32 = 60.0;
/// From how close on letting go keeps what is dragged; see `closeness`.
const CATCHES: f32 = 0.35;
/// How close a point is to the pill: 1 above it or as good as that, 0 from where it feels nothing.
fn closeness(r: Rect, x: f32, y: f32) -> f32 {
    let away = (r.x - x).max(x - r.right()).max(0.0).hypot((r.y - y).max(y - r.bottom()).max(0.0));
    (1.0 - (away - 6.0) / (REACH - 6.0)).clamp(0.0, 1.0)
}

fn first_tray<'a>(mut spots: impl Iterator<Item = (Place, &'a Act)>) -> Option<Place> {
    spots.find_map(|(p, a)| matches!(a, Act::Tray(_)).then_some(p))
}

/// What the middle button does with what is there: another window of an app, or away with it. `about`: whose piece of glass
/// it is on.
fn middle(st: &State, about: Option<&What>, act: &Act, alt: &Act) -> Option<Act> {
    match (act, alt) {
        (Act::App(id), _) => Some(Act::NewWindow(id.clone())),
        (Act::Window(w), _) => Some(Act::CloseWindow(*w)),
        (Act::StashCopy(id), Act::Open(What::Menu(Menu::Stash(_)))) => Some(Act::StashDelete(*id)),
        // The same as its cross: in the list all of the chat.
        (Act::NoteOpen(_) | Act::None, Act::Open(What::Menu(Menu::Told(id)))) => st.notes.iter().find(|n| n.id == *id).map(|n| Act::NotesDismiss(chat(n))),
        (Act::NoteOpen(_) | Act::None, _) => match about {
            Some(What::Note(key)) => st.told_by(*key).map(|t| Act::NoteDismiss(t.note.id)),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pill_feels_what_comes_close() {
        let r = Rect { x: 100.0, y: 8.0, w: 90.0, h: 40.0 };
        assert_eq!((closeness(r, 140.0, 20.0), closeness(r, 195.0, 20.0)), (1.0, 1.0));
        assert_eq!((closeness(r, 140.0, 48.0 + REACH), closeness(r, 900.0, 20.0)), (0.0, 0.0));
        assert!(closeness(r, 140.0, 80.0) > closeness(r, 140.0, 110.0));
    }

    #[test]
    fn the_middle_button_only_takes_away_what_it_is_on() {
        let mut st = State::new(Default::default(), util::SystemLook::default());
        st.notes = vec![smooth_platform::notify::Note {
            id: 7,
            app: "Chat".into(),
            aumid: "chat".into(),
            title: "Ana".into(),
            body: String::new(),
            at: 0,
            face: None,
            lasts: Default::default(),
            later: Default::default(),
            said: vec![],
            offer: Default::default(),
        }];
        let (told, kept) = (Act::Open(What::Menu(Menu::Told(7))), Act::Open(What::Menu(Menu::Stash(3))));
        assert!(matches!(middle(&st, None, &Act::NoteOpen(7), &told), Some(Act::NotesDismiss(_))));
        assert!(matches!(middle(&st, None, &Act::StashCopy(3), &kept), Some(Act::StashDelete(3))));
        // Neither a button of theirs, nor the same words in a menu, nor the bar.
        assert!(middle(&st, None, &Act::NoteAnswer(7, "Yes".into()), &told).is_none());
        assert!(middle(&st, None, &Act::StashCopy(3), &Act::None).is_none());
        assert!(middle(&st, Some(&What::Island(Island::Notes)), &Act::None, &Act::None).is_none());
    }

    #[test]
    fn win_b_skips_controls_and_hidden_icons() {
        let controls = [(Place::Chrome(0), &Act::Wifi(true))];
        assert_eq!(first_tray(controls.into_iter()), None);
        let icons = [(Place::Chrome(1), &Act::Tray(3)), (Place::Chrome(2), &Act::Tray(6))];
        assert_eq!(first_tray(controls.into_iter().chain(icons)), Some(Place::Chrome(1)));
    }
}
