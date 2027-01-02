//! One screen: its two windows, the islands and whatever is open above them.
use crate::clips::Flight;
use crate::layout;
use crate::state::*;
use crate::surface::{px, Cx, Place, Surface};
use crate::ui::{space, Ctx, Spot};
use crate::views;
use crate::win;
use smooth_compose::join::{answer, join, Way};
use smooth_compose::parts::{Frame, Lens};
use smooth_compose::play::{Away, Carrier, Held};
use smooth_compose::{Backdrop, Bitmap, Gfx, Glass, GlassStyle, Goo, Layer, Thumbs};
use smooth_core::config::{Edge, Island};
use smooth_core::{rect, Rect};
use smooth_motion::Motion;
use smooth_platform::taskbar::Strip;
use smooth_platform::util::Monitor;
use smooth_platform::wins::Landing;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;

/// Something open on a screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub what: What,
    /// What the button that opened it asks for. By now it may be at another of its pages.
    pub by: What,
    pub monitor: isize,
    /// What it belongs to: an island, a button, the point of a click.
    pub from: Rect,
    /// The island that turns into it: the one that was clicked, or else the one it usually belongs to.
    pub island: Option<Island>,
}
impl Panel {
    pub fn new(what: What, monitor: isize, from: Rect) -> Panel {
        Panel { by: what.clone(), island: panel_owner(&what), what, monitor, from }
    }
    /// Is this what a button for `w` opens? Then that button closes it.
    pub fn answers(&self, w: &What) -> bool {
        self.what == *w || self.by == *w
    }
}

/// A window taken from the bar by its picture, on its way to another place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cargo {
    pub win: isize,
    /// The pointer, on the desktop, and where on the picture it holds it, in units of the interface.
    pub at: (i32, i32),
    pub grip: (f32, f32),
    /// The part of the desktop where letting go puts it back.
    pub home: Rect,
    /// Where it goes when it is let go now, if anywhere.
    pub to: Option<Landing>,
}

/// Which island a panel grows out of, if it does.
pub fn grows_from(st: &State, p: &Panel) -> Option<Island> {
    let i = p.island?;
    // One that the user has taken off the bar can be opened in other ways. The clock is always there.
    Some(if i.central() || st.cfg.bar.order.contains(&i) { i } else { Island::Status })
}

/// The island a panel belongs to, which has the button for it.
pub fn panel_owner(w: &What) -> Option<Island> {
    match w {
        What::Music => Some(Island::Music),
        What::Shot => Some(Island::Pill),
        What::Start => Some(Island::Apps),
        What::Home | What::Weather | What::Quick(_) => Some(Island::Status),
        What::Widget(i) => Some(*i),
        _ => None,
    }
}
/// The glass of an island that takes in what goes into it, mostly of what is in the middle in full.
fn whole<'a>(body: Option<Island>, bar: &'a [(Island, Surface)], carriers: &'a [(Island, Carrier)]) -> Option<(&'a Glass, &'a Carrier)> {
    Some((&bar.iter().find(|b| Some(b.0) == body)?.1.glass, &carriers.iter().find(|c| Some(c.0) == body)?.1))
}
pub fn in_the_middle(w: &What) -> bool {
    matches!(w, What::Settings(_) | What::Welcome(_))
}

/// From how far away the pill feels what is dragged towards it.
pub const REACH: f32 = 110.0;
/// How wide the place is that feels it. Always the same, or the pill would lose it by turning into something narrower.
const FEELS: f32 = 240.0;
// Whatever is in the middle is within it.
const _: () = assert!(FEELS / 2.0 + REACH > views::bar::LONGEST / 2.0);

/// How far the pieces in the middle feel each other while they move: half of the gap between them, as with more of it a circle
/// next to the pill would be an egg meanwhile. And the most of it in pixels: from about 7.5 on Windows blurs a smaller picture,
/// and the edge of the glass would jump by two pixels on the way there and back.
const FEEL: f32 = layout::GAP / 2.0;
/// The same while no circle is there, or none that stays. With more of it pieces at rest would touch.
const SOAK: f32 = layout::GAP * 0.68;
const FEEL_MOST: f32 = 7.0;
/// How much room they need around them for that: for swinging, and for their shadow.
const SWAY: f32 = 48.0;

/// How much of the bar a screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Here,
    /// Only the middle of it: the pill has something to say, or there are notifications, which go into it.
    Pill,
    /// Only the apps, because a window is on its way to its icon, and the middle if there would be that without them.
    Apps {
        pill: bool,
    },
    /// Nothing of it, but there is a panel in the middle of the screen.
    Bare,
    /// Nothing at all, and the window is gone too.
    Gone,
}

/// What decides about that.
#[derive(Clone, Copy, Debug, Default)]
pub struct Scene {
    /// The bar is not wanted right now.
    pub away: bool,
    /// The pointer called it back.
    pub revealed: bool,
    /// Something belonging to the bar is open.
    pub used: bool,
    pub middle: bool,
    /// The pill has something to say.
    pub news: bool,
    /// There are notifications.
    pub notes: bool,
    /// A window is being minimised.
    pub lands: bool,
}
impl Side {
    pub fn of(s: Scene) -> Side {
        match s {
            _ if !s.away || s.revealed || s.used => Side::Here,
            _ if s.lands => Side::Apps { pill: s.news || s.notes },
            _ if s.news || s.notes => Side::Pill,
            _ if s.middle => Side::Bare,
            _ => Side::Gone,
        }
    }
    pub fn shows(self, i: Island) -> bool {
        match self {
            Side::Here => true,
            Side::Pill => i.central(),
            Side::Apps { pill } => i == Island::Apps || pill && i.central(),
            Side::Bare | Side::Gone => false,
        }
    }
}

#[derive(Default, Clone)]
pub struct Shown {
    pub panel: Option<Panel>,
    pub menu: Option<Panel>,
    pub tip: Option<Panel>,
    /// An island under the pointer while it is being dragged, and the pointer's place.
    pub held: Option<(Island, f32)>,
    pub cargo: Option<Cargo>,
}

/// The layers of a screen, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Menu,
    Sheet,
    Pop,
    Bar(Island),
    /// A notification, by its key.
    Note(u32),
}

pub struct Overlay {
    pub m: Monitor,
    pub scale: f32,
    pub ctx: Ctx,
    pub show: isize,
    pub input: isize,
    gfx: Rc<Gfx>,
    _target: DesktopWindowTarget,
    /// The islands, and what opens above them.
    bars: ContainerVisual,
    panels: ContainerVisual,
    style: GlassStyle,
    wall: Option<Layer>,
    lens: Lens,
    thumbs: Thumbs,
    /// Pictures that are to come, and when: once the panel is there.
    thumbs_at: Option<(Instant, Vec<(isize, Rect)>)>,
    strip: Option<Strip>,
    pub bar: Vec<(Island, Surface)>,
    /// Which of them has the middle.
    body: Option<Island>,
    /// What takes each of them over the edge and back.
    carriers: Vec<(Island, Carrier)>,
    /// Each with the number Windows has for it.
    pub notes: Vec<(u32, Surface, Carrier, u32)>,
    pop: Option<Surface>,
    sheet: Option<Surface>,
    menu: Option<Surface>,
    /// What it is about, and where it was asked for.
    menu_at: Option<Panel>,
    tip: Option<Surface>,
    /// The picture under the pointer, and the outline and the shade of the place the window goes to.
    cargo: Option<Surface>,
    target: Option<[Frame; 2]>,
    leaving: Vec<(Surface, Option<Carrier>)>,
    /// What is between the pieces in the middle while they part or run together, and until when. Windows may not have it.
    goo: Option<Goo>,
    /// Where pieces run together, and until when.
    flows: Option<(Rect, Instant)>,
    /// Drag previews fading out after a drop, and when to remove them.
    fading_drags: Vec<(ContainerVisual, Instant)>,
    /// Only one screenshot can own the pill. Fading clipboard drags are independent.
    shot_flight: Option<ContainerVisual>,
    /// What is being dragged out of the stash.
    held: Option<Held>,
    region: Vec<(i32, i32, i32, i32, i32)>,
    pub side: Side,
    /// Islands on their way out stay as they were. From when on they can catch up, and with what.
    pub behind: Option<Instant>,
    missed: u32,
    /// What has changed on islands out of sight. They are painted when they are about to come back.
    owed: u32,
    /// Something is full screen here, and the edge belongs to it.
    kept_off: bool,
    hide_at: Option<Instant>,
}

impl Overlay {
    pub fn new(gfx: &Rc<Gfx>, st: &State, m: &Monitor) -> Result<Overlay> {
        let (show, input) = win::pair(m.x, m.y, m.w, m.h)?;
        Self::inside(gfx, st, m, show, input).inspect_err(|_| {
            win::destroy(input);
            win::destroy(show);
        })
    }
    fn inside(gfx: &Rc<Gfx>, st: &State, m: &Monitor, show: isize, input: isize) -> Result<Overlay> {
        let scale = m.scale * st.cfg.general.size.factor();
        let c = &gfx.compositor;
        // Not the topmost layer: live pictures of windows go above it.
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(show), false)? };
        let root = c.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        let (bars, panels) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        root.Children()?.InsertAtTop(&bars)?;
        root.Children()?.InsertAtTop(&panels)?;
        let size = (m.w as f32, m.h as f32);
        let goo = Goo::new(gfx, size, (FEEL * scale).min(FEEL_MOST)).ok();
        if let Some(g) = &goo {
            root.Children()?.InsertAtBottom(&g.visual)?;
            root.Children()?.InsertAbove(&g.rim, &bars)?;
        }
        let o = Overlay {
            ctx: Ctx { apps: 0, main: None, monitor: m.id, w: m.w as f32 / scale, h: m.h as f32 / scale },
            m: m.clone(),
            scale,
            show,
            input,
            gfx: gfx.clone(),
            _target: target,
            bars,
            panels,
            style: GlassStyle::new(gfx, Backdrop::Solid, scale, Self::shadow(st))?,
            wall: None,
            lens: Lens::new(gfx)?,
            thumbs: Thumbs::new(show),
            thumbs_at: None,
            strip: None,
            bar: vec![],
            body: None,
            carriers: vec![],
            notes: vec![],
            pop: None,
            sheet: None,
            menu: None,
            menu_at: None,
            tip: None,
            cargo: None,
            target: None,
            leaving: vec![],
            goo,
            flows: None,
            fading_drags: vec![],
            shot_flight: None,
            held: None,
            region: vec![],
            side: Side::Here,
            behind: None,
            missed: 0,
            owed: 0,
            kept_off: false,
            hide_at: None,
        };
        win::visible(show, true);
        win::visible(input, true);
        Ok(o)
    }
    /// Do pieces in the middle move right now?
    pub fn flows(&self) -> bool {
        self.flows.is_some()
    }
    /// Pieces in the middle are about to move, from and to these places, the last of them `after` a while.
    fn flow(&mut self, motion: Motion, places: impl Iterator<Item = Rect>, feel: f32, after: Duration) {
        let Some(g) = self.goo.as_ref().filter(|_| self.side.shows(Island::Pill)) else { return };
        // Some may still be on their way from the last time.
        let all = places.map(|r| px(r.inset(-SWAY, -SWAY), self.scale)).chain(self.flows.map(|f| f.0));
        let Some(all) = all.reduce(|a, b| a.union(b)) else { return };
        let (x, y) = (all.x.max(0.0), all.y.max(0.0));
        let area = rect(x, y, all.right().min(self.m.w as f32) - x, all.bottom().min(self.m.h as f32) - y);
        let time = motion.flowing().max(after + motion.answering());
        self.flows = g.flow(area, time, (feel * self.scale).min(FEEL_MOST)).unwrap_or(false).then(|| (area, Instant::now() + time));
    }
    fn shadow(st: &State) -> f32 {
        if st.pal.dark {
            1.0
        } else {
            0.55
        }
    }
    /// Pixels of the window as units of the interface.
    pub fn point(&self, x: i32, y: i32) -> (f32, f32) {
        (x as f32 / self.scale, y as f32 / self.scale)
    }

    /// Glass made of a blurred picture of the wallpaper; `None` for live blur or a plain colour.
    pub fn restyle(&mut self, st: &State, motion: Motion, solid: bool, wall: Option<&Rc<Bitmap>>) -> Result<()> {
        let backdrop = match wall {
            _ if solid => Backdrop::Solid,
            Some(b) => {
                let l = self.gfx.layer()?;
                l.paint(b.w as f32, b.h as f32, 1.0, |p| p.image(b, p.area(), 0.0, 1.0))?;
                l.stretch()?;
                let brush = l.brush().cast()?;
                self.wall = Some(l);
                Backdrop::Wallpaper(brush)
            }
            None => Backdrop::Live,
        };
        self.style = GlassStyle::new(&self.gfx, backdrop, self.scale, Self::shadow(st))?;
        // Without its brush there would be nothing between the pieces, as if there were no such thing.
        if let Some(g) = &self.goo {
            let _ = g.style(&self.style, &st.pal);
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        for s in self
            .bar
            .iter_mut()
            .map(|b| &mut b.1)
            .chain(self.notes.iter_mut().map(|n| &mut n.1))
            .chain([&mut self.pop, &mut self.sheet, &mut self.menu, &mut self.tip, &mut self.cargo].into_iter().flatten())
        {
            s.redo(&cx, &self.style)?;
        }
        self.target = None;
        Ok(())
    }

    /// Keep maximised windows off the bar.
    pub fn reserve(&mut self, st: &State, on: bool) {
        if !on {
            self.strip = None;
            return;
        }
        let height = (layout::STRIP * self.scale).round() as i32;
        self.strip.get_or_insert_with(|| Strip::new(self.show, win::STRIP)).set(&self.m, st.cfg.bar.edge == Edge::Top, height);
    }
    /// The part of the monitor the bar needs, down to the edge: `left, top, right, bottom`.
    pub fn area(&self, st: &State) -> (i32, i32, i32, i32) {
        let (m, h) = (&self.m, ((layout::STRIP - layout::MARGIN) * self.scale).round() as i32);
        match st.cfg.bar.edge {
            Edge::Bottom => (m.x, m.y + m.h - h, m.x + m.w, m.y + m.h),
            Edge::Top => (m.x, m.y, m.x + m.w, m.y + h),
        }
    }
    pub fn forget_strip(&mut self) {
        self.strip = None;
    }

    /// Paint what has changed on the islands while they were out of sight, before anybody sees them or asks where things are.
    pub fn catch_up(&mut self, st: &State, motion: Motion) -> Result<()> {
        let dirty = std::mem::take(&mut self.owed);
        if dirty == 0 {
            return Ok(());
        }
        let places = layout::islands(st, &self.gfx.shared, &mut self.ctx, None);
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        for (i, s) in &mut self.bar {
            if self.side.shows(*i) || !matches!(s.what, What::Island(_)) {
                continue;
            }
            if self.carriers.iter().any(|c| c.0 == *i && c.1.leaving().is_some()) {
                // Still to be seen; it catches up once it is gone, or has turned around.
                self.missed |= dirty;
            } else if let Some((_, r)) = places.iter().find(|p| p.0 == *i) {
                let mut r = *r;
                // What had the middle turns into what has it now, so it comes from there and not from beside it.
                if let Some(m) = layout::main(self.ctx, &places).filter(|_| Some(*i) == self.body) {
                    r.x = (m.cx() - r.w / 2.0).round();
                }
                s.update(&cx, &What::Island(*i), r, dirty, None)?;
            }
        }
        Ok(())
    }

    /// Bring everything on this screen in line with the state.
    pub fn refresh(&mut self, st: &State, motion: Motion, shown: &Shown, dirty: u32) -> Result<()> {
        let sh = self.gfx.shared.clone();
        self.behind = None;
        let dirty = dirty | std::mem::take(&mut self.missed);
        let mine = |p: &Option<Panel>| p.clone().filter(|p| p.monitor == self.m.id);
        let (panel, menu, tip) = (mine(&shown.panel), mine(&shown.menu), mine(&shown.tip));
        let grown = panel.as_ref().and_then(|p| Some((grows_from(st, p)?, views::size(st, &sh, self.ctx, &p.what))));
        let mut places = layout::islands(st, &sh, &mut self.ctx, grown);
        if let Some((i, x)) = shown.held {
            if let Some(p) = places.iter_mut().find(|p| p.0 == i) {
                p.1.x = x - p.1.w / 2.0;
            }
        }
        let bottom = st.cfg.bar.edge == Edge::Bottom;
        // What floats has its place whatever there is to say, and notifications make room for it.
        let ctx = self.ctx;
        let float = |p: &Panel| {
            let s = views::size(st, &sh, ctx, &p.what);
            layout::above(st, ctx, p.from, s, 10.0)
        };
        let over = match grown {
            Some((i, _)) => places.iter().find(|p| p.0 == i).map(|p| p.1),
            None => panel.as_ref().filter(|p| !in_the_middle(&p.what)).map(float),
        };
        // They hang below the pill, and right at the edge if there is nothing of the bar.
        let main = layout::main(ctx, &places).filter(|_| self.side.shows(Island::Pill));
        let mid = main.map_or(ctx.w / 2.0, |r| r.cx());
        let far = match main {
            None if self.side != Side::Here => layout::MARGIN,
            Some(r) if grown.is_none() => layout::inset(st).max(layout::MARGIN + r.h + layout::GAP),
            _ => layout::inset(st),
        };
        let below = if self.side == Side::Gone { vec![] } else { layout::stack(st, &sh, ctx, mid, far, over) };
        let edge = if bottom { (0.5, 1.0) } else { (0.5, 0.0) };
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let first = self.bar.is_empty();
        let middle = |o: &Overlay| -> Vec<(Slot, Rect)> {
            let islands = o.bar.iter().filter(|b| b.0.central()).map(|b| (Slot::Bar(b.0), b.1.rect));
            islands.chain(o.notes.iter().map(|n| (Slot::Note(n.0), n.1.rect))).collect()
        };
        let was = middle(self);
        // What comes up in the middle comes out of the pill, and what is over goes back into it.
        let settled = self.bar.iter().any(|b| b.0.central());

        // Some islands are only there while they have something to say. They come over the edge, the pill also alone, and go
        // back that way.
        let (mut rises, mut drips) = (vec![], vec![]);
        let mut old = std::mem::take(&mut self.bar);
        // The middle is one piece: it turns into what has it now, and what had a circle of its own goes into that.
        let mut gone: Vec<(Island, Surface, Option<Carrier>)> = vec![];
        let taken = |all: &mut Vec<(Island, Carrier)>, i: Island| all.iter().position(|c| c.0 == i).map(|k| all.remove(k).1);
        let seen = |i: Island| self.carriers.iter().any(|c| c.0 == i && c.1.leaving().is_none());
        let turns = self.body.zip(ctx.main).filter(|(was, now)| was != now && self.side.shows(*was) && seen(*was));
        if let Some((was, now)) = turns.filter(|t| old.iter().any(|b| b.0 == t.0)) {
            if let Some(k) = old.iter().position(|b| b.0 == now) {
                gone.push((now, old.remove(k).1, taken(&mut self.carriers, now)));
            }
            old.iter_mut().filter(|b| b.0 == was).for_each(|b| b.0 = now);
            self.carriers.iter_mut().filter(|c| c.0 == was).for_each(|c| c.0 = now);
        }
        let turned = self.body != ctx.main;
        self.body = ctx.main;
        // A circle does not cross what is in the middle to get to the other side: it goes in there, and comes out here.
        if let Some((m, was)) = main.zip(old.iter().find(|b| Some(b.0) == ctx.main).map(|b| b.1.rect)) {
            for (i, r) in places.iter().filter(|p| p.0.central() && Some(p.0) != ctx.main) {
                if let Some(k) = old.iter().position(|b| b.0 == *i && (b.1.rect.cx() > was.cx()) != (r.cx() > m.cx())) {
                    gone.push((*i, old.remove(k).1, taken(&mut self.carriers, *i)));
                }
            }
        }
        // What makes room for one that grows keeps its pace, or that would run over it.
        let pushed = places.iter().any(|(i, r)| old.iter().any(|b| b.0 == *i && (r.w > b.1.rect.w || r.h > b.1.rect.h)));
        for (i, r) in &places {
            let what = panel.as_ref().map(|p| &p.what).filter(|_| grown.is_some_and(|(owner, _)| owner == *i)).cloned().unwrap_or(What::Island(*i));
            match old.iter().position(|b| b.0 == *i) {
                Some(k) => {
                    let (_, mut s) = old.remove(k);
                    let gone = self.carriers.iter().find(|c| c.0 == *i).and_then(|c| c.1.leaving());
                    if let Some(t) = gone.filter(|_| matches!(s.what, What::Island(_)) && !self.side.shows(*i)) {
                        self.behind = self.behind.max(Some(t));
                        self.missed |= dirty;
                        self.bar.push((*i, s));
                        continue;
                    }
                    if !self.side.shows(*i) && matches!(s.what, What::Island(_)) && matches!(what, What::Island(_)) {
                        self.owed |= dirty;
                        if *i == Island::Apps {
                            // Pictures take a while to load, so they are asked for all the same.
                            for t in st.tasks_on(self.m.id) {
                                let _ = st.icon(&t.id);
                            }
                        }
                        self.bar.push((*i, s));
                        continue;
                    }
                    let held = shown.held.is_some_and(|h| h.0 == *i);
                    let opens = matches!(s.what, What::Island(_)) && !matches!(what, What::Island(_));
                    // Growing swings a little. Going back does not, or a circle would be narrower than it is tall for a moment.
                    let spring = match panel {
                        _ if held => None,
                        _ if pushed && (r.w, r.h) == (s.rect.w, s.rect.h) => motion.panel(),
                        _ if matches!(what, What::Island(_)) && r.w <= s.rect.w && r.h <= s.rect.h => motion.retreat(),
                        _ => motion.panel(),
                    };
                    s.update(&cx, &what, *r, dirty, spring)?;
                    if opens || held {
                        s.glass.lift(0.0, motion.feedback())?;
                        // Panels lie above the other islands.
                        if let Some((_, c)) = self.carriers.iter().find(|c| c.0 == *i) {
                            self.bars.Children()?.Remove(&c.visual)?;
                            self.bars.Children()?.InsertAtTop(&c.visual)?;
                        }
                    }
                    if *i == Island::Apps {
                        s.page.turn(&cx, panel.as_ref().is_some_and(|p| p.what == What::Start))?;
                    }
                    self.bar.push((*i, s));
                }
                None => {
                    let s = Surface::new(&cx, &self.style, size, &what, *r, edge)?;
                    let c = Carrier::new(&self.gfx, &s.glass)?;
                    if let Some(g) = self.goo.as_ref().filter(|_| i.central()) {
                        g.join(&s.glass, &c)?;
                    }
                    let circle = main.is_some() && settled && i.central() && matches!(what, What::Island(_));
                    match circle {
                        true => self.bars.Children()?.InsertAtBottom(&c.visual)?,
                        false => self.bars.Children()?.InsertAtTop(&c.visual)?,
                    }
                    let alone = self.side == Side::Pill;
                    let comes = !first && self.side.shows(*i) && (alone || matches!(what, What::Island(_)));
                    if circle && comes {
                        c.stow()?;
                        s.glass.show()?;
                        // Once the pill is there to let it out.
                        drips.push(*i);
                    } else if comes {
                        rises.push((*i, r.cx()));
                        c.stow()?;
                        s.glass.show()?;
                    } else if first || !self.side.shows(*i) {
                        c.stow()?;
                        s.glass.show()?;
                    } else {
                        s.glass.pop_in(px(*r, self.scale).center_point(), motion.popover())?;
                    }
                    self.carriers.push((*i, c));
                    self.bar.push((*i, s));
                }
            }
        }
        for (i, s) in old {
            gone.push((i, s, taken(&mut self.carriers, i)));
        }
        let host = whole(self.body, &self.bar, &self.carriers).filter(|_| main.is_some());
        for i in drips {
            let (s, c) = (self.bar.iter().find(|b| b.0 == i), self.carriers.iter().find(|c| c.0 == i));
            if let (Some(host), Some(s), Some(c)) = (host, s, c) {
                join(Way::Out, host, (&s.1.glass, &c.1), motion, self.scale, turned)?;
                s.1.glass.lift(0.0, motion.follow())?;
            }
        }
        for (i, s, c) in gone {
            if let Some(c) = c.as_ref().filter(|c| self.side.shows(i) && matches!(s.what, What::Island(_)) && c.leaving().is_none() && !c.hidden()) {
                if i.central() {
                    self.bars.Children()?.Remove(&c.visual)?;
                    self.bars.Children()?.InsertAtBottom(&c.visual)?;
                }
                match host.filter(|_| i.central()) {
                    Some(host) => drop(join(Way::In, host, (&s.glass, c), motion, self.scale, turned)?),
                    None => c.leave(Away { x: 0.0, y: self.beyond(st), scale: 0.3 }, motion.sink(), Duration::ZERO, motion.sinking())?,
                }
            }
            let left = c.as_ref().and_then(|c| c.leaving());
            s.glass.pop_out(left.map_or(motion.popover(), |t| t.saturating_duration_since(Instant::now())))?;
            self.leaving.push((s, c));
        }

        if first {
            self.carry(st, motion, None, |i| self.side.shows(i).then_some(true));
        }
        for (new, x) in rises {
            // Straight from above its place, or from below.
            self.carry(st, motion, Some(x), |i| (i == new).then_some(true));
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };

        let mut old = std::mem::take(&mut self.notes);
        let host = whole(self.body, &self.bar, &self.carriers).filter(|_| main.is_some());
        let led = host.map(|h| h.1);
        let over = Away { x: 0.0, y: self.beyond(st), scale: 0.3 };
        for (k, r) in &below {
            let what = What::Note(*k);
            let (s, c, id) = match old.iter().position(|n| n.0 == *k) {
                Some(n) => {
                    let (_, mut s, c, id) = old.remove(n);
                    s.update(&cx, &what, *r, dirty, motion.panel())?;
                    c.follow(led)?;
                    (s, c, id)
                }
                None => {
                    let s = Surface::new(&cx, &self.style, size, &what, *r, edge)?;
                    let c = Carrier::new(&self.gfx, &s.glass)?;
                    if let Some(g) = &self.goo {
                        g.join(&s.glass, &c)?;
                    }
                    self.bars.Children()?.InsertAtBottom(&c.visual)?;
                    c.stow()?;
                    s.glass.show()?;
                    // It comes out of the one before it, the first one out of the pill, or over the edge if there is none.
                    match self.notes.last().map(|n| (&n.1.glass, &n.2)).or(host) {
                        Some(host) => {
                            join(Way::Out, host, (&s.glass, &c), motion, self.scale, turned)?;
                            // The pill may have to come first.
                            c.follow(led)?;
                        }
                        None => c.enter(over, motion.emerge(1.0), Duration::ZERO, motion.content_out())?,
                    }
                    (s, c, st.told_by(*k).map_or(0, |t| t.note.id))
                }
            };
            self.notes.push((*k, s, c, id));
        }
        for (_, s, c, id) in old {
            // One that stays in the list goes back into the pill, straight up. What was dismissed just goes.
            let stays = st.notes.iter().any(|n| n.id == id);
            let time = match host {
                Some(host) if stays => join(Way::In, host, (&s.glass, &c), motion, self.scale, turned)?,
                None if below.is_empty() => {
                    c.leave(over, motion.sink(), Duration::ZERO, motion.sinking())?;
                    motion.sinking()
                }
                _ => {
                    c.part();
                    motion.popover()
                }
            };
            s.glass.pop_out(time)?;
            self.leaving.push((s, Some(c)));
        }

        let now = middle(self);
        let moves = !first && now != was;

        // What floats: at most one popover, one sheet, one menu, one tooltip.
        let floating = |p: &Option<Panel>, sheet: bool| p.clone().filter(|p| grown.is_none() && in_the_middle(&p.what) == sheet);
        let apps = places.iter().find(|i| i.0 == Island::Apps && st.cfg.bar.magnify).map(|i| i.1);
        let rect_of = |p: &Panel| {
            let s = views::size(st, &sh, cx.ctx, &p.what);
            match &p.what {
                w if in_the_middle(w) => layout::middle(cx.ctx, s),
                What::Menu(_) => layout::at(st, cx.ctx, p.from.x, p.from.y, s),
                // Magnified apps reach above the bar, which is where the name goes unless the bar is at the top.
                What::Tip(_) => layout::above(st, cx.ctx, p.from, s, if bottom && apps.is_some_and(|a| a.contains(p.from.cx(), p.from.cy())) { 19.0 } else { 9.0 }),
                _ => float(p),
            }
        };
        // Another menu is a new one, not the last one on its way to another place.
        if self.menu_at != menu {
            if let Some(s) = self.menu.take() {
                s.glass.pop_out(motion.popover())?;
                self.leaving.push((s, None));
            }
            self.menu_at = menu.clone();
        }
        let slots = [(&mut self.pop, floating(&panel, false), edge), (&mut self.sheet, floating(&panel, true), (0.5, 0.5)), (&mut self.menu, menu, (0.0, 0.0)), (&mut self.tip, tip, edge)];
        for (slot, want, anchor) in slots {
            match (slot.as_mut(), want) {
                (Some(s), Some(p)) => {
                    let r = rect_of(&p);
                    s.update(&cx, &p.what, r, dirty, motion.follow().filter(|_| s.what == p.what).or(motion.panel()))?;
                }
                (None, Some(p)) => {
                    let r = rect_of(&p);
                    let s = Surface::new(&cx, &self.style, size, &p.what, r, anchor)?;
                    self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                    let at = match &p.what {
                        What::Menu(_) => (p.from.x, p.from.y),
                        _ if anchor == (0.5, 0.5) => (r.cx(), r.cy()),
                        _ => (p.from.cx(), if bottom { r.bottom() } else { r.y }),
                    };
                    s.glass.pop_in((at.0 * self.scale, at.1 * self.scale), motion.popover())?;
                    *slot = Some(s);
                }
                (Some(_), None) => {
                    let s = slot.take().unwrap();
                    s.glass.pop_out(motion.popover())?;
                    self.leaving.push((s, None));
                }
                (None, None) => {}
            }
        }
        self.haul(st, motion, shown.cargo.as_ref(), dirty)?;
        if self.cargo.is_none() {
            self.pictures(motion);
        }
        if moves {
            let circles = self.bar.iter().filter(|b| b.0.central()).count() > 1;
            self.flow(motion, was.iter().chain(&now).map(|p| p.1), if circles { FEEL } else { SOAK }, Duration::ZERO);
        }
        self.mask(st);
        Ok(())
    }

    /// The picture of a carried window, if any of it is on this screen.
    fn card(&self, c: &Cargo) -> Option<Rect> {
        let (x, y) = self.point(c.at.0 - self.m.x, c.at.1 - self.m.y);
        let (w, h) = views::widgets::PREVIEW;
        let r = rect(x - c.grip.0, y - c.grip.1, w, h);
        (r.right() > 0.0 && r.x < self.ctx.w && r.bottom() > 0.0 && r.y < self.ctx.h).then_some(r)
    }
    pub fn concerns(&self, c: &Cargo) -> bool {
        c.to.is_some_and(|l| l.monitor == self.m.id) || self.card(c).is_some()
    }
    /// The pointer moves with a window, or without one again. Screens next to each other each show
    /// their part of the picture.
    pub fn haul(&mut self, st: &State, motion: Motion, cargo: Option<&Cargo>, dirty: u32) -> Result<()> {
        if cargo.is_none() && self.cargo.is_none() && self.target.is_none() {
            return Ok(());
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let card = cargo.and_then(|c| Some((What::Carried(c.win), self.card(c)?)));
        match (self.cargo.as_mut(), &card) {
            (Some(s), Some((what, r))) => s.update(&cx, what, *r, dirty, None)?,
            (None, Some((what, r))) => {
                // At once: it takes the place of what the pointer was on.
                let s = Surface::new(&cx, &self.style, size, what, *r, (0.0, 0.0))?;
                self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                s.glass.show()?;
                self.cargo = Some(s);
            }
            (Some(_), None) => {
                let s = self.cargo.take().unwrap();
                s.glass.pop_out(motion.popover())?;
                self.leaving.push((s, None));
                self.thumbs.leave(motion.popover());
            }
            (None, None) => {}
        }
        if self.cargo.is_some() {
            self.thumbs_at = None;
            let list = self.wanted_pictures();
            self.thumbs.show(&list, space::ROUND * self.scale);
        }

        let k = self.scale;
        let to = cargo.and_then(|c| c.to).filter(|l| l.monitor == self.m.id).map(|l| l.seen.offset(-self.m.x as f32, -self.m.y as f32).inset(3.0 * k, 3.0 * k));
        match (to, &self.target) {
            (Some(to), t) => {
                if t.is_none() {
                    let accent = st.pal.accent;
                    let f = [Frame::new(&self.gfx, size, (2.0 * k).round(), accent)?, Frame::new(&self.gfx, size, 0.0, accent.alpha(0.12))?];
                    for f in &f {
                        self.panels.Children()?.InsertAtBottom(&f.visual)?;
                    }
                    self.target = Some(f);
                }
                for f in self.target.iter().flatten() {
                    // It opens out of the picture.
                    if let (None, Some((_, r))) = (f.at(), &card) {
                        f.go(px(*r, k), space::GLASS * k, None, motion.popover())?;
                    }
                    f.go(to, 11.0 * k, motion.follow(), motion.popover())?;
                }
            }
            (None, Some(t)) => {
                for f in t {
                    f.hide(motion.popover())?;
                }
            }
            (None, None) => {}
        }
        Ok(())
    }
    /// The open popover and what is between it and the edge, on the desktop.
    pub fn nest(&self, st: &State) -> Option<Rect> {
        let r = self.pop.as_ref()?.rect;
        let r = if st.cfg.bar.edge == Edge::Bottom { rect(r.x, r.y, r.w, self.ctx.h - r.y) } else { rect(r.x, 0.0, r.w, r.bottom()) };
        Some(px(r, self.scale).offset(self.m.x as f32, self.m.y as f32))
    }
    /// Live pictures of windows belong to the compositor, not to our glass, so they are placed by hand.
    fn pictures(&mut self, motion: Motion) {
        let list = self.wanted_pictures();
        if list.is_empty() {
            self.thumbs.leave(motion.popover());
            self.thumbs_at = None;
        } else if self.thumbs_at.as_ref().is_none_or(|t| t.1 != list) {
            // Those on their way keep their time, however often the panel is painted meanwhile.
            self.thumbs_at = Some((Instant::now() + if self.sheet.is_some() { motion.content_out() / 2 } else { motion.popover() }, list));
        }
    }
    fn wanted_pictures(&self) -> Vec<(isize, Rect)> {
        let k = self.scale;
        [&self.sheet, &self.pop, &self.cargo].into_iter().flatten().flat_map(|s| s.page.out.thumbs.iter().map(move |(h, r)| (*h, px(r.offset(s.rect.x, s.rect.y), k)))).collect()
    }

    /// Take clicks exactly where there is glass.
    fn mask(&mut self, st: &State) {
        let k = self.scale;
        let mut v: Vec<_> = vec![];
        if self.side != Side::Here && !self.kept_off {
            // A thread at the edge brings the bar back.
            let strip = (2.0 * k).round().max(2.0) as i32;
            let y = if st.cfg.bar.edge == Edge::Bottom { self.m.h - strip } else { 0 };
            let (left, right) = layout::calling(self.m.w);
            v.push((left, y, right, y + strip, 0));
        }
        let resting = self.bar.iter().filter(|b| self.side.shows(b.0) && matches!(b.1.what, What::Island(_))).map(|b| &b.1);
        for s in resting.chain(self.notes.iter().map(|n| &n.1)) {
            let r = px(self.to_the_edge(st, s), k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, 0));
        }
        for s in self.bar.iter().filter(|b| self.side.shows(b.0)).map(|b| &b.1).chain(self.notes.iter().map(|n| &n.1)).chain([&self.pop, &self.sheet, &self.menu].into_iter().flatten()) {
            let r = px(s.rect, k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, (views::radius(&s.what, s.rect.h) * k) as i32));
        }
        for s in self.bar.iter().filter(|b| self.side.shows(b.0)).filter_map(|b| self.lintel(st, &b.1)) {
            let r = px(s, k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, 0));
        }
        if let Some(r) = self.catcher(st).filter(|_| st.carried || st.catching.is_some()) {
            // What is dragged is felt from further away than a click, or the pill could not see it come.
            let r = px(r.inset(-REACH, -REACH), k);
            v.push((r.x.max(0.0) as i32, r.y.max(0.0) as i32, r.right() as i32, r.bottom() as i32, 0));
        }
        if v != self.region {
            win::region(self.input, &v);
            self.region = v;
        }
    }

    /// The part between the middle of an island and the edge of the screen. It belongs to the island
    /// too: the edge is easy to hit, and the pointer is there when it has called the bar. What is further away has others
    /// in between.
    fn to_the_edge(&self, st: &State, s: &Surface) -> Rect {
        let r = s.rect;
        match st.cfg.bar.edge {
            _ if r.y > layout::MARGIN && r.bottom() < self.ctx.h - layout::MARGIN => r,
            Edge::Bottom => rect(r.x, r.cy(), r.w, self.ctx.h - r.cy()),
            Edge::Top => rect(r.x, 0.0, r.w, r.cy()),
        }
    }

    /// What is above the name of a panel that has grown out of the bar at the top of the screen.
    fn lintel(&self, st: &State, s: &Surface) -> Option<Rect> {
        let grown = !matches!(s.what, What::Island(_)) && self.bar.iter().any(|b| std::ptr::eq(&b.1, s));
        (grown && st.cfg.bar.edge == Edge::Top).then(|| rect(s.rect.x, 0.0, s.rect.w, s.rect.y + space::SIDE))
    }
    /// The places whose list changed under its chrome since anyone asked.
    pub fn swapped(&mut self) -> Vec<Slot> {
        let mut out = vec![];
        for (i, s) in &mut self.bar {
            if std::mem::take(&mut s.swapped) {
                out.push(Slot::Bar(*i));
            }
        }
        for (slot, s) in [(Slot::Pop, &mut self.pop), (Slot::Sheet, &mut self.sheet), (Slot::Menu, &mut self.menu)] {
            if let Some(s) = s {
                if std::mem::take(&mut s.swapped) {
                    out.push(slot);
                }
            }
        }
        for s in [&mut self.tip, &mut self.cargo].into_iter().flatten() {
            s.swapped = false;
        }
        out
    }
    pub fn surface(&self, s: Slot) -> Option<&Surface> {
        match s {
            Slot::Menu => self.menu.as_ref(),
            Slot::Sheet => self.sheet.as_ref(),
            Slot::Pop => self.pop.as_ref(),
            Slot::Bar(i) => self.bar.iter().find(|b| b.0 == i).map(|b| &b.1),
            Slot::Note(k) => self.notes.iter().find(|n| n.0 == k).map(|n| &n.1),
        }
    }
    /// Do something to a surface that may paint.
    pub fn with<R>(&mut self, st: &State, motion: Motion, s: Slot, f: impl FnOnce(&Cx, &mut Surface) -> R) -> Option<R> {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let surface = match s {
            Slot::Menu => self.menu.as_mut(),
            Slot::Sheet => self.sheet.as_mut(),
            Slot::Pop => self.pop.as_mut(),
            Slot::Bar(i) => self.bar.iter_mut().find(|b| b.0 == i).map(|b| &mut b.1),
            Slot::Note(k) => self.notes.iter_mut().find(|n| n.0 == k).map(|n| &mut n.1),
        }?;
        Some(f(&cx, surface))
    }
    /// What is at a point, from the top layer down.
    pub fn hit(&self, st: &State, x: f32, y: f32) -> Option<(Slot, Option<Place>)> {
        let mut slots = vec![Slot::Menu, Slot::Sheet, Slot::Pop];
        // An open panel covers its neighbours.
        let (open, rest): (Vec<_>, Vec<_>) = self.bar.iter().filter(|b| self.side.shows(b.0)).partition(|b| !matches!(b.1.what, What::Island(_)));
        slots.extend(open.into_iter().map(|b| Slot::Bar(b.0)));
        slots.extend(self.notes.iter().map(|n| Slot::Note(n.0)));
        slots.extend(rest.into_iter().map(|b| Slot::Bar(b.0)));
        slots.into_iter().find_map(|s| {
            let f = self.surface(s)?;
            let below = || {
                let reach = matches!(f.what, What::Island(_) | What::Note(_)).then(|| self.to_the_edge(st, f))?;
                reach.contains(x, y).then(|| ((x - f.rect.x).min(f.rect.w - 1.0), f.rect.h / 2.0))
            };
            // The same of a panel that has grown out of one, down to its name. Where it was opened it can be closed.
            let above = || self.lintel(st, f).filter(|r| r.contains(x, y)).map(|r| (x - r.x, space::SIDE + 1.0));
            let (lx, ly) = above().or_else(|| f.local(x, y)).or_else(below)?;
            Some((s, f.page.hit(lx, ly)))
        })
    }
    pub fn spot(&self, s: Slot, p: Place) -> Option<(&Spot, Rect)> {
        let f = self.surface(s)?;
        Some((f.page.spot(p)?, f.page.place(p)?.offset(f.rect.x, f.rect.y)))
    }
    /// The notification that is answered in this field.
    pub fn answers(&self, f: Field) -> Option<Slot> {
        self.notes.iter().map(|n| Slot::Note(n.0)).find(|s| self.surface(*s).is_some_and(|s| s.page.edit(f).is_some()))
    }
    pub fn island(&self, i: Island) -> Option<Rect> {
        self.bar.iter().find(|b| b.0 == i).map(|b| b.1.rect)
    }

    /// The pointer is over the apps, at `x` in units of the interface, or no longer there.
    pub fn magnify(&self, x: Option<f32>, motion: Motion) {
        let _ = match x {
            Some(x) => {
                let left = self.island(Island::Apps).map_or(0.0, |r| r.x);
                self.lens.follow((x - left) * self.scale)
            }
            None => Ok(()),
        }
        .and_then(|_| self.lens.strength(x.is_some() as u8 as f32, motion.popover()));
    }
    pub fn lens_to(&self, x: f32) {
        let left = self.island(Island::Apps).map_or(0.0, |r| r.x);
        let _ = self.lens.follow((x - left) * self.scale);
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        for (_, s) in &self.bar {
            s.page.levels(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.bar.iter().any(|b| self.side.shows(b.0) && b.1.page.has_wave())
    }

    /// How far away the other side of the edge is.
    fn beyond(&self, st: &State) -> f32 {
        let up = if st.cfg.bar.edge == Edge::Bottom { 76.0 } else { -76.0 };
        up * self.scale
    }
    /// Send islands over the edge (`false`) or bring them back (`true`), in a wave that starts at
    /// `from`, a place along the bar, or ends there. Returns how long the last one is on its way.
    fn carry(&self, st: &State, motion: Motion, from: Option<f32>, which: impl Fn(Island) -> Option<bool>) -> Duration {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let mut x = from.unwrap_or(self.ctx.w / 2.0);
        let dy = self.beyond(st);
        let list: Vec<_> = self.bar.iter().filter_map(|(i, s)| Some((*i, s, &self.carriers.iter().find(|c| c.0 == *i)?.1, which(*i)?))).collect();
        // The middle alone comes out from below itself, and so do the apps.
        let alone = list.len() == 1 || list.iter().all(|l| l.0.central());
        if let [one] = &list[..] {
            x = one.1.rect.cx();
        }
        let far = |r: Rect| if alone { 0.0 } else { (r.x - x).max(x - r.right()).max(0.0) };
        let (first, last) = list.iter().map(|l| far(l.1.rect)).fold((f32::MAX, 0.0f32), |a, f| (a.0.min(f), a.1.max(f)));
        let mut longest = Duration::ZERO;
        for (i, s, c, on) in list {
            let f = far(s.rect);
            // Gathered under the pointer, from where they spread out.
            let pull = if alone { 0.0 } else { ((x - s.rect.cx()) * 0.24).clamp(-150.0, 150.0) * self.scale };
            // What grows from less swings further, so the place of the pointer stands out.
            let near = (1.0 - f / 600.0).max(0.0);
            let there = Away { x: pull, y: dy, scale: 0.66 - 0.36 * near };
            let _ = if on {
                let after = motion.wave(f - first);
                if i == Island::Apps {
                    let _ = s.page.emerge(&cx, x - s.rect.x, after, c.hidden());
                }
                c.enter(there, motion.emerge(near), after, motion.content_out())
            } else {
                // The same way back: the furthest go first, the last one is where the pointer was.
                let after = motion.wave(last - f);
                longest = longest.max(after);
                if i == Island::Apps {
                    let _ = s.page.submerge(&cx, after);
                }
                c.leave(there, motion.sink(), after, motion.sinking())
            };
        }
        longest + motion.sinking()
    }

    /// Step aside, or come back. `from`: where along the bar the pointer is, if it is on this screen.
    pub fn step_aside(&mut self, st: &State, motion: Motion, side: Side, from: Option<f32>) {
        let was = std::mem::replace(&mut self.side, side);
        if was == side {
            return;
        }
        let body = self.body;
        let time = self.carry(st, motion, from, |i| Some(side.shows(i)).filter(|on| *on != was.shows(i) && (!on || st.comes(i, body))));
        if side == Side::Gone {
            // Gone from the screen altogether, so the system can hand it to the video or the game.
            self.hide_at = Some(Instant::now() + time + Duration::from_millis(60));
            if !self.kept_off {
                win::raise(self.input);
            }
        } else if was == Side::Gone {
            self.wake();
        }
        self.mask(st);
    }
    fn wake(&mut self) {
        self.hide_at = None;
        win::visible(self.show, true);
        win::raise(self.show);
        win::raise(self.input);
    }
    /// Leave the edge to what is full screen: neither the pointer nor clicks end up with us there.
    pub fn keep_off(&mut self, st: &State, on: bool) {
        if std::mem::replace(&mut self.kept_off, on) != on {
            self.mask(st);
        }
    }
    /// Is this place, in pixels from the left of the screen, where the edge brings the bar back?
    pub fn calls(&self, x: i32) -> bool {
        let (left, right) = layout::calling(self.m.w);
        (left..right).contains(&x)
    }
    /// Is this place on the desktop at something that is shown, or on the way from there to the edge or to what is next to it?
    pub fn among(&self, st: &State, (x, y): (i32, i32)) -> bool {
        let (x, y) = self.point(x - self.m.x, y - self.m.y);
        self.islands(st).any(|r| r.contains(x, y)) || layout::among(self.notes.iter().map(|n| n.1.rect), x, y)
    }
    fn islands<'a>(&'a self, st: &'a State) -> impl Iterator<Item = Rect> + 'a {
        let all = self.bar.iter().filter(|b| self.side.shows(b.0)).flat_map(|b| [b.1.rect, self.to_the_edge(st, &b.1)]);
        // Icons grow a little out of theirs.
        all.map(|r| r.inset(-layout::GAP, -2.0 * layout::GAP))
    }
    /// All that is shown, if this place on the desktop is at some of it: what the pointer has not left when that closes or gets
    /// smaller.
    pub fn ground(&self, st: &State, at: (i32, i32)) -> Option<Vec<Rect>> {
        let (x, y) = self.point(at.0 - self.m.x, at.1 - self.m.y);
        let float = |s: &Surface| s.rect.inset(-layout::GAP, -layout::GAP);
        let floats: Vec<Rect> = [&self.menu, &self.sheet, &self.pop].into_iter().flatten().map(float).collect();
        let on = self.among(st, at) || floats.iter().any(|r| r.contains(x, y));
        on.then(|| self.islands(st).chain(self.notes.iter().map(|n| float(&n.1))).chain(floats).collect())
    }
    /// A little room about a place on the desktop.
    pub fn around(&self, at: (i32, i32)) -> Rect {
        let (x, y) = self.point(at.0 - self.m.x, at.1 - self.m.y);
        rect(x, y, 0.0, 0.0).inset(-REACH / 2.0, -REACH / 2.0)
    }
    /// Is it in one of these places?
    pub fn within(&self, all: &[Rect], at: (i32, i32)) -> bool {
        let (x, y) = self.point(at.0 - self.m.x, at.1 - self.m.y);
        all.iter().any(|r| r.contains(x, y))
    }
    /// Where windows go when they are minimised: to the icon of their app. The flag: they are on this screen.
    pub fn homes<'a>(&'a self, st: &'a State) -> impl Iterator<Item = (bool, isize, win::Home)> + 'a {
        let apps = self.surface(Slot::Bar(Island::Apps));
        apps.into_iter().flat_map(move |a| {
            a.page.out.sprites.iter().flat_map(move |s| {
                let r = px(s.r.offset(a.rect.x, a.rect.y), self.scale).offset(self.m.x as f32, self.m.y as f32);
                let home = [r.x, r.y, r.right(), r.bottom()].map(|v| v as i16);
                st.windows_on(&s.key, self.m.id).into_iter().map(move |w| (w.monitor == self.m.id, w.hwnd, home))
            })
        })
    }
    /// An island or a notification rises to meet the pointer. What hangs on the pill or is on its way into it goes along.
    pub fn lift(&self, st: &State, slot: Slot, up: bool, motion: Motion) {
        let own = |s: &&Surface| matches!(slot, Slot::Bar(_) | Slot::Note(_)) && (!up || matches!(s.what, What::Island(_) | What::Note(_)));
        let Some(s) = self.surface(slot).filter(own) else { return };
        let dy = if st.cfg.bar.edge == Edge::Bottom { -3.0 } else { 3.0 } * self.scale;
        let dy = if up && !motion.reduced { dy.round() } else { 0.0 };
        let goes = |s: &&Surface| matches!(s.what, What::Note(_)) || matches!(s.what, What::Island(i) if i.central());
        let along = self.notes.iter().map(|n| &n.1).chain(self.leaving.iter().map(|l| &l.0).filter(goes));
        for s in std::iter::once(s).chain(along.filter(|_| matches!(slot, Slot::Bar(i) if Some(i) == self.body))) {
            let _ = s.glass.lift(dy, motion.follow());
        }
    }
    /// Where the pill is or would be, if the middle can be seen and nothing has grown out of it.
    pub fn catcher(&self, st: &State) -> Option<Rect> {
        let main = self.bar.iter().find(|b| Some(b.0) == self.body).map(|b| &b.1);
        let free = self.side.shows(Island::Pill) && main.is_none_or(|s| matches!(s.what, What::Island(_)));
        let mid = main.map_or(self.ctx.w / 2.0, |s| s.rect.cx());
        let y = if st.cfg.bar.edge == Edge::Bottom { self.ctx.h - layout::MARGIN - views::bar::H } else { layout::MARGIN };
        free.then(|| rect(mid - FEELS / 2.0, y, FEELS, views::bar::H))
    }
    /// Would something of this size show here, with the pointer there on the desktop?
    pub fn touches(&self, (w, h): (f32, f32), at: (i32, i32)) -> bool {
        // As it leans, it takes a little more.
        let (x, y, r) = (at.0 - self.m.x, at.1 - self.m.y, (w.max(h) * self.scale) as i32 + 40);
        x > -r && x < self.m.w + r && y > -r && y < self.m.h + r
    }
    /// Something of the stash hangs on the pointer. Screens next to each other show their part of it.
    pub fn hold(&mut self, motion: Motion, b: &Bitmap, size: (f32, f32), at: (i32, i32), lean: f32) -> Result<()> {
        let k = self.scale;
        if self.held.is_none() {
            if !self.touches(size, at) {
                return Ok(());
            }
            let (w, h) = ((size.0 * k).round(), (size.1 * k).round());
            // By its lower part, so that the place it goes to can be seen.
            let v = Held::new(&self.gfx, b, (w, h), (w / 2.0, h * 0.86), k, motion.follow())?;
            self.panels.Children()?.InsertAtTop(&v.root)?;
            self.held = Some(v);
            // Over windows that stay on top as well.
            self.raise();
        }
        let v = self.held.as_ref().unwrap();
        v.at((at.0 - self.m.x) as f32, (at.1 - self.m.y) as f32)?;
        v.lean(lean, motion.swing())
    }
    /// The button is up. What was held goes into the program below, or is gone at once. `home`: nobody took it, so it returns to
    /// the island it came from, if that is there.
    pub fn let_go(&mut self, motion: Motion, gently: bool, home: Option<(Island, (i32, i32))>) {
        let Some(v) = self.held.take() else { return };
        let home = home.and_then(|(i, at)| {
            let i = self.taker(i)?;
            Some((i, self.bar.iter().find(|b| b.0 == i)?.1.rect, self.point(at.0 - self.m.x, at.1 - self.m.y)))
        });
        let time = match home {
            Some(_) => motion.soaking(),
            None if gently => motion.popover(),
            None => Duration::ZERO,
        };
        if !time.is_zero() {
            let _ = v.leave(home.map(|h| (h.1.cx() * self.scale, h.1.cy() * self.scale)), motion.retreat(), time);
        }
        if let Some((i, _, (x, y))) = home {
            self.takes(rect(x, y, 0.0, 0.0), i, motion, time.saturating_sub(motion.gulping()));
        }
        self.fading_drags.push((v.root, Instant::now() + time));
    }
    pub fn end_flight(&mut self) {
        if let Some(v) = self.shot_flight.take() {
            let _ = self.panels.Children().and_then(|c| c.Remove(&v));
        }
    }
    /// The picture of a screenshot flies from the pointer into the pill. Says when it is there; `None`
    /// if it cannot go.
    pub fn fly(&mut self, st: &State, motion: Motion, f: &Flight) -> Option<Duration> {
        if st.pill() != Pill::Shot {
            return None;
        }
        let (b, at) = (&f.picture, f.at);
        let time = motion.flight();
        let k = self.scale;
        let pill = self.surface(Slot::Bar(Island::Pill)).filter(|s| !time.is_zero() && self.side.shows(Island::Pill) && matches!(s.what, What::Island(_)))?.rect;
        let to = px(views::bar::shot_place(st)?.offset(pill.x, pill.y), k);
        // As large as the pointer can hold, and all of it on the screen.
        let w = (f.width * k).min(self.m.w as f32 / 3.0);
        let h = w * to.h / to.w;
        let on = |at: i32, size: f32, all: i32| (at as f32 - size / 2.0).clamp(12.0 * k, (all as f32 - size - 12.0 * k).max(12.0 * k));
        let from = rect(on(at.0 - self.m.x, w, self.m.w), on(at.1 - self.m.y, h, self.m.h), w, h);
        let v = smooth_compose::play::fly(&self.gfx, b, k, from, to, views::bar::SHOT_ROUND * k, f.fresh, time).ok()?;
        self.panels.Children().and_then(|c| c.InsertAtTop(&v)).ok()?;
        self.shot_flight = Some(v);
        // The pill reaches out as it comes near.
        self.takes(px(from, 1.0 / k), Island::Pill, motion, time.saturating_sub(motion.gulping()));
        Some(time)
    }
    /// What takes in something for an island: itself, or what has the middle if it is not there.
    fn taker(&self, i: Island) -> Option<Island> {
        let there = |i: &Island| self.side.shows(*i) && self.bar.iter().any(|b| b.0 == *i);
        Some(i).filter(there).or(self.body.filter(there))
    }
    /// An island takes in something that is no glass itself and comes from `from`. `after`: when it begins to reach out for it.
    pub fn takes(&mut self, from: Rect, into: Island, motion: Motion, after: Duration) {
        let into = self.taker(into);
        let Some(host) = whole(into, &self.bar, &self.carriers) else { return };
        let _ = answer(Way::In, host, px(from, self.scale), motion, self.scale, after);
        let place = self.bar.iter().find(|b| Some(b.0) == into).map(|b| b.1.rect);
        self.flow(motion, place.into_iter(), FEEL, after);
    }

    /// Finish what was scheduled. Returns when to look again.
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut soon = |t: Option<Instant>| {
            if let Some(t) = t {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        };
        for s in self
            .bar
            .iter_mut()
            .map(|b| &mut b.1)
            .chain(self.notes.iter_mut().map(|n| &mut n.1))
            .chain([&mut self.pop, &mut self.sheet, &mut self.menu, &mut self.tip, &mut self.cargo].into_iter().flatten())
        {
            soon(s.tick(now));
        }
        self.leaving.retain_mut(|(s, c)| {
            let t = s.tick(now);
            soon(t);
            // A surface on its way out lives until its glass is hidden.
            let keep = s.glass.leaving();
            if !keep {
                let _ = match c {
                    Some(c) => self.bars.Children().and_then(|k| k.Remove(&c.visual)),
                    None => self.panels.Children().and_then(|k| k.Remove(&s.glass.root)),
                };
            }
            keep
        });
        if self.thumbs_at.as_ref().is_some_and(|t| now >= t.0) {
            self.thumbs_at = None;
            let list = self.wanted_pictures();
            self.thumbs.show(&list, space::ROUND * self.scale);
        }
        if self.flows.is_some_and(|f| now >= f.1) {
            self.flows = None;
            self.goo.iter().for_each(|g| drop(g.stop()));
        }
        soon(self.flows.map(|f| f.1));
        soon(self.thumbs_at.as_ref().map(|t| t.0));
        soon(self.thumbs.tick(now));
        soon(self.behind);
        let panels = &self.panels;
        self.fading_drags.retain(|(v, t)| {
            if now >= *t {
                let _ = panels.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        soon(self.fading_drags.iter().map(|f| f.1).min());
        if self.hide_at.is_some_and(|t| now >= t) {
            // A panel may take longer than the bar.
            self.hide_at = (!self.leaving.is_empty()).then(|| now + Duration::from_millis(20));
            if self.hide_at.is_none() {
                win::visible(self.show, false);
            }
        }
        soon(self.hide_at);
        next
    }
    pub fn raise(&self) {
        if self.side != Side::Gone {
            win::raise(self.show);
            win::raise(self.input);
        } else if !self.kept_off {
            win::raise(self.input);
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.thumbs.clear();
        self.strip = None;
        crate::uia::forget(self.input);
        crate::drop::refuse(self.input);
        win::destroy(self.input);
        win::destroy(self.show);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_button_closes_only_what_it_has_opened() {
        let (main, devices) = (What::Quick(Quick::Main), What::Quick(Quick::Bluetooth));
        let mut p = Panel::new(main.clone(), 1, rect(0.0, 0.0, 0.0, 0.0));
        assert!(p.answers(&main) && !p.answers(&devices), "another button goes on to its own panel");
        p.what = What::Quick(Quick::Wifi);
        assert!(p.answers(&main) && !p.answers(&devices), "at another page");
    }
    #[test]
    fn panels_grow_out_of_their_islands() {
        let look = smooth_platform::util::SystemLook::default();
        let mut st = State::new(Default::default(), look);
        st.cfg.bar.order.push(Island::Batteries);
        let from = |w: What| grows_from(&st, &Panel::new(w, 1, Rect::default()));
        for (what, i) in [
            (What::Start, Island::Apps),
            (What::Home, Island::Status),
            (What::Weather, Island::Status),
            (What::Music, Island::Music),
            (What::Widget(Island::Notes), Island::Notes),
            (What::Widget(Island::System), Island::System),
        ] {
            assert_eq!(from(what), Some(i));
        }
        assert_eq!(from(What::Settings(Page::Look)), None);
        let mut p = Panel::new(What::Quick(Quick::Bluetooth), 1, Rect::default());
        p.island = Some(Island::Batteries);
        assert_eq!(grows_from(&st, &p), Some(Island::Batteries), "the one that was clicked");
        p.island = Some(Island::Network);
        assert_eq!(grows_from(&st, &p), Some(Island::Status), "it is not on the bar");
    }
    #[test]
    fn the_bar_leaves_only_when_nobody_needs_it() {
        let away = Scene { away: true, ..Default::default() };
        assert_eq!(Side::of(Scene { news: true, middle: true, ..Default::default() }), Side::Here);
        assert_eq!(Side::of(away), Side::Gone);
        assert_eq!(Side::of(Scene { revealed: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { used: true, news: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { news: true, middle: true, ..away }), Side::Pill);
        assert_eq!(Side::of(Scene { middle: true, ..away }), Side::Bare);
        assert_eq!(Side::of(Scene { notes: true, ..away }), Side::Pill, "they go into it");
        assert_eq!(Side::of(Scene { lands: true, ..Default::default() }), Side::Here);
        let lands = Side::of(Scene { lands: true, ..away });
        assert!(lands.shows(Island::Apps) && !lands.shows(Island::Pill) && !lands.shows(Island::Status));
        let both = Side::of(Scene { lands: true, news: true, ..away });
        assert!(both.shows(Island::Apps) && both.shows(Island::Pill) && !both.shows(Island::Status));
        assert!(Side::Pill.shows(Island::Pill) && Side::Pill.shows(Island::Music) && !Side::Pill.shows(Island::Apps));
    }
}
