//! Animations that DWM runs by itself, so they cost this process nothing per frame.

use std::time::Duration;

use windows::Foundation::TimeSpan;
use windows::UI::Composition::*;
use windows::core::{HSTRING, Interface, Result};

fn span(duration: Duration) -> TimeSpan {
    // 100 ns units.
    TimeSpan {
        Duration: (duration.as_nanos() / 100) as i64,
    }
}

#[derive(Clone, Copy)]
pub enum Property {
    Offset,
    Size,
    Color,
}

/// Animations that make later changes of some properties glide instead of jump.
/// Build once, then switch on and off per visual with [`apply`].
pub fn collection(
    compositor: &Compositor,
    properties: &[Property],
    duration: Duration,
) -> Result<ImplicitAnimationCollection> {
    // Fast start, soft landing: a retargeted animation still moves at once.
    let ease = compositor.CreateCubicBezierEasingFunction(
        windows_numerics::Vector2 { X: 0.2, Y: 0.8 },
        windows_numerics::Vector2 { X: 0.2, Y: 1.0 },
    )?;
    let collection = compositor.CreateImplicitAnimationCollection()?;
    for property in properties {
        let (name, animation): (HSTRING, CompositionAnimation) = match property {
            Property::Offset => {
                let animation = compositor.CreateVector3KeyFrameAnimation()?;
                animation.InsertExpressionKeyFrameWithEasingFunction(
                    1.0,
                    &"this.FinalValue".into(),
                    &ease,
                )?;
                animation.SetDuration(span(duration))?;
                animation.SetTarget(&"Offset".into())?;
                ("Offset".into(), animation.cast()?)
            }
            Property::Size => {
                let animation = compositor.CreateVector2KeyFrameAnimation()?;
                animation.InsertExpressionKeyFrameWithEasingFunction(
                    1.0,
                    &"this.FinalValue".into(),
                    &ease,
                )?;
                animation.SetDuration(span(duration))?;
                animation.SetTarget(&"Size".into())?;
                ("Size".into(), animation.cast()?)
            }
            Property::Color => {
                let animation = compositor.CreateColorKeyFrameAnimation()?;
                animation.InsertExpressionKeyFrameWithEasingFunction(
                    1.0,
                    &"this.FinalValue".into(),
                    &ease,
                )?;
                animation.SetDuration(span(duration))?;
                animation.SetTarget(&"Color".into())?;
                ("Color".into(), animation.cast()?)
            }
        };
        collection.Insert(&name, &animation)?;
    }
    Ok(collection)
}

/// Switches gliding on (`Some`) or off (`None`) for one object.
pub fn apply<T: Interface>(target: &T, glide: Option<&ImplicitAnimationCollection>) -> Result<()> {
    target
        .cast::<CompositionObject>()?
        .SetImplicitAnimations(glide)
}

/// Hops upwards by `height` pixels, repeating until [`stop_bounce`].
pub fn start_bounce(compositor: &Compositor, visual: &Visual, height: f32) -> Result<()> {
    let animation = compositor.CreateScalarKeyFrameAnimation()?;
    let up = compositor.CreateCubicBezierEasingFunction(
        windows_numerics::Vector2 { X: 0.2, Y: 0.7 },
        windows_numerics::Vector2 { X: 0.4, Y: 1.0 },
    )?;
    let down = compositor.CreateCubicBezierEasingFunction(
        windows_numerics::Vector2 { X: 0.6, Y: 0.0 },
        windows_numerics::Vector2 { X: 0.8, Y: 0.3 },
    )?;
    animation.InsertKeyFrame(0.0, 0.0)?;
    animation.InsertKeyFrameWithEasingFunction(0.5, -height, &up)?;
    animation.InsertKeyFrameWithEasingFunction(1.0, 0.0, &down)?;
    animation.SetDuration(span(Duration::from_millis(640)))?;
    animation.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
    visual.StartAnimation(&"Offset.Y".into(), &animation)
}

pub fn stop_bounce(visual: &Visual) -> Result<()> {
    visual.StopAnimation(&"Offset.Y".into())?;
    visual.SetOffset(windows_numerics::Vector3::default())
}

/// Appears from nothing.
pub fn fade_in(compositor: &Compositor, visual: &Visual, duration: Duration) -> Result<()> {
    let animation = compositor.CreateScalarKeyFrameAnimation()?;
    animation.InsertKeyFrame(0.0, 0.0)?;
    animation.InsertKeyFrame(1.0, 1.0)?;
    animation.SetDuration(span(duration))?;
    visual.StartAnimation(&"Opacity".into(), &animation)
}

/// On and off like a text cursor, starting on; repeats until the visual is gone.
pub fn blink(compositor: &Compositor, visual: &Visual) -> Result<()> {
    let animation = compositor.CreateScalarKeyFrameAnimation()?;
    // Held between pairs of equal frames, so it switches instead of fading.
    for (at, opacity) in [(0.0, 1.0), (0.5, 1.0), (0.51, 0.0), (0.99, 0.0), (1.0, 1.0)] {
        animation.InsertKeyFrame(at, opacity)?;
    }
    animation.SetDuration(span(Duration::from_millis(1060)))?;
    animation.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
    visual.StartAnimation(&"Opacity".into(), &animation)
}

/// Comes to rest at its place from `dx` pixels to the side.
pub fn slide_in(
    compositor: &Compositor,
    visual: &Visual,
    dx: f32,
    duration: Duration,
) -> Result<()> {
    let ease = compositor.CreateCubicBezierEasingFunction(
        windows_numerics::Vector2 { X: 0.2, Y: 0.8 },
        windows_numerics::Vector2 { X: 0.2, Y: 1.0 },
    )?;
    let at = |x| windows_numerics::Vector3 {
        X: x,
        Y: 0.0,
        Z: 0.0,
    };
    let animation = compositor.CreateVector3KeyFrameAnimation()?;
    animation.InsertKeyFrame(0.0, at(dx))?;
    animation.InsertKeyFrameWithEasingFunction(1.0, at(0.0), &ease)?;
    animation.SetDuration(span(duration))?;
    visual.StartAnimation(&"Offset".into(), &animation)
}
