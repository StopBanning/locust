//! A vertical textarea grip. The editor keeps the used height until its host remounts it.
use std::sync::Arc;

use crate::el::TextareaBorder;
use crate::{Color, Cursor, El, Icon, Phase, ScrollSpec, TextEdit, col, icon, row};
use taffy::style::FlexDirection;
use taffy::util::ResolveOrZero;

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
    let height = draft.textarea_resize.as_ref().and_then(|resize| resize.height).unwrap_or(opts.initial_height);
    let frame = scroll_field(field, height);
    let Some(resize) = &draft.textarea_resize else {
        return frame;
    };
    let owner = resize.owner.clone();
    col().w_full().child(frame).child(
        row().key(opts.handle_key).size(16.0, 16.0)
            .pin(None, None, Some(0.0), Some(0.0))
            .cursor(Cursor::ResizeRow)
            .preserve_focus_on_press(true)
            .a11y_hidden()
            .child(icon(&GRIP, 16.0).color(Color::WHITE))
            .on_drag(move |s: &mut S, drag: &mut crate::Drag, tx| {
                let Some(state) = edit(s).and_then(|draft| draft.textarea_resize.as_mut())
                    .filter(|state| Arc::ptr_eq(&state.owner, &owner)) else { return };
                match drag.phase {
                    Phase::Down => drag.data = height,
                    Phase::Move if drag.dy.is_finite() => {
                        let next = (drag.data + drag.dy).max(opts.min_height);
                        tx.textarea_resized = next != state.height.unwrap_or(height);
                        state.height = Some(next);
                    }
                    _ => {}
                }
            }),
    )
}

fn scroll_field(mut field: El, height: f32) -> El {
    let padding = field.style.padding();
    let [t, r, b, l] = [padding.top, padding.right, padding.bottom, padding.left]
        .map(|p| p.resolve_or_zero(None, |_, _| 0.0));
    let mut frame = col();
    frame.style = std::mem::replace(
        &mut field.style,
        col().grow_from_content(1.0).shrink_weight(0.0)
            .pl(l).pr(r).pt(t).pb(b).style,
    );
    frame.style.set_flex_direction(FlexDirection::Column);
    frame.vis = std::mem::take(&mut field.vis);
    field.vis.paint_alpha = frame.vis.paint_alpha;
    frame.inert = field.inert;
    frame.focus.ring = field.focus.ring.take();
    frame.focus.within = field.focus.within;
    frame.focus.within_glow = field.focus.within_glow.take();
    frame.focus.hover_ring = field.focus.hover_ring.take();
    frame.focus.flat_within = field.focus.flat_within;
    field.focus.flat_within = false;

    let mut viewport = col().grow(1.0).min_h(0.0).w_full()
        .scroll(ScrollSpec { stick_bottom: false });
    viewport.scroll_edges.textarea = Some(if frame.vis.border_layout {
        TextareaBorder::Layout
    } else {
        TextareaBorder::Overlay
    });
    let [t, r, b, l] = frame.vis.border_sides.unwrap_or([frame.vis.border_width; 4]);
    let corners = [t.max(l), t.max(r), b.max(r), b.max(l)];
    let radii = std::array::from_fn(|i| (frame.vis.radius[i] - corners[i]).max(0.0));
    if radii != [0.0; 4] {
        viewport = viewport.clip_corners(radii);
        viewport.vis.continuous_corners = frame.vis.continuous_corners;
    }
    frame.h(height).padding(0.0).border_layout().child(viewport.child(field))
}
