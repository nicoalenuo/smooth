//! Minimal effect graph nodes for `CompositionEffectFactory`: the compositor only needs to be
//! told which Direct2D effect it is and what its properties are.
use windows::core::*;
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectSource_Impl, IGraphicsEffect_Impl};
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COMPOSITE_MODE_SOURCE_OVER;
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
    id: GUID,
    values: Vec<Value>,
    sources: Vec<IGraphicsEffectSource>,
}

impl Effect {
    pub fn saturation(source: IGraphicsEffectSource, amount: f32) -> IGraphicsEffect {
        Effect { id: CLSID_D2D1Saturation, values: vec![Value::F32(amount)], sources: vec![source] }.into()
    }
    pub fn blur(source: IGraphicsEffectSource, sigma: f32) -> IGraphicsEffect {
        // Deviation, optimisation (balanced), border (hard: no transparent edge creeping in).
        Effect { id: CLSID_D2D1GaussianBlur, values: vec![Value::F32(sigma), Value::U32(1), Value::U32(1)], sources: vec![source] }.into()
    }
    /// The same with nothing around it, for shapes that end in the picture.
    pub fn soft(source: IGraphicsEffectSource, sigma: f32) -> IGraphicsEffect {
        Effect { id: CLSID_D2D1GaussianBlur, values: vec![Value::F32(sigma), Value::U32(1), Value::U32(0)], sources: vec![source] }.into()
    }
    /// Everywhere either there or not, with an edge of about `1 / slope`: what is at least half there stays.
    pub fn firm(source: IGraphicsEffectSource, slope: f32) -> IGraphicsEffect {
        let same = || [Value::F32(0.0), Value::F32(1.0), Value::Bool(true)];
        let alpha = [Value::F32(0.5 - slope / 2.0), Value::F32(slope), Value::Bool(false), Value::Bool(true)];
        Effect { id: CLSID_D2D1LinearTransfer, values: same().into_iter().chain(same()).chain(same()).chain(alpha).collect(), sources: vec![source] }.into()
    }
    pub fn color(rgba: [f32; 4]) -> IGraphicsEffect {
        Effect { id: CLSID_D2D1Flood, values: vec![Value::Color(rgba)], sources: vec![] }.into()
    }
    /// One picture on another.
    pub fn over(below: IGraphicsEffectSource, above: IGraphicsEffectSource) -> IGraphicsEffect {
        Effect { id: CLSID_D2D1Composite, values: vec![Value::U32(D2D1_COMPOSITE_MODE_SOURCE_OVER.0 as u32)], sources: vec![below, above] }.into()
    }
    /// As much of a picture as there is of `mask`.
    pub fn masked(source: IGraphicsEffectSource, mask: IGraphicsEffectSource) -> IGraphicsEffect {
        Effect { id: CLSID_D2D1AlphaMask, values: vec![], sources: vec![source, mask] }.into()
    }
}

impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(HSTRING::new())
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
    fn GetNamedPropertyMapping(&self, _: &PCWSTR, _: *mut u32, _: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING) -> Result<()> {
        Err(E_INVALIDARG.into())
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
