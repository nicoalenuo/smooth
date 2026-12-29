//! Pieces of glass that come close to each other run together, like drops do.
//!
//! While they move, the pieces do not draw their own glass. Their shapes are drawn together, blurred, and cut off where
//! they are less than half there: alone each of them is as before, and between two that come near there is enough of both
//! for a neck. That is one body of the same glass for all of them, below what is on the pieces.
//!
//! How far they feel each other grows from nearly nothing and goes back to it, so nobody sees when one takes the place of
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
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::UI::Composition::*;
use windows_collections::IIterable;
use windows_numerics::Vector2;

pub struct Goo {
    gfx: Rc<Gfx>,
    pub visual: ContainerVisual,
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
    /// `None` until there is a style that works.
    brush: RefCell<Option<CompositionEffectBrush>>,
    size: (f32, f32),
    sigma: f32,
}

/// How sharp the edge is.
const SLOPE: f32 = 9.0;
/// The number that says how far the pieces feel each other.
const FEELS: &str = "Feel.BlurAmount";
/// How much of the feeling is there at rest, which changes no shape.
const REST: f32 = 0.1;
/// The part of the time after which the pieces draw themselves again.
const OVER: f32 = 0.85;

/// The part a piece has in it, for as long as this is kept.
pub struct Bead {
    shapes: ContainerVisual,
    visual: ContainerVisual,
    body: [Visual; 4],
}
impl Bead {
    pub(crate) fn show(&self, on: bool) -> Result<()> {
        self.visual.SetIsVisible(on)
    }
}
impl Drop for Bead {
    fn drop(&mut self) {
        let _ = self.shapes.Children().and_then(|c| c.Remove(&self.visual));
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
        let (mask, cast) = (c.CreateSurfaceBrushWithSurface(&picture)?, c.CreateSurfaceBrushWithSurface(&picture)?);
        for b in [&mask, &cast] {
            b.SetStretch(CompositionStretch::None)?;
            b.SetHorizontalAlignmentRatio(0.0)?;
            b.SetVerticalAlignmentRatio(0.0)?;
        }
        // As large as the overlay, because the picture of the wallpaper is.
        let (visual, body, clip) = (c.CreateContainerVisual()?, c.CreateSpriteVisual()?, c.CreateInsetClip()?);
        visual.SetSize(whole)?;
        visual.SetClip(&clip)?;
        body.SetSize(whole)?;
        visual.Children()?.InsertAtTop(&body)?;
        visual.SetIsVisible(false)?;
        let state = c.CreatePropertySet()?;
        state.InsertScalar(h!("on"), 0.0)?;
        Ok(Goo { gfx: gfx.clone(), visual, body, shapes, picture, mask, cast, drop: Cell::new(0.0), clip, state, brush: RefCell::new(None), size, sigma })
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
        let shape = Effect::firm(Effect::soft("Feel", source(h!("shapes"))?, self.sigma * REST).cast()?, SLOPE);
        let body = Effect::masked(glass.cast()?, shape.cast()?);
        let dark = flood(Color { r: 0.0, g: 0.0, b: 0.0, a: 0.75 * s.shade });
        let shadow = Effect::masked(dark.cast()?, Effect::soft("Shade", source(h!("cast"))?, s.shadow_reach * 0.3).cast()?);
        let numbers: IIterable<HSTRING> = vec![HSTRING::from(FEELS)].into();
        let brush = c.CreateEffectFactoryWithProperties(&Effect::over(shadow.cast()?, body.cast()?), &numbers)?.CreateBrush()?;
        brush.SetSourceParameter(h!("shapes"), &self.mask)?;
        brush.SetSourceParameter(h!("cast"), &self.cast)?;
        self.drop.set((s.shadow_reach * BELOW).round());
        if let Some(b) = &behind {
            brush.SetSourceParameter(h!("behind"), b)?;
        }
        self.body.SetBrush(&brush)?;
        self.brush.replace(Some(brush));
        Ok(())
    }

    /// A visual that goes wherever `v` goes.
    fn shadowing(&self, v: &ContainerVisual) -> Result<ContainerVisual> {
        let c = &self.gfx.compositor;
        let out = c.CreateContainerVisual()?;
        for (name, formula) in [("Offset", "v.Offset"), ("Scale", "v.Scale"), ("CenterPoint", "v.CenterPoint")] {
            let x = c.CreateExpressionAnimationWithExpression(&HSTRING::from(formula))?;
            x.SetReferenceParameter(h!("v"), v)?;
            out.StartAnimation(&HSTRING::from(name), &x)?;
        }
        Ok(out)
    }
    /// Let a piece take part for as long as it has its carrier, wherever the two go.
    pub fn join(&self, glass: &Glass, carrier: &Carrier) -> Result<()> {
        let c = &self.gfx.compositor;
        let v = self.shadowing(&carrier.visual)?;
        let own = self.shadowing(&glass.root)?;
        // However faint the glass is, it is a drop from the start and until the end.
        let there = c.CreateExpressionAnimationWithExpression(h!("Min(v.Opacity * 4, 1)"))?;
        there.SetReferenceParameter(h!("v"), &glass.root)?;
        own.StartAnimation(h!("Opacity"), &there)?;
        v.Children()?.InsertAtTop(&own)?;
        let shape = c.CreateShapeVisual()?;
        shape.SetSize(self.shapes.Size()?)?;
        let s = c.CreateSpriteShapeWithGeometry(&glass.outline()?)?;
        s.SetFillBrush(&c.CreateColorBrushWithColor(ui_color(Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }))?)?;
        shape.Shapes()?.Append(&s)?;
        own.Children()?.InsertAtTop(&shape)?;
        self.shapes.Children()?.InsertAtTop(&v)?;
        let body = glass.body()?;
        let rest = c.CreateExpressionAnimationWithExpression(h!("1 - s.on"))?;
        rest.SetReferenceParameter(h!("s"), &self.state)?;
        body.iter().try_for_each(|b| b.StartAnimation(h!("Opacity"), &rest))?;
        carrier.bead.replace(Some(Bead { shapes: self.shapes.clone(), visual: v, body }));
        Ok(())
    }
    /// Run together within this part of the overlay for this long. `false`: there is nothing to do it with.
    pub fn flow(&self, a: Rect, time: Duration) -> Result<bool> {
        let brush = self.brush.borrow();
        let Some(brush) = brush.as_ref().filter(|_| !time.is_zero()) else { return Ok(false) };
        let at = Vector2 { X: a.x, Y: a.y };
        self.picture.SetSourceOffset(at)?;
        self.picture.SetSourceSize(Vector2 { X: a.w, Y: a.h })?;
        self.mask.SetOffset(at)?;
        self.cast.SetOffset(Vector2 { Y: a.y + self.drop.get(), ..at })?;
        self.clip.SetLeftInset(a.x)?;
        self.clip.SetTopInset(a.y)?;
        self.clip.SetRightInset(self.size.0 - a.right())?;
        self.clip.SetBottomInset(self.size.1 - a.bottom())?;
        self.visual.SetIsVisible(true)?;
        let run = |keys: &[(f32, f32)]| -> Result<ScalarKeyFrameAnimation> {
            let x = self.gfx.compositor.CreateScalarKeyFrameAnimation()?;
            keys.iter().try_for_each(|(t, v)| x.InsertKeyFrame(*t, *v))?;
            x.SetDuration(span(time))?;
            Ok(x)
        };
        // From where it is, as they may be running together already.
        brush.Properties()?.StartAnimation(&HSTRING::from(FEELS), &run(&[(0.12, self.sigma), (0.4, self.sigma), (OVER, self.sigma * REST), (1.0, self.sigma * REST)])?)?;
        self.state.StartAnimation(h!("on"), &run(&[(0.0, 1.0), (OVER, 1.0), (1.0, 0.0)])?)?;
        Ok(true)
    }
    /// It is over. At rest it would only cost something.
    pub fn stop(&self) -> Result<()> {
        put(&self.state, h!("on"), 0.0)?;
        self.visual.SetIsVisible(false)
    }
}
