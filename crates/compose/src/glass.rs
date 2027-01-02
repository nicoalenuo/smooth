//! A piece of glass: backdrop, tint, rim, shadow and content that all follow one shape.
//!
//! The shape is five numbers in one property set. Springs run on those numbers inside the
//! compositor, and everything else is an expression of them, so no part can lag behind another.
use crate::effect::Effect;
use crate::gfx::Gfx;
use crate::join::Side;
use smooth_motion::{Animated, Flow, Spring};
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::{IReference, PropertyValue, TimeSpan};
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub fn ui_color(c: Color) -> windows::UI::Color {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    windows::UI::Color { A: q(c.a), R: q(c.r), G: q(c.g), B: q(c.b) }
}
pub fn single(v: f32) -> Result<IReference<f32>> {
    PropertyValue::CreateSingle(v)?.cast()
}
pub fn span(d: Duration) -> TimeSpan {
    TimeSpan { Duration: (d.as_nanos() / 100) as i64 }
}

/// How the glass is made; shared by all pieces on one screen.
#[derive(Clone)]
pub enum Backdrop {
    /// What is behind the window, blurred live by the compositor.
    Live,
    /// The wallpaper, blurred once. Placed at the origin of the overlay.
    Wallpaper(CompositionBrush),
    Solid,
}

pub struct GlassStyle {
    pub backdrop: Backdrop,
    pub shadow: CompositionNineGridBrush,
    pub shadow_reach: f32,
}
/// How far below the glass its shadow is, as a share of how far it reaches.
const BELOW: f32 = 0.25;

impl GlassStyle {
    pub fn new(gfx: &Rc<Gfx>, backdrop: Backdrop, scale: f32, strength: f32) -> Result<GlassStyle> {
        let (reach, corner) = ((20.0 * scale).round(), (22.0 * scale).round());
        let inset = reach + corner;
        let n = (inset * 2.0) as u32 + 2;
        let px = shadow_pixels(n, reach, corner, strength);
        let layer = gfx.layer()?;
        layer.paint(n as f32, n as f32, 1.0, |p| p.raw(n, n, &px))?;
        layer.stretch()?;
        let nine = gfx.compositor.CreateNineGridBrush()?;
        nine.SetInsets(inset)?;
        nine.SetSource(layer.brush())?;
        Ok(GlassStyle { backdrop, shadow: nine, shadow_reach: reach })
    }
}

fn shadow_pixels(n: u32, reach: f32, corner: f32, strength: f32) -> Vec<u8> {
    let half = n as f32 / 2.0;
    let edge = half - reach;
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let (px, py) = ((x as f32 + 0.5 - half).abs(), (y as f32 + 0.5 - half).abs());
            let (qx, qy) = (px - edge + corner, py - edge + corner);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - corner;
            // A wide soft fall-off plus a tight contact shadow.
            let soft = (1.0 - (d / reach + 0.12).clamp(0.0, 1.0)).powi(3) * 0.45;
            let tight = (1.0 - (d / (reach * 0.22)).clamp(0.0, 1.0)).powi(2) * 0.30;
            let a = ((soft + tight) * strength).clamp(0.0, 1.0);
            out.extend_from_slice(&[0, 0, 0, (a * 255.0).round() as u8]);
        }
    }
    out
}

/// Where a piece of glass is, in physical pixels of its overlay. `ax`/`ay` say which point of it
/// stays put while it grows: `(0.5, 1.0)` is the middle of the bottom edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub rect: Rect,
    pub radius: f32,
}

pub struct Glass {
    gfx: Rc<Gfx>,
    pub root: ContainerVisual,
    props: CompositionPropertySet,
    backdrop: SpriteVisual,
    tint: SpriteVisual,
    /// Light all over it, while the pointer is on it and it is one single button.
    light: SpriteVisual,
    glow: CompositionLinearGradientBrush,
    shadow: SpriteVisual,
    rim: ShapeVisual,
    /// Clipped to the shape; its origin is the overlay's origin.
    pub content: ContainerVisual,
    /// Not clipped; its origin is the overlay's origin too.
    pub above: ContainerVisual,
    anchor: Cell<(f32, f32)>,
    values: RefCell<[Animated; 5]>,
    visible: Cell<bool>,
    pressed: Cell<bool>,
    lifted: Cell<f32>,
    fade_until: Cell<Option<Instant>>,
    /// Where it popped up from, seen from its resting point.
    origin: Cell<(f32, f32)>,
    /// Blurs what other glass of the same window shows underneath.
    frost: RefCell<Option<SpriteVisual>>,
    even: Cell<bool>,
    lit: Cell<bool>,
}
/// How much of its color an even rim has: as much as one that gets fainter from top to bottom has on average.
pub(crate) const MEAN: f32 = 0.6;

const NAMES: [&HSTRING; 5] = [h!("px"), h!("py"), h!("w"), h!("h"), h!("r")];
/// How far each side is out of its place for a moment, see `join`: left, top, right, bottom.
const OUT: [&HSTRING; 4] = [h!("ol"), h!("ot"), h!("or"), h!("ob")];
/// Where the glass is on the screen, in the words of the compositor. What is on it does not follow `OUT`.
const LEFT: &str = "(g.px - g.w * g.ax - g.ol)";
const TOP: &str = "(g.py - g.h * g.ay - g.ot)";
const WIDE: &str = "Max(g.w + g.ol + g.or, 0)";
const TALL: &str = "Max(g.h + g.ot + g.ob, 0)";
/// What is round at its ends stays that.
const ROUND: &str = "(g.r > g.h / 2 - 1 ? Max(g.h + g.ot + g.ob, 0) / 2 : Min(g.r, Max(g.h + g.ot + g.ob, 0) / 2))";

impl Glass {
    pub fn new(gfx: &Rc<Gfx>, overlay: (f32, f32)) -> Result<Glass> {
        let c = &gfx.compositor;
        let props = c.CreatePropertySet()?;
        for n in NAMES.iter().chain(&OUT).chain(&[h!("ax"), h!("ay")]) {
            props.InsertScalar(n, 0.0)?;
        }
        let expr = |e: &HSTRING| about(c, &props, e);
        let pos3 = expr(&corner())?;
        let size = expr(&extent())?;
        let geo = outline(c, &props)?;

        let root = c.CreateContainerVisual()?;
        let shadow = c.CreateSpriteVisual()?;
        let body = c.CreateContainerVisual()?;
        body.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        body.SetClip(&c.CreateGeometricClipWithGeometry(&geo)?)?;
        let (backdrop, tint) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        for v in [&backdrop, &tint] {
            v.StartAnimation(h!("Offset"), &pos3)?;
            v.StartAnimation(h!("Size"), &size)?;
            body.Children()?.InsertAtTop(v)?;
        }
        let (light, glow) = (c.CreateSpriteVisual()?, c.CreateLinearGradientBrush()?);
        light.StartAnimation(h!("Offset"), &pos3)?;
        light.StartAnimation(h!("Size"), &size)?;
        light.SetOpacity(0.0)?;
        light.SetBrush(&glow)?;
        // Its two ends, and from where on it is as bright as it gets.
        for at in [0.0, 0.5, 0.5, 1.0] {
            glow.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(Color::WHITE.alpha(0.0)))?)?;
        }
        body.Children()?.InsertAtTop(&light)?;
        let content = c.CreateContainerVisual()?;
        body.Children()?.InsertAtTop(&content)?;
        let above = c.CreateContainerVisual()?;

        let rim = c.CreateShapeVisual()?;
        rim.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        let line = c.CreateRoundedRectangleGeometry()?;
        line.StartAnimation(h!("Offset"), &expr(&HSTRING::from(format!("Vector2({LEFT} + 0.5, {TOP} + 0.5)")))?)?;
        line.StartAnimation(h!("Size"), &expr(&HSTRING::from(format!("Vector2(Max({WIDE} - 1, 0), Max({TALL} - 1, 0))")))?)?;
        line.StartAnimation(h!("CornerRadius"), &expr(&HSTRING::from(format!("Vector2({ROUND} - 0.5, {ROUND} - 0.5)")))?)?;
        let shape = c.CreateSpriteShapeWithGeometry(&line)?;
        shape.SetStrokeThickness(1.0)?;
        rim.Shapes()?.Append(&shape)?;

        let kids = root.Children()?;
        kids.InsertAtTop(&shadow)?;
        kids.InsertAtTop(&body)?;
        kids.InsertAtTop(&rim)?;
        kids.InsertAtTop(&above)?;
        root.SetIsVisible(false)?;
        Ok(Glass {
            gfx: gfx.clone(),
            root,
            props,
            backdrop,
            tint,
            light,
            glow,
            shadow,
            rim,
            content,
            above,
            anchor: Cell::new((0.0, 0.0)),
            values: RefCell::new([Animated::new(0.0); 5]),
            visible: Cell::new(false),
            pressed: Cell::new(false),
            lifted: Cell::new(0.0),
            fade_until: Cell::new(None),
            origin: Cell::new((0.0, 0.0)),
            frost: RefCell::new(None),
            even: Cell::new(false),
            lit: Cell::new(false),
        })
    }

    /// From now on its rim is as bright at the bottom as at the top, as one around several pieces has to be.
    pub(crate) fn even(&self) -> Result<()> {
        self.even.set(true);
        let brush = self.rim.Shapes()?.GetAt(0)?.cast::<CompositionSpriteShape>()?.StrokeBrush()?;
        let stops = brush.cast::<CompositionGradientBrush>()?.ColorStops()?;
        let (first, last) = (stops.GetAt(0)?, stops.GetAt(1)?);
        let c = first.Color()?;
        let c = windows::UI::Color { A: (c.A as f32 * MEAN).round() as u8, ..c };
        first.SetColor(c)?;
        last.SetColor(c)
    }
    /// For glass that lies on other glass. The live backdrop only knows what is behind the window, so
    /// without this the text underneath would shine through. Call it before `style`.
    pub fn over(&self) -> Result<()> {
        let v = self.gfx.compositor.CreateSpriteVisual()?;
        v.StartAnimation(h!("Offset"), &self.expr(&corner())?)?;
        v.StartAnimation(h!("Size"), &self.expr(&extent())?)?;
        self.backdrop.Parent()?.Children()?.InsertAbove(&v, &self.backdrop)?;
        self.frost.replace(Some(v));
        Ok(())
    }
    /// A formula in which `g` is the shape.
    fn expr(&self, e: &HSTRING) -> Result<ExpressionAnimation> {
        about(&self.gfx.compositor, &self.props, e)
    }
    /// Its shape, once more, which follows it.
    pub(crate) fn outline(&self) -> Result<CompositionRoundedRectangleGeometry> {
        outline(&self.gfx.compositor, &self.props)
    }

    /// All that is glass of it, without what is on it and without its shadow.
    pub(crate) fn body(&self) -> Result<[Visual; 3]> {
        Ok([self.backdrop.cast()?, self.tint.cast()?, self.rim.cast()?])
    }
    pub(crate) fn shadow(&self) -> &SpriteVisual {
        &self.shadow
    }

    pub fn style(&self, s: &GlassStyle, p: &Palette) -> Result<()> {
        let c = &self.gfx.compositor;
        match &s.backdrop {
            Backdrop::Live => {
                if let Ok(behind) = c.CreateHostBackdropBrush() {
                    // Raw blur washes colours out; put some life back.
                    let src = CompositionEffectSourceParameter::Create(h!("behind"))?;
                    let fx = Effect::saturation(src.cast::<IGraphicsEffectSource>()?, p.vivid());
                    let brush = c.CreateEffectFactory(&fx)?.CreateBrush()?;
                    brush.SetSourceParameter(h!("behind"), &behind)?;
                    self.backdrop.SetBrush(&brush)?;
                } else {
                    self.backdrop.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.solid))?)?;
                }
            }
            Backdrop::Wallpaper(b) => self.backdrop.SetBrush(b)?,
            Backdrop::Solid => self.backdrop.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.solid))?)?,
        }
        if let Some(f) = &*self.frost.borrow() {
            let live = matches!(s.backdrop, Backdrop::Live);
            if live {
                let src = CompositionEffectSourceParameter::Create(h!("below"))?;
                let brush = c.CreateEffectFactory(&Effect::blur(src.cast::<IGraphicsEffectSource>()?, s.shadow_reach * 0.6))?.CreateBrush()?;
                brush.SetSourceParameter(h!("below"), &c.CreateBackdropBrush()?)?;
                f.SetBrush(&brush)?;
            }
            f.SetIsVisible(live)?;
        }
        // The wallpaper is drawn as if the sprite were the whole screen.
        let expr = |e: &HSTRING| self.expr(e);
        if let Backdrop::Wallpaper(_) = s.backdrop {
            self.backdrop.StopAnimation(h!("Offset"))?;
            self.backdrop.StopAnimation(h!("Size"))?;
            self.backdrop.SetOffset(Vector3::default())?;
            self.backdrop.SetSize(self.rim.Size()?)?;
        } else {
            self.backdrop.StartAnimation(h!("Offset"), &expr(&corner())?)?;
            self.backdrop.StartAnimation(h!("Size"), &expr(&extent())?)?;
        }
        self.tint.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.tint))?)?;
        for s in self.glow.ColorStops()? {
            s.StopAnimation(h!("Color"))?;
            s.SetColor(ui_color(p.glow))?;
        }

        let rim = c.CreateLinearGradientBrush()?;
        rim.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        rim.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        rim.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, ui_color(p.rim))?)?;
        rim.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(1.0, ui_color(p.rim.alpha(p.rim.a * 0.3)))?)?;
        self.rim.Shapes()?.GetAt(0)?.cast::<CompositionSpriteShape>()?.SetStrokeBrush(&rim)?;
        if self.even.get() {
            self.even()?;
        }

        self.shadow.SetBrush(&s.shadow)?;
        let r = s.shadow_reach;
        self.shadow.StartAnimation(h!("Offset"), &expr(&HSTRING::from(format!("Vector3({LEFT} - {r}, {TOP} - {r} + {}, 0)", (r * BELOW).round())))?)?;
        self.shadow.StartAnimation(h!("Size"), &expr(&HSTRING::from(format!("Vector2({WIDE} + {}, {TALL} + {})", r * 2.0, r * 2.0)))?)
    }

    pub fn resize_overlay(&self, w: f32, h: f32) -> Result<()> {
        let s = Vector2 { X: w, Y: h };
        self.rim.SetSize(s)?;
        self.content.Parent()?.cast::<Visual>()?.SetSize(s)
    }

    /// Tie content of size `w`×`h` to the resting point: while the glass grows from its bottom
    /// edge the content stays on that edge and is only uncovered.
    pub fn pin(&self, v: &ContainerVisual, w: f32, h: f32) -> Result<()> {
        v.SetSize(Vector2 { X: w, Y: h })?;
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(g.px - {w} * g.ax, g.py - {h} * g.ay, 0)")))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("Offset"), &x)
    }

    /// Let `view`, which is the lowest thing on a pinned `page` that is `whole` tall, always end as far from the end of the glass
    /// as it does at rest: `h` pixels tall then, and more or less while the glass swings or the page is not at its full size.
    pub fn stretch(&self, view: &ContainerVisual, page: &ContainerVisual, w: f32, h: f32, whole: f32, least: f32) -> Result<()> {
        let x = self.expr(&HSTRING::from(format!("Vector2({w}, Max({h} + (g.h / Max(p.Scale.Y, 0.1) - {whole}) * (1 - g.ay), {least}))")))?;
        x.SetReferenceParameter(h!("p"), page)?;
        view.StartAnimation(h!("Size"), &x)
    }

    fn numbers(&self, s: Shape) -> [f32; 5] {
        let (ax, ay) = self.anchor.get();
        [s.rect.x + s.rect.w * ax, s.rect.y + s.rect.h * ay, s.rect.w, s.rect.h, s.radius]
    }

    /// Change the resting point without moving anything.
    pub fn set_anchor(&self, ax: f32, ay: f32) -> Result<()> {
        if self.anchor.get() == (ax, ay) {
            return Ok(());
        }
        let now = Instant::now();
        let shape = self.shape(now);
        self.anchor.set((ax, ay));
        self.props.InsertScalar(h!("ax"), ax)?;
        self.props.InsertScalar(h!("ay"), ay)?;
        self.move_to(shape, None)
    }

    /// Head for a shape, like a drop: how tall it is follows its sides. `None` jumps there.
    pub fn move_to(&self, s: Shape, spring: Option<Spring>) -> Result<()> {
        let now = Instant::now();
        let target = self.numbers(s);
        let mut vals = self.values.borrow_mut();
        let taller = target[3] - vals[3].target();
        for (i, a) in vals.iter_mut().enumerate() {
            if a.target() == target[i] && (spring.is_some() || a.settled(now)) {
                continue;
            }
            let spring = if matches!(i, 1 | 3) { spring.map(|s| s.down(taller > 0.0)) } else { spring };
            drive(&self.gfx.compositor, &self.props, NAMES[i], a, target[i], spring, now)?;
        }
        Ok(())
    }
    /// Head for a shape with every part at its own pace, as what goes into something else or comes out of it, that way or `sideways`.
    pub(crate) fn flow_to(&self, s: Shape, by: Flow, sideways: bool) -> Result<()> {
        let now = Instant::now();
        let paces = if sideways { [by.near, by.sides, by.tall, by.sides, by.sides] } else { [by.sides, by.near, by.sides, by.tall, by.sides] };
        let (target, mut vals) = (self.numbers(s), self.values.borrow_mut());
        for (i, a) in vals.iter_mut().enumerate() {
            drive(&self.gfx.compositor, &self.props, NAMES[i], a, target[i], Some(paces[i]), now)?;
        }
        Ok(())
    }
    /// Let its sides, in the order of `OUT`, go out of their places and come back. Each step is a part of the time and a distance.
    pub(crate) fn bulge(&self, sides: [Vec<(f32, f32)>; 4], after: Duration, time: Duration) -> Result<()> {
        let c = &self.gfx.compositor;
        let sway = c.CreateCubicBezierEasingFunction(Vector2 { X: 0.35, Y: 0.0 }, Vector2 { X: 0.4, Y: 1.0 })?;
        for (name, steps) in OUT.iter().zip(sides) {
            let a = c.CreateScalarKeyFrameAnimation()?;
            steps.iter().try_for_each(|(t, v)| a.InsertKeyFrameWithEasingFunction(*t, *v, &sway))?;
            a.SetDuration(span(time))?;
            a.SetDelayTime(span(after))?;
            self.props.StartAnimation(name, &a)?;
        }
        Ok(())
    }
    /// What is on it gets larger for a moment too, and less so the larger it is.
    pub(crate) fn swell(&self, on: Spring, after: Duration, k: f32) -> Result<()> {
        let r = self.target().rect;
        self.root.SetCenterPoint(Vector3 { X: r.cx(), Y: r.cy(), Z: 0.0 })?;
        for n in SIDES {
            let a = self.gfx.compositor.CreateSpringScalarAnimation()?;
            a.SetDampingRatio(on.zeta)?;
            a.SetPeriod(span(on.period()))?;
            a.SetInitialValue(&single(1.0)?)?;
            a.SetFinalValue(&single(1.0)?)?;
            a.SetInitialVelocity(0.06 * on.omega * (40.0 * k / r.h.max(1.0)).min(1.0))?;
            a.SetDelayTime(span(after))?;
            self.root.StartAnimation(n, &a)?;
        }
        Ok(())
    }
    /// Light it up, or no longer.
    pub fn light(&self, on: bool, time: Duration) -> Result<()> {
        if self.lit.replace(on) == on {
            return Ok(());
        }
        fade(&self.light, None, if on { 1.0 } else { 0.0 }, time, Duration::ZERO)
    }
    /// Let its light end softly within `far` of a side for a while, as another piece that has none runs together with it there.
    pub(crate) fn dim(&self, side: Side, far: f32, after: Duration, time: Duration) -> Result<()> {
        let c = &self.gfx.compositor;
        let r = self.target().rect;
        let last = matches!(side, Side::Right | Side::Bottom);
        // There may be one on either side of it, but not both above and below.
        let (to, from, until) = if side.sideways() {
            let part = (far / r.w.max(1.0)).min(0.5);
            (Vector2 { X: 1.0, Y: 0.0 }, part, 1.0 - part)
        } else {
            let part = (far / r.h.max(1.0)).min(1.0);
            let at = if last { 1.0 - part } else { part };
            (Vector2 { X: 0.0, Y: 1.0 }, at, at)
        };
        self.glow.SetStartPoint(Vector2::default())?;
        self.glow.SetEndPoint(to)?;
        let stops = self.glow.ColorStops()?;
        stops.GetAt(1)?.SetOffset(from)?;
        stops.GetAt(2)?.SetOffset(until)?;
        // The ones in between always have the whole color.
        let full = stops.GetAt(1)?.Color()?;
        let a = c.CreateColorKeyFrameAnimation()?;
        for (t, col) in [(0.12, windows::UI::Color { A: 0, ..full }), (0.55, windows::UI::Color { A: 0, ..full }), (1.0, full)] {
            a.InsertKeyFrame(t, col)?;
        }
        a.SetDuration(span(time))?;
        a.SetDelayTime(span(after))?;
        stops.GetAt(if last { 3 } else { 0 })?.StartAnimation(h!("Color"), &a)
    }
    /// Where it is on screen right now.
    pub fn shape(&self, now: Instant) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].value(now));
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    pub fn target(&self) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].target());
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    pub fn settled(&self, now: Instant) -> bool {
        self.values.borrow().iter().all(|v| v.settled(now))
    }
    pub fn visible(&self) -> bool {
        self.visible.get()
    }
    pub fn show(&self) -> Result<()> {
        self.visible.set(true);
        self.fade_until.set(None);
        self.root.SetIsVisible(true)?;
        fade(&self.root, None, 1.0, Duration::ZERO, Duration::ZERO)?;
        scale(&self.root, None, 1.0, None, Duration::ZERO)
    }
    pub fn hide(&self) -> Result<()> {
        self.visible.set(false);
        self.fade_until.set(None);
        self.root.SetIsVisible(false)
    }
    /// Give way a little under the finger.
    pub fn press(&self, down: bool, on: Option<Spring>) -> Result<()> {
        if self.pressed.replace(down) == down {
            return Ok(());
        }
        let r = self.target().rect;
        self.root.SetCenterPoint(Vector3 { X: r.cx(), Y: r.cy(), Z: 0.0 })?;
        scale(&self.root, None, if down { 0.955 } else { 1.0 }, on, Duration::ZERO)
    }
    /// Rise towards the pointer by `dy` pixels; 0 to lie down again.
    pub fn lift(&self, dy: f32, on: Option<Spring>) -> Result<()> {
        if self.lifted.replace(dy) == dy {
            return Ok(());
        }
        go(&self.root, h!("Offset.Y"), None, dy, on, Duration::ZERO)
    }
    /// How far it has risen towards the pointer, or is about to.
    pub fn lifted(&self) -> f32 {
        self.lifted.get()
    }
    /// The point that stays while the glass grows, for expressions about it.
    pub(crate) fn rest(&self, v: &Visual) -> Result<()> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(h!("Vector3(g.px, g.py, 0)"))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("CenterPoint"), &x)
    }
    pub fn anchor(&self) -> (f32, f32) {
        self.anchor.get()
    }
    /// Fade and scale in from the point nearest its owner.
    pub fn pop_in(&self, from: (f32, f32), time: Duration) -> Result<()> {
        self.show()?;
        let (x, y) = self.resting();
        self.origin.set((from.0 - x, from.1 - y));
        if time.is_zero() {
            return Ok(());
        }
        self.root.SetCenterPoint(Vector3 { X: from.0, Y: from.1, Z: 0.0 })?;
        fade(&self.root, Some(0.0), 1.0, time, Duration::ZERO)?;
        zoom(&self.root, Some(0.93), 1.0, time)
    }
    fn resting(&self) -> (f32, f32) {
        let v = self.values.borrow();
        (v[0].target(), v[1].target())
    }
    /// The same backwards: it goes into the point it came from.
    pub fn pop_out(&self, time: Duration) -> Result<()> {
        if time.is_zero() || !self.visible() {
            return self.hide();
        }
        self.visible.set(false);
        self.fade_until.set(Some(Instant::now() + time));
        let ((x, y), (dx, dy)) = (self.resting(), self.origin.get());
        self.root.SetCenterPoint(Vector3 { X: x + dx, Y: y + dy, Z: 0.0 })?;
        vanish(&self.root, time, Duration::ZERO)?;
        shrink(&self.root, 0.93, time)
    }
    /// On its way out, but still to be seen.
    pub fn leaving(&self) -> bool {
        self.fade_until.get().is_some()
    }
    /// Finish a `pop_out`. Returns when to call again.
    pub fn tick(&self, now: Instant) -> Result<Option<Instant>> {
        match self.fade_until.get() {
            Some(t) if now >= t => self.hide().map(|_| None),
            other => Ok(other),
        }
    }
}

/// Its upper left corner and its size.
fn corner() -> HSTRING {
    HSTRING::from(format!("Vector3({LEFT}, {TOP}, 0)"))
}
fn extent() -> HSTRING {
    HSTRING::from(format!("Vector2({WIDE}, {TALL})"))
}
/// A formula in which `g` is the shape.
fn about(c: &Compositor, props: &CompositionPropertySet, e: &HSTRING) -> Result<ExpressionAnimation> {
    let x = c.CreateExpressionAnimationWithExpression(e)?;
    x.SetReferenceParameter(h!("g"), props)?;
    Ok(x)
}
fn outline(c: &Compositor, props: &CompositionPropertySet) -> Result<CompositionRoundedRectangleGeometry> {
    let geo = c.CreateRoundedRectangleGeometry()?;
    geo.StartAnimation(h!("Offset"), &about(c, props, &HSTRING::from(format!("Vector2({LEFT}, {TOP})")))?)?;
    geo.StartAnimation(h!("Size"), &about(c, props, &extent())?)?;
    geo.StartAnimation(h!("CornerRadius"), &about(c, props, &HSTRING::from(format!("Vector2({ROUND}, {ROUND})")))?)?;
    Ok(geo)
}

/// Run one number on a spring in the compositor, starting from where it is and how fast it moves.
pub fn drive(c: &Compositor, props: &CompositionPropertySet, name: &HSTRING, a: &mut Animated, target: f32, spring: Option<Spring>, now: Instant) -> Result<()> {
    let from = a.value(now);
    let v = a.go(now, target, spring);
    match spring {
        Some(s) if !a.settled(now) => {
            let x = c.CreateSpringScalarAnimation()?;
            x.SetDampingRatio(s.zeta)?;
            x.SetPeriod(span(s.period()))?;
            x.SetInitialValue(&single(from)?)?;
            x.SetInitialVelocity(v)?;
            x.SetFinalValue(&single(target)?)?;
            props.StartAnimation(name, &x)
        }
        _ => {
            props.InsertScalar(name, target)?;
            put(props, name, target)
        }
    }
}

type Curve = fn(&Compositor) -> Result<CubicBezierEasingFunction>;

pub fn fade(v: &impl Interface, from: Option<f32>, to: f32, time: Duration, delay: Duration) -> Result<()> {
    opacity(v, from, to, time, delay, ease)
}
/// Fade out while it moves away. It can be seen for most of the time, or there would be no way to see.
pub fn vanish(v: &impl Interface, time: Duration, delay: Duration) -> Result<()> {
    opacity(v, None, 0.0, time, delay, gather)
}
fn opacity(v: &impl Interface, from: Option<f32>, to: f32, time: Duration, delay: Duration, curve: Curve) -> Result<()> {
    let v: Visual = v.cast()?;
    if time.is_zero() {
        v.SetOpacity(to)?;
        return put(&v, h!("Opacity"), to);
    }
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &curve(&c)?)?;
    a.SetDuration(span(time))?;
    if !delay.is_zero() {
        a.SetDelayTime(span(delay))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    v.StartAnimation(h!("Opacity"), &a)
}

/// Both sides of a visual's size, each animated on its own: other movements touch only one of them.
const SIDES: [&HSTRING; 2] = [h!("Scale.X"), h!("Scale.Y")];

pub fn zoom(v: &impl Interface, from: Option<f32>, to: f32, time: Duration) -> Result<()> {
    resize(v, from, to, time, ease)
}
/// What goes with `vanish`.
fn shrink(v: &impl Interface, to: f32, time: Duration) -> Result<()> {
    resize(v, None, to, time, gather)
}
fn resize(v: &impl Interface, from: Option<f32>, to: f32, time: Duration, curve: Curve) -> Result<()> {
    let v: Visual = v.cast()?;
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &curve(&c)?)?;
    a.SetDuration(span(time.max(Duration::from_millis(1))))?;
    SIDES.iter().try_for_each(|n| v.StartAnimation(n, &a))
}

/// Set one number of something that may be moving, at once. An animation surely takes the place of
/// the one before. A value set after stopping that one can get lost, because the compositor skips
/// what it believes to be there already and does not know where the animation has got to.
pub fn put(o: &impl Interface, name: &HSTRING, v: f32) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let a = o.Compositor()?.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(0.0, v)?;
    a.InsertKeyFrame(1.0, v)?;
    a.SetDuration(span(Duration::from_millis(1)))?;
    o.StartAnimation(name, &a)
}

/// Send one number of something to a value: on a spring that starts from where it is, as fast as it
/// moves, or from `from`; without a spring at once. It sets out `after` a while.
pub fn go(o: &impl Interface, name: &HSTRING, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let c = o.Compositor()?;
    // A spring without a way to go would not even start, and leave everything as it is.
    let Some(s) = on.filter(|_| from != Some(to)) else {
        return put(&o, name, to);
    };
    let a = c.CreateSpringScalarAnimation()?;
    a.SetDampingRatio(s.zeta)?;
    a.SetPeriod(span(s.period()))?;
    a.SetFinalValue(&single(to)?)?;
    if let Some(f) = from {
        a.SetInitialValue(&single(f)?)?;
    }
    if !after.is_zero() {
        a.SetDelayTime(span(after))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    o.StartAnimation(name, &a)
}
pub fn scale(v: &impl Interface, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    SIDES.iter().try_for_each(|n| go(v, n, from, to, on, after))
}

/// Quick start, long soft landing.
pub fn ease(c: &Compositor) -> Result<CubicBezierEasingFunction> {
    c.CreateCubicBezierEasingFunction(Vector2 { X: 0.16, Y: 1.0 }, Vector2 { X: 0.3, Y: 1.0 })
}
/// The other way round, for what leaves: slow at first, then faster and faster.
fn gather(c: &Compositor) -> Result<CubicBezierEasingFunction> {
    c.CreateCubicBezierEasingFunction(Vector2 { X: 0.5, Y: 0.0 }, Vector2 { X: 0.85, Y: 0.5 })
}
