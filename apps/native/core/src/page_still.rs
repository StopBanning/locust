//! When a still picture of a running page stands in for it. A web view lies over everything the window draws, so where
//! something opens over the page the view gives way, and the picture drawn under it is what is seen instead.
//!
//! The order is what keeps it from flashing. The picture lies under the view for as long as there is one, so the view
//! can come back at any moment. To give way, a new picture is asked for first; the view goes once that has been drawn.

/// How long a page is waited for before it gives way without a new picture. One takes a few milliseconds; a page whose
/// script does not let go gives none until it does.
pub const PATIENCE: f64 = 0.25;
/// How long a page that starts again stands behind its last picture, if its own first paint has not come by then.
pub const START_PATIENCE: f64 = 2.;
/// Frames between a picture's arrival and the view giving way: one that draws it, and one for that to reach the screen
/// (the window keeps up to two in hand).
const FRAMES: u8 = 2;
/// The most pixels kept of one page, at four bytes each. The widest card (840 by 359 points) at twice its points has
/// 1.21 million.
pub const MOST_PIXELS: f64 = 1_250_000.;
/// How many pages' pictures are kept at once.
pub const MOST_PICTURES: usize = 4;
/// A page that scrolls beside its own picture is pictured again no more often than this.
pub const AGAIN: f64 = 0.1;

/// A picture of a page, in memory only. Rows top first, sRGB.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// How many pages that are scrolled away stay open, hidden, so that they come back where they were. A small one keeps
/// 13 to 24 MB for itself, one full of canvases well over 100; the one out of sight the longest is closed.
pub const MOST_AWAY: usize = 3;
/// How long a page has been behind its picture before it is hidden there too. WebKit then stops its animation and slows
/// its timers, and tells the page it is hidden. Electron's frame runs on under whatever covers it, so a game or a
/// countdown must not notice a menu or a look at Settings: only a page nobody has seen for a good while rests.
pub const REST_AFTER: f64 = 30.;

/// How wide, in points, a page of `size` points is pictured on a screen of `scale` pixels to the point: as it is, unless
/// that is more than `MOST_PIXELS`.
pub fn width_to_take([w, h]: [f64; 2], scale: f64) -> f64 {
    let pixels = w * h * scale * scale;
    if pixels <= MOST_PIXELS { w } else { w * (MOST_PIXELS / pixels).sqrt() }
}

/// How much of the page the view gives up to the picture under it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd)]
pub enum Gives {
    #[default]
    Nothing,
    /// The strip at the end of the conversation's scroll.
    Strip,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Ask {
    number: u64,
    until: f64,
    frames: u8,
}

/// One page's view, and the picture it is waiting for before it gives more way.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Still {
    pub gives: Gives,
    ask: Option<Ask>,
}

impl Still {
    /// A page that starts again behind the picture it left.
    pub fn behind() -> Still {
        Still { gives: Gives::All, ask: None }
    }

    /// What the view gives up right now. Coming back never waits, and neither does a page that has nothing to picture.
    pub fn now(&self, wanted: Gives, pictured: bool) -> Gives {
        if pictured { self.gives.min(wanted) } else { wanted }
    }

    /// Whether the next look has anything to do.
    pub fn due(&self, wanted: Gives) -> bool {
        self.gives != wanted && self.ask.is_none()
    }

    /// One look, once a frame at most. `landed` is the number of the newest picture that has arrived; true asks for
    /// another, numbered `next`.
    pub fn step(&mut self, wanted: Gives, pictured: bool, next: u64, landed: u64, now: f64) -> bool {
        if !pictured || wanted <= self.gives {
            *self = Still { gives: wanted, ask: None };
            return false;
        }
        match &mut self.ask {
            None => {
                self.ask = Some(Ask { number: next, until: now + PATIENCE, frames: FRAMES });
                return true;
            }
            Some(ask) if landed < ask.number && now < ask.until => {}
            Some(ask) if ask.frames > 0 => ask.frames -= 1,
            Some(_) => *self = Still { gives: wanted, ask: None },
        }
        false
    }

    /// How long until it has to be looked at again, though nothing else happens.
    pub fn wait(&self, landed: u64, now: f64) -> Option<f64> {
        let ask = self.ask?;
        Some(if landed < ask.number { (ask.until - now).max(0.) } else { 0. })
    }
}

/// Whether two rectangles, `[x, y, w, h]`, share any ground.
pub fn meets(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

#[cfg(test)]
mod tests {
    use super::*;
    use Gives::*;

    #[test]
    fn the_view_goes_only_once_its_new_picture_has_been_drawn() {
        let mut still = Still::default();
        assert!(still.step(All, true, 4, 3, 1.), "asks for one");
        assert!(!still.step(All, true, 5, 3, 1.01), "once, and an older picture will not do");
        assert_eq!((still.gives, still.now(All, true)), (Nothing, Nothing));
        for _ in 0..FRAMES {
            assert!(!still.step(All, true, 5, 4, 1.02));
            assert_eq!(still.gives, Nothing, "drawn, but not yet on the screen");
            assert_eq!(still.wait(4, 1.02), Some(0.));
        }
        still.step(All, true, 5, 4, 1.05);
        assert_eq!((still.gives, still.wait(4, 1.05)), (All, None));
    }

    #[test]
    fn it_is_back_at_once() {
        let mut still = Still::behind();
        assert_eq!(still.now(Nothing, true), Nothing);
        assert!(!still.step(Nothing, true, 2, 1, 1.));
        assert_eq!(still, Still::default());
        // What closes before the picture is here leaves the page alone, and the next one asks anew.
        assert!(still.step(All, true, 2, 1, 1.));
        still.step(Nothing, true, 3, 1, 1.);
        assert_eq!(still, Still::default());
        assert!(still.step(All, true, 3, 2, 1.));
    }

    #[test]
    fn a_page_that_gives_no_picture_goes_all_the_same() {
        let mut still = Still::default();
        still.step(All, true, 1, 0, 1.);
        assert!(still.wait(0, 1.1).is_some_and(|w| (w - 0.15).abs() < 1e-9));
        for _ in 0..=FRAMES { still.step(All, true, 2, 0, 1. + PATIENCE); }
        assert_eq!(still.gives, All);
        // Nothing to picture yet, a page still loading: no wait at all.
        let mut still = Still::default();
        assert_eq!(still.now(All, false), All);
        assert!(!still.step(All, false, 1, 0, 1.));
        assert_eq!(still.gives, All);
    }

    #[test]
    fn a_strip_stays_given_while_the_rest_waits() {
        let mut still = Still { gives: Strip, ask: None };
        assert!(still.due(All) && !still.due(Strip));
        assert!(still.step(All, true, 2, 1, 1.));
        assert_eq!(still.now(All, true), Strip);
        assert!(!still.due(All), "waiting for its picture");
        // The other way it only gives back.
        let mut still = Still::behind();
        assert!(!still.step(Strip, true, 2, 1, 1.));
        assert_eq!(still.gives, Strip);
    }

    #[test]
    fn a_picture_is_bounded_and_keeps_its_shape() {
        assert_eq!(width_to_take([840., 359.], 2.), 840.);
        let w = width_to_take([3000., 359.], 2.);
        assert!(w < 3000. && (w * w * 359. / 3000. * 4. - MOST_PIXELS).abs() < 1.);
    }

    #[test]
    fn only_shared_ground_meets() {
        let page = [100., 100., 500., 359.];
        assert!(meets(page, [550., 400., 200., 200.]));
        assert!(meets(page, [0., 0., 2000., 2000.]));
        assert!(!meets(page, [600., 100., 50., 50.]), "side by side");
        assert!(!meets(page, [100., 459., 50., 50.]), "just under it");
    }
}
