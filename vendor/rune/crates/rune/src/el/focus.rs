//! What `El` holds for focus and keys: `FocusSpec`, kept behind `Cold` because most elements set none of it.
use crate::el::{InputKeyFn, StepFn, StepLimitFn};
use crate::color::Color;
use crate::el::Outline;

#[derive(Clone)]
pub(crate) struct FocusSpec {
    pub physical: Option<crate::input::physical_input::Handler>,
    pub enabled: bool,
    pub order: i32,
    pub group: bool,
    pub arrow_list: bool,
    pub arrow_item: bool,
    pub selected: bool,
    pub reveal_selected: bool,
    pub preserve_on_press: crate::runtime::selectable::OnPress,
    pub selection_action: bool,
    pub ring: Option<Outline>,
    /// Optional outer paint behind the focused edge.
    pub within_glow: Option<Outline>,
    /// Optional outline driven by the hover track, superseded by focus.
    pub hover_ring: Option<Outline>,
    /// `focus_within_ring`: `ring` shows while focus is on this element or inside it, from
    /// the pointer or the keyboard.
    pub within: bool,
    /// `no_focus_ring`: no default ring on this control, and none from this element.
    pub ring_off: bool,
    /// `focus_within_flat`: no outer or inset shadows and no hover fill while focus is on this
    /// element or inside it.
    pub flat_within: bool,
    /// `default_button`: Return presses it.
    pub default: bool,
    pub highlight: Option<Color>,
    pub follows: bool,
    pub return_to: Option<String>,
    pub request_token: Option<String>,
    pub request_from_empty: Option<String>,
    /// `on_step`: a slider's arrow and page keys.
    pub step: Option<StepFn>,
    /// `on_step_limit`: a slider's Home and End.
    pub step_limit: Option<StepLimitFn>,
    /// `on_key_up`.
    pub key_up: Option<InputKeyFn>,
    /// `El::on_key`: keys while this element or one inside it has focus.
    pub key: Option<InputKeyFn>,
}

impl crate::cold::Empty for FocusSpec {
    const EMPTY: &'static Self = &FocusSpec {
        physical: None,
        enabled: false,
        order: 0,
        group: false,
        arrow_list: false,
        arrow_item: false,
        selected: false,
        reveal_selected: false,
        preserve_on_press: crate::runtime::selectable::OnPress { focus: false, selection: false },
        selection_action: false,
        ring: None,
        within_glow: None,
        hover_ring: None,
        within: false,
        ring_off: false,
        flat_within: false,
        default: false,
        highlight: None,
        follows: false,
        return_to: None,
        request_token: None,
        request_from_empty: None,
        step: None,
        step_limit: None,
        key_up: None,
        key: None,
    };
}
