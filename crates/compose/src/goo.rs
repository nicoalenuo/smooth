//! Pieces of glass that come close to each other run together, like drops do.
//!
//! The pieces themselves know nothing of it. Their shapes are drawn once more, blurred, and cut off where they are less
//! than half there: alone each of them is as before, and between two that nearly touch there is enough of both for a neck.
//! That is made of the same glass and lies below the pieces, so that only the neck can be seen.
use crate::effect::Effect;
use crate::gfx::Gfx;
use crate::glass::{ui_color, Backdrop, Glass, GlassStyle};
use crate::play::Carrier;
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::Rect;
use std::rc::Rc;
use windows::core::*;
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::UI::Composition::*;
use windows_numerics::Vector2;

pub struct Goo {
    gfx: Rc<Gfx>,
    pub visual: ContainerVisual,
    body: SpriteVisual,
    /// The shapes, which are never on the screen themselves.
    shapes: ContainerVisual,
    picture: CompositionVisualSurface,
    mask: CompositionSurfaceBrush,
    clip: InsetClip,
    size: (f32, f32),
    sigma: f32,
}

/// How sharp the edge of the neck is.
const SLOPE: f32 = 9.0;

/// The part a piece has in it, for as long as this is kept.
pub struct Bead {
    shapes: ContainerVisual,
    visual: ContainerVisual,
}
impl Drop for Bead {
    fn drop(&mut self) {
        let _ = self.shapes.Children().and_then(|c| c.Remove(&self.visual));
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
        let (visual, body, clip) = (c.CreateContainerVisual()?, c.CreateSpriteVisual()?, c.CreateInsetClip()?);
        visual.SetSize(whole)?;
        visual.SetClip(&clip)?;
        body.SetSize(whole)?;
        visual.Children()?.InsertAtTop(&body)?;
        visual.SetIsVisible(false)?;
        Ok(Goo { gfx: gfx.clone(), visual, body, shapes, picture, mask, clip, size, sigma })
    }

    /// The same glass as that of the pieces.
    pub fn style(&self, s: &GlassStyle, p: &Palette) -> Result<()> {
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
        let shape = Effect::firm(Effect::soft(source(h!("shapes"))?, self.sigma).cast()?, SLOPE);
        let brush = c.CreateEffectFactory(&Effect::masked(glass.cast()?, shape.cast()?))?.CreateBrush()?;
        brush.SetSourceParameter(h!("shapes"), &self.mask)?;
        if let Some(b) = &behind {
            brush.SetSourceParameter(h!("behind"), b)?;
        }
        self.body.SetBrush(&brush)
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
        // What comes out of another piece fades in, but it is a drop from the start and until the end.
        let v = self.shadowing(&carrier.visual, "Min(v.Opacity * 4, 1)")?;
        let own = self.shadowing(&glass.root, "v.Opacity")?;
        v.Children()?.InsertAtTop(&own)?;
        let shape = c.CreateShapeVisual()?;
        shape.SetSize(self.shapes.Size()?)?;
        let s = c.CreateSpriteShapeWithGeometry(&glass.outline()?)?;
        s.SetFillBrush(&c.CreateColorBrushWithColor(ui_color(Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }))?)?;
        shape.Shapes()?.Append(&s)?;
        own.Children()?.InsertAtTop(&shape)?;
        self.shapes.Children()?.InsertAtTop(&v)?;
        carrier.bead.replace(Some(Bead { shapes: self.shapes.clone(), visual: v }));
        Ok(())
    }
    /// Have it in this part of the overlay, or not at all: it costs a little, and at rest there is nothing to see of it.
    pub fn show(&self, area: Option<Rect>) -> Result<()> {
        if let Some(a) = area {
            let at = Vector2 { X: a.x, Y: a.y };
            self.picture.SetSourceOffset(at)?;
            self.picture.SetSourceSize(Vector2 { X: a.w, Y: a.h })?;
            self.mask.SetOffset(at)?;
            self.clip.SetLeftInset(a.x)?;
            self.clip.SetTopInset(a.y)?;
            self.clip.SetRightInset(self.size.0 - a.right())?;
            self.clip.SetBottomInset(self.size.1 - a.bottom())?;
        }
        self.visual.SetIsVisible(area.is_some())
    }
}
