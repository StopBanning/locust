//! Width caps that resolve against the parent, not the window or a previous layout.
use super::*;

impl El {
    /// Limit width to a fraction of the parent's content box without giving short
    /// content a fixed width. CSS `max-width: 60%` is `.max_w_frac(0.6)`.
    pub fn max_w_frac(mut self, fraction: f32) -> Self {
        self.style.set_max_width(percent(fraction));
        self
    }
}
