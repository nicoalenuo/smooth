//! Pieces of glass that come close to each other run together, like drops do.
//!
//! While they move, the pieces do not draw their own glass. Their shapes are drawn together, blurred, and cut off where
//! they are less than half there: alone each of them is as before, and between two that come near there is enough of both
//! for a neck. That is one body of the same glass for all of them, below what is on the pieces.
//!
//! How far they feel each other grows from nearly nothing and goes back to it, and there the two look the same. Glass is never
//! half there: its layers would let more light through than all of it does, which is a flash. So that of the pieces comes and
//! goes at once, while the body is still below it, and only rims fade. The body has a rim of its own all around, also along the
//! necks: dark glass on something dark is told by nothing else. Every piece keeps its own shadow all the time. So nobody
//! sees when one takes the place of the other.
use crate::effect::Effect;
use crate::gfx::Gfx;
use crate::glass::{put, span, ui_color, Backdrop, Glass, GlassStyle, MEAN};
use crate::play::Carrier;
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::Rect;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::UI::Composition::*;
use windows_collections::IIterable;
use windows_numerics::Vector2;

pub struct Goo {
    gfx: Rc<Gfx>,
    pub visual: ContainerVisual,
    /// The shadows of the pieces, below all of them.
    own: ContainerVisual,
    /// The body of all, which is only there while something moves.
    pool: ContainerVisual,
    body: SpriteVisual,
    /// The rim of that. It belongs above what is on the pieces, like their own.
    pub rim: SpriteVisual,
    rim_clip: InsetClip,
    /// The shapes, which are never on the screen themselves.
    shapes: ContainerVisual,
    picture: CompositionVisualSurface,
    mask: CompositionSurfaceBrush,
    clip: InsetClip,
    /// `on`: how much of the glass is drawn here, and not by the pieces. `rim`: how much of the rims.
    state: CompositionPropertySet,
    /// `None` until there is a style that works.
    brush: RefCell<Option<CompositionEffectBrush>>,
    /// The same for its rim, without which it does as well.
    line: RefCell<Option<CompositionEffectBrush>>,
    size: (f32, f32),
    sigma: f32,
}

/// How sharp the edge is while they feel each other, and at rest, where there is hardly any blur to make up for: more would
/// leave steps in it.
const SLOPE: [f32; 2] = [9.0, 2.2];
/// The numbers that change: how far the pieces feel each other, and the two that make the edge.
const NUMBERS: [&str; 3] = ["Feel.BlurAmount", "Firm.AlphaOffset", "Firm.AlphaSlope"];
/// The same for the rim, which is what is there of the shape without a slightly smaller one.
const RIM: [&str; 6] = ["Feel.BlurAmount", "Firm.AlphaOffset", "Firm.AlphaSlope", "Inner.BlurAmount", "Less.AlphaOffset", "Less.AlphaSlope"];
/// How wide it is in pixels. It is as bright as those of the pieces (`Glass::even`): nobody is to see that there is another one
/// while something moves.
const LINE: f32 = 1.0;
/// How much of the feeling is there at rest, which changes no shape.
const REST: f32 = 0.1;
/// The parts of the time after which it is all drawn here, no more felt, and drawn by the pieces again.
const TAKEN: f32 = 0.05;
const OVER: f32 = 0.8;
const GIVEN: f32 = 0.95;

/// The part a piece has in it, for as long as this is kept.
pub struct Bead {
    shapes: ContainerVisual,
    visual: ContainerVisual,
    /// What it puts out towards another piece, somewhere inside of it otherwise.
    lip: CompositionRoundedRectangleGeometry,
    body: [Visual; 3],
    /// Where the shadow is meanwhile, and the glass it belongs to.
    own: ContainerVisual,
    below: ContainerVisual,
    shadow: SpriteVisual,
    root: ContainerVisual,
}
impl Bead {
    pub(crate) fn show(&self, on: bool) -> Result<()> {
        self.visual.SetIsVisible(on)
    }
    /// Put out a round lip that is `r` while it is inside, as far as `steps` say, which are parts of the time and of `way`.
    pub(crate) fn reach(&self, r: Rect, way: (f32, f32), steps: &[(f32, f32)], after: Duration, time: Duration) -> Result<()> {
        let c = self.visual.Compositor()?;
        let sway = c.CreateCubicBezierEasingFunction(Vector2 { X: 0.35, Y: 0.0 }, Vector2 { X: 0.4, Y: 1.0 })?;
        let round = r.w.min(r.h) / 2.0;
        self.lip.SetCornerRadius(Vector2 { X: round, Y: round })?;
        let run = |name: &HSTRING, keys: &mut dyn Iterator<Item = (f32, f32)>| -> Result<()> {
            let a = c.CreateScalarKeyFrameAnimation()?;
            for (t, v) in keys {
                a.InsertKeyFrameWithEasingFunction(t, v, &sway)?;
            }
            a.SetDuration(span(time))?;
            a.SetDelayTime(span(after))?;
            a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
            self.lip.StartAnimation(name, &a)
        };
        run(h!("Offset.X"), &mut std::iter::once((0.0, r.x)).chain(steps.iter().map(|(t, v)| (*t, r.x + way.0 * v))))?;
        run(h!("Offset.Y"), &mut std::iter::once((0.0, r.y)).chain(steps.iter().map(|(t, v)| (*t, r.y + way.1 * v))))?;
        // Nothing of it stays, as the piece may be smaller the next time.
        run(h!("Size.X"), &mut [(0.0, r.w), (0.9, r.w), (1.0, 0.0)].into_iter())?;
        run(h!("Size.Y"), &mut [(0.0, r.h), (0.9, r.h), (1.0, 0.0)].into_iter())
    }
}
impl Drop for Bead {
    fn drop(&mut self) {
        let _ = self.shapes.Children().and_then(|c| c.Remove(&self.visual));
        let _ = self.own.Children().and_then(|c| c.Remove(&self.below));
        let _ = self.shadow.Parent().and_then(|p| p.Children()).and_then(|c| c.Remove(&self.shadow));
        let _ = self.root.Children().and_then(|c| c.InsertAtBottom(&self.shadow));
        self.body.iter().for_each(|v| drop(put(v, h!("Opacity"), 1.0)));
    }
}

impl Goo {
    /// For an overlay of that size, in physical pixels like everything here. `sigma`: how far the pieces feel each other.
    pub fn new(gfx: &Rc<Gfx>, size: (f32, f32), sigma: f32) -> Result<Goo> {
        let c = &gfx.compositor;
        let whole = Vector2 { X: size.0, Y: size.1 };
        let shapes = c.CreateContainerVisual()?;
        shapes.SetSize(whole)?;
        let picture = c.CreateVisualSurface()?;
        picture.SetSourceVisual(&shapes)?;
        let mask = c.CreateSurfaceBrushWithSurface(&picture)?;
        mask.SetStretch(CompositionStretch::None)?;
        mask.SetHorizontalAlignmentRatio(0.0)?;
        mask.SetVerticalAlignmentRatio(0.0)?;
        // As large as the overlay, because the picture of the wallpaper is.
        let (visual, own, pool, clip) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateInsetClip()?);
        visual.Children()?.InsertAtTop(&own)?;
        visual.Children()?.InsertAtTop(&pool)?;
        pool.SetSize(whole)?;
        pool.SetClip(&clip)?;
        pool.SetIsVisible(false)?;
        let body = c.CreateSpriteVisual()?;
        body.SetSize(whole)?;
        pool.Children()?.InsertAtTop(&body)?;
        let rim = c.CreateSpriteVisual()?;
        rim.SetSize(whole)?;
        let rim_clip = c.CreateInsetClip()?;
        rim.SetClip(&rim_clip)?;
        rim.SetIsVisible(false)?;
        let state = c.CreatePropertySet()?;
        state.InsertScalar(h!("on"), 0.0)?;
        state.InsertScalar(h!("rim"), 0.0)?;
        Ok(Goo { gfx: gfx.clone(), visual, own, pool, body, rim, rim_clip, shapes, picture, mask, clip, state, brush: RefCell::new(None), line: RefCell::new(None), size, sigma })
    }

    /// The same glass as that of the pieces.
    pub fn style(&self, s: &GlassStyle, p: &Palette) -> Result<()> {
        self.brush.replace(None);
        let source = |name: &HSTRING| -> Result<IGraphicsEffectSource> { CompositionEffectSourceParameter::Create(name)?.cast() };
        let flood = |c: Color| Effect::color([c.r, c.g, c.b, c.a]);
        let c = &self.gfx.compositor;
        let behind: Option<CompositionBrush> = match &s.backdrop {
            Backdrop::Live => c.CreateHostBackdropBrush().ok().and_then(|b| b.cast().ok()),
            Backdrop::Wallpaper(b) => Some(b.clone()),
            Backdrop::Solid => None,
        };
        let ground: IGraphicsEffectSource = match (&behind, &s.backdrop) {
            (Some(_), Backdrop::Live) => Effect::saturation(source(h!("behind"))?, p.vivid()).cast()?,
            (Some(_), _) => source(h!("behind"))?,
            (None, _) => flood(p.solid).cast()?,
        };
        let glass = Effect::over(ground, flood(p.tint).cast()?);
        let shape = Effect::firm("Firm", Effect::soft("Feel", source(h!("shapes"))?, self.sigma * REST).cast()?, SLOPE[1]);
        let numbers: IIterable<HSTRING> = NUMBERS.map(HSTRING::from).to_vec().into();
        let brush = c.CreateEffectFactoryWithProperties(&Effect::masked(glass.cast()?, shape.cast()?), &numbers)?.CreateBrush()?;
        brush.SetSourceParameter(h!("shapes"), &self.mask)?;
        if let Some(b) = &behind {
            brush.SetSourceParameter(h!("behind"), b)?;
        }
        self.body.SetBrush(&brush)?;
        self.brush.replace(Some(brush));
        self.line.replace(None);
        self.line.replace(Some(self.outlined(p.rim.alpha(p.rim.a * MEAN))?));
        Ok(())
    }
    fn outlined(&self, col: Color) -> Result<CompositionEffectBrush> {
        // Each has the shapes under a name of its own, as Windows takes nothing that is used twice.
        let part = |shapes: &HSTRING, feel: &str, firm: &str| -> Result<IGraphicsEffectSource> {
            let shapes = CompositionEffectSourceParameter::Create(shapes)?.cast()?;
            Effect::firm(firm, Effect::soft(feel, shapes, self.sigma * REST).cast()?, SLOPE[1]).cast()
        };
        let line = Effect::without(part(h!("shapes"), "Feel", "Firm")?, part(h!("again"), "Inner", "Less")?);
        let flood = Effect::color([col.r, col.g, col.b, col.a]);
        let numbers: IIterable<HSTRING> = RIM.map(HSTRING::from).to_vec().into();
        let brush = self.gfx.compositor.CreateEffectFactoryWithProperties(&Effect::masked(flood.cast()?, line.cast()?), &numbers)?.CreateBrush()?;
        brush.SetSourceParameter(h!("shapes"), &self.mask)?;
        brush.SetSourceParameter(h!("again"), &self.mask)?;
        self.rim.SetBrush(&brush)?;
        Ok(brush)
    }

    /// A visual that goes wherever `v` goes, and is as much there as `opacity` says.
    fn shadowing(&self, v: &ContainerVisual, opacity: &str) -> Result<ContainerVisual> {
        let c = &self.gfx.compositor;
        let out = c.CreateContainerVisual()?;
        for (name, formula) in [("Offset", "v.Offset"), ("Scale", "v.Scale"), ("CenterPoint", "v.CenterPoint"), ("Opacity", opacity)] {
            let x = c.CreateExpressionAnimationWithExpression(&HSTRING::from(formula))?;
            x.SetReferenceParameter(h!("v"), v)?;
            out.StartAnimation(&HSTRING::from(name), &x)?;
        }
        Ok(out)
    }
    /// Let a piece take part for as long as it has its carrier, wherever the two go.
    pub fn join(&self, glass: &Glass, carrier: &Carrier) -> Result<()> {
        let c = &self.gfx.compositor;
        // However faint the glass is, it is a drop from the start and until the end.
        let v = self.shadowing(&carrier.visual, "1")?;
        let own = self.shadowing(&glass.root, "Min(v.Opacity * 4, 1)")?;
        v.Children()?.InsertAtTop(&own)?;
        let shape = c.CreateShapeVisual()?;
        shape.SetSize(self.shapes.Size()?)?;
        let s = c.CreateSpriteShapeWithGeometry(&glass.outline()?)?;
        s.SetFillBrush(&c.CreateColorBrushWithColor(ui_color(Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }))?)?;
        shape.Shapes()?.Append(&s)?;
        let lip = c.CreateRoundedRectangleGeometry()?;
        let l = c.CreateSpriteShapeWithGeometry(&lip)?;
        l.SetFillBrush(&s.FillBrush()?)?;
        shape.Shapes()?.Append(&l)?;
        own.Children()?.InsertAtTop(&shape)?;
        glass.even()?;
        self.shapes.Children()?.InsertAtTop(&v)?;
        let body = glass.body()?;
        let from = |formula: &HSTRING| -> Result<ExpressionAnimation> {
            let x = c.CreateExpressionAnimationWithExpression(formula)?;
            x.SetReferenceParameter(h!("s"), &self.state)?;
            Ok(x)
        };
        let (rest, whole) = (from(h!("1 - s.rim"))?, from(h!("s.on > 0.5 ? 0.0 : 1.0"))?);
        let [backdrop, tint, rim] = &body;
        for (v, x) in [(backdrop, &whole), (tint, &whole), (rim, &rest)] {
            v.StartAnimation(h!("Opacity"), x)?;
        }
        let (below, inner, shadow) = (self.shadowing(&carrier.visual, "v.Opacity")?, self.shadowing(&glass.root, "v.Opacity")?, glass.shadow().clone());
        glass.root.Children()?.Remove(&shadow)?;
        inner.Children()?.InsertAtTop(&shadow)?;
        below.Children()?.InsertAtTop(&inner)?;
        self.own.Children()?.InsertAtTop(&below)?;
        carrier.bead.replace(Some(Bead { shapes: self.shapes.clone(), visual: v, lip, body, own: self.own.clone(), below, shadow, root: glass.root.clone() }));
        Ok(())
    }
    /// Run together within this part of the overlay for this long, feeling each other from `sigma` away. `false`: there is nothing to do it with.
    pub fn flow(&self, a: Rect, time: Duration, sigma: f32) -> Result<bool> {
        let brush = self.brush.borrow();
        let Some(brush) = brush.as_ref().filter(|_| !time.is_zero()) else { return Ok(false) };
        let at = Vector2 { X: a.x, Y: a.y };
        self.picture.SetSourceOffset(at)?;
        self.picture.SetSourceSize(Vector2 { X: a.w, Y: a.h })?;
        self.mask.SetOffset(at)?;
        for c in [&self.clip, &self.rim_clip] {
            c.SetLeftInset(a.x)?;
            c.SetTopInset(a.y)?;
            c.SetRightInset(self.size.0 - a.right())?;
            c.SetBottomInset(self.size.1 - a.bottom())?;
        }
        self.pool.SetIsVisible(true)?;
        self.rim.SetIsVisible(self.line.borrow().is_some())?;
        let run = |keys: &[(f32, f32)]| -> Result<ScalarKeyFrameAnimation> {
            let x = self.gfx.compositor.CreateScalarKeyFrameAnimation()?;
            keys.iter().try_for_each(|(t, v)| x.InsertKeyFrame(*t, *v))?;
            x.SetDuration(span(time))?;
            Ok(x)
        };
        // From where it is, as they may be running together already.
        let there = |on: f32, off: f32| run(&[(TAKEN * 1.5, on), (0.6, on), (OVER, off), (1.0, off)]);
        let [on, off] = SLOPE;
        let all = [there(sigma, self.sigma * REST)?, there(Effect::offset(on), Effect::offset(off))?, there(on, off)?];
        let numbers = brush.Properties()?;
        NUMBERS.iter().zip(&all).try_for_each(|(n, x)| numbers.StartAnimation(&HSTRING::from(*n), x))?;
        if let Some(line) = &*self.line.borrow() {
            // That far from the edge there is so much more of a blurred shape.
            let more = (0.5 + LINE * 0.4 / sigma).min(0.9);
            let less = there(Effect::offset_at(more, on), Effect::offset(off))?;
            let numbers = line.Properties()?;
            RIM.iter().zip([&all[0], &all[1], &all[2], &all[0], &less, &all[2]]).try_for_each(|(n, x)| numbers.StartAnimation(&HSTRING::from(*n), x))?;
        }
        self.body.StartAnimation(h!("Opacity"), &run(&[(0.0, 1.0), (GIVEN, 1.0), (1.0, 0.0)])?)?;
        self.state.StartAnimation(h!("on"), &run(&[(TAKEN, 1.0), (OVER, 1.0), (GIVEN, 0.0), (1.0, 0.0)])?)?;
        // One rim goes as the other comes, or there would be a flicker.
        self.state.StartAnimation(h!("rim"), &there(1.0, 0.0)?)?;
        Ok(true)
    }
    /// It is over. At rest it would only cost something.
    pub fn stop(&self) -> Result<()> {
        put(&self.state, h!("on"), 0.0)?;
        put(&self.state, h!("rim"), 0.0)?;
        self.rim.SetIsVisible(false)?;
        self.pool.SetIsVisible(false)
    }
}
