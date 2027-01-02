//! A piece of glass together with what is in it. Painting happens only here; everything that
//! moves is handed to the compositor.
use crate::state::{Act, Field, State, Tile, What};
use crate::ui::space::{PAD, SIDE};
use crate::ui::{draw_sprite, Ctx, Drawn, Out, Spot, Sprite, Ui};
use crate::views::{self, bar::SLOT};
use smooth_compose::glass::{fade, go, scale, vanish, zoom};
use smooth_compose::parts::{glide, soft_edges, Caret, Frame, Lens, Light, Marquee, Wave};
use smooth_compose::play;
use smooth_compose::{Gfx, Glass, GlassStyle, Layer, Shape};
use smooth_core::color::Color;
use smooth_core::config::Edge;
use smooth_core::{rect, Rect};
use smooth_motion::{Animated, Motion, Spring};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// What painting needs to know.
pub struct Cx<'a> {
    pub gfx: &'a Rc<Gfx>,
    pub st: &'a State,
    pub motion: Motion,
    pub ctx: Ctx,
    pub scale: f32,
    pub lens: &'a Lens,
}

const TILE: f32 = 480.0;
/// How much an icon grows right under the pointer.
const GROWTH: f32 = 1.4;

pub fn px(r: Rect, k: f32) -> Rect {
    let (x, y) = ((r.x * k).round(), (r.y * k).round());
    rect(x, y, (r.right() * k).round() - x, (r.bottom() * k).round() - y)
}

/// One of the clickable places of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Chrome(usize),
    Body(usize),
}

/// The scrolled part. It is painted in strips, and only the ones near the view exist.
struct Body {
    /// The view and the scroll bar next to it.
    frame: ContainerVisual,
    /// What cuts the list off.
    view: ContainerVisual,
    scroller: ContainerVisual,
    strips: BTreeMap<i32, Layer>,
    hover: Light,
    ring: Option<Light>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    thumb: SpriteVisual,
    /// The pointer is on the scroll bar.
    lit: bool,
    area: Rect,
    /// How tall the page is that it is on.
    whole: f32,
    total: f32,
    /// Where it is or is heading.
    scroll: f32,
    /// Where it can be seen to be, as the compositor moves it.
    seen: Animated,
    out: Out,
}

/// How thick the mark on a scroll bar is, how short it may get, and how far from the ends of the list it stays.
const THUMB: f32 = 3.0;
const SHORTEST: f32 = 24.0;
const END: f32 = 4.0;
/// How tall the mark is next to `view` of `total`, and how far it can go.
fn thumb(view: f32, total: f32) -> (f32, f32) {
    let track = (view - 2.0 * END).max(0.0);
    let h = (track * view / total.max(1.0)).max(SHORTEST).min(track);
    (h, track - h)
}

/// Over how much of it a list fades at an end where it goes on.
const SOFT: f32 = 26.0;

/// How far the light from a click on a whole page goes beyond it: more than a pill grows when it turns into another.
const ROOM: f32 = 400.0;

/// How long it takes a light behind something to come up, and to go out.
fn lighting(cx: &Cx) -> Duration {
    cx.motion.content_in().mul_f32(0.6)
}

impl Body {
    /// `host`: the page it is on, which is `whole` tall.
    fn new(cx: &Cx, glass: &Glass, host: &ContainerVisual, whole: f32, area: Rect, total: f32) -> Result<Body> {
        let c = &cx.gfx.compositor;
        let k = cx.scale;
        let a = px(area, k);
        let (frame, view) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        frame.SetOffset(Vector3 { X: a.x, Y: a.y, Z: 0.0 })?;
        frame.Children()?.InsertAtTop(&view)?;
        view.SetSize(Vector2 { X: a.w, Y: a.h })?;
        view.SetClip(&c.CreateInsetClip()?)?;
        // With nothing below it the list goes along with the end of the glass.
        if whole - area.bottom() <= PAD {
            glass.stretch(&view, host, a.w, a.h, px(rect(0.0, 0.0, 0.0, whole), k).h, 2.0 * SOFT * k)?;
        }
        let scroller = c.CreateContainerVisual()?;
        view.Children()?.InsertAtTop(&scroller)?;
        let hover = Light::new(cx.gfx, (a.w, total * k), cx.st.pal.glow)?;
        scroller.Children()?.InsertAtTop(&hover.visual)?;
        let thumb = c.CreateSpriteVisual()?;
        thumb.SetBrush(&c.CreateColorBrushWithColor(smooth_compose::glass::ui_color(cx.st.pal.faint))?)?;
        thumb.SetOpacity(0.0)?;
        frame.Children()?.InsertAtTop(&thumb)?;
        host.Children()?.InsertAtTop(&frame)?;
        Ok(Body {
            frame,
            view,
            whole,
            lit: false,
            scroller,
            strips: BTreeMap::new(),
            hover,
            ring: None,
            focus: None,
            caret: None,
            thumb,
            area,
            total,
            scroll: 0.0,
            seen: Animated::new(0.0),
            out: Out::default(),
        })
    }
    fn paint(&mut self, cx: &Cx, w: &What, again: bool) -> Result<()> {
        let k = cx.scale;
        let last = ((self.total / TILE).ceil() as i32 - 1).max(0);
        let from = (((self.scroll - TILE * 0.5) / TILE).floor() as i32).clamp(0, last);
        let to = (((self.scroll + self.area.h + TILE * 0.5) / TILE).floor() as i32).clamp(0, last);
        let kids = self.scroller.Children()?;
        self.strips.retain(|i, l| {
            let keep = (from - !again as i32..=to + !again as i32).contains(i);
            if !keep {
                let _ = kids.Remove(&l.visual);
            }
            keep
        });
        for i in from..=to {
            if self.strips.contains_key(&i) && !again {
                continue;
            }
            let y = i as f32 * TILE;
            let h = TILE.min(self.total - y).max(1.0);
            let fresh = !self.strips.contains_key(&i);
            if fresh {
                self.strips.insert(i, cx.gfx.layer()?);
            }
            let l = &self.strips[&i];
            let out = &mut self.out;
            l.paint(self.area.w, h, k, |p| {
                p.inner(rect(0.0, -y, self.area.w, self.total), |p| {
                    let mut ui = Ui::new(p, cx.st, cx.ctx);
                    views::body(&mut ui, w);
                    *out = ui.out;
                })
            })?;
            if fresh {
                let top = (y * k).round();
                l.visual.SetOffset(Vector3 { X: 0.0, Y: top, Z: 0.0 })?;
                if self.limit() > 0.0 {
                    soft_edges(cx.gfx, l, &self.scroller.cast()?, &self.view.cast()?, top, self.total * k, SOFT * k)?;
                }
                kids.InsertAtBottom(&l.visual)?;
            }
        }
        match self.out.ring {
            Some((r, q)) => {
                if self.ring.is_none() {
                    let f = Light::new(cx.gfx, (self.area.w * k, self.total * k), cx.st.pal.track)?;
                    kids.InsertAtTop(&f.visual)?;
                    self.ring = Some(f);
                }
                self.ring.as_ref().unwrap().go(px(r, k), q * k, lighting(cx))?;
            }
            None => {
                if let Some(f) = self.ring.take() {
                    kids.Remove(&f.visual)?;
                }
            }
        }
        match (self.out.caret, &self.caret) {
            (Some(r), Some(c)) => c.place(px(r, k))?,
            (Some(r), None) => {
                let c = Caret::new(cx.gfx, cx.st.pal.accent)?;
                kids.InsertAtTop(&c.visual)?;
                c.place(px(r, k))?;
                self.caret = Some(c);
            }
            (None, _) => {
                if let Some(c) = self.caret.take() {
                    kids.Remove(&c.visual)?;
                }
            }
        }
        Ok(())
    }
    /// Scroll no further than it takes to see all of `r`.
    fn show(&mut self, cx: &Cx, w: &What, r: Rect) -> Result<()> {
        let spring = cx.motion.follow().map(|s| Spring::new(s.omega, 1.0));
        // Clear of the edges, where everything fades. At the top the heading above it comes along.
        const EDGE: f32 = 24.0;
        if r.y < 60.0 {
            self.go(cx, w, 0.0, spring)
        } else if r.y - EDGE < self.scroll {
            self.go(cx, w, r.y - EDGE, spring)
        } else if r.bottom() + EDGE > self.scroll + self.area.h {
            self.go(cx, w, r.bottom() + EDGE - self.area.h, spring)
        } else {
            Ok(())
        }
    }
    fn limit(&self) -> f32 {
        (self.total - self.area.h).max(0.0)
    }
    /// Where the mark is, from the top of the list, and how tall.
    fn thumb(&self) -> (f32, f32) {
        let (h, way) = thumb(self.area.h, self.total);
        (END + way * self.scroll / self.limit().max(1.0), h)
    }
    /// Put the mark where the scrolling has got to. It is beside the list, in the margin of the panel, so that it
    /// covers nothing.
    fn mark(&self, k: f32, spring: Option<Spring>) -> Result<()> {
        let (y, h) = self.thumb();
        self.thumb.SetSize(Vector2 { X: (THUMB * k).round(), Y: h * k })?;
        glide(&self.thumb, ((self.area.w + (SIDE - THUMB) / 2.0) * k).round(), y * k, spring)
    }
    fn go(&mut self, cx: &Cx, w: &What, to: f32, spring: Option<Spring>) -> Result<()> {
        let to = to.clamp(0.0, self.limit());
        if to == self.scroll {
            return Ok(());
        }
        self.scroll = to;
        self.seen.go(Instant::now(), to, spring);
        self.paint(cx, w, false)?;
        glide(&self.scroller, 0.0, -(to * cx.scale).round(), spring)?;
        self.mark(cx.scale, spring)?;
        if self.lit {
            return Ok(());
        }
        // Show for a moment where we are.
        let a = cx.gfx.compositor.CreateScalarKeyFrameAnimation()?;
        for (t, v) in [(0.1, 1.0), (0.6, 1.0), (1.0, 0.0)] {
            a.InsertKeyFrame(t, v)?;
        }
        a.SetDuration(smooth_compose::glass::span(Duration::from_millis(900)))?;
        self.thumb.StartAnimation(h!("Opacity"), &a)
    }
    /// Keep the mark in sight, or let it go.
    fn light(&mut self, cx: &Cx, on: bool) -> Result<()> {
        if std::mem::replace(&mut self.lit, on) == on {
            return Ok(());
        }
        fade(&self.thumb, None, on as u8 as f32, cx.motion.content_in(), Duration::ZERO)
    }
    /// Begin where the page before this one had got to.
    fn resume(&mut self, cx: &Cx, w: &What, at: f32) -> Result<()> {
        self.scroll = at.clamp(0.0, self.limit());
        self.seen.set(self.scroll);
        self.paint(cx, w, false)?;
        glide(&self.scroller, 0.0, -(self.scroll * cx.scale).round(), None)?;
        self.mark(cx.scale, None)
    }
}

/// A sprite on screen. A picture has two parts: the outer one glides to its place and grows under
/// the pointer, the picture inside gives way and hops.
struct Live {
    sprite: Sprite,
    pic: Option<(ContainerVisual, Layer)>,
    dot: Option<Frame>,
}

/// What can happen to a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Poke {
    Down,
    Up,
    /// So many units high.
    Hop(f32),
    Dip,
}
/// How far a hop goes when something opens, and when it only comes to the front.
pub const LEAP: f32 = 15.0;
pub const STEP: f32 = 6.0;

/// One content of the glass. Another panel is a new page fading in; another list under the
/// same chrome keeps this page and cross-fades only the list.
pub struct Page {
    root: ContainerVisual,
    above: ContainerVisual,
    chrome: Layer,
    size: Rect,
    body: Option<Body>,
    hover: Option<Light>,
    ring: Option<Light>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    wave: Option<(Rect, Color, Wave)>,
    marquee: Option<(Rect, String, Marquee)>,
    sprites: HashMap<String, Live>,
    /// On their way out: from where to take them, and when.
    gone: Vec<(ContainerVisual, Visual, Instant)>,
    turned: bool,
    /// Follows the pointer, so it is not told where to be.
    pub held: Option<String>,
    pub out: Out,
}

impl Page {
    fn new(cx: &Cx, glass: &Glass) -> Result<Page> {
        let c = &cx.gfx.compositor;
        let (root, above) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let chrome = cx.gfx.layer()?;
        root.Children()?.InsertAtTop(&chrome.visual)?;
        glass.content.Children()?.InsertAtTop(&root)?;
        glass.above.Children()?.InsertAtTop(&above)?;
        Ok(Page {
            root,
            above,
            chrome,
            size: Rect::default(),
            body: None,
            hover: None,
            ring: None,
            focus: None,
            caret: None,
            wave: None,
            marquee: None,
            sprites: HashMap::new(),
            gone: vec![],
            turned: false,
            held: None,
            out: Out::default(),
        })
    }

    fn drop_part(&self, v: &impl Interface) {
        if let Ok(v) = v.cast::<Visual>() {
            let _ = self.root.Children().and_then(|c| c.Remove(&v));
        }
    }

    /// The list that was there fades out under the new one, then goes.
    fn retire(&mut self, cx: &Cx, old: Body) -> Result<()> {
        let out = cx.motion.content_out();
        fade(&old.frame, None, 0.0, out, Duration::ZERO)?;
        self.gone.push((self.root.clone(), old.frame.cast()?, Instant::now() + out));
        Ok(())
    }

    /// `at`: the glass' target in units of the interface. `swap`: another list under the same
    /// chrome, so the list cross-fades and starts at its top, however alike the two lists are.
    fn paint(&mut self, cx: &Cx, glass: &Glass, w: &What, at: Rect, swap: bool) -> Result<()> {
        let k = cx.scale;
        let p = px(at, k);
        if (p.w, p.h) != (self.size.w, self.size.h) {
            self.size = p;
            glass.pin(&self.root, p.w, p.h)?;
            glass.pin(&self.above, p.w, p.h)?;
            // These are as large as the page.
            for f in [self.hover.take(), self.ring.take()].into_iter().flatten() {
                self.drop_part(&f.visual);
            }
            if let Some(f) = self.focus.take() {
                self.drop_part(&f.visual);
            }
        }
        let mut out = Out::default();
        self.chrome.paint(at.w, at.h, k, |p| {
            let mut ui = Ui::new(p, cx.st, cx.ctx);
            views::draw(&mut ui, w);
            out = ui.out;
        })?;
        self.out = out;
        self.parts(cx)?;
        self.sprites(cx)?;
        match self.out.body {
            Some((area, total)) => {
                if swap || self.body.as_ref().is_none_or(|b| b.area != area || b.total != total || b.whole != at.h) {
                    let was = self.body.take();
                    let mut b = Body::new(cx, glass, &self.root, at.h, area, total)?;
                    if swap {
                        b.scroll = 0.0;
                        b.seen.set(0.0);
                        // Where there was no list it is there at once, or its place would be empty for a moment.
                        if let Some(old) = was {
                            fade(&b.frame, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                            self.retire(cx, old)?;
                        }
                    } else if let Some(old) = was {
                        self.drop_part(&old.frame);
                        b.light(cx, old.lit && b.limit() > 0.0)?;
                        b.scroll = old.scroll.clamp(0.0, b.limit());
                        b.seen.set(b.scroll);
                        glide(&b.scroller, 0.0, -(b.scroll * k).round(), None)?;
                    }
                    // It must be in its place before it is seen for the first time.
                    b.mark(k, None)?;
                    self.body = Some(b);
                }
                self.body.as_mut().unwrap().paint(cx, w, true)?;
            }
            None => {
                if let Some(b) = self.body.take() {
                    if swap {
                        self.retire(cx, b)?;
                    } else {
                        self.drop_part(&b.frame);
                    }
                }
            }
        }
        if swap {
            // Places have new numbers: no frame may stay on the place it had.
            self.hover(cx, glass, None)?;
            self.focus(cx, w, None)?;
        }
        Ok(())
    }

    fn parts(&mut self, cx: &Cx) -> Result<()> {
        let (k, pal, kids) = (cx.scale, &cx.st.pal, self.root.Children()?);
        let area = (self.size.w, self.size.h);
        match self.out.ring {
            Some((r, q)) => {
                if self.ring.is_none() {
                    let f = Light::new(cx.gfx, area, pal.track)?;
                    kids.InsertAtTop(&f.visual)?;
                    self.ring = Some(f);
                }
                self.ring.as_ref().unwrap().go(px(r, k), q * k, lighting(cx))?;
            }
            None => {
                if let Some(f) = self.ring.take() {
                    self.drop_part(&f.visual);
                }
            }
        }
        match self.out.wave {
            Some((r, c)) => {
                let r = px(r, k);
                match &mut self.wave {
                    Some((at, col, w)) if *at == r => {
                        if *col != c {
                            *col = c;
                            w.color(cx.gfx, c)?;
                        }
                    }
                    _ => {
                        if let Some(w) = self.wave.take() {
                            self.drop_part(&w.2.visual);
                        }
                        let w = Wave::new(cx.gfx, r, c)?;
                        kids.InsertAtTop(&w.visual)?;
                        self.wave = Some((r, c, w));
                    }
                }
            }
            None => {
                if let Some(w) = self.wave.take() {
                    self.drop_part(&w.2.visual);
                }
            }
        }
        match self.out.marquee.clone() {
            Some((r, t, s)) => {
                let r = px(r, k);
                if self.marquee.as_ref().is_none_or(|m| m.0 != r || m.1 != t) {
                    if let Some(m) = self.marquee.take() {
                        self.drop_part(&m.2.visual);
                    }
                    let m = Marquee::new(cx.gfx, r, k, &t, s)?;
                    kids.InsertAtTop(&m.visual)?;
                    self.marquee = Some((r, t, m));
                }
            }
            None => {
                if let Some(m) = self.marquee.take() {
                    self.drop_part(&m.2.visual);
                }
            }
        }
        match self.out.caret {
            Some(r) => {
                if self.caret.is_none() {
                    let c = Caret::new(cx.gfx, pal.accent)?;
                    kids.InsertAtTop(&c.visual)?;
                    self.caret = Some(c);
                }
                self.caret.as_ref().unwrap().place(px(r, k))?;
            }
            None => {
                if let Some(c) = self.caret.take() {
                    self.drop_part(&c.visual);
                }
            }
        }
        Ok(())
    }

    /// Match the sprites on screen with the ones the view declared: move, change, add, remove.
    fn sprites(&mut self, cx: &Cx) -> Result<()> {
        let k = cx.scale;
        let kids = self.above.Children()?;
        let list = std::mem::take(&mut self.out.sprites);
        let first = self.sprites.is_empty();
        // The island makes room for what is new before that comes into it.
        let after = cx.motion.popover();
        let mut old = std::mem::take(&mut self.sprites);
        for s in &list {
            let r = px(s.r, k);
            let was = old.remove(&s.key);
            let fresh = was.is_none();
            let mut live = was.unwrap_or(Live { sprite: s.clone(), pic: None, dot: None });
            let q = r.h / 2.0;
            match &s.draw {
                Drawn::Dot(col) => {
                    if live.dot.is_none() {
                        let f = Frame::new(cx.gfx, (self.size.w * 4.0, self.size.h * 2.0), 0.0, *col)?;
                        kids.InsertAtBottom(&f.visual)?;
                        live.dot = Some(f);
                    }
                    let d = live.dot.as_ref().unwrap();
                    if live.sprite.draw != s.draw {
                        d.color(cx.gfx, *col)?;
                    }
                    d.go(r, q, cx.motion.follow(), cx.motion.content_in())?;
                    if fresh && !first {
                        fade(&d.visual, Some(0.0), 1.0, cx.motion.content_in(), after)?;
                    }
                }
                _ => {
                    let changed = live.sprite.draw != s.draw || live.sprite.r.w != s.r.w;
                    if live.pic.is_none() {
                        let (holder, l) = (cx.gfx.compositor.CreateContainerVisual()?, cx.gfx.layer()?);
                        holder.Children()?.InsertAtTop(&l.visual)?;
                        kids.InsertAtTop(&holder)?;
                        live.pic = Some((holder, l));
                    }
                    let (holder, l) = live.pic.as_ref().unwrap();
                    if fresh || changed || l.stale() {
                        // Twice the pixels where the picture may grow.
                        let more = if s.magnify { 2.0 } else { 1.0 };
                        l.paint(s.r.w, s.r.h, k * more, |p| {
                            let a = p.area();
                            draw_sprite(p, &cx.st.pal, &s.draw, a)
                        })?;
                        l.stretch()?;
                        l.visual.SetSize(Vector2 { X: r.w, Y: r.h })?;
                        holder.SetSize(Vector2 { X: r.w, Y: r.h })?;
                    }
                    if fresh {
                        // It stands on the edge of the screen; the mark turns around its middle.
                        let ground = if s.draw == Drawn::Mark { r.h / 2.0 } else { self.ground(cx, r.h) };
                        l.visual.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: ground, Z: 0.0 })?;
                    }
                    if fresh && s.magnify {
                        // It grows upwards on either edge: below it is the mark of an open app, which has to stay visible.
                        holder.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: r.h, Z: 0.0 })?;
                        if cx.st.cfg.bar.magnify && !cx.motion.reduced {
                            cx.lens.attach(&holder.cast()?, 92.0 * k, GROWTH)?;
                        }
                    }
                    if self.held.as_deref() != Some(&s.key) {
                        glide(holder, r.x, r.y, cx.motion.follow().filter(|_| !fresh))?;
                    }
                    if fresh && !first {
                        fade(holder, Some(0.0), 1.0, cx.motion.content_in(), after)?;
                        scale(&l.visual, Some(0.35), 1.0, cx.motion.bounce(), after)?;
                    }
                }
            }
            live.sprite = s.clone();
            self.sprites.insert(s.key.clone(), live);
        }
        // What goes shrinks along with the gap that its neighbours close, so they never run into it.
        let (out, on) = (cx.motion.sinking(), cx.motion.follow());
        for (key, l) in old {
            let r = px(l.sprite.r, k);
            // The mark of an app that stays has no gap to close.
            let stays = ["dot:", "rest:"].iter().find_map(|p| key.strip_prefix(p)).is_some_and(|app| self.sprites.contains_key(app));
            let x = if stays { 0.0 } else { -SLOT / 2.0 * k };
            let v: Visual = match (&l.pic, &l.dot) {
                (Some((holder, l)), _) => {
                    l.visual.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: r.h / 2.0, Z: 0.0 })?;
                    scale(&l.visual, None, 0.0, on, Duration::ZERO)?;
                    glide(holder, r.x + x, r.y, on)?;
                    holder.cast()?
                }
                (_, Some(d)) => {
                    d.go(rect(r.cx() + x - r.h / 2.0, r.y, r.h, r.h), r.h / 2.0, on, out)?;
                    d.visual.cast()?
                }
                _ => continue,
            };
            vanish(&v, out, Duration::ZERO)?;
            self.gone.push((self.above.clone(), v, Instant::now() + out));
        }
        self.out.sprites = list;
        Ok(())
    }
    /// Put a held sprite under the pointer.
    pub fn carry(&self, key: &str, x: f32, k: f32) -> Result<()> {
        if let Some((l, s)) = self.sprites.get(key).and_then(|l| Some((l.pic.as_ref()?, &l.sprite))) {
            glide(&l.0, ((x - s.r.w / 2.0) * k).round(), (s.r.y * k).round(), None)?;
        }
        Ok(())
    }

    /// The side of a picture that is towards the edge of the screen.
    fn ground(&self, cx: &Cx, h: f32) -> f32 {
        if cx.st.cfg.bar.edge == Edge::Bottom {
            h
        } else {
            0.0
        }
    }
    /// Let a picture feel what happened to it.
    pub fn poke(&self, cx: &Cx, key: &str, p: Poke) -> Result<()> {
        let Some((_, l)) = self.sprites.get(key).and_then(|l| l.pic.as_ref()) else { return Ok(()) };
        let up = if cx.st.cfg.bar.edge == Edge::Bottom { cx.scale } else { -cx.scale };
        let v: Visual = l.visual.cast()?;
        match p {
            _ if cx.motion.reduced => Ok(()),
            Poke::Down => scale(&v, None, 0.8, cx.motion.feedback(), Duration::ZERO),
            Poke::Up => scale(&v, None, 1.0, cx.motion.bounce(), Duration::ZERO),
            Poke::Hop(_) if cx.motion.hop().is_zero() => scale(&v, None, 1.0, cx.motion.bounce(), Duration::ZERO),
            // A smaller hop takes less time.
            Poke::Hop(high) => play::hop(&v, high * up, cx.motion.hop().mul_f32((high / LEAP).sqrt().min(1.0))),
            Poke::Dip => play::dip(&v, 7.0 * up, cx.motion.bounce()),
        }
    }
    /// How far the pictures are from their places before they come out.
    fn depth(cx: &Cx) -> f32 {
        if cx.st.cfg.bar.edge == Edge::Bottom {
            30.0 * cx.scale
        } else {
            -30.0 * cx.scale
        }
    }
    /// The pictures come out one after another, starting at the pointer. `x` is where that is on the page.
    /// Unless they are `hidden`, they turn around where they are.
    pub fn emerge(&self, cx: &Cx, x: f32, after: Duration, hidden: bool) -> Result<()> {
        let down = Self::depth(cx);
        for l in self.sprites.values().filter(|l| l.sprite.magnify) {
            let Some((_, p)) = &l.pic else { continue };
            let far = (l.sprite.r.cx() - x).abs();
            let after = after + cx.motion.wave(far * 2.2);
            let on = cx.motion.emerge((1.0 - far / 400.0).max(0.0));
            let fresh = on.filter(|_| hidden);
            go(&p.visual, h!("Offset.Y"), fresh.map(|_| down), 0.0, on, after)?;
            scale(&p.visual, fresh.map(|_| 0.3), 1.0, on, after)?;
        }
        Ok(())
    }
    /// They go back in, together with the island.
    pub fn submerge(&self, cx: &Cx, after: Duration) -> Result<()> {
        for l in self.sprites.values().filter(|l| l.sprite.magnify) {
            let Some((_, p)) = &l.pic else { continue };
            go(&p.visual, h!("Offset.Y"), None, Self::depth(cx), cx.motion.sink(), after)?;
            scale(&p.visual, None, 0.3, cx.motion.sink(), after)?;
        }
        Ok(())
    }
    /// The mark lies on its side while Start is open.
    pub fn turn(&mut self, cx: &Cx, on: bool) -> Result<()> {
        if std::mem::replace(&mut self.turned, on) == on {
            return Ok(());
        }
        match self.sprites.values().find(|l| l.sprite.draw == Drawn::Mark).and_then(|l| l.pic.as_ref()) {
            Some((_, l)) => go(&l.visual, h!("RotationAngleInDegrees"), None, if on { 90.0 } else { 0.0 }, cx.motion.panel(), Duration::ZERO),
            None => Ok(()),
        }
    }

    /// A place gives way under the finger and lights up from there; `None` when it is let go.
    pub fn press(&mut self, cx: &Cx, p: Place, at: Option<(f32, f32)>) -> Result<()> {
        let k = cx.scale;
        let frame = match p {
            Place::Chrome(_) => self.hover.as_ref(),
            Place::Body(_) => self.body.as_ref().map(|b| &b.hover),
        };
        if let Some(f) = frame {
            let (by, on) = if at.is_some() { (2.0 * k, cx.motion.feedback()) } else { (0.0, cx.motion.bounce()) };
            f.squeeze(by, on)?;
        }
        let time = cx.motion.bloom();
        let Some(((x, y), (r, q))) = at.zip(self.spot(p).and_then(|s| Some((s.r, s.glow?)))).filter(|_| !time.is_zero()) else { return Ok(()) };
        let c = cx.st.pal.glow;
        let light = c.alpha((c.a * 3.2).min(0.5));
        // Above what is painted, below what moves.
        let (host, above, x, y): (_, Visual, _, _) = match (p, &self.body) {
            (Place::Body(_), Some(b)) => (b.scroller.clone(), b.hover.visual.cast()?, x - b.area.x, y - b.area.y + b.seen.value(Instant::now())),
            _ => (self.root.clone(), self.chrome.visual.cast()?, x, y),
        };
        // The glass cuts it off.
        let room = if matches!(p, Place::Chrome(_)) && self.whole(r, k) { ROOM * k } else { 0.0 };
        let (r, q) = (px(r, k).inset(-room, -room), if room > 0.0 { 0.0 } else { q * k });
        let v = play::bloom(cx.gfx, r, q, (x * k, y * k), light, time)?;
        host.Children()?.InsertAbove(&v, &above)?;
        self.gone.push((host, v.cast()?, Instant::now() + time));
        Ok(())
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        if let Some(w) = &self.wave {
            let _ = w.2.set(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.wave.is_some()
    }

    /// What is at a point of the page. Later spots lie on top of earlier ones.
    pub fn hit(&self, x: f32, y: f32) -> Option<Place> {
        if let Some(b) = self.body.as_ref().filter(|b| b.area.contains(x, y)) {
            let (bx, by) = (x - b.area.x, y - b.area.y + b.seen.value(Instant::now()));
            return b.out.spots.iter().rposition(|s| s.r.contains(bx, by)).map(Place::Body);
        }
        self.out.spots.iter().rposition(|s| s.r.contains(x, y)).map(Place::Chrome)
    }
    pub fn spot(&self, p: Place) -> Option<&Spot> {
        match p {
            Place::Chrome(i) => self.out.spots.get(i),
            Place::Body(i) => self.body.as_ref()?.out.spots.get(i),
        }
    }
    /// What the cross does that is on the thing at `p`, or is that itself.
    pub fn cross(&self, p: Place) -> Option<Act> {
        match p {
            Place::Chrome(i) => cross(&self.out.spots, i),
            Place::Body(i) => cross(&self.body.as_ref()?.out.spots, i),
        }
    }
    /// Where a spot is on the page, scrolling included.
    pub fn place(&self, p: Place) -> Option<Rect> {
        let r = self.spot(p)?.r;
        Some(match (p, &self.body) {
            (Place::Body(_), Some(b)) => r.offset(b.area.x, b.area.y - b.scroll),
            _ => r,
        })
    }
    /// Whether something in the scrolled part can be seen.
    pub fn in_view(&self, r: Rect) -> bool {
        self.body.as_ref().is_none_or(|b| r.bottom() > b.area.y + 2.0 && r.y < b.area.bottom() - 2.0)
    }
    /// All places in reading order: what is above the scrolled part, the part itself, the rest. The ground
    /// of a tile does nothing but be dragged, so it is not among them.
    pub fn order(&self) -> Vec<Place> {
        let used = |p: &Place| self.spot(*p).is_some_and(|s| s.tile.is_none() || !matches!(s.act, Act::None));
        let chrome = (0..self.out.spots.len()).map(Place::Chrome);
        let Some(b) = &self.body else { return chrome.filter(used).collect() };
        let (top, bottom): (Vec<_>, Vec<_>) = chrome.partition(|p| matches!(p, Place::Chrome(i) if self.out.spots[*i].r.y < b.area.y));
        top.into_iter().chain((0..b.out.spots.len()).map(Place::Body)).chain(bottom).filter(used).collect()
    }
    /// The tiles like this one, in their order, and where they are on the page.
    pub fn tiles(&self, like: &Tile) -> Vec<(Tile, Rect)> {
        let body = self.body.as_ref().map_or(0, |b| b.out.spots.len());
        let mut v: Vec<(Tile, Rect)> = vec![];
        for p in (0..self.out.spots.len()).map(Place::Chrome).chain((0..body).map(Place::Body)) {
            let tile = self.spot(p).and_then(|s| s.tile.as_ref()).filter(|t| t.like(like));
            if let (Some(t), Some(r)) = (tile, self.place(p)) {
                // Its first spot covers all of it.
                if !v.iter().any(|x| x.0 == *t) {
                    v.push((t.clone(), r));
                }
            }
        }
        v
    }
    /// The place of a field's text on the page and the size of its letters.
    pub fn edit(&self, f: Field) -> Option<(Rect, f32)> {
        let find = |o: &Out| o.edits.iter().find(|e| e.0 == f).map(|e| (e.1, e.2));
        find(&self.out).or_else(|| {
            let b = self.body.as_ref()?;
            find(&b.out).map(|(r, s)| (r.offset(b.area.x, b.area.y - b.scroll), s))
        })
    }
    /// The caret on the page, for input methods.
    pub fn caret(&self) -> Option<Rect> {
        self.out.caret.or_else(|| {
            let b = self.body.as_ref()?;
            b.out.caret.map(|r| r.offset(b.area.x, b.area.y - b.scroll))
        })
    }

    /// Is this all of the page? Then it is the glass that is lit, and all of it while it turns into something else.
    fn whole(&self, r: Rect, k: f32) -> bool {
        let r = px(r, k);
        r.w >= self.size.w && r.h >= self.size.h
    }
    pub fn hover(&mut self, cx: &Cx, glass: &Glass, p: Option<Place>) -> Result<()> {
        let k = cx.scale;
        let glow = p.and_then(|p| self.spot(p).and_then(|s| Some((p, s.r, s.glow?))));
        let time = lighting(cx);
        let all = matches!(glow, Some((Place::Chrome(_), r, _)) if self.whole(r, k));
        glass.light(all, time)?;
        let mut done = [false; 2];
        match glow {
            Some((Place::Chrome(_), r, q)) if !all => {
                if self.hover.is_none() {
                    let f = Light::new(cx.gfx, (self.size.w, self.size.h), cx.st.pal.glow)?;
                    self.root.Children()?.InsertAbove(&f.visual, &self.chrome.visual)?;
                    self.hover = Some(f);
                }
                let f = self.hover.as_ref().unwrap();
                f.go(px(r, k), q * k, time)?;
                done[0] = true;
            }
            Some((Place::Body(_), r, q)) => {
                if let Some(b) = &self.body {
                    b.hover.go(px(r, k), q * k, time)?;
                    done[1] = true;
                }
            }
            _ => {}
        }
        if let Some(f) = self.hover.as_ref().filter(|_| !done[0]) {
            f.hide(time)?;
        }
        if let Some(b) = self.body.as_ref().filter(|_| !done[1]) {
            b.hover.hide(time)?;
        }
        Ok(())
    }

    /// The frame that shows where the keyboard is.
    pub fn focus(&mut self, cx: &Cx, w: &What, p: Option<Place>) -> Result<()> {
        if let Some(f) = &self.focus {
            f.hide(Duration::ZERO)?;
        }
        if let Some(f) = self.body.as_ref().and_then(|b| b.focus.as_ref()) {
            f.hide(Duration::ZERO)?;
        }
        let Some((p, r, q)) = p.and_then(|p| self.spot(p).map(|s| (p, s.r, s.glow.unwrap_or(10.0)))) else { return Ok(()) };
        let k = cx.scale;
        let make = |w: f32, h: f32| Frame::new(cx.gfx, (w, h), (2.0 * k).round(), cx.st.pal.text);
        match p {
            Place::Chrome(_) => {
                if self.focus.is_none() {
                    let f = make(self.size.w, self.size.h)?;
                    self.root.Children()?.InsertAtTop(&f.visual)?;
                    self.focus = Some(f);
                }
                self.focus.as_ref().unwrap().go(px(r, k), q * k, None, Duration::ZERO)
            }
            Place::Body(_) => {
                let Some(b) = &mut self.body else { return Ok(()) };
                if b.focus.is_none() {
                    let f = make(b.area.w * k, b.total * k)?;
                    b.scroller.Children()?.InsertAtTop(&f.visual)?;
                    b.focus = Some(f);
                }
                b.focus.as_ref().unwrap().go(px(r, k), q * k, None, Duration::ZERO)?;
                b.show(cx, w, r)
            }
        }
    }

    /// Is the list still on its way? Then other things come under a pointer that rests.
    pub fn moving(&self) -> bool {
        self.body.as_ref().is_some_and(|b| !b.seen.settled(Instant::now()))
    }
    /// Is there more in it than there is room for?
    pub fn scrolls(&self) -> bool {
        self.body.as_ref().is_some_and(|b| b.limit() > 0.0)
    }
    /// Returns whether there was anything to scroll. The pointer may be anywhere on the page.
    pub fn scroll(&mut self, cx: &Cx, w: &What, by: f32) -> Result<bool> {
        let spring = cx.motion.follow().map(|s| Spring::new(s.omega, 1.0));
        match self.body.as_mut().filter(|b| b.limit() > 0.0) {
            Some(b) => b.go(cx, w, b.scroll + by, spring).map(|_| true),
            None => Ok(false),
        }
    }

    /// Is this point of the page on the scroll bar? It has the whole margin next to the list.
    pub fn on_rail(&self, x: f32, y: f32) -> bool {
        self.body.as_ref().is_some_and(|b| b.limit() > 0.0 && rect(b.area.right(), b.area.y, SIDE, b.area.h).contains(x, y))
    }
    /// How far from the upper end of the mark a finger at `y` holds it: in the middle, if it is not on it.
    pub fn hold(&self, y: f32) -> f32 {
        let Some(b) = &self.body else { return 0.0 };
        let (top, h) = b.thumb();
        Some(y - b.area.y - top).filter(|d| (0.0..=h).contains(d)).unwrap_or(h / 2.0)
    }
    /// Scroll until the upper end of the mark is at `y`.
    pub fn scroll_to(&mut self, cx: &Cx, w: &What, y: f32) -> Result<()> {
        let Some(b) = &mut self.body else { return Ok(()) };
        let way = thumb(b.area.h, b.total).1.max(1.0);
        b.go(cx, w, (y - b.area.y - END) / way * b.limit(), None)
    }
    pub fn light(&mut self, cx: &Cx, on: bool) -> Result<()> {
        self.body.as_mut().map_or(Ok(()), |b| b.light(cx, on))
    }

    /// Fades out while it is on its way to the size `to`.
    fn leave(&self, glass: &Glass, to: f32, time: Duration) -> Result<()> {
        for v in [&self.root, &self.above] {
            fade(v, None, 0.0, time, Duration::ZERO)?;
            self.around(v, glass)?;
            zoom(v, None, to, time * 2)?;
        }
        Ok(())
    }
    /// It grows and shrinks around the point the glass does.
    fn around(&self, v: &ContainerVisual, glass: &Glass) -> Result<()> {
        let (ax, ay) = glass.anchor();
        v.SetCenterPoint(Vector3 { X: self.size.w * ax, Y: self.size.h * ay, Z: 0.0 })
    }
    fn remove(&self, glass: &Glass) {
        let _ = glass.content.Children().and_then(|c| c.Remove(&self.root));
        let _ = glass.above.Children().and_then(|c| c.Remove(&self.above));
    }
    fn tick(&mut self, now: Instant) -> Option<Instant> {
        // Touching the compositor without need would wake this thread again, forever.
        self.gone.retain(|(host, v, t)| {
            if now >= *t {
                let _ = host.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        self.gone.iter().map(|g| g.2).min()
    }
}

pub struct Surface {
    pub what: What,
    key: views::Key,
    /// The list under the chrome changed since anyone asked: places have new numbers.
    pub swapped: bool,
    pub glass: Glass,
    pub page: Page,
    old: Vec<(Page, Instant)>,
    /// Where it is or is heading, in units of the interface.
    pub rect: Rect,
}

impl Surface {
    /// `anchor`: the point that stays while the glass grows.
    pub fn new(cx: &Cx, style: &GlassStyle, overlay: (f32, f32), what: &What, r: Rect, anchor: (f32, f32)) -> Result<Surface> {
        let glass = Glass::new(cx.gfx, overlay)?;
        if matches!(what, What::Menu(_)) {
            glass.over()?;
        }
        glass.style(style, &cx.st.pal)?;
        glass.set_anchor(anchor.0, anchor.1)?;
        let mut s = Surface { what: what.clone(), key: views::key(cx.st, cx.ctx, what), swapped: false, page: Page::new(cx, &glass)?, glass, old: vec![], rect: r };
        s.glass.move_to(s.shape(cx, r), None)?;
        s.page.paint(cx, &s.glass, what, r, false)?;
        Ok(s)
    }
    fn shape(&self, cx: &Cx, r: Rect) -> Shape {
        Shape { rect: px(r, cx.scale), radius: views::radius(&self.what, r.h).min(r.w / 2.0) * cx.scale }
    }
    /// Show `what` at `r`. Paints only when `dirty` touches what is shown.
    pub fn update(&mut self, cx: &Cx, what: &What, r: Rect, dirty: u32, spring: Option<Spring>) -> Result<()> {
        let key = views::key(cx.st, cx.ctx, what);
        let mut change = views::change(&self.key, &key);
        let other = self.what != *what;
        if change == views::Change::InPlace && other {
            change = views::Change::Page;
        }
        self.what = what.clone();
        let sized = (px(r, cx.scale).w, px(r, cx.scale).h) != (self.page.size.w, self.page.size.h);
        if change == views::Change::Content {
            // The chrome is painted again where it stands; only the list cross-fades.
            self.key = key;
            self.swapped = true;
            self.page.paint(cx, &self.glass, what, r, true)?;
        } else if change == views::Change::Page {
            self.key = key;
            let mut next = Page::new(cx, &self.glass)?;
            next.paint(cx, &self.glass, what, r, false)?;
            // One turns into the other: both take part in the change of the glass, the more the larger that is, and the old
            // one can be seen for as long.
            let (change, larger) = turns(self.rect.h, r.h);
            let (out, into) = (cx.motion.content_out().mul_f32(1.0 + change), cx.motion.content_in().mul_f32(1.0 + change));
            let was = std::mem::replace(&mut self.page, next);
            self.glass.light(false, lighting(cx))?;
            if !into.is_zero() {
                for v in [&self.page.root, &self.page.above] {
                    fade(v, Some(0.0), 1.0, into, out.mul_f32(0.5))?;
                    self.page.around(v, &self.glass)?;
                    zoom(v, Some(1.0 - larger), 1.0, into * 3)?;
                }
            }
            was.leave(&self.glass, 1.0 + larger, out)?;
            self.old.push((was, Instant::now() + out));
        } else if sized || other || dirty & views::topics(what) != 0 {
            self.page.paint(cx, &self.glass, what, r, false)?;
        }
        self.rect = r;
        self.glass.move_to(self.shape(cx, r), spring)
    }
    /// Colours or sizes changed: start over, without a transition.
    pub fn redo(&mut self, cx: &Cx, style: &GlassStyle) -> Result<()> {
        self.glass.style(style, &cx.st.pal)?;
        for (p, _) in self.old.drain(..) {
            p.remove(&self.glass);
        }
        let mut next = Page::new(cx, &self.glass)?;
        next.paint(cx, &self.glass, &self.what, self.rect, false)?;
        if let (Some(b), Some(old)) = (&mut next.body, &self.page.body) {
            b.resume(cx, &self.what, old.scroll)?;
        }
        std::mem::replace(&mut self.page, next).remove(&self.glass);
        self.glass.light(false, Duration::ZERO)
    }
    /// A point of the overlay as a point of the page, if it is on this glass.
    pub fn local(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        self.rect.contains(x, y).then_some((x - self.rect.x, y - self.rect.y))
    }
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let glass = &self.glass;
        self.old.retain(|(p, t)| {
            if now >= *t {
                p.remove(glass);
            }
            now < *t
        });
        let a = self.glass.tick(now).ok().flatten();
        let b = self.page.tick(now);
        self.old.iter().map(|o| o.1).chain(a).chain(b).min()
    }
}

/// What a glass that goes from one height to another does to what is on it: how much of a change that is, from 0 to 1, and by
/// how much things get larger, or smaller where it is less than nothing.
fn turns(from: f32, to: f32) -> (f32, f32) {
    let change = 1.0 - from.min(to) / from.max(to).max(1.0);
    (change, change * if to >= from { 0.2 } else { -0.2 })
}
#[test]
fn what_is_on_the_glass_changes_with_it() {
    let (open, close, next) = (turns(40.0, 500.0), turns(500.0, 40.0), turns(480.0, 400.0));
    assert!(open.1 > 0.15 && close == (open.0, -open.1));
    assert!(next.1 < 0.0 && next.1 > -0.05, "from one page of a panel to another it is hardly seen");
    assert_eq!(turns(40.0, 40.0), (0.0, 0.0));
}
#[test]
fn the_mark_of_a_scroll_bar_stays_beside_its_list() {
    let (h, way) = thumb(400.0, 800.0);
    assert_eq!((h, h + way), (196.0, 392.0));
    assert_eq!(thumb(400.0, 1e6).0, SHORTEST);
    assert_eq!(thumb(20.0, 1e6), (12.0, 0.0), "a list lower than the mark");
}
/// What the compositor needs on a thread of its own.
#[cfg(test)]
fn queue() -> windows::System::DispatcherQueueController {
    use windows::Win32::System::WinRT::*;
    unsafe {
        let _ = RoInitialize(RO_INIT_SINGLETHREADED);
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA }).unwrap()
    }
}
#[test]
fn windows_takes_what_makes_pieces_run_together() {
    let _queue = queue();
    let gfx = Gfx::new().unwrap();
    let st = State::new(Default::default(), smooth_platform::util::SystemLook::default());
    let g = smooth_compose::Goo::new(&gfx, (800.0, 600.0), 4.0).unwrap();
    let style = GlassStyle::new(&gfx, smooth_compose::Backdrop::Solid, 1.0, 1.0).unwrap();
    g.style(&style, &st.pal).unwrap();
    let piece = |r: Rect| {
        use smooth_compose::{play::Carrier, Shape};
        let glass = Glass::new(&gfx, (800.0, 600.0)).unwrap();
        glass.style(&style, &st.pal).unwrap();
        glass.move_to(Shape { rect: r, radius: 20.0 }, None).unwrap();
        let carrier = Carrier::new(&gfx, &glass).unwrap();
        g.join(&glass, &carrier).unwrap();
        (glass, carrier)
    };
    use smooth_compose::join::{join, Way};
    let pill = piece(rect(100.0, 8.0, 230.0, 40.0));
    pill.0.light(true, Duration::from_millis(90)).unwrap();
    for r in [rect(30.0, 56.0, 370.0, 60.0), rect(338.0, 8.0, 40.0, 40.0)] {
        let guest = piece(r);
        for way in [Way::Out, Way::In] {
            assert!(!join(way, (&pill.0, &pill.1), (&guest.0, &guest.1), Motion::default(), 1.0, false).unwrap().is_zero());
        }
    }
    // Another look at the same glass keeps its rim.
    pill.0.style(&style, &st.pal).unwrap();
    assert!(g.flow(rect(0.0, 0.0, 400.0, 200.0), std::time::Duration::from_millis(600), 5.4).unwrap());
}
#[test]
fn a_list_goes_along_with_the_end_of_its_glass() {
    let _queue = queue();
    let gfx = Gfx::new().unwrap();
    let st = State::new(Default::default(), smooth_platform::util::SystemLook::default());
    let (style, lens) = (GlassStyle::new(&gfx, smooth_compose::Backdrop::Solid, 1.0, 1.0).unwrap(), Lens::new(&gfx).unwrap());
    let cx = Cx { gfx: &gfx, st: &st, motion: Motion::default(), ctx: Ctx { apps: 0, main: None, monitor: 0, w: 1920.0, h: 1080.0 }, scale: 1.5, lens: &lens };
    // Windows refuses a formula it does not understand, and then the panel would not open.
    let what = What::Settings(crate::state::Page::Look);
    let mut s = Surface::new(&cx, &style, (2880.0, 1620.0), &what, rect(100.0, 100.0, 880.0, 300.0), (0.5, 0.0)).unwrap();
    let b = s.page.body.as_ref().unwrap();
    assert!(b.limit() > 0.0 && b.whole - b.area.bottom() <= PAD, "{:?} of {}", b.area, b.whole);
    s.update(&cx, &what, rect(100.0, 100.0, 880.0, 420.0), 0, cx.motion.panel()).unwrap();
    assert_eq!(s.page.body.as_ref().unwrap().whole, 420.0);
}

fn cross(spots: &[Spot], i: usize) -> Option<Act> {
    let r = spots.get(i)?.r;
    let away = |a: &Act| matches!(a, Act::CloseWindow(_) | Act::NoteDismiss(_) | Act::NotesDismiss(_) | Act::StashDelete(_) | Act::ActivityEnd(_) | Act::TimerStop(_));
    spots.iter().find(|s| away(&s.act) && r.contains(s.r.cx(), s.r.cy())).map(|s| s.act.clone())
}

#[test]
fn a_cross_is_for_the_row_it_is_on() {
    let spot = |r: Rect, act: Act| Spot {
        r,
        act,
        alt: Act::None,
        label: String::new(),
        detail: String::new(),
        role: crate::ui::Role::Button,
        glow: None,
        value: 0.0,
        tip: None,
        parts: vec![],
        drag: None,
        tile: None,
        take: None,
        pic: None,
    };
    let row = |y: f32, id: u64| [spot(rect(0.0, y, 400.0, 44.0), Act::StashCopy(id)), spot(rect(300.0, y + 6.0, 32.0, 32.0), Act::None), spot(rect(368.0, y + 6.0, 32.0, 32.0), Act::StashDelete(id))];
    let spots: Vec<_> = row(0.0, 1).into_iter().chain(row(48.0, 2)).collect();
    let gone = |i: usize| if let Some(Act::StashDelete(id)) = cross(&spots, i) { Some(id) } else { None };
    // Another button on the row is not the row.
    assert_eq!([0, 1, 2, 3, 4, 5, 6].map(gone), [Some(1), None, Some(1), Some(2), None, Some(2), None]);
}
