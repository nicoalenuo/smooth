//! Pieces of glass that come close to each other run together, like drops do.
//!
//! While they move, the pieces do not draw their own glass. Their shapes are drawn together, blurred, and cut off where
//! they are less than half there: alone each of them is as before, and between two that come near there is enough of both
//! for a neck. That is one body of the same glass for all of them, below what is on the pieces.
//!
//! How far they feel each other grows from nearly nothing and goes back to it, and there the two look the same. Glass is never
//! half there: its layers would let more light through than all of it does, which is a flash. So that of the pieces comes and
//! goes at once, while the body is still below it. Only shadows and rims fade. So nobody sees when one takes the place of
//! the other.
use crate::effect::Effect;
use crate::gfx::Gfx;
use crate::glass::{put, span, ui_color, Backdrop, Glass, GlassStyle, BELOW};
use crate::play::Carrier;
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::Rect;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource};
use windows::UI::Composition::*;
use windows_collections::IIterable;
use windows_numerics::Vector2;

pub struct Goo {
    gfx: Rc<Gfx>,
    pub visual: ContainerVisual,
    /// The shadows of the pieces, below all of them.
    own: ContainerVisual,
    /// What is only there while something moves: the shadow of all, in two parts, and their body.
    pool: ContainerVisual,
    shades: [SpriteVisual; 2],
    body: SpriteVisual,
    /// The shapes, which are never on the screen themselves.
    shapes: ContainerVisual,
    picture: CompositionVisualSurface,
    mask: CompositionSurfaceBrush,
    /// The same picture where the shadow is, and how much lower that is.
    cast: CompositionSurfaceBrush,
    drop: Cell<f32>,
    clip: InsetClip,
    /// `on`: how much of the glass is drawn here, and not by the pieces.
    state: CompositionPropertySet,
    /// Those of the body and of the two parts of the shadow; `None` until there is a style that works.
    brushes: RefCell<Option<[CompositionEffectBrush; 3]>>,
    size: (f32, f32),
    sigma: f32,
}

/// How sharp the edge is while they feel each other, and at rest, where there is hardly any blur to make up for: more would
/// leave steps in it.
const SLOPE: [f32; 2] = [9.0, 2.2];
/// The numbers that change: how far the pieces feel each other, and the two that make the edge.
const NUMBERS: [&str; 3] = ["Feel.BlurAmount", "Firm.AlphaOffset", "Firm.AlphaSlope"];
/// How much of the feeling is there at rest, which changes no shape.
const REST: f32 = 0.1;
/// The parts of the time after which it is all drawn here, no more felt, and drawn by the pieces again.
const TAKEN: f32 = 0.1;
const OVER: f32 = 0.8;
const GIVEN: f32 = 0.95;
/// The shadow of `glass::shadow_pixels`, once wide and soft and once close to the edge: how dark, and how far it is blurred
/// as a share of its reach. Each is drawn by itself, as both are too much for one effect.
const SHADOW: [(f32, f32); 2] = [(0.6, 0.3), (0.75, 0.08)];

/// The part a piece has in it, for as long as this is kept.
pub struct Bead {
    shapes: ContainerVisual,
    visual: ContainerVisual,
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
}
impl Drop for Bead {
    fn drop(&mut self) {
        let _ = self.shapes.Children().and_then(|c| c.Remove(&self.visual));
        let _ = self.own.Children().and_then(|c| c.Remove(&self.below));
        let _ = self.shadow.Parent().and_then(|p| p.Children()).and_then(|c| c.Remove(&self.shadow));
        let _ = self.root.Children().and_then(|c| c.InsertAtBottom(&self.shadow));
        self.body.iter().for_each(|v| drop(put(v, h!("Opacity"), 1.0)));
        let _ = put(&self.shadow, h!("Opacity"), 1.0);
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
        let (mask, cast) = (c.CreateSurfaceBrushWithSurface(&picture)?, c.CreateSurfaceBrushWithSurface(&picture)?);
        for b in [&mask, &cast] {
            b.SetStretch(CompositionStretch::None)?;
            b.SetHorizontalAlignmentRatio(0.0)?;
            b.SetVerticalAlignmentRatio(0.0)?;
        }
        // As large as the overlay, because the picture of the wallpaper is.
        let (visual, own, pool, clip) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateInsetClip()?);
        visual.Children()?.InsertAtTop(&own)?;
        visual.Children()?.InsertAtTop(&pool)?;
        pool.SetSize(whole)?;
        pool.SetClip(&clip)?;
        pool.SetIsVisible(false)?;
        let (shade, shades, body) = (c.CreateContainerVisual()?, [c.CreateSpriteVisual()?, c.CreateSpriteVisual()?], c.CreateSpriteVisual()?);
        shade.SetSize(whole)?;
        for v in &shades {
            v.SetSize(whole)?;
            shade.Children()?.InsertAtTop(v)?;
        }
        body.SetSize(whole)?;
        pool.Children()?.InsertAtTop(&shade)?;
        pool.Children()?.InsertAtTop(&body)?;
        let state = c.CreatePropertySet()?;
        state.InsertScalar(h!("on"), 0.0)?;
        let there = c.CreateExpressionAnimationWithExpression(h!("s.on"))?;
        there.SetReferenceParameter(h!("s"), &state)?;
        shade.StartAnimation(h!("Opacity"), &there)?;
        Ok(Goo { gfx: gfx.clone(), visual, own, pool, shades, body, shapes, picture, mask, cast, drop: Cell::new(0.0), clip, state, brushes: RefCell::new(None), size, sigma })
    }

    /// The same glass as that of the pieces.
    pub fn style(&self, s: &GlassStyle, p: &Palette) -> Result<()> {
        self.brushes.replace(None);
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
        let shape = || -> Result<IGraphicsEffectSource> { Effect::firm("Firm", Effect::soft("Feel", source(h!("shapes"))?, self.sigma * REST).cast()?, SLOPE[1]).cast() };
        let make = |e: &IGraphicsEffect| -> Result<CompositionEffectBrush> {
            let numbers: IIterable<HSTRING> = NUMBERS.map(HSTRING::from).to_vec().into();
            c.CreateEffectFactoryWithProperties(e, &numbers)?.CreateBrush()
        };
        let body = make(&Effect::masked(glass.cast()?, shape()?))?;
        body.SetSourceParameter(h!("shapes"), &self.mask)?;
        if let Some(b) = &behind {
            body.SetSourceParameter(h!("behind"), b)?;
        }
        let dark = |(a, far): (f32, f32)| -> Result<CompositionEffectBrush> {
            let black = flood(Color { r: 0.0, g: 0.0, b: 0.0, a: a * s.shade });
            let b = make(&Effect::masked(black.cast()?, Effect::soft("", shape()?, s.shadow_reach * far).cast()?))?;
            b.SetSourceParameter(h!("shapes"), &self.cast)?;
            Ok(b)
        };
        let (wide, close) = (dark(SHADOW[0])?, dark(SHADOW[1])?);
        self.drop.set((s.shadow_reach * BELOW).round());
        self.body.SetBrush(&body)?;
        self.shades[0].SetBrush(&wide)?;
        self.shades[1].SetBrush(&close)?;
        self.brushes.replace(Some([body, wide, close]));
        Ok(())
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
        own.Children()?.InsertAtTop(&shape)?;
        self.shapes.Children()?.InsertAtTop(&v)?;
        let body = glass.body()?;
        let from = |formula: &HSTRING| -> Result<ExpressionAnimation> {
            let x = c.CreateExpressionAnimationWithExpression(formula)?;
            x.SetReferenceParameter(h!("s"), &self.state)?;
            Ok(x)
        };
        let (rest, whole) = (from(h!("1 - s.on"))?, from(h!("s.on > 0.5 ? 0.0 : 1.0"))?);
        let [backdrop, tint, rim] = &body;
        for (v, x) in [(backdrop, &whole), (tint, &whole), (rim, &rest)] {
            v.StartAnimation(h!("Opacity"), x)?;
        }
        let (below, inner, shadow) = (self.shadowing(&carrier.visual, "v.Opacity")?, self.shadowing(&glass.root, "v.Opacity")?, glass.shadow().clone());
        glass.root.Children()?.Remove(&shadow)?;
        inner.Children()?.InsertAtTop(&shadow)?;
        below.Children()?.InsertAtTop(&inner)?;
        self.own.Children()?.InsertAtTop(&below)?;
        shadow.StartAnimation(h!("Opacity"), &rest)?;
        carrier.bead.replace(Some(Bead { shapes: self.shapes.clone(), visual: v, body, own: self.own.clone(), below, shadow, root: glass.root.clone() }));
        Ok(())
    }
    /// Run together within this part of the overlay for this long. `false`: there is nothing to do it with.
    pub fn flow(&self, a: Rect, time: Duration) -> Result<bool> {
        let brushes = self.brushes.borrow();
        let Some(brushes) = brushes.as_ref().filter(|_| !time.is_zero()) else { return Ok(false) };
        let at = Vector2 { X: a.x, Y: a.y };
        self.picture.SetSourceOffset(at)?;
        self.picture.SetSourceSize(Vector2 { X: a.w, Y: a.h })?;
        self.mask.SetOffset(at)?;
        self.cast.SetOffset(Vector2 { Y: a.y + self.drop.get(), ..at })?;
        self.clip.SetLeftInset(a.x)?;
        self.clip.SetTopInset(a.y)?;
        self.clip.SetRightInset(self.size.0 - a.right())?;
        self.clip.SetBottomInset(self.size.1 - a.bottom())?;
        self.pool.SetIsVisible(true)?;
        let run = |keys: &[(f32, f32)]| -> Result<ScalarKeyFrameAnimation> {
            let x = self.gfx.compositor.CreateScalarKeyFrameAnimation()?;
            keys.iter().try_for_each(|(t, v)| x.InsertKeyFrame(*t, *v))?;
            x.SetDuration(span(time))?;
            Ok(x)
        };
        // From where it is, as they may be running together already.
        let there = |on: f32, off: f32| run(&[(TAKEN * 1.5, on), (0.4, on), (OVER, off), (1.0, off)]);
        let [on, off] = SLOPE;
        let all = [there(self.sigma, self.sigma * REST)?, there(Effect::offset(on), Effect::offset(off))?, there(on, off)?];
        for b in brushes {
            let numbers = b.Properties()?;
            NUMBERS.iter().zip(&all).try_for_each(|(n, x)| numbers.StartAnimation(&HSTRING::from(*n), x))?;
        }
        self.body.StartAnimation(h!("Opacity"), &run(&[(0.0, 1.0), (GIVEN, 1.0), (1.0, 0.0)])?)?;
        self.state.StartAnimation(h!("on"), &run(&[(TAKEN, 1.0), (OVER, 1.0), (GIVEN, 0.0), (1.0, 0.0)])?)?;
        Ok(true)
    }
    /// It is over. At rest it would only cost something.
    pub fn stop(&self) -> Result<()> {
        put(&self.state, h!("on"), 0.0)?;
        self.pool.SetIsVisible(false)
    }
}
