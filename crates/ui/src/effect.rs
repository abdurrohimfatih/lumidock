//! D2D effects described to Composition: the blurred backdrop, kept vivid, and blurred
//! further when the user wants it softer.

use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::*;
use windows::UI::Composition::*;
use windows::Win32::Foundation::{E_BOUNDS, E_INVALIDARG};
use windows::Win32::Graphics::Direct2D::{CLSID_D2D1GaussianBlur, CLSID_D2D1Saturation};
use windows::Win32::System::WinRT::Graphics::Direct2D::*;
use windows::core::*;

const BACKDROP: &str = "backdrop";

/// The few kinds of property these effects take.
#[derive(Clone, Copy)]
enum Property {
    Float(f32),
    Unsigned(u32),
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Effect {
    id: GUID,
    name: &'static str,
    source: IGraphicsEffectSource,
    properties: Vec<Property>,
}

impl IGraphicsEffectSource_Impl for Effect_Impl {}

impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(HSTRING::from(self.name))
    }
    fn SetName(&self, _name: &HSTRING) -> Result<()> {
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for Effect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(self.id)
    }
    fn GetNamedPropertyMapping(
        &self,
        _name: &PCWSTR,
        _index: *mut u32,
        _mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        Err(E_INVALIDARG.into())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(self.properties.len() as u32)
    }
    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        match self.properties.get(index as usize) {
            Some(Property::Float(v)) => PropertyValue::CreateSingle(*v)?.cast(),
            Some(Property::Unsigned(v)) => PropertyValue::CreateUInt32(*v)?.cast(),
            None => Err(E_BOUNDS.into()),
        }
    }
    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        match index {
            0 => Ok(self.source.clone()),
            _ => Err(E_BOUNDS.into()),
        }
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
}

/// The desktop behind the window, blurred by DWM, blurred further by `blur` (the standard
/// deviation in pixels; 0 adds none), with saturation boosted.
pub fn vivid_backdrop(compositor: &Compositor, amount: f32, blur: f32) -> Result<CompositionBrush> {
    let host = compositor.CreateHostBackdropBrush()?;
    let mut source: IGraphicsEffectSource =
        CompositionEffectSourceParameter::Create(&HSTRING::from(BACKDROP))?.cast()?;
    if blur > 0.0 {
        let effect: IGraphicsEffect = Effect {
            id: CLSID_D2D1GaussianBlur,
            name: "blur",
            source,
            // Standard deviation, optimization (balanced), border mode (hard: the edge
            // of the window does not fade out).
            properties: vec![
                Property::Float(blur),
                Property::Unsigned(1),
                Property::Unsigned(1),
            ],
        }
        .into();
        source = effect.cast()?;
    }
    let effect: IGraphicsEffect = Effect {
        id: CLSID_D2D1Saturation,
        name: "saturation",
        source,
        properties: vec![Property::Float(amount)],
    }
    .into();
    let brush = compositor.CreateEffectFactory(&effect)?.CreateBrush()?;
    brush.SetSourceParameter(&HSTRING::from(BACKDROP), &host)?;
    brush.cast()
}
