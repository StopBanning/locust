//! Settings-only controls, ported from the pinned Electron shell.css.
use super::*;
use crate::look::controls::Look;
use rune::TextStyle;

pub(crate) fn setting_lede(l: &Look, key: &str, words: impl Into<String>) -> El {
    // shell.css:25730–25736: a 58ch measure and explicitly quieter secondary ink.
    let style = TextStyle { size: crate::look::type_::SETTINGS_NOTE_PX, line_height: crate::look::type_::SETTINGS_NOTE_PX * 1.42, ..l.ty.body };
    let max = 58.0 * rune::text::advance("0", style);
    let words = text(words.into()).font(style).max_w(max).color(l.c("text-secondary")).wrap();
    if key.is_empty() { words } else { words.key(key.to_owned()) }
}

pub(crate) fn note(l: &Look, words: impl Into<String>) -> El {
    setting_lede(l, "", words)
}

pub(crate) fn line_words(l: &Look, heading: &str, lede: &str) -> El {
    col().gap(1.0).grow(1.0).shrink().min_w(0.0)
        .child(text(heading.to_owned()).role("heading").level(2).font(TextStyle {
            size: crate::look::type_::SETTINGS_BOX_HEADING_PX, weight: 500.0, tracking: 0.0, line_height: crate::look::type_::SETTINGS_BOX_HEADING_PX * 1.55, ..l.ty.body
        }).color(l.c("text-primary")).wrap())
        .child(note(l, lede))
}

pub(crate) fn setting_row(key: &str, words: El, control: El) -> El {
    // shell.css:25747–25755: the horizontal line and its minimum.
    row().key(key.to_owned()).w_full().min_h(24.0).gap(24.0).center_y().child(words).child(control)
}

pub(crate) fn settings_box(l: &Look, key: &str, content: El) -> El {
    // shell.css:25606–25623. The inset edge does not take space in the line.
    col().key(key.to_owned()).w_full().max_w(680.0).px(16.0).py(14.0).radius(crate::look::shape::SETTINGS_COMPONENTS_SETTINGS_BOX_CORNER)
        .fill(l.c("text-primary").alpha(0.035)).box_shadow(rune::Shadow {
            spread: 0.5, color: l.c("text-primary").alpha(0.07), inset: true, ..Default::default()
        }).child(content)
}

/// The inset settings rule: primary ink at 8%, not the app's ordinary
/// hairline (shell.css:25606–25610,25635–25640). Each owner provides
/// its inset and either a painted overlay or its allotted point of layout.
pub(crate) fn joined_rule(l: &Look) -> El {
    el().h(1.0).fill(l.c("text-primary").alpha(0.08)).a11y_hidden()
}

/// The chrome of a line joined to the next Settings section (shell.css:25628–25645).
/// In the middle it starts with the inset rule, and only the first row has top corners.
pub(crate) fn joined_box(l: &Look, key: &str, first: bool, top_pad: f32, content: El) -> El {
    let edge = l.c("text-primary").alpha(0.07);
    let side = |x| rune::Shadow { x: x, color: edge, inset: true, ..Default::default() };
    let mut view = col().key(key.to_owned()).w_full().max_w(680.0).px(16.0).pt(top_pad).pb(14.0)
        .corners(if first { [12.0, 12.0, 0.0, 0.0] } else { [0.0; 4] })
        .fill(l.c("text-primary").alpha(0.035)).box_shadow(side(0.5)).box_shadow(side(-0.5));
    if first {
        view = view.box_shadow(rune::Shadow { y: 0.5, color: edge, inset: true, ..Default::default() });
    } else {
        // CSS's 1px rule is paint, not a point of layout height.
        view = view.child(joined_rule(l).pin(Some(16.0), Some(0.0), Some(16.0), None));
    }
    view.child(content)
}

pub(crate) fn segmented(l: &Look, key: &str, label: &str, choices: impl IntoIterator<Item = El>) -> El {
    // shell.css:3608–3618. A track, not three separately boxed buttons.
    row().key(key.to_owned()).role("radiogroup").label(label.to_owned()).center_y()
        .gap(2.0).padding(2.0).radius(crate::look::shape::SEGMENTED_CONTROL_TRACK).clip_rounded(crate::look::shape::SEGMENTED_CONTROL_TRACK).fill(l.c("segment-track"))
        .box_shadow(rune::Shadow { spread: 1.0, inset: true, color: l.c("border-hairline"), ..Default::default() })
        .children(choices)
}

pub(crate) fn segmented_choice(l: &Look, key: &str, words: &str, checked: bool) -> El {
    choice(l, key, words, checked, None, if checked { Raise::Whole } else { Raise::No })
}

/// A choice that cannot be made now: `.lc-button:disabled`'s half strength (shell.css:710-713), and none of the hover,
/// which Electron gives only `:not(:disabled)` (3636).
pub(crate) fn segmented_choice_unavailable(l: &Look, key: &str, words: &str, checked: bool) -> El {
    let label = TextStyle { weight: 500.0, line_height: l.ty.body.size * 1.55, ..l.ty.body };
    let mut choice = row().center().child(text(words.to_owned()).font(label).color(l.c(if checked { "text-primary" } else { "text-muted" })))
        .key(key.to_owned()).role("radio").label(words.to_owned()).checked(checked)
        .focusable(false).disabled(true).opacity(0.5).min_w(34.0).h(24.0).px(l.t.px("space-5"))
        .radius(crate::look::shape::SEGMENTED_CONTROL_CHOICE);
    if checked { choice = raised(l, choice); }
    choice
}

/// Where the sliding thumb of `track` stands under its chosen segment `chosen`, from the last layout, as
/// `[left, top, width, height]` in the track: `None` until both have been laid out once.
fn thumb_place(track: &str, chosen: &str) -> Option<[f32; 4]> {
    let (c, t) = rune::memo::layout(chosen).zip(rune::memo::layout(track))?;
    Some([c[0] - t[0], c[1] - t[1], c[2], c[3]])
}

/// The chosen look a segment is raised in (shell.css:3630-3635).
fn raised(l: &Look, e: El) -> El {
    l.t.shadows("segment-thumb-shadow").into_iter().fold(e.fill(l.c("segment-thumb")), El::box_shadow)
}

/// [`raised`] over a [`sliding_segmented`] thumb resting under it: the fill and the inset highlight, the shadow below
/// left to the thumb, which draws it in the same place, so it is not drawn twice.
fn raised_over_thumb(l: &Look, e: El) -> El {
    l.t.shadows("segment-thumb-shadow").into_iter().filter(|s| s.inset).fold(e.fill(l.c("segment-thumb")), El::box_shadow)
}

/// [`segmented`] whose raised look slides from the old choice to the new one over `--lc-motion-hover` on `--lc-ease`
/// (`look::motion::SEGMENT_THUMB_SLIDE_SECONDS`), where Electron's segments trade their raised look over the same time
/// (Big Brother M10). `chosen` is the key of the chosen segment; build the segments with [`segmented_choice_on_thumb`]
/// and the same `key` and `rest`. A thumb in the raised look under the segments follows the chosen one on that curve.
/// It tells `on_rest` where it came to rest (window points; pass the last one as `rest`), and when that is a new
/// place, that commit lands at once: the segment it rests
/// under is raised itself again, as Electron's is, in the frame it arrives. While it travels the new choice is not
/// raised ahead of it; the old one's look goes over Electron's `background` transition, the colour's own fade.
pub(crate) fn sliding_segmented<S: 'static>(
    l: &Look,
    key: &str,
    label: &str,
    chosen: &str,
    rest: Option<[f32; 4]>,
    on_rest: impl Fn(&mut S, [f32; 4]) + 'static,
    choices: impl IntoIterator<Item = El>,
) -> El {
    let thumb = thumb_place(key, chosen).map(|[x, y, w, h]| {
        raised(l, el().key(format!("{key}-thumb")).absolute(x, y).size(w, h).radius(crate::look::shape::SEGMENTED_CONTROL_CHOICE))
            .layout_motion(crate::look::press::ease(crate::look::motion::SEGMENT_THUMB_SLIDE_SECONDS))
            // It is the chosen segment's raised look moved under the track, not a new thing arriving.
            .transition(rune::Transition::none())
            .on_drawn_layout_tx(move |s: &mut S, at, tx| {
                on_rest(s, at);
                // Only a new place lands at once. Its first rest changes nothing drawn (with no rest yet the chosen
                // segment is raised already), and an instant commit lands everything else in that frame too: the
                // first rest often falls in the frame of a first scroll, whose scroll-bar fade-in it would land.
                if rest.is_some_and(|r| r != at) {
                    tx.instant();
                }
            })
            .a11y_hidden()
    });
    segmented(l, key, label, thumb.into_iter().chain(choices))
}

/// Whether the [`sliding_segmented`] thumb of `track` is still travelling to the segment `key`: it has a rest it
/// reported, and that rest is not where `key` is laid out.
fn thumb_travelling(track: &str, key: &str, rest: Option<[f32; 4]>) -> bool {
    let (Some(rest), Some(_), Some(at)) = (rest, thumb_place(track, key), rune::memo::window_layout(key)) else { return false };
    (0..4).any(|k| (rest[k] - at[k]).abs() > 0.5)
}

/// A segment of the [`sliding_segmented`] track `track`, `rest` being where its thumb last came to rest: the chosen
/// segment is raised itself except while the thumb travels to it.
pub(crate) fn segmented_choice_on_thumb(l: &Look, track: &str, key: &str, words: &str, checked: bool, rest: Option<[f32; 4]>) -> El {
    let raise = match (checked && !thumb_travelling(track, key, rest), thumb_place(track, key).is_some()) {
        (false, _) => Raise::No,
        (true, true) => Raise::OverThumb,
        (true, false) => Raise::Whole,
    };
    choice(l, key, words, checked, None, raise)
}

/// A font preview is itself the keyed radio. Install activation there before adding
/// the ancestor that supplies the glyphs’ hover colour (shell.css:3624–3644).
pub(crate) fn segmented_font_choice<S: 'static>(
    l: &Look, key: &str, words: &str, full: &str, checked: bool, family: rune::Family,
    press: impl Fn(&mut S, &mut rune::Tx) + 'static,
) -> El {
    // The face's whole name is read out and shown on hover; the row has room for the short one.
    let mut radio = choice(l, key, words, checked, Some(family), if checked { Raise::Whole } else { Raise::No }).label(full.to_owned());
    if words != full { radio = radio.help(full.to_owned()); }
    let radio = radio
        .on_press_tx(press);
    crate::look::press::hover_fade(row().hover_group(), crate::look::press::Fade::SEGMENT).child(radio)
}

/// How a segment draws the raised look: not at all, whole, or over a resting thumb ([`raised_over_thumb`]).
#[derive(Clone, Copy, PartialEq)]
enum Raise {
    No,
    Whole,
    OverThumb,
}

fn choice(l: &Look, key: &str, words: &str, checked: bool, family: Option<rune::Family>, raise: Raise) -> El {
    // shell.css:3624–3649; Code font alone previews each option in that face (Screens.tsx:3146–3154).
    let label = TextStyle { weight: 500.0, line_height: l.ty.body.size * 1.55, ..l.ty.body };
    let colour = if checked { "text-primary" } else { "text-muted" };
    let mut choice = if let Some(family) = family {
        // Keep the actual label on the keyed radio; it is also the preview glyph run.
        text(words.to_owned()).font(label.family(family)).color(l.c(colour)).align(rune::Align::Center)
            .group_color(l.c(if checked { "text-primary" } else { "text-secondary" }))
            .py((24.0 - label.line_px()) / 2.0)
    } else {
        row().center().hover_group().child(text(words.to_owned()).font(label).color(l.c(colour))
            .group_color(l.c(if checked { "text-primary" } else { "text-secondary" })))
    };
    choice = choice.key(key.to_owned()).role("radio").label(words.to_owned()).checked(checked)
        .focusable(true).focus_ring(1.0, 0.0, l.c("focus-ring")).min_w(34.0).h(24.0).px(l.t.px("space-5"))
        .radius(crate::look::shape::SEGMENTED_CONTROL_CHOICE);
    if raise == Raise::Whole {
        choice = raised(l, choice);
    } else if raise == Raise::OverThumb {
        choice = raised_over_thumb(l, choice);
    } else if !checked {
        choice = choice.hover(l.c("hover-surface"));
    }
    // M1 and M2: a segment's fade, and the press it takes from `.lc-button:active` (look::press).
    let choice = crate::look::press::hover_fade(choice, crate::look::press::Fade::SEGMENT);
    let choice = crate::look::press::pressed_scale(choice, crate::look::motion::SEGMENT_PRESS_SCALE);
    choice
}

/// .lc-control and .lc-control--boxed (shell.css:9095–9156).
pub(crate) fn control(l: &Look, key: &str, words: &str, boxed: bool, disabled: bool) -> El {
    let mut button = row().key(key.to_owned()).role("button").label(words.to_owned()).focusable(!disabled)
        .disabled(disabled).center_y().gap(l.t.px("space-3"))
        .px(l.t.px("space-3")).py(l.t.px("space-2")).radius(l.t.px("radius-control"))
        .focus_ring(3.0, 0.0, l.c("focus-glow"))
        .child(text(words.to_owned()).font(l.ty.control.lh(l.ty.control.size * 1.55))
            .color(l.c(if disabled { "text-muted" } else { "text-secondary" })));
    if boxed {
        // Rune's border draws inside the box. CSS's automatic box height adds its 1px on each edge.
        button = button.px(l.t.px("space-3") + 1.0).py(l.t.px("space-2") + 1.0).border(1.0, l.c(if disabled { "border-hairline" } else { "border-control" }))
            .fill(l.c("bg-control"));
    }
    if !disabled {
        button = button.hover(l.c("hover-surface"));
        if boxed { button = button.hover_border(l.c("border-hover")); }
    }
    button
}

#[derive(Default)]
pub(crate) struct SelectState {
    open: Option<&'static str>,
    active: i64,
    // For a bound (identity-sensitive) picker, highlighting belongs to the
    // actual option key, not its position after a roster refresh.
    active_identity: Option<String>,
    typed: (String, Option<std::time::Instant>),
}

impl SelectState {
    /// Whether the select with this key has its list open.
    pub(crate) fn is_open(&self, key: &str) -> bool {
        self.open == Some(key)
    }

    /// Close this picker without resetting a different picker.
    pub(crate) fn close(&mut self, key: &str) {
        if self.is_open(key) {
            self.open = None;
            self.active_identity = None;
        }
    }
}

pub(crate) struct SelectOption {
    pub key: String,
    pub words: String,
    pub disabled: bool,
}

pub(crate) struct Select<'a> {
    pub key: &'static str,
    pub label: &'a str,
    pub current: Option<usize>,
    pub options: &'a [SelectOption],
    pub disabled: bool,
    pub width: f32,
    pub choose: fn(&mut State, usize),
}

/// The same select seating, without the old index-only callback. A caller
/// can bind a commit to precisely the identities offered in the drawn list.
pub(crate) struct SelectView<'a> {
    pub key: &'static str,
    pub label: &'a str,
    pub current: Option<usize>,
    pub options: &'a [SelectOption],
    pub disabled: bool,
    pub width: f32,
}

#[derive(Clone)]
pub(crate) enum SelectCommit {
    Index(fn(&mut State, usize)),
    Bound(std::sync::Arc<dyn Fn(&mut State, usize) + Send + Sync>),
}
impl SelectCommit {
    fn is_bound(&self) -> bool { matches!(self, Self::Bound(_)) }
    fn choose(&self, s: &mut State, i: usize) {
        match self {
            Self::Index(f) => f(s, i),
            Self::Bound(f) => f(s, i),
        }
    }
}

impl<'a> Select<'a> {
    fn into_parts(self) -> (SelectView<'a>, SelectCommit) {
        let Select { key, label, current, options, disabled, width, choose } = self;
        (SelectView { key, label, current, options, disabled, width }, SelectCommit::Index(choose))
    }
}

fn key_input(
    s: &mut State, event: &KeyEvent, key: &'static str, labels: &[String], enabled: &[i64],
    current: Option<usize>, choose: &SelectCommit, identities: Option<&[String]>,
) -> bool {
    use crate::look::select_keys::{SelectKeyInput, TYPEAHEAD_SECONDS, apply_select_key, dom_key};
    let Some(dom) = dom_key(&event.key) else { return false; };
    let state = &mut s.settings_panel.select;
    let now = std::time::Instant::now();
    let live = state.typed.1.is_some_and(|at| now.saturating_duration_since(at).as_secs_f64() < TYPEAHEAD_SECONDS);
    let labels: Vec<_> = labels.iter().map(String::as_str).collect();
    let open = state.open == Some(key);
    let mut active = state.active;
    if open && let Some(ids) = identities {
        // The active option may have disappeared or changed position between
        // the last highlight and this key. A confirmation is not a new choice.
        active = state.active_identity.as_ref().and_then(|id| ids.iter().position(|offered| offered == id))
            .map_or(-1, |i| i as i64);
        if active < 0 && matches!(dom.as_str(), "Enter" | " ") {
            state.open = None;
            state.active_identity = None;
            state.typed = Default::default();
            return true;
        }
    }
    let outcome = apply_select_key(&SelectKeyInput {
        open, active, selected: current.map_or(-1, |i| i as i64), enabled, labels: &labels,
        key: &dom, alt: event.mods.alt, ctrl: event.mods.ctrl, meta: event.mods.cmd, query: &state.typed.0,
        query_live: live,
    });
    if outcome.prevent || outcome.open != open {
        state.open = outcome.open.then_some(key);
        state.active = outcome.active;
        state.active_identity = if outcome.open { identities.and_then(|ids| usize::try_from(outcome.active).ok().and_then(|i| ids.get(i))).cloned() } else { None };
        state.typed = (outcome.query, Some(now));
        if outcome.choose && let Ok(i) = usize::try_from(outcome.active) && Some(i) != current {
            choose.choose(s, i);
        }
    }
    outcome.prevent
}

/// The shared select face. The caller owns which scope may open and commit a choice.
pub(crate) fn select_face(l: &Look, key: &'static str, label: &str, words: &str, open: bool, disabled: bool, width: f32) -> El {
    let colour = l.c(if disabled { "text-muted" } else { "text-secondary" });
    // Select.tsx:352's ChevronGlyph is a 16px right chevron, turned down by shell.css:21938.
    static CHEVRON: rune::Icon = rune::Icon {
        name: "settings-select-chevron", view: 16.0,
        body: r#"<path d="M5 7L8 10L11 7" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
    };
    let control_font = l.ty.control.lh(l.ty.control.size * 1.55);
    let mut button = row().key(key).role("combobox").label(label).a11y_value(words.to_owned()).expanded(open)
        .disabled(disabled).focusable(!disabled).focus_ring(3.0, 0.0, l.c("focus-glow"))
        .px(l.t.px("space-3")).py(l.t.px("space-2")).gap(8.0).radius(l.t.px("radius-control")).center_y()
        .child(text(words.to_owned()).font(control_font).color(colour).grow(1.0).shrink().min_w(0.0).truncate())
        .child(rune::icon(&CHEVRON, 16.0).color(l.c("chip-chevron")).a11y_hidden());
    if width > 0.0 { button = button.w(width); }
    button
}

/// The Select.tsx trigger keeps focus, while the list is mounted over the pane.
pub(crate) fn select(l: &Look, s: &State, spec: Select<'_>) -> El {
    let open = !spec.disabled && s.settings_panel.select.open == Some(spec.key);
    let words = spec.current.and_then(|i| spec.options.get(i)).map(|option| option.words.as_str()).unwrap_or("");
    let mut face = select_face(l, spec.key, spec.label, words, open, spec.disabled, spec.width);
    if !spec.disabled { face = face.hover(l.c("hover-surface")); }
    select_with_face(s, spec, face)
}

/// Select.tsx's trigger wearing another class on its button (`className`, as NewTeammateDialog's Voice wears
/// `lc-input`): `face` is that button's look; it opens, chooses and takes keys as `select` does, and `select_menu`
/// draws its list.
pub(crate) fn select_with_face(s: &State, spec: Select<'_>, face: El) -> El {
    let (view, commit) = spec.into_parts();
    select_with_commit(s, view, face, commit)
}

pub(crate) fn select_with_commit(s: &State, spec: SelectView<'_>, mut face: El, commit: SelectCommit) -> El {
    // Select.tsx:329–340: the still-focused face points to the currently highlighted
    // option, not necessarily the selected option. Scope the relation to this list.
    let bound = commit.is_bound();
    let active = if bound {
        s.settings_panel.select.active_identity.as_ref().and_then(|id| spec.options.iter().position(|o| &o.key == id))
    } else { usize::try_from(s.settings_panel.select.active).ok() };
    if !spec.disabled && s.settings_panel.select.open == Some(spec.key)
        && let Some(option) = active.and_then(|i| spec.options.get(i)).filter(|option| !option.disabled)
    {
        face = face.active_descendant(format!("{}-menu/{}", spec.key, option.key));
    }
    let SelectView { key, current, options, disabled, .. } = spec;
    let enabled: Vec<_> = options.iter().enumerate().filter(|(_, o)| !o.disabled).map(|(i, _)| i as i64).collect();
    let selected = current.filter(|&i| enabled.contains(&(i as i64))).map(|i| i as i64);
    let first = selected.or_else(|| enabled.first().copied()).unwrap_or(-1);
    let all_words: Vec<_> = options.iter().map(|o| o.words.clone()).collect();
    let identities = bound.then(|| options.iter().map(|o| o.key.clone()).collect::<Vec<_>>());
    let initial_identity = identities.as_ref().and_then(|ids| usize::try_from(first).ok().and_then(|i| ids.get(i))).cloned();
    if disabled { return face; }
    face.on_press(move |s: &mut State| {
            let state = &mut s.settings_panel.select;
            state.open = (state.open != Some(key)).then_some(key);
            state.active = first;
            state.active_identity = if state.open.is_some() { initial_identity.clone() } else { None };
            state.typed = Default::default();
        })
        .on_key(move |s: &mut State, event, _| key_input(s, event, key, &all_words, &enabled, current, &commit, identities.as_deref()))
}

pub(crate) fn select_menu(l: &Look, s: &State, spec: Select<'_>) -> Option<El> {
    let (view, commit) = spec.into_parts();
    select_menu_with_commit(l, s, view, commit)
}

pub(crate) fn select_menu_with_commit(l: &Look, s: &State, spec: SelectView<'_>, commit: SelectCommit) -> Option<El> {
    let SelectView { key, label, current, options, disabled, width } = spec;
    if disabled || s.settings_panel.select.open != Some(key) { return None; }
    // Select.tsx: the fixed portal, bounded by viewport and list maximum. The scrim has no paint.
    let mut list = col().role("listbox").label(label).items_stretch().min_w(width.max(192.0))
        .max_w(360.0).max_h(320.0).min_h(0.0).shrink().scroll(ScrollSpec { stick_bottom: false });
    for (i, option) in options.iter().enumerate() {
        let checked = Some(i) == current;
        let disabled = option.disabled;
        let bound = commit.is_bound();
        let active = !disabled && if bound { s.settings_panel.select.active_identity.as_deref() == Some(option.key.as_str()) }
            else { s.settings_panel.select.active == i as i64 };
        let mut e = row().key(option.key.clone()).role("option").label(option.words.clone())
            .checked(checked).focus_selected(checked).disabled(disabled).w_full().px(12.0).py(10.0).gap(8.0).center_y()
            .child(text(option.words.clone()).font(l.ty.control)
                .color(l.c(if disabled { "text-muted" } else { "text-secondary" })).a11y_hidden());
        if checked { e = e.child(rune::icon(&crate::look::icons::CHECK, 13.0).color(l.c("text-secondary")).a11y_hidden()); }
        if active { e = e.fill(l.c("hover-surface-strong")); }
        if !disabled {
            let commit = commit.clone();
            let identity = bound.then(|| option.key.clone());
            // Select.tsx:244–249 ends the choice on the trigger. Options do
            // not take keyboard focus, so keep it there during the mouse press.
            e = e.hover(l.c("hover-surface-strong")).preserve_focus_on_press(true)
                .on_hover(move |s: &mut State| {
                    s.settings_panel.select.active = i as i64;
                    s.settings_panel.select.active_identity = identity.clone();
                })
                .on_press(move |s: &mut State| {
                    s.settings_panel.select.open = None;
                    s.settings_panel.select.active_identity = None;
                    if !checked { commit.choose(s, i); }
                });
        }
        list = list.child(e);
    }
    let mut surface = col().key(format!("{key}-menu")).radius(crate::look::shape::SETTINGS_COMPONENTS_SELECT_MENU_SURFACE).clip_rounded(crate::look::shape::SETTINGS_COMPONENTS_SELECT_MENU_SURFACE)
        .fill(l.c("bg-raised-2")).border(1.0, l.c("border-strong")).child(list)
        .anchored_fit(key, rune::Side::Bottom, rune::Align::Start, 4.0);
    for shadow in l.t.shadows("shadow-menu") { surface = surface.box_shadow(shadow); }
    Some(col().key("settings-select-layer").absolute(0.0, 0.0).w_full().h_full()
        .child(el().key("settings-select-scrim").absolute(0.0, 0.0).w_full().h_full()
            .role("presentation").on_press(|s: &mut State| s.settings_panel.select.open = None))
        .child(crate::window_glass::frosted_surface(s, l.dark, surface)))
}

#[cfg(test)]
#[path = "settings_select_accessibility_tests.rs"]
mod select_accessibility_tests;

/// The marker in Electron's Settings More component (shell.css:12454–12460).
pub(crate) fn more_marker(l: &Look, key: &str, open: bool) -> El {
    text("›").key(format!("settings-{key}-more-marker")).font(type_::LABEL).w(10.0)
        .color(l.c("text-muted"))
        .rotate(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 })
        .rotate_motion(rune::Curve::tween(crate::look::motion::SETTINGS_MORE_DISCLOSURE_SECONDS, rune::Easing::EASE))
        .a11y_hidden()
}

/// Screens.tsx:1395–1400; shell.css:12435–12469,13125–13131,25757–25764.
/// The caller owns the collapsed top margin (e.g. the lede's 10px wins over
/// details' 6px). The inline summary sits in a description-size line strut.
pub(crate) fn section_more(s: &State, l: &Look, key: &'static str) -> El {
    section_more_with(s, l, key, crate::how_it_works::words(key), move |s| s.settings_panel.folds.toggle(key))
}

pub(super) fn section_more_with(
    s: &State, l: &Look, key: &'static str, paragraphs: &[&str], toggle: impl Fn(&mut State) + 'static,
) -> El {
    let open = s.settings_panel.folds.is_open(key);
    let muted = l.c("text-muted");
    // The later pane-scoped color (shell.css:25775–25778) wins over :hover (12461).
    let summary = row().key(format!("how-it-works-{key}")).role("button")
        .label(crate::settings_pages::HOW_IT_WORKS).expanded(open).focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring")).center_y().gap(l.t.px("space-3")).hover_group()
        .child(more_marker(l, key, open))
        .child(text(crate::settings_pages::HOW_IT_WORKS).key(format!("settings-{key}-more-label"))
            .font(type_::LABEL).color(muted))
        .on_press(toggle);
    let mut details = col().w_full()
        .child(row().w_full().min_h(type_::BODY.line_height).center_y().child(summary));
    if open {
        let gap = l.t.px("space-3");
        let mut words = col().key(format!("how-it-works-{key}-text")).w_full().mt(gap).gap(gap);
        for paragraph in paragraphs {
            words = words.child(text(*paragraph).font(type_::BODY).color(muted).wrap().pretty_lines());
        }
        details = details.child(words);
    }
    details
}
