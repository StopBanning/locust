//! The ghost's slow float (`lcBotFloat`) handed to Core Animation while the ghost is alone on screen: a repeating
//! keyframe animation on the overlay's Metal layer, which the window server plays at the display's own rate while the
//! app sleeps, as Electron's compositor plays the CSS float. Drawn by the app instead, the float was a frame 30 times a
//! second at rest (Colin, 2 Dec: "5% is still too much"). With the bubble or a panel showing, the whole layer would bob
//! with it, so the app floats the ghost itself (`State::float_offset`), on the same clock, so the hand-over never jumps.

#[cfg(any(target_os = "macos", test))]
use crate::buddy::{FLOAT_RISE, PET};

#[cfg(any(target_os = "macos", test))]
/// The float's keyframes for Core Animation: (fraction of the period, points up), from `lcBotFloat`'s curve.
pub(crate) fn keyframes() -> Vec<(f64, f64)> {
    crate::buddy_view::FLOAT_CURVE.iter().map(|[t, v]| (f64::from(*t), f64::from(v * FLOAT_RISE * PET))).collect()
}

/// The clock both floats run on, in seconds: Core Animation's own (`CACurrentMediaTime`), so the layer's float and the
/// app's agree to the frame. `None` in tests, which pass their own.
pub(crate) fn media_now() -> Option<f64> {
    #[cfg(all(target_os = "macos", not(test)))]
    {
        #[link(name = "QuartzCore", kind = "framework")]
        unsafe extern "C" {
            fn CACurrentMediaTime() -> f64;
        }
        // SAFETY: a pure clock read, callable from any thread.
        Some(unsafe { CACurrentMediaTime() })
    }
    #[cfg(not(all(target_os = "macos", not(test))))]
    {
        None
    }
}

/// Puts the float on the Metal layer of the overlay window numbered `window` (on), or takes it off. True when the
/// layer was found. The main thread only; never in tests.
#[cfg(all(target_os = "macos", not(test)))]
pub(crate) fn set_on_layer(window: u32, on: bool) -> bool {
    use crate::buddy::FLOAT_PERIOD_S;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::NSString;

    const KEY: &str = "locust-buddy-float";
    // SAFETY: AppKit and Core Animation calls on the main thread (the overlay's poll), on objects they hand back.
    unsafe {
        let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        let windows: Retained<AnyObject> = msg_send![&*app, windows];
        let count: usize = msg_send![&*windows, count];
        let mut layer: Option<Retained<AnyObject>> = None;
        for i in 0..count {
            let w: Retained<AnyObject> = msg_send![&*windows, objectAtIndex: i];
            let number: isize = msg_send![&*w, windowNumber];
            if number != window as isize {
                continue;
            }
            let view: Option<Retained<AnyObject>> = msg_send![&*w, contentView];
            let Some(view) = view else { break };
            let root: Option<Retained<AnyObject>> = msg_send![&*view, layer];
            let Some(root) = root else { break };
            let metal = class!(CAMetalLayer);
            let is_metal: bool = msg_send![&*root, isKindOfClass: metal];
            if is_metal {
                layer = Some(root);
                break;
            }
            let subs: Option<Retained<AnyObject>> = msg_send![&*root, sublayers];
            if let Some(subs) = subs {
                let n: usize = msg_send![&*subs, count];
                for j in 0..n {
                    let sub: Retained<AnyObject> = msg_send![&*subs, objectAtIndex: j];
                    let is_metal: bool = msg_send![&*sub, isKindOfClass: metal];
                    if is_metal {
                        layer = Some(sub);
                        break;
                    }
                }
            }
            break;
        }
        let Some(layer) = layer else { return false };
        let key = NSString::from_str(KEY);
        if !on {
            let _: () = msg_send![&*layer, removeAnimationForKey: &*key];
            return true;
        }
        let frames = keyframes();
        let number = |v: f64| -> Retained<AnyObject> { msg_send![class!(NSNumber), numberWithDouble: v] };
        let array = |items: Vec<Retained<AnyObject>>| -> Retained<AnyObject> {
            let ptrs: Vec<*const AnyObject> = items.iter().map(|o| Retained::as_ptr(o)).collect();
            msg_send![class!(NSArray), arrayWithObjects: ptrs.as_ptr(), count: ptrs.len()]
        };
        let times = array(frames.iter().map(|(t, _)| number(*t)).collect());
        // The overlay's layer is flipped (its y runs down the window, measured on screen 2 Dec: a positive translation
        // sank the ghost), so a lift is a negative translation.
        let values = array(frames.iter().map(|(_, v)| number(-*v)).collect());
        let anim: Retained<AnyObject> =
            msg_send![class!(CAKeyframeAnimation), animationWithKeyPath: &*NSString::from_str("transform.translation.y")];
        let _: () = msg_send![&*anim, setKeyTimes: &*times];
        let _: () = msg_send![&*anim, setValues: &*values];
        let _: () = msg_send![&*anim, setDuration: FLOAT_PERIOD_S];
        let _: () = msg_send![&*anim, setRepeatCount: f32::INFINITY];
        // Begun on a whole period of the shared clock, so its phase is the app's float's (`float_lift`).
        let now = media_now().unwrap_or(0.0);
        let local: f64 = msg_send![&*layer, convertTime: now, fromLayer: std::ptr::null::<AnyObject>()];
        let _: () = msg_send![&*anim, setBeginTime: local - now.rem_euclid(FLOAT_PERIOD_S)];
        let _: () = msg_send![&*layer, addAnimation: &*anim, forKey: &*key];
        true
    }
}

#[cfg(not(all(target_os = "macos", not(test))))]
pub(crate) fn set_on_layer(_window: u32, _on: bool) -> bool {
    false
}
