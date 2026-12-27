//! The web view of a page that runs in its turn's card: WebKit's own, but for the wheel, which goes on to the
//! conversation where the page has no further to scroll (core `page_wheel`).
use crate::browser::Shared;
use locust_core::page_wheel::{Part, To, Wheel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, sel};
use objc2_app_kit::{NSEvent, NSEventPhase, NSView};
use locust_core::page_still::{Picture, width_to_take};
use objc2_app_kit::NSImage;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo, kCGColorSpaceSRGB};
use objc2_foundation::{NSError, NSNumber, NSObjectProtocol, NSPoint, NSRect, NSSize};
use objc2_web_kit::{WKSnapshotConfiguration, WKWebView, WKWebViewConfiguration};
use std::cell::RefCell;

struct Ivars {
    host: Shared,
    id: u64,
    wheel: RefCell<Wheel>,
}

define_class!(
    #[unsafe(super(WKWebView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LocustPageInItsTurn"]
    #[ivars = Ivars]
    struct CardView;
    impl CardView {
        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            let to = self.whose(event);
            if to != To::Thread {
                let _: () = unsafe { msg_send![super(self), scrollWheel: event] };
            }
            if to != To::Page && let Some(next) = unsafe { self.nextResponder() } {
                next.scrollWheel(event);
            }
        }
    }
);

impl CardView {
    fn whose(&self, event: &NSEvent) -> To {
        let ended = |phase: NSEventPhase| phase == NSEventPhase::Ended || phase == NSEventPhase::Cancelled;
        let (phase, glide) = (event.phase(), event.momentumPhase());
        let part = if glide == NSEventPhase::Began {
            Part::GlideStart
        } else if ended(glide) {
            Part::GlideEnd
        } else if glide != NSEventPhase::None {
            Part::Glide
        } else if phase == NSEventPhase::None {
            Part::Notch
        } else if phase == NSEventPhase::Began || phase == NSEventPhase::MayBegin {
            Part::Start
        } else if ended(phase) {
            Part::End
        } else {
            Part::Move
        };
        let ivars = self.ivars();
        let room = crate::invariants::lock(&ivars.host).tabs.iter().find(|t| t.id == ivars.id).map_or([false; 2], |t| t.room);
        ivars.wheel.borrow_mut().send(part, event.scrollingDeltaY(), room)
    }
}

/// A web view for tab `id`, made with `config`.
pub(super) fn view(mtm: MainThreadMarker, config: &WKWebViewConfiguration, host: &Shared, id: u64) -> Retained<WKWebView> {
    let this = CardView::alloc(mtm).set_ivars(Ivars { host: host.clone(), id, wheel: RefCell::default() });
    let first = NSRect::new(NSPoint::new(0., 0.), NSSize::new(1., 1.));
    // SAFETY: WKWebView's designated initializer, on the main thread.
    let view: Retained<CardView> = unsafe { msg_send![super(this), initWithFrame: first, configuration: config] };
    // A page that cannot scroll must not bounce while the conversation scrolls. Private to WebKit, so asked for first.
    if view.respondsToSelector(sel!(_setRubberBandingEnabled:)) {
        let _: () = unsafe { msg_send![&*view, _setRubberBandingEnabled: 0usize] };
    }
    view.into_super()
}

/// What `view` is seen through: it shows the part of the page the conversation's scroll lets show, and only that part
/// takes the pointer.
pub(super) fn window_onto(mtm: MainThreadMarker, view: &WKWebView) -> Retained<NSView> {
    let frame = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
    frame.setWantsLayer(true);
    frame.setClipsToBounds(true);
    frame.addSubview(view);
    frame.setHidden(true);
    frame
}

/// Cuts the page to its card's corners, which Rune's clip cannot do to a view that lies over it.
pub(super) fn round(frame: &NSView, round: crate::browser::Round) {
    let Some(layer) = frame.layer() else { return };
    // CACornerMask: the two at the least y, then the two at the greatest. A plain NSView counts up from its bottom edge.
    let corners = if round.bottom { 0b0011usize } else { 0 } | if round.top { 0b1100 } else { 0 };
    layer.setCornerRadius(round.radius.into());
    // SAFETY: a CALayer property since macOS 10.13, set on the main thread; the mask is an NSUInteger.
    let _: () = unsafe { msg_send![&*layer, setMaskedCorners: corners] };
}

/// A still picture of what `view` shows, once WebKit has painted it; `done` is told either way, and never keeps the view.
#[cfg_attr(test, allow(dead_code))] // no web view in a test, so no picture is taken
pub(super) fn picture(view: Option<&WKWebView>, done: impl Fn(Option<Picture>) + 'static) {
    let (Some(view), Some(mtm)) = (view, MainThreadMarker::new()) else { return done(None) };
    let size = view.bounds().size;
    let scale = view.window().map_or(2., |window| window.backingScaleFactor());
    let wide = width_to_take([size.width, size.height], scale);
    // SAFETY: WebKit hands the handler an image or null, on the main thread.
    let taken = block2::RcBlock::new(move |image: *mut NSImage, _error: *mut NSError| done(unsafe { image.as_ref() }.and_then(pixels)));
    // SAFETY: made and called on the main thread; the handler has the shape WebKit asks for.
    unsafe {
        let config = WKSnapshotConfiguration::new(mtm);
        config.setAfterScreenUpdates(true);
        if wide < size.width { config.setSnapshotWidth(Some(&NSNumber::new_f64(wide))); }
        view.takeSnapshotWithConfiguration_completionHandler(Some(&config), &taken);
    }
}

/// `image` as Rune draws one: sRGB, four bytes a pixel, rows top first.
#[cfg_attr(test, allow(dead_code))] // no web view in a test, so no picture is taken
fn pixels(image: &NSImage) -> Option<Picture> {
    // SAFETY: no rectangle, context or hints: the image's own best picture of itself.
    let image = unsafe { image.CGImageForProposedRect_context_hints(std::ptr::null_mut(), None, None) }?;
    let (width, height) = (CGImage::width(Some(&image)), CGImage::height(Some(&image)));
    if width == 0 || height == 0 { return None; }
    let mut rgba = vec![0u8; width * height * 4];
    // SAFETY: a constant Core Graphics exports.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    // SAFETY: `rgba` holds `height` rows of `width` four-byte pixels, and outlives the context.
    let context = unsafe {
        CGBitmapContextCreate(rgba.as_mut_ptr().cast(), width, height, 8, width * 4, Some(&space), CGImageAlphaInfo::PremultipliedLast.0)
    }?;
    // A page is drawn on white where it draws nothing itself, so its pixels are opaque, and straight alpha is the same.
    CGContext::draw_image(Some(&context), CGRect::new(CGPoint::new(0., 0.), CGSize::new(width as f64, height as f64)), Some(&image));
    drop(context);
    Some(Picture { width: width as u32, height: height as u32, rgba })
}
