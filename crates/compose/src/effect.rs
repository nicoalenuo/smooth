//! Minimal effect graph nodes for `CompositionEffectFactory`: the compositor only needs to be
//! told which Direct2D effect it is and what its properties are.
use windows::core::*;
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectSource_Impl, IGraphicsEffect_Impl};
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COMPOSITE_MODE_SOURCE_OUT, D2D1_COMPOSITE_MODE_SOURCE_OVER};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::System::WinRT::Graphics::Direct2D::*;

pub enum Value {
    F32(f32),
    U32(u32),
    Bool(bool),
    Color([f32; 4]),
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
pub struct Effect {
    /// What its numbers go by for those who want to change them later.
    name: HSTRING,
    id: GUID,
    values: Vec<Value>,
    sources: Vec<IGraphicsEffectSource>,
}

impl Effect {
    pub fn saturation(source: IGraphicsEffectSource, amount: f32) -> IGraphicsEffect {
        Effect { name: HSTRING::new(), id: CLSID_D2D1Saturation, values: vec![Value::F32(amount)], sources: vec![source] }.into()
    }
    pub fn blur(source: IGraphicsEffectSource, sigma: f32) -> IGraphicsEffect {
        // Deviation, optimisation (balanced), border (hard: no transparent edge creeping in).
        Effect { name: HSTRING::new(), id: CLSID_D2D1GaussianBlur, values: vec![Value::F32(sigma), Value::U32(1), Value::U32(1)], sources: vec![source] }.into()
    }
    /// The same with nothing around it, for shapes that end in the picture. `name.BlurAmount` is how far it goes.
    pub fn soft(name: &str, source: IGraphicsEffectSource, sigma: f32) -> IGraphicsEffect {
        Effect { name: name.into(), id: CLSID_D2D1GaussianBlur, values: vec![Value::F32(sigma), Value::U32(2), Value::U32(0)], sources: vec![source] }.into()
    }
    /// Everywhere either there or not, with an edge of about `1 / slope`: what is at least half there stays. How much that is
    /// goes by `name.AlphaOffset` and `name.AlphaSlope`, which belong together, see `offset`.
    pub fn firm(name: &str, source: IGraphicsEffectSource, slope: f32) -> IGraphicsEffect {
        let same = || [Value::F32(0.0), Value::F32(1.0), Value::Bool(true)];
        let alpha = [Value::F32(Effect::offset(slope)), Value::F32(slope), Value::Bool(false), Value::Bool(true)];
        Effect { name: name.into(), id: CLSID_D2D1LinearTransfer, values: same().into_iter().chain(same()).chain(same()).chain(alpha).collect(), sources: vec![source] }.into()
    }
    /// What keeps the half where it is with that slope.
    pub fn offset(slope: f32) -> f32 {
        Effect::offset_at(0.5, slope)
    }
    /// What puts the edge where there is that much of it.
    pub fn offset_at(part: f32, slope: f32) -> f32 {
        0.5 - slope * part
    }
    pub fn color(rgba: [f32; 4]) -> IGraphicsEffect {
        Effect { name: HSTRING::new(), id: CLSID_D2D1Flood, values: vec![Value::Color(rgba)], sources: vec![] }.into()
    }
    /// One picture on another.
    pub fn over(below: IGraphicsEffectSource, above: IGraphicsEffectSource) -> IGraphicsEffect {
        Effect { name: HSTRING::new(), id: CLSID_D2D1Composite, values: vec![Value::U32(D2D1_COMPOSITE_MODE_SOURCE_OVER.0 as u32)], sources: vec![below, above] }.into()
    }
    /// What there is of one picture where there is nothing of the other.
    pub fn without(picture: IGraphicsEffectSource, other: IGraphicsEffectSource) -> IGraphicsEffect {
        Effect { name: HSTRING::new(), id: CLSID_D2D1Composite, values: vec![Value::U32(D2D1_COMPOSITE_MODE_SOURCE_OUT.0 as u32)], sources: vec![other, picture] }.into()
    }
    /// As much of a picture as there is of `mask`.
    pub fn masked(source: IGraphicsEffectSource, mask: IGraphicsEffectSource) -> IGraphicsEffect {
        Effect { name: HSTRING::new(), id: CLSID_D2D1AlphaMask, values: vec![], sources: vec![source, mask] }.into()
    }
}

impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(self.name.clone())
    }
    fn SetName(&self, _: &HSTRING) -> Result<()> {
        Ok(())
    }
}
impl IGraphicsEffectSource_Impl for Effect_Impl {}
impl IGraphicsEffectD2D1Interop_Impl for Effect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(self.id)
    }
    // Only the compositor calls this, with places of its own to write to.
    #[allow(clippy::not_unsafe_ptr_arg_deref)]
    fn GetNamedPropertyMapping(&self, name: &PCWSTR, index: *mut u32, mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING) -> Result<()> {
        // Of the others only the first number is ever changed.
        unsafe {
            index.write(match name.to_string()?.as_str() {
                "AlphaOffset" => D2D1_LINEARTRANSFER_PROP_ALPHA_Y_INTERCEPT.0 as u32,
                "AlphaSlope" => D2D1_LINEARTRANSFER_PROP_ALPHA_SLOPE.0 as u32,
                _ => 0,
            });
            mapping.write(GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT);
        }
        Ok(())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(self.values.len() as u32)
    }
    fn GetProperty(&self, i: u32) -> Result<IPropertyValue> {
        match self.values.get(i as usize) {
            Some(Value::F32(v)) => PropertyValue::CreateSingle(*v)?.cast(),
            Some(Value::U32(v)) => PropertyValue::CreateUInt32(*v)?.cast(),
            Some(Value::Bool(v)) => PropertyValue::CreateBoolean(*v)?.cast(),
            Some(Value::Color(v)) => PropertyValue::CreateSingleArray(v)?.cast(),
            None => Err(E_INVALIDARG.into()),
        }
    }
    fn GetSource(&self, i: u32) -> Result<IGraphicsEffectSource> {
        self.sources.get(i as usize).cloned().ok_or_else(|| E_INVALIDARG.into())
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(self.sources.len() as u32)
    }
}
