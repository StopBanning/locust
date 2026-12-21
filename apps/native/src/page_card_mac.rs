//! The web view of a page that runs in its turn's card: WebKit's own, but for the wheel, which goes on to the
//! conversation where the page has no further to scroll (core `page_wheel`).
use crate::browser::Shared;
use locust_core::page_wheel::{Part, To, Wheel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, sel};
use objc2_app_kit::{NSEvent, NSEventPhase, NSView};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};
use objc2_web_kit::{WKWebView, WKWebViewConfiguration};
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
