//! A vertical textarea grip. The editor keeps the used height until its host remounts it.
use std::sync::Arc;

use crate::{Color, Cursor, El, Icon, Phase, TextEdit, col, icon, row};

#[derive(Clone, PartialEq)]
pub(crate) struct TextareaResize {
    owner: Arc<()>,
    pub(crate) height: Option<f32>,
}

impl TextEdit {
    /// Begin a mounted textarea's resize session. Existing text, selection and undo are left alone.
    pub fn begin_textarea_resize(&mut self) {
        self.textarea_resize = Some(Box::new(TextareaResize { owner: Arc::new(()), height: None }));
    }
}

pub struct VerticalTextarea {
    /// Number of CSS-sized points the un-resized textarea naturally needs.
    pub initial_height: f32,
    /// The smallest outer box that can contain this field's padding and border.
    pub min_height: f32,
    pub handle_key: String,
}

// Chromium 152's textarea corner, measured at 1× in the Electron referee: the two diagonals
// occupy the bottom right of an otherwise transparent 16-point mouse target.
static GRIP: Icon = Icon {
    name: "textarea-vertical-resize",
    view: 16.0,
    // The UA's shadow and highlight are the same translucent black and white in both themes.
    // A diagonal stroked path would spread each pixel over two columns at 1×.
    body: r##"<path fill="#000000" fill-opacity=".6" d="M13 7h1v1h-1zM12 8h1v1h-1zM11 9h1v1h-1zM10 10h1v1h-1zM9 11h1v1h-1zM8 12h1v1h-1zM7 13h1v1h-1zM13 11h1v1h-1zM12 12h1v1h-1zM11 13h1v1h-1z"/><path fill="#ffffff" fill-opacity=".6" d="M13 8h1v1h-1zM12 9h1v1h-1zM11 10h1v1h-1zM10 11h1v1h-1zM9 12h1v1h-1zM8 13h1v1h-1zM13 12h1v1h-1zM12 13h1v1h-1z"/>"##,
};

/// Apply vertical drag resizing to a multiline input without taking its text focus. The host
/// opens a session with TextEdit::begin_textarea_resize and refuses access if the field is stale.
pub fn resize_textarea_vertical<S: 'static>(
    field: El,
    draft: &TextEdit,
    opts: VerticalTextarea,
    edit: impl Fn(&mut S) -> Option<&mut TextEdit> + 'static,
) -> El {
    let Some(resize) = &draft.textarea_resize else {
        return field.h(opts.initial_height);
    };
    let owner = resize.owner.clone();
    let height = resize.height.unwrap_or(opts.initial_height);
    col().w_full().child(field.h(height)).child(
        row().key(opts.handle_key).size(16.0, 16.0)
            .pin(None, None, Some(0.0), Some(0.0))
            .cursor(Cursor::ResizeRow)
            .preserve_focus_on_press(true)
            .a11y_hidden()
            .child(icon(&GRIP, 16.0).color(Color::WHITE))
            .on_drag(move |s: &mut S, drag: &mut crate::Drag, _| {
                let Some(state) = edit(s).and_then(|draft| draft.textarea_resize.as_mut())
                    .filter(|state| Arc::ptr_eq(&state.owner, &owner)) else { return };
                match drag.phase {
                    Phase::Down => drag.data = height,
                    Phase::Move if drag.dy.is_finite() => state.height = Some((drag.data + drag.dy).max(opts.min_height)),
                    _ => {}
                }
            }),
    )
}
