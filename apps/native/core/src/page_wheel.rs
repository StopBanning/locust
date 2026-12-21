//! Whose the wheel is over a page that runs inside a scrolling conversation. Electron's page is a frame, and Chromium
//! gives a frame the wheel while it can still scroll that way, then the page around it; it settles this once, as a
//! trackpad gesture starts. WebKit's view keeps every wheel to itself, so the window settles it here.

/// Where one wheel event goes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum To {
    Page,
    Thread,
    /// The page has no further to go this way. It hears of it all the same: it may use the wheel itself (a map).
    Both,
}

/// What a wheel event is part of.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Part {
    /// One notch of a mouse wheel, on its own.
    Notch,
    /// Fingers came down on a trackpad here.
    Start,
    Move,
    End,
    /// What is left of the gesture once the fingers are up.
    Glide,
}

#[derive(Debug, Default)]
pub struct Wheel {
    /// The gesture under way began over this page. One that began over the conversation stays the conversation's, though
    /// the scroll brings a page under the pointer.
    here: bool,
    held: bool,
}

impl Wheel {
    /// `up` is how far the content is asked to come down (AppKit's `scrollingDeltaY`); `room` is whether the page can
    /// still go up, and down.
    pub fn send(&mut self, part: Part, up: f64, room: [bool; 2]) -> To {
        let can = (up > 0. && room[0]) || (up < 0. && room[1]);
        match part {
            Part::Notch => return if can { To::Page } else { To::Both },
            Part::Glide => return if self.held { To::Page } else { To::Both },
            Part::Start => (self.here, self.held) = (true, false),
            Part::Move | Part::End => {}
        }
        if !self.here {
            return To::Thread;
        }
        self.held |= can;
        self.here = part != Part::End;
        if self.held { To::Page } else { To::Both }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOWN: f64 = -40.;
    const SHORT: [bool; 2] = [false, false];
    const AT_ITS_TOP: [bool; 2] = [false, true];

    #[test]
    fn a_page_with_no_further_to_go_lets_the_conversation_scroll() {
        let mut wheel = Wheel::default();
        assert_eq!(wheel.send(Part::Notch, DOWN, SHORT), To::Both);
        assert_eq!(wheel.send(Part::Notch, -DOWN, AT_ITS_TOP), To::Both);
        for part in [Part::Start, Part::Move, Part::End, Part::Glide] {
            assert_eq!(wheel.send(part, DOWN, SHORT), To::Both, "{part:?}");
        }
    }

    #[test]
    fn a_page_that_can_scroll_keeps_the_wheel_to_the_end_of_the_gesture() {
        let mut wheel = Wheel::default();
        assert_eq!(wheel.send(Part::Notch, DOWN, AT_ITS_TOP), To::Page);
        assert_eq!(wheel.send(Part::Start, 0., AT_ITS_TOP), To::Both, "no way chosen yet");
        assert_eq!(wheel.send(Part::Move, DOWN, AT_ITS_TOP), To::Page);
        // It reached its end on the way: the conversation does not lurch on under the same flick.
        for part in [Part::Move, Part::End, Part::Glide] {
            assert_eq!(wheel.send(part, DOWN, [true, false]), To::Page, "{part:?}");
        }
        assert_eq!(wheel.send(Part::Start, DOWN, [true, false]), To::Both, "the next one goes on");
    }

    #[test]
    fn a_scroll_of_the_conversation_is_not_caught_by_a_page_passing_under_the_pointer() {
        let mut wheel = Wheel::default();
        assert_eq!(wheel.send(Part::Move, DOWN, AT_ITS_TOP), To::Thread);
        wheel.send(Part::Start, DOWN, AT_ITS_TOP);
        wheel.send(Part::End, DOWN, AT_ITS_TOP);
        assert_eq!(wheel.send(Part::Move, DOWN, AT_ITS_TOP), To::Thread, "a gesture of its own, begun elsewhere");
    }
}
