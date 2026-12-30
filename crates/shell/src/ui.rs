//! The controls. A view is a function that draws itself and says what can be clicked;
//! anything that has to move is declared here and carried out by the compositor.
use crate::state::*;
use smooth_compose::{Align, Bitmap, Painter, TextStyle};
use smooth_core::color::{Color, Palette};
use smooth_core::config::Island;
use smooth_core::{rect, Rect};
use std::rc::Rc;

/// What a row of a list begins with.
pub enum Sign<'x> {
    None,
    Glyph(char, Color),
    Picture(&'x IconRef),
    /// Something else, this wide.
    Room(f32),
}

/// How large text is. What plays the same part has the same size everywhere.
pub mod font {
    /// Under the small tiles and in charts.
    pub const TINY: f32 = 11.0;
    /// Second lines, headings of groups, times.
    pub const SMALL: f32 = 12.0;
    /// Names, buttons, and everything on the bar.
    pub const BODY: f32 = 13.0;
    /// What a panel is called.
    pub const TITLE: f32 = 15.0;
    pub const HEAD: f32 = 20.0;
    /// The one number a panel is about.
    pub const BIG: f32 = 28.0;
}
/// The distances and corners all panels share.
pub mod space {
    /// From the edge of a panel to what is in it.
    pub const PAD: f32 = 18.0;
    /// What a panel does without at its end if that is a list: the light behind the last row is as far from it as from the
    /// sides.
    pub const UNDER: f32 = PAD - SIDE + APART;
    /// From the edge of a row to what is in it.
    pub const ROW: f32 = 10.0;
    /// From the edge of a panel to its rows, so that what they show starts where everything else does.
    pub const SIDE: f32 = PAD - ROW;
    /// Between the parts of a panel.
    pub const GAP: f32 = 10.0;
    /// Between two parts that have nothing to do with each other. There is no line: the room says it.
    pub const PART: f32 = 20.0;
    /// How tall the heading of a group is.
    pub const LABEL: f32 = 28.0;
    /// How tall the buttons at the end of a panel are.
    pub const BUTTON: f32 = 34.0;
    /// How large the light behind a button is that is only a sign.
    pub const KEY: f32 = 32.0;
    /// How tall small buttons are, and those signs where there is less room.
    pub const SMALL: f32 = 28.0;
    /// The three sizes signs have: the usual one, one for what only goes with something, and one for what stands alone.
    pub const GLYPH: f32 = 16.0;
    pub const MINOR: f32 = 12.0;
    pub const MAJOR: f32 = 20.0;
    /// How thick the rings around a sign are.
    pub const RING: f32 = 2.4;
    /// The corners of all glass: as round as an island, whatever it grows into.
    pub const GLASS: f32 = 20.0;
    /// Those of everything on it. A row lies `SIDE` inside the glass, so that both curves run side by side.
    pub const ROUND: f32 = GLASS - SIDE;
    /// Those of small pictures, as a part of their height: like an app icon.
    pub const ICON: f32 = 0.26;
    /// How wide the panels are that open from the bar.
    pub const WIDE: f32 = 420.0;
    /// How tall the name of a panel is, with the buttons next to it.
    pub const HEAD: f32 = 32.0;
    /// How tall a row of a list is, whether it has a second line or not.
    pub const LINE: f32 = 48.0;
    /// How wide and how tall a switch is.
    pub const SWITCH: (f32, f32) = (36.0, 20.0);
    /// Between two tabs.
    pub const TAB: f32 = 18.0;
    /// Between a row and the light behind it, so that those of two neighbours do not touch.
    pub const APART: f32 = 2.0;
    /// The picture or sign at the start of a row, and from there to the text.
    pub const SIGN: f32 = 24.0;
    pub const AFTER: f32 = 12.0;
    /// Between two buttons next to each other.
    pub const NEXT: f32 = 8.0;
    /// How far a button without a ground reaches out at the end of a line, so that its sign ends where everything else does.
    pub const OUT: f32 = slack(KEY, 12.0);
    /// How thick bars are.
    pub const BAR: f32 = 4.0;
    /// What a row leaves empty above and below what it shows in its middle. A panel that begins or ends in a row is that
    /// much shorter there, so that all of them have `PAD` around what there is to see.
    pub const fn slack(row: f32, shown: f32) -> f32 {
        (row - shown) / 2.0
    }
    /// That of the name of a panel. The capitals count, not the line they stand on.
    pub const HEAD_SLACK: f32 = slack(HEAD, 12.0);
}

pub mod g {
    //! Glyphs of Segoe Fluent Icons.
    pub const SETTINGS: char = '\u{E713}';
    pub const SEARCH: char = '\u{E721}';
    pub const WIFI: [char; 5] = ['\u{EB5E}', '\u{E872}', '\u{E873}', '\u{E874}', '\u{E701}'];
    pub const ETHERNET: char = '\u{E839}';
    pub const OFFLINE: char = '\u{F384}';
    pub const BLUETOOTH: char = '\u{E702}';
    pub const VOLUME: [char; 4] = ['\u{E992}', '\u{E993}', '\u{E994}', '\u{E995}'];
    pub const MUTE: char = '\u{E74F}';
    pub const POWER: char = '\u{E7E8}';
    pub const LOCK: char = '\u{E72E}';
    pub const MOON: char = '\u{E708}';
    pub const RESTART: char = '\u{E777}';
    pub const SIGN_OUT: char = '\u{F3B1}';
    pub const PLAY: char = '\u{F5B0}';
    pub const PAUSE: char = '\u{F8AE}';
    pub const NEXT: char = '\u{F8AD}';
    pub const PREV: char = '\u{F8AC}';
    pub const BELL: char = '\u{EA8F}';
    pub const ADD: char = '\u{E710}';
    pub const DELETE: char = '\u{E74D}';
    pub const PIN: char = '\u{E718}';
    pub const UNPIN: char = '\u{E77A}';
    pub const CLOSE: char = '\u{E711}';
    pub const RIGHT: char = '\u{E76C}';
    pub const LEFT: char = '\u{E76B}';
    pub const DOWN: char = '\u{E70D}';
    pub const UP: char = '\u{E70E}';
    pub const BACK: char = '\u{E72B}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const FILE: char = '\u{E8A5}';
    pub const GLOBE: char = '\u{E774}';
    pub const CALC: char = '\u{E8EF}';
    pub const COPY: char = '\u{E8C8}';
    pub const CAMERA: char = '\u{E722}';
    pub const MIC: char = '\u{E720}';
    pub const SUN: char = '\u{E706}';
    pub const NIGHT: char = '\u{F08C}';
    pub const TIMER: char = '\u{E916}';
    pub const CLOCK: char = '\u{E823}';
    pub const DISK: char = '\u{EDA2}';
    pub const NETWORK: char = '\u{E968}';
    pub const HEADPHONES: char = '\u{E7F6}';
    pub const SPEAKER: char = '\u{E7F5}';
    pub const KEYBOARD: char = '\u{E765}';
    pub const MOUSE: char = '\u{E962}';
    pub const GAMEPAD: char = '\u{E7FC}';
    pub const PHONE: char = '\u{E8EA}';
    pub const COMPUTER: char = '\u{E977}';
    pub const PERSON: char = '\u{E77B}';
    pub const BRUSH: char = '\u{E771}';
    pub const APPS: char = '\u{E71D}';
    pub const INFO: char = '\u{E946}';
    pub const LINK: char = '\u{E71B}';
    pub const SHIELD: char = '\u{EA18}';
    pub const PICTURE: char = '\u{E8B9}';
    pub const TEXT: char = '\u{E8D2}';
    pub const MORE: char = '\u{E712}';
    pub const LEAF: char = '\u{EC0A}';
    pub const SPEED: char = '\u{EC4A}';
    pub const HOME: char = '\u{E80F}';
    pub const WINDOW: char = '\u{E8A7}';
    pub const FOCUS: char = '\u{F272}';
    pub const STASH: char = '\u{F0E3}';
    pub const BOLT: char = '\u{E945}';
    pub const SCREEN: char = '\u{E7F4}';
    pub const PLACE: char = '\u{E707}';
    pub const CAST: char = '\u{EC15}';
    pub const AIRPLANE: char = '\u{E709}';
    pub const PROJECT: char = '\u{EBC6}';
    pub const EDIT: char = '\u{E70F}';
    pub const KEY: char = '\u{E8D7}';
    pub const STOP: char = '\u{E71A}';
    pub const MIC_OFF: char = '\u{EC54}';
    pub const USB: char = '\u{E88E}';
    pub const UNPLUG: char = '\u{E8CD}';
    pub const MUSIC: char = '\u{EC4F}';
    pub const BATTERY: [char; 11] = ['\u{E850}', '\u{E851}', '\u{E852}', '\u{E853}', '\u{E854}', '\u{E855}', '\u{E856}', '\u{E857}', '\u{E858}', '\u{E859}', '\u{E83F}'];
    pub const CHARGING: [char; 11] = ['\u{E85A}', '\u{E85B}', '\u{E85C}', '\u{E85D}', '\u{E85E}', '\u{E85F}', '\u{E860}', '\u{E861}', '\u{E862}', '\u{E83E}', '\u{EA93}'];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Button,
    Toggle(bool),
    Radio(bool),
    Slider,
    Field,
}

/// One of several things on a button.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub r: Rect,
    pub says: String,
    /// Right click.
    pub menu: Menu,
}

#[derive(Clone)]
pub struct Spot {
    pub r: Rect,
    pub act: Act,
    /// Right click.
    pub alt: Act,
    /// For screen readers.
    pub label: String,
    /// What it shows at the moment, also for them; may change while the button is held.
    pub detail: String,
    pub role: Role,
    /// Corner radius of the hover highlight; `None`: no highlight.
    pub glow: Option<f32>,
    /// A slider's value.
    pub value: f32,
    /// Shown in a bubble while hovering.
    pub tip: Option<String>,
    /// The same for something with several things on it: where each of them is, from left to right.
    pub parts: Vec<Part>,
    /// Can be dragged along the bar.
    pub drag: Option<String>,
    /// Dragging this moves a tile.
    pub tile: Option<Tile>,
    /// What dragging this carries into other programs.
    pub take: Option<Take>,
    /// The sprite that gives way when this is pressed.
    pub pic: Option<String>,
}

/// A picture that keeps its identity between redraws, so it can glide to its new place.
#[derive(Clone)]
pub struct Sprite {
    pub key: String,
    pub r: Rect,
    pub draw: Drawn,
    /// Grows when the pointer comes near.
    pub magnify: bool,
}
#[derive(Clone)]
pub enum Drawn {
    Icon(Rc<Bitmap>, f32),
    /// Name to take a letter from while there is no icon.
    Letter(String),
    Dot(Color),
    /// The first with a small picture on its corner.
    Signed(Rc<Drawn>, Rc<Bitmap>),
    /// The mark of Start.
    Mark,
}
impl PartialEq for Drawn {
    fn eq(&self, o: &Self) -> bool {
        match (self, o) {
            (Drawn::Icon(a, x), Drawn::Icon(b, y)) => Rc::ptr_eq(a, b) && x == y,
            (Drawn::Letter(a), Drawn::Letter(b)) => a == b,
            (Drawn::Dot(a), Drawn::Dot(b)) => a == b,
            (Drawn::Signed(a, x), Drawn::Signed(b, y)) => a == b && Rc::ptr_eq(x, y),
            (Drawn::Mark, Drawn::Mark) => true,
            _ => false,
        }
    }
}

/// Everything a view declares besides what it paints.
#[derive(Default, Clone)]
pub struct Out {
    pub spots: Vec<Spot>,
    /// Where the scrolled part goes and how tall it is.
    pub body: Option<(Rect, f32)>,
    pub caret: Option<Rect>,
    /// Behind what is selected; it glides between places.
    pub ring: Option<(Rect, f32)>,
    pub sprites: Vec<Sprite>,
    pub wave: Option<(Rect, Color)>,
    pub thumbs: Vec<(isize, Rect)>,
    /// Text too long for its place: it scrolls by.
    pub marquee: Option<(Rect, String, TextStyle)>,
    /// Text fields: where the text starts, how wide it is, its size.
    pub edits: Vec<(Field, Rect, f32)>,
}

pub struct Ui<'a, 'p> {
    pub p: &'a mut Painter<'p>,
    pub st: &'a State,
    pub c: Palette,
    pub out: Out,
    pub ctx: Ctx,
}

/// What depends on the screen the view is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ctx {
    /// How many app buttons fit in the bar.
    pub apps: usize,
    /// What the middle of the bar shows in full. The others there are circles.
    pub main: Option<Island>,
    /// The rest of the bar is hidden, whatever the pill says.
    pub alone: bool,
    pub monitor: isize,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Normal,
    Quiet,
}
/// The corners of the cells of `segments`, which lie this much inside.
pub const CELL: f32 = space::ROUND - 3.0;

impl<'a, 'p> Ui<'a, 'p> {
    pub fn new(p: &'a mut Painter<'p>, st: &'a State, ctx: Ctx) -> Self {
        Ui { p, st, c: st.pal, out: Out::default(), ctx }
    }
    pub fn style(size: f32, weight: u16, color: Color, align: Align) -> TextStyle {
        TextStyle { size, weight, align, color, wrap: false }
    }
    pub fn text(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        self.p.text(s, r, Self::style(size, weight, color, Align::Left));
    }
    pub fn center(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        self.p.text(s, r, Self::style(size, weight, color, Align::Center));
    }
    pub fn right(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        self.p.text(s, r, Self::style(size, weight, color, Align::Right));
    }
    /// Wrapped text. Returns its height.
    pub fn para(&self, s: &str, r: Rect, size: f32, color: Color) -> f32 {
        let h = self.p.shared().measure(s, size, 400, Some(r.w)).1;
        self.p.text(s, rect(r.x, r.y, r.w, h.min(r.h) + 1.0), TextStyle { size, weight: 400, align: Align::Left, color, wrap: true });
        h
    }
    /// Where the rows of a panel go. Everything else starts `space::ROW` further in.
    pub fn panel(&self) -> Rect {
        self.p.area().inset(space::SIDE, space::PAD)
    }
    /// The same in one that begins and ends in rows with this slack.
    pub fn panel_in(&self, (above, below): (f32, f32)) -> Rect {
        let a = self.panel();
        rect(a.x, a.y - above, a.w, a.h + above + below)
    }
    /// The name of a panel at its top, where the island was that it has grown out of. A click on that line makes it an
    /// island again, except on what else there is. Returns what is left of it.
    pub fn head(&mut self, a: &mut Rect, title: &str, back: Option<Act>) -> Rect {
        let line = a.cut_top(space::HEAD);
        a.cut_top(space::GAP);
        self.spot(line, smooth_core::i18n::tr("Close"), space::ROUND, Act::Close);
        let mut h = line.inset(space::ROW, 0.0);
        if let Some(act) = back {
            // The arrow, not the invisible button, lines up with what is below.
            self.icon_button(rect(h.x - space::slack(space::KEY, 16.0), h.y, h.h, h.h), g::BACK, smooth_core::i18n::tr("Back"), act);
            // The name starts where those in the rows below do.
            h.cut_left(space::SIGN + space::AFTER);
            self.closes(h.x, f32::MAX);
        }
        // Tabs in its place start where it would.
        let w = if title.is_empty() { 0.0 } else { self.p.measure(title, font::TITLE, 600).ceil() + 10.0 };
        self.text(title, h.cut_left(w.min(h.w)), font::TITLE, 600, self.c.text);
        h
    }
    /// Of the line with the name, only what is between these two closes the panel, and lights up for that. The rest is for
    /// other buttons.
    pub fn closes(&mut self, from: f32, to: f32) {
        if let Some(s) = self.out.spots.iter_mut().rfind(|s| matches!(s.act, Act::Close)) {
            let (left, right) = (s.r.x.max(from - space::NEXT), s.r.right().min(to + space::NEXT));
            (s.r.x, s.r.w) = (left, right - left);
        }
    }
    /// A sign at the end of that line. Another one goes before it.
    pub fn head_key(&mut self, h: &mut Rect, glyph: char, label: &str, act: Act) -> &mut Spot {
        let q = h.cut_right(space::SIGN);
        h.cut_right(space::AFTER);
        self.closes(0.0, h.right());
        self.icon_button(rect(q.right() + space::slack(space::KEY, 16.0) - space::KEY, h.y, space::KEY, space::KEY), glyph, label, act)
    }
    /// The way to everything that is not on the panel.
    pub fn gear(&mut self, h: &mut Rect, label: &str, act: Act) {
        self.head_key(h, g::SETTINGS, label, act);
    }
    /// The heading of a group.
    pub fn label(&self, a: &mut Rect, s: &str) {
        self.text(s, a.cut_top(space::LABEL).inset(space::ROW, 0.0), font::SMALL, 600, self.c.dim);
    }
    /// The place of the next row of a list. What lights up does not touch that of its neighbours.
    pub fn next_row(a: &mut Rect) -> Rect {
        a.cut_top(space::LINE).inset(0.0, space::APART)
    }
    /// A row of a list: what it begins with, its name, and below that what there is to say, if anything. Returns the places
    /// of what it begins with and of what it ends with, which is `end` wide and for the caller to draw.
    pub fn row(&self, r: Rect, sign: Sign, name: &str, sub: (&str, Color), end: f32) -> (Rect, Rect) {
        self.row_in((400, self.c.text), r, sign, name, sub, end)
    }
    /// The same with its name in this weight and colour.
    pub fn row_in(&self, (weight, ink): (u16, Color), r: Rect, sign: Sign, name: &str, (sub, color): (&str, Color), end: f32) -> (Rect, Rect) {
        let mut r = r.inset(space::ROW, 0.0);
        let wide = match sign {
            Sign::None => 0.0,
            Sign::Room(w) => w,
            _ => space::SIGN,
        };
        let first = r.cut_left(wide);
        if wide > 0.0 {
            r.cut_left(space::AFTER);
        }
        match sign {
            Sign::Glyph(glyph, c) => self.glyph(glyph, first, space::GLYPH, c),
            Sign::Picture(IconRef::Glyph(glyph)) => self.glyph(*glyph, first, space::GLYPH, self.c.text),
            Sign::Picture(i) => self.picture(i, first.center(space::SIGN, space::SIGN)),
            Sign::None | Sign::Room(_) => {}
        }
        let last = r.cut_right(end);
        if end > 0.0 {
            r.cut_right(space::NEXT);
        }
        if sub.is_empty() {
            self.text(name, r, font::BODY, weight, ink);
        } else {
            self.text(name, rect(r.x, r.cy() - 19.0, r.w, 20.0), font::BODY, weight, ink);
            self.text(sub, rect(r.x, r.cy() + 1.0, r.w, 17.0), font::SMALL, 400, color);
        }
        (first, last)
    }
    /// How much of something there is, in the middle of `r`.
    pub fn bar(&self, r: Rect, v: f32, color: Color, track: Color) {
        let thick = space::BAR;
        let r = rect(r.x, r.cy() - thick / 2.0, r.w, thick);
        self.p.fill(r, thick / 2.0, track);
        if v > 0.0 {
            self.p.fill(rect(r.x, r.y, (r.w * v.min(1.0)).max(thick), r.h), thick / 2.0, color);
        }
    }
    /// How far something is, around the small sign or picture of what it is about.
    pub fn ring(&self, r: Rect, v: f32, color: Color) {
        self.p.ring(r.cx(), r.cy(), 12.0, space::RING, v, color, self.c.track);
    }
    /// How full a battery is, whose it is or how full in words, and more about it.
    pub fn charge(&self, mut r: Rect, (full, plugged): (u8, bool), name: &str, more: &str) {
        let ring = r.cut_left(44.0);
        self.p.ring(ring.cx(), ring.cy(), 18.0, 4.5, full as f32 / 100.0, charge_color(&self.c, full, plugged), self.c.track);
        r.cut_left(space::AFTER);
        self.text(name, rect(r.x, r.cy() - 21.0, r.w, 22.0), font::TITLE, 600, self.c.text);
        self.text(more, rect(r.x, r.cy() + 2.0, r.w, 18.0), font::SMALL, 400, self.c.dim);
    }
    /// Make an area clickable.
    pub fn spot(&mut self, r: Rect, label: &str, glow: f32, act: Act) -> &mut Spot {
        self.out.spots.push(Spot {
            r,
            act,
            alt: Act::None,
            label: label.into(),
            detail: String::new(),
            role: Role::Button,
            glow: Some(glow.min(r.w / 2.0).min(r.h / 2.0)),
            value: 0.0,
            tip: None,
            parts: vec![],
            drag: None,
            tile: None,
            take: None,
            pic: None,
        });
        self.out.spots.last_mut().unwrap()
    }
    /// An area with a menu and nothing to click on, below what comes after it.
    pub fn ground(&mut self, r: Rect, label: &str, m: Menu) {
        let s = self.spot(r, label, 0.0, Act::None);
        (s.glow, s.alt) = (None, Act::Open(What::Menu(m)));
    }
    /// Whatever can be clicked after the first `from` spots has this menu, unless it has one of its own.
    pub fn about(&mut self, from: usize, m: Menu) {
        for s in self.out.spots[from..].iter_mut().filter(|s| matches!(s.alt, Act::None)) {
            s.alt = Act::Open(What::Menu(m.clone()));
        }
    }
    /// Whatever can be clicked in `r`, which is all there is after the first `from` spots, also moves that
    /// tile. The first of them has to cover it.
    pub fn tile(&mut self, from: usize, r: Rect, radius: f32, t: Tile) {
        if self.st.moving.as_ref() == Some(&t) {
            self.out.ring = Some((r, radius));
        }
        for s in self.out.spots[from..].iter_mut().filter(|s| s.tile.is_none()) {
            s.tile = Some(t.clone());
        }
    }
    /// A button that is only a sign, so pointing at it says what it does.
    pub fn icon_button(&mut self, r: Rect, glyph: char, label: &str, act: Act) -> &mut Spot {
        self.glyph(glyph, r, space::GLYPH, self.c.dim);
        let s = self.spot(r, label, space::ROUND, act);
        s.tip = Some(label.into());
        s
    }
    /// The same at the end of a row. It ends where everything else does, not the invisible button around it. Cuts its place off
    /// the end of `r`.
    pub fn row_key(&mut self, r: &mut Rect, glyph: char, label: &str, act: Act) -> &mut Spot {
        // A cross and the dots are narrower than the other signs.
        let out = if matches!(glyph, g::CLOSE | g::MORE) { space::OUT } else { space::slack(space::KEY, space::GLYPH) };
        let key = rect(r.right() + out - space::KEY, r.cy() - space::KEY / 2.0, space::KEY, space::KEY);
        r.cut_right(space::KEY - out);
        self.icon_button(key, glyph, label, act)
    }
    /// How wide a button is that says this.
    pub fn wide(&self, glyph: Option<char>, label: &str) -> f32 {
        self.p.measure(label, font::BODY, 400).ceil() + if glyph.is_some() { 50.0 } else { 28.0 }
    }
    pub fn button(&mut self, r: Rect, glyph: Option<char>, label: &str, kind: Kind, act: Act) -> &mut Spot {
        let (bg, fg) = match kind {
            Kind::Primary => (self.c.accent, self.c.on_accent),
            Kind::Normal => (self.c.track, self.c.text),
            Kind::Quiet => (Color::BLACK.alpha(0.0), self.c.dim),
        };
        let q = space::ROUND;
        let weight = if kind == Kind::Primary { 600 } else { 400 };
        self.p.fill(r, q, bg);
        match glyph {
            Some(gl) if label.is_empty() => self.glyph(gl, r, space::GLYPH, fg),
            Some(gl) => {
                let w = self.p.measure(label, font::BODY, weight) + 22.0;
                let mut row = r.center(w.min(r.w - 12.0), r.h);
                self.glyph(gl, row.cut_left(space::GLYPH), space::GLYPH, fg);
                row.cut_left(6.0);
                self.text(label, row, font::BODY, weight, fg);
            }
            None => self.center(label, r.inset(8.0, 0.0), font::BODY, weight, fg),
        }
        self.spot(r, label, q, act)
    }
    /// The whole row is interactive. Padding positions only the switch itself.
    pub fn toggle(&mut self, r: Rect, pad: f32, radius: f32, on: bool, label: &str, act: Act) {
        let (w, h) = space::SWITCH;
        self.draw_toggle(rect(r.right() - pad - w, r.cy() - h / 2.0, w, h), on);
        self.spot(r, label, radius, act).role = Role::Toggle(on);
    }
    /// A switch by itself, that ends where  does. What lights up is as wide on all sides of it.
    pub fn lone_toggle(&mut self, r: Rect, on: bool, label: &str, act: Act) {
        let (w, h) = space::SWITCH;
        let q = rect(r.right() - w, r.cy() - h / 2.0, w, h).inset(-4.0, -4.0);
        self.toggle(q, 4.0, q.h / 2.0, on, label, act);
    }
    /// The same next to the name of a panel. Cuts its place off the end of `h`.
    pub fn head_toggle(&mut self, h: &mut Rect, on: bool, label: &str, act: Act) {
        let t = h.cut_right(space::SWITCH.0);
        h.cut_right(4.0 + space::AFTER);
        self.closes(0.0, h.right());
        self.lone_toggle(t, on, label, act);
        self.out.spots.last_mut().unwrap().tip = Some(label.into());
    }
    fn draw_toggle(&self, t: Rect, on: bool) {
        let q = t.h / 2.0;
        self.p.fill(t, q, if on { self.c.accent } else { self.c.track });
        let x = if on { t.right() - q } else { t.x + q };
        self.p.circle(x, t.cy(), q * 0.7, if on { self.c.on_accent } else { self.c.dim });
    }
    /// Something to set by dragging, in the middle of `r`.
    pub fn slider(&mut self, r: Rect, value: f32, label: &str, slide: Slide) {
        self.slider_in(self.c.text, r, value, label, slide);
    }
    /// The same in a colour of its own.
    pub fn slider_in(&mut self, color: Color, r: Rect, value: f32, label: &str, slide: Slide) {
        let v = value.clamp(0.0, 1.0);
        self.bar(r, v, color, self.c.track);
        let s = self.spot(r, label, 0.0, Act::Slide(slide));
        s.role = Role::Slider;
        s.glow = None;
        s.value = v;
    }
    /// Lists that take each other's place, by their names. Returns what is left of that line.
    pub fn tabs(&mut self, mut r: Rect, items: &[(String, bool, Act)]) -> Rect {
        for (n, (label, on, act)) in items.iter().enumerate() {
            if n > 0 {
                r.cut_left(space::TAB);
            }
            // As wide as the chosen one, so that nothing moves when it changes.
            let w = self.p.measure(label, font::TITLE, 600).ceil() + 1.0;
            let q = r.cut_left(w.min(r.w));
            self.text(label, q, font::TITLE, if *on { 600 } else { 400 }, if *on { self.c.text } else { self.c.dim });
            let light = q.center(q.w + space::TAB - 2.0, space::SMALL);
            self.spot(light, label, space::ROUND, act.clone()).role = Role::Radio(*on);
        }
        r
    }
    /// What can be set to one of a few values.
    pub fn segments(&mut self, r: Rect, items: &[(String, bool, Act)]) {
        self.p.fill(r, space::ROUND, self.c.well);
        let cells = r.inset(3.0, 3.0).columns(items.len(), 3.0);
        for ((label, on, act), cell) in items.iter().zip(cells) {
            if *on {
                self.p.fill(cell, CELL, self.c.raised);
            }
            self.center(label, cell.inset(4.0, 0.0), font::SMALL, 400, if *on { self.c.text } else { self.c.dim });
            let s = self.spot(cell, label, CELL, act.clone());
            s.role = Role::Radio(*on);
        }
    }
    pub fn field(&mut self, r: Rect, f: Field, placeholder: &str, glyph: Option<char>, size: f32) {
        let on = self.st.field == Some(f);
        self.p.fill(r, space::ROUND, if on { self.c.raised } else { self.c.well });
        let mut a = r.inset(space::ROW, 0.0);
        if let Some(gl) = glyph {
            // As far from the side as from above and below.
            self.glyph(gl, rect(r.x, r.y, r.h, r.h), space::GLYPH, self.c.dim);
            a.cut_left(26.0);
        }
        let s = self.spot(r, placeholder, space::ROUND, Act::Field(f));
        s.role = Role::Field;
        s.glow = None;
        self.edit(a, f, placeholder, size);
    }
    /// The text of a field, its selection and caret.
    pub fn edit(&mut self, a: Rect, f: Field, placeholder: &str, size: f32) {
        let empty = Default::default();
        let t = self.st.drafts.get(&f).unwrap_or(&empty);
        let on = self.st.field == Some(f);
        let secret = f == Field::WifiPassword;
        let mask = |s: String| if secret { "•".repeat(s.chars().count()) } else { s };
        let shown = mask(t.text.clone());
        if shown.is_empty() {
            self.text(placeholder, a, size, 400, self.c.faint);
        }
        let x = |at: usize| self.p.measure(&mask(t.before(at)), size, 400);
        let caret = x(t.caret);
        let marked = t.selection();
        let marked = (marked.0 != marked.1).then(|| (x(marked.0), x(marked.1)));
        // Keep the caret in view.
        let shift = (caret - a.w + 4.0).max(0.0);
        self.out.edits.push((f, rect(a.x - shift, a.y, a.w + shift, a.h), size));
        self.p.clip(a.inset(-1.0, 0.0));
        if let Some((l, r)) = marked.filter(|_| on) {
            self.p.fill(rect(a.x + l - shift, a.cy() - size * 0.75, r - l, size * 1.5), 4.0, self.c.accent.alpha(0.35));
        }
        if !shown.is_empty() {
            self.text(&shown, rect(a.x - shift, a.y, a.w + shift + 1000.0, a.h), size, 400, self.c.text);
        }
        self.p.unclip();
        if on {
            self.out.caret = Some(rect(a.x + caret - shift, a.cy() - size * 0.7, 1.6, size * 1.4));
        }
    }
    /// A sign in the middle of `r`. How strong or loud something is shows on a faint sign of the most there could be, or it
    /// would shrink with it.
    pub fn glyph(&self, glyph: char, r: Rect, size: f32, color: Color) {
        let (more, whole) = Self::drawn(glyph);
        if whole != glyph {
            self.p.icon(whole, r, size * more, color.alpha(color.a * 0.3));
        }
        self.p.icon(glyph, r, size * more, color);
    }
    /// How a sign is drawn: those that are wide and low get a little more, so that all look equally large, and some are only
    /// a part of another one.
    pub fn drawn(glyph: char) -> (f32, char) {
        let of = |all: &[char]| all.contains(&glyph);
        if of(&g::WIFI[1..]) {
            (1.12, g::WIFI[4])
        } else if of(&g::VOLUME) {
            (1.06, g::VOLUME[3])
        } else if glyph == g::MUTE {
            (1.06, glyph)
        } else if of(&g::BATTERY) || of(&g::CHARGING) {
            (1.12, glyph)
        } else {
            (1.0, glyph)
        }
    }
    /// Draw an app or file picture, or its first letter until it arrives.
    pub fn picture(&self, i: &IconRef, r: Rect) {
        // Out of sight there is no need to load anything either.
        if !self.p.sees(r) {
            return;
        }
        match i {
            IconRef::Glyph(gl) => self.glyph(*gl, r, r.h * 0.56, self.c.text),
            IconRef::App(k) | IconRef::File(k) => match self.st.icon(k) {
                Some(b) => self.p.image_fit(&b, r, 1.0),
                None => letter(self.p, &self.c, &self.st.app_name(k), r),
            },
        }
    }
    /// Who a notification is from: their picture with the app in the corner, or just the app.
    pub fn sender(&self, n: &smooth_platform::notify::Note, r: Rect) {
        let app = if n.aumid.is_empty() { IconRef::Glyph(g::BELL) } else { IconRef::App(self.st.sender(n)) };
        match n.face.as_ref().filter(|_| self.p.sees(r)).and_then(|f| Some((self.st.icon(&format!("{}{}", crate::icons::FACE, f.path))?, f.round))) {
            Some((b, round)) => {
                self.p.image(&b, r, if round { r.h / 2.0 } else { r.h * space::ICON }, 1.0);
                if !n.aumid.is_empty() {
                    let s = (r.h * 0.5).round();
                    self.picture(&app, rect(r.right() - s + 3.0, r.bottom() - s + 3.0, s, s));
                }
            }
            None => self.picture(&app, r),
        }
    }
    pub fn empty(&self, r: Rect, glyph: char, title: &str, sub: &str) {
        let a = r.center(r.w - 40.0, if sub.is_empty() { 52.0 } else { 78.0 });
        self.glyph(glyph, rect(a.x, a.y, a.w, 26.0), space::MAJOR, self.c.faint);
        self.center(title, rect(a.x, a.y + 32.0, a.w, 20.0), font::BODY, 400, self.c.dim);
        self.center(sub, rect(a.x, a.y + 52.0, a.w, 18.0), font::SMALL, 400, self.c.faint);
    }
}

/// So little is left in a battery that it has to be said.
pub const LOW: u8 = 15;
/// The colour of how full a battery is, the same wherever one is shown.
pub fn charge_color(c: &Palette, full: u8, plugged: bool) -> Color {
    match full {
        _ if plugged => c.good,
        0..=LOW => c.bad,
        16..=30 => c.warn,
        _ => c.good,
    }
}
pub fn letter(p: &Painter, c: &Palette, name: &str, r: Rect) {
    p.fill(r, r.h * space::ICON, c.track);
    let l: String = name.chars().next().unwrap_or('?').to_uppercase().collect();
    p.text(&l, r, Ui::style(r.h * 0.5, 600, c.dim, Align::Center));
}

pub fn draw_sprite(p: &Painter, c: &Palette, d: &Drawn, r: Rect) {
    match d {
        Drawn::Icon(b, o) => p.image_fit(b, r, *o),
        Drawn::Letter(n) => letter(p, c, n, r),
        Drawn::Dot(col) => p.fill(r, r.h / 2.0, *col),
        Drawn::Signed(d, b) => {
            draw_sprite(p, c, d, r);
            let s = r.h * 0.62;
            p.image_fit(b, rect(r.right() - s, r.bottom() - s, s, s), 1.0);
        }
        // Four drops around a point.
        Drawn::Mark => {
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let s = r.h * 0.285;
                let q = rect(r.cx() + if dx < 0.0 { -s - 1.0 } else { 1.0 }, r.cy() + if dy < 0.0 { -s - 1.0 } else { 1.0 }, s, s);
                p.fill(q, s * 0.38, if dx * dy > 0.0 { c.accent } else { c.accent.mix(c.text, 0.55) });
            }
        }
    }
}

/// `1,5 GB` style, short.
pub fn bytes(n: u64) -> String {
    let n = n as f64;
    let (v, u) = match n {
        n if n >= 1e12 => (n / 1099511627776.0, "TB"),
        n if n >= 1e9 => (n / 1073741824.0, "GB"),
        n if n >= 1e6 => (n / 1048576.0, "MB"),
        _ => (n / 1024.0, "KB"),
    };
    let s = if v >= 100.0 || u == "KB" { format!("{v:.0}") } else { format!("{v:.1}") };
    format!("{} {u}", smooth_core::i18n::decimals(s))
}
