//! Locust's controls, each drawn to its rule in Electron's `shell.css` (named beside each builder) from the tokens of
//! `look::tokens`. Builders return an `El` without handlers; the caller adds `.on_press(…)`. Menus, selects, tooltips,
//! toasts and segmented controls come from rune-kit, styled by `look::kit`, for their keyboard and overlay behaviour.

use super::{Glass, LocustType, Tokens, glass_sidebar_kit, glass_tokens, kit, locust_type, tokens};
use rune::{Color, Curve, Easing, El, Icon, Shadow, TextStyle, col, el, row, text};
use rune_kit::Kit;

/// One appearance's tokens, kit and type, handed to every builder.
pub struct Look {
    pub dark: bool,
    pub t: &'static Tokens,
    pub k: &'static Kit,
    pub ty: LocustType,
}

impl Look {
    pub fn new(dark: bool) -> Look {
        Look { dark, t: tokens(dark), k: kit(dark), ty: locust_type() }
    }
    /// The look of the page `p` is the palette of: what every screen in the main window is drawn in. In Liquid glass
    /// its cards, fields and controls are washes over the glass (shell.css:25384-25385,25407-25415,25425-25433).
    pub(crate) fn of(p: &crate::Palette) -> Look {
        if p.glass { Look::on_glass(p.dark, Glass::Page) } else { Look::new(p.dark) }
    }
    /// The same in a window drawn in Liquid glass, for what is drawn at `place` (`window_glass::dialog_look` and
    /// `sidebar_look` ask for it only there).
    pub(crate) fn on_glass(dark: bool, place: Glass) -> Look {
        let k = match place {
            Glass::Page => kit(dark),
            Glass::Sidebar => glass_sidebar_kit(dark),
        };
        Look { dark, t: glass_tokens(dark, place), k, ty: locust_type() }
    }
    pub fn c(&self, name: &str) -> Color {
        self.t.color(name)
    }

    /// The ink of a tick or a cross on a filled mark: the window's own ground, solid in every look. Electron writes
    /// `color: var(--lc-bg-window)` (shell.css:11053,14377), which Liquid glass makes transparent (25404), so its ticks
    /// are not drawn there. A KNOWN DIFFERENCE: these are.
    pub(crate) fn tick_ink(&self) -> Color {
        Look::new(self.dark).c("bg-window")
    }

    /// The standalone window error uses these roles from Electron's window fallback in shell.css.
    pub(crate) fn window_fallback_type(&self) -> (TextStyle, TextStyle, TextStyle) {
        let body = self.t.px("text-body");
        let regular = TextStyle::new(body, 400.0);
        let title = self.t.px("text-screen-title");
        // The title and button inherit the body’s unitless leading (shell.css:25,23033–23037,23053).
        let leading: f32 = self.t.raw("leading-prose").parse().expect("the unitless prose leading");
        let heading = TextStyle::new(title, 500.0).lh(title * leading);
        (heading, regular.lh(body * 1.5), regular.lh(body * leading))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    /// `.lc-button`
    Neutral,
    /// `.lc-button.is-active`: the chosen one of a set.
    Active,
    /// `.lc-button--danger`
    Danger,
}

fn ring(width: f32, color: Color) -> Shadow {
    Shadow { spread: width, color, inset: true, ..Shadow::default() }
}

fn focusable(l: &Look, e: El, label: &str, disabled: bool) -> El {
    // `disabled` as the `<button disabled>` it stands for: said to assistive tech, and the arrow, not the hand
    // (`.lc-button:disabled { cursor: default }`, shell.css:710-713).
    e.focusable(!disabled).focus_ring(2.0, 2.0, l.c("focus-ring")).role("button").label(label.to_owned()).disabled(disabled)
}

/// `.lc-button`: 30 high, 12 across, a 1-point border on the control fill, secondary text at 13.
pub fn button(l: &Look, label: &str, tone: Tone, disabled: bool) -> El {
    button_led_by(l, None, label, tone, disabled)
}

/// [`button`] led by a 13-point icon in the words' own ink (`.lc-button` with an `<Icon size={13} />`).
pub(crate) fn button_with_icon(l: &Look, icon: &'static rune::Icon, label: &str, tone: Tone, disabled: bool) -> El {
    button_led_by(l, Some(icon), label, tone, disabled)
}

fn button_led_by(l: &Look, icon: Option<&'static rune::Icon>, label: &str, tone: Tone, disabled: bool) -> El {
    let (border, fill, ink) = match tone {
        Tone::Neutral => ("border-control", "bg-control", "text-secondary"),
        Tone::Active => ("lime-border", "lime-tint", "lime-text"),
        Tone::Danger => ("red-border", "red-tint", "red-text"),
    };
    let mut e = row()
        .h(30.0)
        .px(12.0)
        .gap(7.0)
        .center_y()
        .radius(l.t.px("radius-control"))
        .fill(l.c(fill))
        .border(1.0, l.c(border))
        .children(icon.map(|icon| rune::icon(icon, 13.0).color(l.c(ink))))
        .child(text(label.to_owned()).font(l.ty.body).color(l.c(ink)));
    if disabled {
        e = e.opacity(0.5);
    } else {
        // `.lc-button:hover:not(:disabled)`: the hover surface and the border lifted to `--lc-hover-border`, both on
        // `transition: background var(--lc-motion-hover) var(--lc-ease), border-color …` (shell.css:698, 701-704), 140ms ease.
        let ease = Curve::tween(crate::look::motion::CONTROL_HOVER_SECONDS, Easing::EASE);
        e = e.hover(l.c("hover-surface")).hover_border(l.c("hover-border")).hover_motion(ease, ease)
            .press_scale(super::motion::SEGMENT_PRESS_SCALE).press_motion(rune::Anim::INSTANT);
    }
    focusable(l, e, label, disabled)
}

/// The colour that, drawn over `under`, shows `want`: Rune's hover paints over the fill, where CSS's `:hover` replaces
/// the background. Exact when the two share their hue and differ in alpha, as the switch's off and off-hover tracks do.
pub(crate) fn over_to(under: Color, want: Color) -> Color {
    if under.a >= 1.0 || want.a <= under.a {
        return want;
    }
    let a = (want.a - under.a) / (1.0 - under.a);
    let ch = |w: f32, u: f32| ((w * want.a - u * under.a * (1.0 - a)) / a).clamp(0.0, 1.0);
    Color { r: ch(want.r, under.r), g: ch(want.g, under.g), b: ch(want.b, under.b), a }
}

/// `color-mix(in srgb, ink t, under)`. Over a solid ground it is Rune's own `mix`; over a see-through one the two mix by
/// how much of each there is, as CSS mixes them (premultiplied), or the ground's white would drown the ink.
pub(crate) fn mix_in(under: Color, ink: Color, t: f32) -> Color {
    if under.a >= 1.0 {
        return under.mix(ink, t);
    }
    let (u, i) = (under.premul_srgb(1.0 - t), ink.premul_srgb(t));
    let a = u[3] + i[3];
    let ch = |n: usize| if a > 0.0 { rune::color::srgb_decode((u[n] + i[n]) / a) } else { 0.0 };
    Color { r: ch(0), g: ch(1), b: ch(2), a }
}

/// CSS ch is the zero's unrounded advance in the current face. Rounding
/// the glyph before multiplying can add tens of points (e.g. 60ch).
pub(crate) fn ch_width(font: TextStyle,count: f32)->f32 {
    rune::text::advance("0",font)*count
}

pub(crate) fn status_tag_style() -> TextStyle { TextStyle { weight: 500.0, ..crate::look::type_::LABEL } }

/// The ordinary `.lc-control` and its boxed variant (shell.css:9095–9131,9149–9156).
/// Unlike .lc-button they use control text and 4×6 padding, not a fixed 30px box.
pub(crate) fn quiet_control(l: &Look, label: &str, boxed: bool, disabled: bool) -> El {
    let mut e = row().px(6.0).py(4.0).center_y().radius(l.t.px("radius-control"))
        .child(text(label.to_owned()).font(l.ty.control)
            .color(l.c(if disabled { "text-muted" } else { "text-secondary" })));
    if boxed {
        e = e.fill(l.c("bg-control")).border(1.0, l.c(if disabled { "border-hairline" } else { "border-control" })).border_layout();
        if !disabled { e = e.hover_border(l.c("border-hover")); }
    }
    if !disabled { e = e.hover(l.c("hover-surface")); }
    focusable(l, e, label, disabled)
}

/// Late .lc-tag: shell.css:26142–26175. Keep the radial dot behind a 12px leading seat.
pub(crate) fn status_tag(words: &str, ink: Color, dot_key: String, text_key: String) -> El {
    let ty = status_tag_style();
    row().center_y()
        .child(el().key(dot_key).size(12.0, ty.line_px()).a11y_hidden()
            .radial_gradient([0.25, 0.55], 3.5, [(0.0, ink), (3.0 / 3.5, ink), (1.0, Color::TRANSPARENT)]))
        .child(text(words.to_owned()).key(text_key).font(ty).color(ink))
}

/// `.lc-primarybutton`: the one filled control in a dialog, ivory on dark and ink on light, 32 high, semibold 14.
pub fn primary_button(l:&Look,label:&str,disabled:bool)->El{
    primary_button_kind(l,label,disabled,false)
}

/// Board actions wrap rather than forcing a long label outside the card
/// (shell.css:12103–12110).
pub(crate) fn primary_button_wrapped(l:&Look,label:&str,disabled:bool)->El{
    primary_button_kind(l,label,disabled,true)
}

fn primary_button_kind(l: &Look, label: &str, disabled: bool,wrap:bool) -> El {
    let row=if wrap { row().min_h(32.0).max_w_frac(1.0).min_w(0.0).shrink() }else{row().h(32.0)};
    let words=text(label.to_owned()).font(TextStyle{weight:600.0,..l.ty.control}).color(l.c("primary-fg"));
    let words=if wrap{words.wrap_anywhere().shrink().min_w(0.0)}else{words};
    let mut e = row
        .px(16.0)
        .center_y()
        .radius(l.t.px("radius-button"))
        .fill(l.c("primary-bg"))
        .border(1.0, Color::TRANSPARENT).border_layout()
        .child(words);
    if disabled {
        e = e.opacity(0.38);
    } else {
        // shell.css:11327–11336: background uses motion-hover; only the
        // primary control also transitions transform on the way in and out.
        let hover = super::press::ease(super::motion::CONTROL_HOVER_SECONDS);
        let press = super::press::ease(super::motion::PRESS_RELEASE_SECONDS);
        e = e.hover(l.c("primary-bg-hover")).hover_motion(hover, hover)
            .press_scale(super::motion::SEGMENT_PRESS_SCALE).press_transition(press, press);
    }
    focusable(l, e, label, disabled)
}

/// `.lc-chip`: a pill of mono 11 with a card border; `on` takes the lime tint.
pub fn chip(l: &Look, label: &str, on: bool) -> El {
    let (border, fill, ink) =
        if on { ("lime-border", l.c("lime-tint"), "text-primary") } else { ("border-card", Color::TRANSPARENT, "text-secondary") };
    let e = row()
        .py(3.0)
        .px(10.0)
        .center_y()
        .radius(crate::look::shape::CONTROLS_CHIP_PILL)
        .fill(fill)
        .border(1.0, l.c(border)).border_layout()
        .child(text(label.to_owned()).font(TextStyle::new(crate::look::type_::CONTROL_TAG_PX, 400.0)
            .lh(crate::look::type_::CONTROL_TAG_PX * crate::look::type_::LEADING).mono()).color(l.c(ink)));
    // The equally specific .lc-chip.is-on follows :hover in the cascade.
    // shell.css:16033–16053; only the unselected background can change.
    let e = if on { e } else {
        let curve = super::press::ease(super::motion::CONTROL_HOVER_SECONDS);
        e.hover(l.c("bg-selected")).hover_motion(curve, curve)
    };
    focusable(l, e, label, false)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CardTone {
    Plain,
    Amber,
    Red,
    Blue,
}

/// `.lc-card` with its `__head` and `__body`: raised, a card border, radius 10; a tone tints border and fill.
pub fn card(l: &Look, title: &str, body: &str, tone: CardTone) -> El {
    let (border, fill) = match tone {
        CardTone::Plain => (l.c("border-card"), l.c("bg-raised")),
        CardTone::Amber => (l.c("amber-border"), l.c("amber-tint")),
        CardTone::Red => (l.c("red-border"), l.c("red-tint")),
        CardTone::Blue => (l.c("blue-border"), l.c("blue-tint")),
    };
    col()
        .w_full()
        .radius(l.t.px("radius-card"))
        .fill(fill)
        .border(1.0, border)
        .child(row().py(8.0).px(12.0).child(text(title.to_owned()).font(l.ty.control).color(l.c("text-primary"))))
        // A column, not a row: a row sizes to its text and never lets it wrap.
        .child(col().w_full().px(12.0).pb(12.0).child(text(body.to_owned()).font(l.ty.body).color(l.c("text-secondary")).wrap()))
}

/// `.lc-switch`: a 32 by 18 track with 2 of padding and a 14 knob, off on a faint fill and on in ivory.
pub fn switch(l: &Look, on: bool, label: &str, disabled: bool) -> El {
    let ease_out = Easing::cubic(0.22, 0.8, 0.24, 1.0);
    let ink_motion = Curve::tween(crate::look::motion::SWITCH_HOVER_SECONDS, ease_out);
    let slide = Curve::tween(crate::look::motion::SWITCH_KNOB_SLIDE_SECONDS, ease_out);
    let radius = crate::look::shape::CONTROLS_SWITCH_KNOB;
    let mut knob = row().key("switch-knob").size(14.0, 14.0).radius(radius)
        .offset(if on { 14.0 } else { 0.0 }, 0.0).offset_motion(slide)
        .fill(l.c("switch-knob"))
        .child(el().key("switch-knob-on-ink").size(14.0, 14.0).radius(radius)
            .fill(l.c("switch-knob-on")).opacity(if on { 1.0 } else { 0.0 })
            .opacity_motion(ink_motion));
    for shadow in l.t.shadows("switch-knob-shadow") {
        knob = knob.box_shadow(shadow);
    }
    let track_radius = crate::look::shape::CONTROLS_SWITCH_TRACK;
    let full_track = || el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(track_radius).a11y_hidden();
    let mut e = row()
        .w(32.0)
        .h(18.0)
        .padding(2.0)
        .center_y()
        .radius(track_radius)
        .fill(l.c("switch-off"))
        .child(full_track().key("switch-track-on-ink").fill(l.c("switch-on"))
            .opacity(if on { 1.0 } else { 0.0 }).opacity_motion(ink_motion))
        .child(full_track().key("switch-track-ring").box_shadow(ring(0.5, l.c("border-hairline"))))
        .child(knob);
    if disabled {
        e = e.opacity(0.45);
    } else if !on {
        // `button.lc-switch:hover:not(:disabled):not(.is-on) { background: var(--lc-switch-off-hover) }`
        // (shell.css:18814–18819; the curve is tokens.css:784).
        e = e.hover(over_to(l.c("switch-off"), l.c("switch-off-hover"))).hover_motion(ink_motion, ink_motion);
    }
    // Says on or off and whether it can be used, as Electron's `aria-checked` and `disabled` do: a switch that only
    // looked on was silent to a screen reader.
    focusable(l, e, label, disabled).role("switch").checked(on).disabled(disabled)
}

#[cfg(test)]
pub(crate) fn switch_track_is_on(nodes: &[rune::ElementInfo], switch: &rune::ElementInfo, l: &Look) -> bool {
    let path = format!("{}/", switch.path);
    let ink = nodes.iter().find(|n| n.key.as_deref() == Some("switch-track-on-ink") && n.path.starts_with(&path))
        .expect("the switch has an on-ink layer");
    assert_eq!(ink.fill, l.c("switch-on"));
    assert_eq!(switch.fill, l.c("switch-off"));
    if (ink.opacity - switch.opacity).abs() < 0.001 { true } else {
        assert!(ink.opacity < 0.001, "settle the track before reading its final paint");
        false
    }
}

/// `.lc-input`: 34 high, 11 across, radius 8, a card border on the raised fill, primary text at 14. `focused` draws
/// the soft treatment Electron gives a focused field: the edge lightens and a 3-point glow rings it.
pub fn field(l: &Look, value: &str, placeholder: &str, focused: bool) -> El {
    let (shown, ink) = if value.is_empty() { (placeholder, "text-faint") } else { (value, "text-primary") };
    let mut e = row()
        .h(34.0)
        .px(11.0)
        .center_y()
        .w_full()
        .radius(l.t.px("radius-button"))
        .fill(l.c("bg-raised"))
        .border(1.0, l.c(if focused { "focus-edge" } else { "border-card" }))
        .child(text(shown.to_owned()).font(l.ty.control).color(l.c(ink)));
    if focused {
        e = e.box_shadow(Shadow { spread: 3.0, color: l.c("focus-glow"), ..Shadow::default() });
    }
    e.role("textbox").label(placeholder.to_owned())
}

/// The dialog close washes and glyph share the authored background/color
/// tween (shell.css:10753–10783); both generic dialogs and Usage use it.
pub(crate) fn dialog_close_motion(l: &Look, e: El) -> El {
    let curve = super::press::ease(super::motion::CONTROL_HOVER_SECONDS);
    let hover = l.c("hover-surface-strong");
    e.hover(hover).hover_group().hover_motion(curve, curve)
        .press(over_to(hover, l.c("lime-tint-strong"))).press_transition(curve, curve)
}

/// Electron shell.css:10705–10795,11262–11270. The caller owns the scrim, actions and modal policy.
pub fn dialog(l: &Look, title: &str, subtitle: Option<El>, body: El, foot: El, close: impl FnOnce(El) -> El) -> El {
    dialog_frame(l, dialog_title(l, title).key("dialog-title"), subtitle, body, Some(foot), false, close)
        .label(title.to_owned())
}

pub(crate) fn dialog_title(l: &Look, words: &str) -> El {
    text(words.to_owned())
        .font(TextStyle { size: crate::look::type_::DIALOG_FRAME_TITLE_PX, weight: 600.0, ..l.ty.body }.tracking(-0.15).lh(crate::look::type_::DIALOG_FRAME_TITLE_PX * 1.55))
        .color(l.c("text-name"))
}

/// Shared frame for Electron dialogs that differ in the header's contents or omit a footer.
pub(crate) fn dialog_frame(
    l: &Look, title: El, subtitle: Option<El>, body: El, foot: Option<El>, text_close: bool,
    close: impl FnOnce(El) -> El,
) -> El {
    let mut shadows = l.t.shadows("shadow-palette");
    shadows.insert(0, Shadow { y: 1.0, color: l.c("dialog-highlight"), inset: true, ..Shadow::default() });
    // A dialog leaves 16 points per side in the centered scrim row even when it needs to shrink.
    let mut e = col().w_full().ml(16.0).mr(16.0).max_w(560.0).min_h(0.0).shrink().radius(crate::look::shape::CONTROLS_DIALOG_SURFACE).clip_rounded(crate::look::shape::CONTROLS_DIALOG_SURFACE)
        .fill(l.c("bg-raised-2")).border(1.0, l.c("dialog-edge")).border_layout();
    for s in shadows {
        e = e.box_shadow(s);
    }
    let mark = if text_close {
        // RoutineDialog.tsx:232–234 uses the text ×, not the SVG close icon.
        text("×").font(crate::look::type_::BODY_INHERITED.lh(crate::look::type_::BODY_INHERITED.size * 1.55)).color(l.c("text-muted")).a11y_hidden()
    } else {
        glyph(l, &crate::look::icons::CLOSE, 14.0, Some(l.c("text-muted")))
    };
    let dismiss = close(dialog_close_motion(l,
        row().size(28.0, 28.0).center().radius(l.t.px("radius-button"))
            .role("button").label("Close").focusable(true)
            .focus_ring(2.0, 2.0, l.c("focus-ring"))
            .child(mark.group_color(l.c("text-primary"))),
    ));
    let mut head = row().w_full().min_h(56.0).pl(20.0).pr(12.0).py(12.0).gap(10.0)
        .key("dialog-head").center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout()
        .child(title);
    if let Some(subtitle) = subtitle {
        head = head.child(subtitle);
    }
    e.child(head.child(rune::spacer()).child(dismiss))
        .child(col().w_full().min_h(0.0).shrink().padding(18.0).key("dialog-body")
            .scroll(rune::ScrollSpec { stick_bottom: false }).child(body))
        .children(foot.map(|foot| col().w_full().pl(20.0).pr(16.0).py(12.0).key("dialog-foot")
            .fill(l.c("bg-raised"))
            // Cut to the inside of the frame's edge, as `overflow: hidden` does, so the edge stays whole at its corners.
            .corners([0.0, 0.0, crate::look::shape::CONTROLS_DIALOG_SURFACE - 1.0, crate::look::shape::CONTROLS_DIALOG_SURFACE - 1.0])
            .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout().child(foot)))
        .role("dialog")
}

#[cfg(test)]
#[path = "dialog_frame_port_tests.rs"]
mod dialog_frame_port_tests;

// Chromium checkbox, as in FeedbackDialog.tsx:159; this is not a toggle or a radio.
// Keep the whole labelled row as the keyboard and pointer target.
pub(crate) fn form_checkbox(l: &Look, key: &str, words: &str, checked: bool, caption: El) -> El {
    let mut box_ = row().key(format!("{key}-box")).size(13.0, 13.0).center()
        .radius(crate::look::shape::FEEDBACK_DIALOG_CONVERSATION_CHECKBOX_BOX)
        .fill(if checked { rune::color::hex("#0075ff").unwrap() } else { Color::WHITE })
        .border(1.0, if checked { Color::TRANSPARENT } else { rune::color::hex("#767676").unwrap() })
        .a11y_hidden();
    if checked {
        box_ = box_.child(rune::icon(&crate::look::icons::CHECK, 11.0).color(Color::WHITE));
    }
    row().key(key.to_owned()).gap(6.0).center_y().role("checkbox").label(words.to_owned())
        .checked(checked).focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring"))
        .child(box_).child(caption)
}

/// A screen or section title, set as the wordmark: bold capitals spaced wide.
pub fn title(l: &Look, words: &str) -> El {
    text(words.to_uppercase()).font(l.ty.title).color(l.c("text-primary"))
}

/// A small mono capital label over a group.
pub fn label(l: &Look, words: &str) -> El {
    text(words.to_uppercase()).font(l.ty.label).color(l.c("text-muted"))
}

/// An icon from `look::icons` (Electron's `Icon.tsx`), in the control foreground unless given a colour; decorative,
/// since every place that draws one also says what it means.
pub fn glyph(l: &Look, i: &'static Icon, size: f32, colour: Option<Color>) -> El {
    rune::icon(i, size).color(colour.unwrap_or_else(|| l.c("text-control-fg"))).a11y_hidden()
}

/// An agent's mark (`RuntimeMark.tsx`): Claude's in its own orange (`--lc-mark-claude`), Gemini's in its gradient,
/// the rest in the colour of the words beside it. Nothing for a runtime with no mark.
pub fn agent_mark(l: &Look, runtime: &str, size: f32, words: Color) -> Option<El> {
    runtime_mark(l, runtime, size, words, None, false)
}

/// Gemini greyed with its words (`RuntimeMark muted`): its star in the words' colour, no gradient.
static MARK_GEMINI_PLAIN: rune::Icon = Icon { name: "mark-gemini-plain", view: 28.0, body: r##"<path d="M14 28C14 26.0633 13.6267 24.2433 12.88 22.54C12.1567 20.8367 11.165 19.355 9.905 18.095C8.645 16.835 7.16333 15.8433 5.46 15.12C3.75667 14.3733 1.93667 14 0 14C1.93667 14 3.75667 13.6383 5.46 12.915C7.16333 12.1683 8.645 11.165 9.905 9.905C11.165 8.645 12.1567 7.16333 12.88 5.46C13.6267 3.75667 14 1.93667 14 0C14 1.93667 14.3617 3.75667 15.085 5.46C15.8317 7.16333 16.835 8.645 18.095 9.905C19.355 11.165 20.8367 12.1683 22.54 12.915C24.2433 13.6383 26.0633 14 28 14C26.0633 14 24.2433 14.3733 22.54 15.12C20.8367 15.8433 19.355 16.835 18.095 18.095C16.835 19.355 15.8317 20.8367 15.085 22.54C14.3617 24.2433 14 26.0633 14 28Z" fill="currentColor"/>"## };

/// Apple Intelligence on this Mac (runtime::apple): Apple's logo (Simple Icons "Apple", source apple.com), as every other
/// agent wears its maker's mark. Colin, 22 Nov: a chip of our own was the one made-up mark in the row. Drawn here, not in
/// icons.rs, which marks.py writes from Electron's drawings.
static MARK_APPLE_ON_DEVICE: rune::Icon = Icon { name: "mark-apple", view: 24.0, body: r##"<path d="M12.152 6.896c-.948 0-2.415-1.078-3.96-1.04-2.04.027-3.91 1.183-4.961 3.014-2.117 3.675-.546 9.103 1.519 12.09 1.013 1.454 2.208 3.09 3.792 3.039 1.52-.065 2.09-.987 3.935-.987 1.831 0 2.35.987 3.96.948 1.637-.026 2.676-1.48 3.676-2.948 1.156-1.688 1.636-3.325 1.662-3.415-.039-.013-3.182-1.221-3.22-4.857-.026-3.04 2.48-4.494 2.597-4.559-1.429-2.09-3.623-2.324-4.39-2.376-2-.156-3.675 1.09-4.61 1.09zM15.53 3.83c.843-1.012 1.4-2.427 1.245-3.83-1.207.052-2.662.805-3.532 1.818-.78.896-1.454 2.338-1.273 3.714 1.338.104 2.715-.688 3.559-1.701" fill="currentColor"/>"## };

/// The mark to draw: `icons::mark`, but Gemini's plain star when muted, as Electron greys it with its words, and the
/// apple runtime's logo. Kept here, not in icons.rs, which `scripts/marks.py` writes from Electron's drawings.
pub fn mark_drawn(runtime: &str, muted: bool) -> Option<&'static rune::Icon> {
    match runtime {
        "gemini" if muted => Some(&MARK_GEMINI_PLAIN),
        "apple" => Some(&MARK_APPLE_ON_DEVICE),
        _ => super::icons::mark(runtime),
    }
}

/// `RuntimeMark`: decorative beside a name (hidden from a screen reader), or, given a label, named where it stands in
/// for one (an image with that name). Muted, it greys with its words: Claude's orange and Gemini's gradient give way to
/// the words' colour. Nothing for a runtime with no mark.
pub fn runtime_mark(l: &Look, runtime: &str, size: f32, words: Color, label: Option<&str>, muted: bool) -> Option<El> {
    let mark = mark_drawn(runtime, muted)?;
    let colour = if runtime == "claude" && !muted { l.c("mark-claude") } else { words };
    let icon = rune::icon(mark, size).color(colour);
    // shell.css `.lc-runtimemark.is-muted[data-runtime]`: the words' colour, at half strength.
    let icon = if muted { icon.opacity(0.5) } else { icon };
    Some(match label {
        Some(name) => icon.role("img").label(name.to_owned()),
        None => icon.a11y_hidden(),
    })
}

/// The Locust mark above the wordmark, as the boot screen and About draw them, in the primary text colour.
pub fn lockup(l: &Look, width: f32) -> El {
    // Both drawings sit centred in square boxes; negative margins take back the empty rows above and below them.
    let mark_h = width * 176.39 / 306.89;
    let word_w = width * 0.92;
    let word_h = word_w * 39.36 / 283.65;
    col()
        .center()
        .gap(width * 0.12)
        .child(rune::icon(&super::icons::LOCUST_MARK, width).color(l.c("text-primary")).my(-(width - mark_h) / 2.0))
        .child(rune::icon(&super::icons::LOCUST_WORDMARK, word_w).color(l.c("text-primary")).my(-(word_w - word_h) / 2.0))
        .role("img")
        .label("Locust")
}

/// `.lc-headicon`: a toolbar's icon button, a quiet glyph in `--lc-text-muted` at rest (shell.css:15856-15879 at
/// 3f8b2e0b2) whose `help` is its tooltip and whose `label` is its name for screen readers, for the icon buttons beside
/// panels and rows. The conversation header's row (Activity, Terminal, Browser, More) is [`head_glyph`]. Add
/// `.on_press(..)` and `.build(l.k)`.
pub fn head_icon(i: &'static Icon, label: &str, help: &str) -> rune_kit::IconButton {
    rune_kit::IconButton::new(i).variant(rune_kit::IconButtonVariant::GhostMuted).label(label).help(help)
}

/// `.lc-headicon` (shell.css:15965-15997) as the conversation header draws its row of icons (Activity, Terminal,
/// Browser, the folder, More): a 15-point glyph (App.tsx:10364, TerminalToggle.tsx:17, BrowserToggle.tsx:28) in a
/// 30-point box, in `--lc-text-muted` at rest, `--lc-text-primary` under the pointer or while its panel is open
/// (`.is-active`, over `--lc-hover-surface-strong`), and dimmed to 0.4 only when it cannot be used (`:disabled`: the
/// organization turned it off). The glyph's ink rides the box's hover fade and press (`look::press`), so the four
/// rest, light and press alike (Big Brother M3). Add `.key(..)`, then `.on_press(..)` unless `refused`.
pub(crate) fn head_glyph(l: &Look, i: &'static Icon, label: String, help: String, open: bool, refused: bool) -> El {
    let primary = l.c("text-primary");
    let e = row()
        .w(HEAD_ICON_BOX)
        .h(HEAD_ICON_BOX)
        .center()
        .radius(l.t.px("radius-control"))
        .child(glyph(l, i, HEAD_ICON_GLYPH, Some(if open { primary } else { l.c("text-muted") })).group_color(primary))
        .role("button")
        .label(label)
        .help(help)
        .focus_ring(2.0, 1.0, l.c("border-strong"))
        .disabled(refused);
    let e = if open { e.fill(l.c("hover-surface-strong")) } else { e };
    if refused {
        return e.opacity(HEAD_ICON_DISABLED_OPACITY).focusable(false);
    }
    let e = e.hover(l.c("hover-surface")).hover_group().cursor(rune::Cursor::Pointer).focusable(true);
    super::press::pressed_wash(l, super::press::hover_fade(e, super::press::Fade::HEAD_ICON), l.c("hover-surface"))
}

/// `.lc-headicon`'s box (`width`/`height: 30px`, shell.css:15966-15967).
pub(crate) const HEAD_ICON_BOX: f32 = 30.0;
/// The header icons' glyph (`<Icon size={15}>`, App.tsx:10364).
pub(crate) const HEAD_ICON_GLYPH: f32 = 15.0;
/// `.lc-headicon:disabled { opacity: 0.4 }` (shell.css:15990-15993).
pub(crate) const HEAD_ICON_DISABLED_OPACITY: f32 = 0.4;

/// `.lc-brand__lockup`: the mark (24 high) beside the wordmark (13 high), 9 apart, as the sidebar's head draws them.
pub fn brand_row(l: &Look) -> El {
    let (mark_h, word_h) = (24.0_f32, 13.0_f32);
    // Chromium uses the SVGs' intrinsic width/height, not their viewBox, for auto width.
    let mark_w = mark_h * 307.0 / 176.0;
    let word_w = word_h * 284.0 / 39.0;
    // Both SVGs are white. The light token inverts white by 89% (tokens.css:392,908).
    let ink = if l.k.dark { Color::WHITE } else { rune::color::hex("#1c1c1c").unwrap() };
    row()
        .pl(2.0)
        .gap(9.0)
        .center_y()
        .child(
            rune::icon(&super::icons::LOCUST_MARK, mark_w)
                .color(ink.alpha(0.95))
                .my(-(mark_w - mark_h) / 2.0)
                .a11y_hidden(),
        )
        .child(
            rune::icon(&super::icons::LOCUST_WORDMARK, word_w)
                .color(ink.alpha(0.9))
                .my(-(word_w - word_h) / 2.0)
                .a11y_hidden(),
        )
}

// shell.css:25141–25161: the footer overrides the boxed controls; opening a menu does not override
// this paint. Only hover changes the background and inherited ink.
pub(crate) fn composer_footer_ink(l: &Look, hovered: bool) -> Color {
    l.c(if hovered { "text-secondary" } else { "text-muted" })
}

// The wash fades in and out with the row's hover (M2) and takes the press over it (M1), as `look::press` gives every
// quiet control; Electron changes the ink at once (`.lc-control` has no transition), so the ink keeps reading `hovered`.
// The wash is a layer under the words, not the row's own hover colour: a row with a hover or press colour is framed and
// set on whole pixels (rune `pixel_snap::frames`), which moved its words and marks a fraction of a pixel at rest and
// changed the locked pictures. The press colour goes on only while the row is hovered, when the old hover fill framed it.
// Its colours (that press colour, and the ink) land at once, as `.lc-control` changes them with no transition: a press
// just after the pointer arrives shows its whole wash, and nothing springs on after the hover is in.
fn composer_footer_row(l: &Look, lead: Option<El>, gap: f32, hovered: bool) -> El {
    composer_footer_row_cornered(l, lead, gap, hovered, [crate::look::shape::CONTROLS_COMPOSER_FOOTER_ROW_CORNER; 4])
}

fn composer_footer_row_cornered(l: &Look, lead: Option<El>, gap: f32, hovered: bool, corners: [f32; 4]) -> El {
    let wash = l.c("chip-bg-hover");
    let under = row().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).corners(corners).fill(wash).group_opacity(0.0, 1.0).a11y_hidden();
    let e = row().min_h(26.0).py(2.0).px(6.0).gap(gap).center_y().corners(corners).hover_group().motion(rune::Spring::NONE).child(under).children(lead);
    let e = super::press::hover_fade(e, super::press::Fade::COMPOSER_CHIP);
    if hovered { super::press::pressed_wash(l, e, wash) } else { super::press::let_go(e) }
}

fn composer_footer_chevron(l: &Look) -> El {
    // ChatGlyphs.tsx:33–37 and shell.css:21938–21944.
    glyph(l, &super::icons::CHEVRON_DOWN, 16.0, Some(l.c("chip-chevron")))
}

pub(crate) fn composer_footer_chip(l: &Look, lead: Option<El>, words: &str, chevron: bool, gap: f32, hovered: bool) -> El {
    let mut e = composer_footer_row(l, lead, gap, hovered);
    if !words.is_empty() {
        e = e.child(text(words.to_owned()).font(super::type_::COMPOSER_CHIP)
            .color(composer_footer_ink(l, hovered)).truncate().shrink());
    }
    if chevron {
        e = e.child(composer_footer_chevron(l));
    }
    e.role("button").label(words)
}

/// The under-box folder chip (Composer.tsx:2693–2711; shell.css:9224–9246,
/// 13375–13387,25224–25243 at 3f8b2e0b2). The caption alone gives ground;
/// the 13px mark and the full accessible name and path remain reachable.
pub(crate) fn composer_folder_chip(l: &Look, lead: El, words: &str, icon_only: bool, hovered: bool) -> El {
    let mut e = composer_footer_row(l, Some(lead.key("folder-chip-mark")), 6.0, hovered)
        .min_w(0.0).shrink();
    if !icon_only {
        let writing = super::type_::COMPOSER_CHIP;
        let cap = ch_width(writing,16.0);
        e = e.child(text(words.to_owned()).key("folder-chip-name").font(writing)
            .color(composer_footer_ink(l, hovered)).truncate().min_w(0.0).shrink().max_w(cap));
    }
    e.role("button").label(words)
}

/// `.lc-control--slot { max-width: 190px }` (shell.css:6682).
const COMPARE_SLOT_MAX_W: f32 = 190.0;

/// One compared model's chip in the under-box row (Composer.tsx:2843–2859; shell.css:6682–6719, 25141–25162). Its name
/// gives way, never the chip beside it. With an effort joined on, that half carries the chevron (shell.css:6749).
pub(crate) fn composer_slot_chip(l: &Look, lead: Option<El>, name: &str, joined: bool, narrow: bool, hovered: bool) -> El {
    let corners = if joined { crate::look::shape::COMPARE_SLOT_JOINED } else { [crate::look::shape::CONTROLS_COMPOSER_FOOTER_ROW_CORNER; 4] };
    let writing = super::type_::COMPOSER_CHIP;
    let cap = ch_width(writing,if narrow { 9.0 } else { 24.0 });
    let mut e = composer_footer_row_cornered(l, lead, 6.0, hovered, corners).min_w(0.0).shrink().max_w(COMPARE_SLOT_MAX_W)
        .child(text(name.to_owned()).font(writing).color(composer_footer_ink(l, hovered)).truncate().min_w(0.0).shrink().max_w(cap));
    if !joined {
        e = e.child(composer_footer_chevron(l));
    }
    e.role("button").label(name)
}

/// A compared model's effort, joined to its chip: four bars, `filled` of them lit (Composer.tsx:2861–2883,
/// `EffortMeter`; shell.css:6715–6745). The level's name is the control's label.
pub(crate) fn composer_effort_chip(l: &Look, filled: usize, fast: bool, hovered: bool) -> El {
    let mut meter = row().h(12.0).gap(2.0).items_end().a11y_hidden();
    for bar in 1..=4_usize {
        let lit = bar <= filled;
        let ink = if !lit { "text-muted" } else if fast { "amber-text" } else { "text-secondary" };
        meter = meter.child(el().key(format!("{}-{bar}", if lit { "effort-bar-on" } else { "effort-bar" }))
            .size(3.0, 4.0 + bar as f32 * 2.0).radius(crate::look::shape::COMPARE_EFFORT_BAR)
            .fill(l.c(ink)).opacity(if lit { 1.0 } else { 0.35 }));
    }
    composer_footer_row_cornered(l, None, 6.0, hovered, crate::look::shape::COMPARE_EFFORT_JOINED)
        .ml(-1.0).child(meter).role("button")
}

/// The under-box model chip. Only the model can give way to the other items in this control.
pub(crate) fn composer_route_chip(
    l: &Look, lead: Option<El>, accessible: &str, runtime: Option<&str>, model: &str,
    free: bool, effort: Option<&str>, narrow: bool, hovered: bool, model_inherits_ink: bool,
) -> El {
    let mut e = composer_footer_row(l, lead, 6.0, hovered);
    let writing = super::type_::COMPOSER_CHIP;
    if let Some(runtime) = runtime.filter(|_| !narrow) {
        e = e.child(text(runtime.to_owned()).font(writing).color(composer_footer_ink(l, hovered)))
            .child(text("/").font(writing).color(l.c("text-faint")));
    }
    // In the footer, .lc-control__mono inherits the UI face. A CSS ch is the advance of 0 in that face.
    let cap = ch_width(writing,if narrow { 9.0 } else { 24.0 });
    // shell.css:9158–9161 and :25210 restore the UI face on the named model but not inherited ink.
    let model_ink = composer_footer_ink(l, hovered && model_inherits_ink);
    e = e.child(text(model.to_owned()).key("model-chip-name").font(writing).color(model_ink)
        .truncate().shrink().max_w(cap));
    if free && !narrow {
        e = e.child(
            row()
                .key("model-chip-free")
                .ml(4.0)
                .px(5.0)
                .h(18.0)
                .center_y()
                .radius(crate::look::shape::CONTROLS_COMPOSER_ROUTE_CHIP_MODEL_CHIP_FREE)
                .border(1.0, l.c("border-control"))
                .border_layout()
                .child(text("Free").font(super::type_::COMPOSER_FREE).color(l.c("text-muted"))),
        );
    }
    if let Some(words) = effort {
        e = e.child(text(format!("· {words}")).key("model-chip-effort").font(writing).color(l.c("text-muted")));
    }
    e.child(composer_footer_chevron(l))
        .role("button")
        .label(if free { format!("{accessible} Free") } else { accessible.to_owned() })
}

/// What the round send button says and does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SendState {
    /// Nothing to send: the dim circle.
    Idle,
    /// Something to send now: the dark disc, its arrow in the full ink.
    Ready,
    /// Send after this reply: a dark disc with its own hover.
    Queue,
    /// A reply is running and nothing waits: a square stops it.
    Stop,
}

/// The composer's round send button: 40 across, the circle's fill and border; the arrow turns the full ink at full
/// strength once there is something to send (shell.css `.lc-send:not(:disabled):not(.is-stop):not(.is-queue)`), or a
/// borderless disc with a card-border inner ring, stop-glow and 14-point square while a reply runs, as Electron's metal
/// composer draws it (`.lc-composer__controls .lc-send`, `.is-stop`).
/// The send circle's size; a one-line message field is as tall, so they share a centre.
pub const SEND_SIZE: f32 = 40.0;
pub const SEND_BORDER: f32 = 1.0;
pub const SEND_ARROW_SIZE: f32 = 16.0;
pub const STOP_SQUARE_SIZE: f32 = 14.0;
pub const STOP_SQUARE_RADIUS: f32 = crate::look::shape::SEND_STOP_MARK;
pub const STOP_GLOW_BLUR: f32 = 50.0;
/// shell.css:8862–8865: the same opacity for a disabled Send or Stop.
pub const SEND_DISABLED_OPACITY: f32 = 0.40;

pub fn send_circle(l: &Look, state: SendState, label: &str) -> El {
    let (fill, ink) = match state {
        SendState::Ready => (l.c("circle-bg"), l.c("text-primary")),
        SendState::Queue => (l.c("circle-bg"), l.c("circle-fg")),
        SendState::Stop => (l.c("circle-bg"), l.c("text-secondary")),
        SendState::Idle => (l.c("circle-bg"), l.c("circle-fg")),
    };
    let inner = match state {
        SendState::Stop => row().key("stop-square").w(STOP_SQUARE_SIZE).h(STOP_SQUARE_SIZE).radius(STOP_SQUARE_RADIUS).fill(ink),
        _ => {
            let arrow = glyph(l, &super::icons::ARROW_UP, SEND_ARROW_SIZE, Some(ink)).key("send-arrow");
            if state == SendState::Queue { arrow.group_color(l.c("lime-text")) } else { arrow }
        }
    };
    let mut e = row().w(SEND_SIZE).h(SEND_SIZE).center();
    if state != SendState::Queue { e = e.fill(fill); }
    e = match state {
        SendState::Stop => e
            .radius(crate::look::shape::CONTROLS_SEND_CIRCLE_PILL)
            .box_shadow(ring(1.0, l.c("border-card")))
            .box_shadow(Shadow { blur: STOP_GLOW_BLUR, color: l.c("stop-glow"), inset: true, ..Shadow::default() })
            .hover(l.c("red-tint")),
        // Ready wears the same dark disc as the empty button; only its arrow and strength change.
        SendState::Ready => e.radius(crate::look::shape::disc_radius(SEND_SIZE)).border(SEND_BORDER, l.c("circle-border")),
        SendState::Queue => {
            // CSS replaces the backdrop on hover; don't tint an opaque resting disc.
            let disc = |bg, border| row().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(crate::look::shape::disc_radius(SEND_SIZE)).fill(bg).border(SEND_BORDER, border).a11y_hidden();
            e.radius(crate::look::shape::disc_radius(SEND_SIZE)).hover_group()
                .child(disc(l.c("circle-bg"), l.c("circle-border")).group_opacity(1.0, 0.0))
                .child(disc(l.c("lime-tint-strong"), l.c("lime-border-strong")).group_opacity(0.0, 1.0))
        }
        _ => e.radius(crate::look::shape::disc_radius(SEND_SIZE)).border(SEND_BORDER, l.c("circle-border")),
    };
    if state == SendState::Idle {
        // shell.css:8862-8865 dims the button as a whole, not MetalFx's opaque parent.
        e = e.opacity(SEND_DISABLED_OPACITY);
    } else {
        e = super::press::pressed_scale(e, super::motion::SEND_PRESS_SCALE);
    }
    focusable(l, e.child(inner), label, state == SendState::Idle)
}

/// MetalSend.tsx:272 returns the plain button when the shader is off or
/// unavailable. shell.css:22137–22144 lights the disc from within; :8862–8865
/// dims the whole disabled control. The MetalFx path owns its own depth.
pub fn plain_disabled_send_inset(l: &Look, button: El) -> El {
    button.box_shadow(Shadow { blur: STOP_GLOW_BLUR, color: l.c("stop-glow"), inset: true, ..Shadow::default() })
}

/// `.lc-composer__box`: the rounded box a message is written in, radius 20 on the chat fill. One row, as Claude Code's:
/// the + and the buttons sit on the field's last line as it grows (`align-items: end`), and while the box has focus its
/// edge is `--lc-focus-edge-box`, 1 point outside with a separate 3-point glow. Hover shows only the hairline.
pub fn composer_box(l: &Look) -> El {
    row()
        .w_full()
        .items_end()
        .gap(12.0)
        .padding(8.0)
        .radius(crate::look::shape::CONTROLS_COMPOSER_BOX_CORNER)
        .fill(l.c("chat-bg"))
        .hover_outline(1.0, l.c("border-hairline"))
        .focus_within_ring(1.0, 0.0, l.c("focus-edge-box"))
        .focus_within_glow(3.0, l.c("focus-glow"))
        // M14: the rim fades as Electron's box-shadow does (shell.css:8714).
        .focus_within_motion(super::press::ease(super::motion::COMPOSER_FOCUS_FADE_SECONDS))
}

/// `.lc-ghostbutton`: an outlined choice beside the primary one, 32 high, the strong border, secondary words at 14.
pub fn ghost_button(l:&Look,label:&str)->El{
    ghost_button_kind(l,label,false)
}
pub(crate) fn ghost_button_wrapped(l:&Look,label:&str)->El{
    ghost_button_kind(l,label,true)
}
fn ghost_button_kind(l: &Look, label: &str,wrap:bool) -> El {
    let hover = super::press::ease(super::motion::CONTROL_HOVER_SECONDS);
    let row=if wrap{row().min_h(32.0).max_w_frac(1.0).min_w(0.0).shrink()}else{row().h(32.0)};
    let words=text(label.to_owned()).font(l.ty.control).color(l.c("text-secondary"));
    let words=if wrap{words.wrap_anywhere().min_w(0.0).shrink()}else{words};
    let e = row
        .px(15.0)
        .center()
        .radius(l.t.px("radius-control"))
        .border(1.0, l.c("border-strong"))
        // The wash and the border both lift (shell.css:11285–11288).
        .hover(l.c("hover-surface-strong")).hover_border(l.c("hover-border")).hover_motion(hover, hover)
        .child(words);
    focusable(l, e, label, false)
}

/// `.lc-denybutton`: the same, outlined and worded in red.
pub fn deny_button(l: &Look, label: &str) -> El {
    let hover = super::press::ease(super::motion::CONTROL_HOVER_SECONDS);
    let e = row()
        .h(32.0)
        .px(15.0)
        .center()
        .radius(l.t.px("radius-control"))
        .border(1.0, l.c("red-border"))
        .hover(l.c("red-tint")).hover_motion(hover, hover)
        .child(text(label.to_owned()).font(l.ty.control).color(l.c("red-text")));
    focusable(l, e, label, false)
}

#[cfg(test)]
#[path = "runtime_mark_colour_tests.rs"]
mod runtime_mark_colour_tests;

#[cfg(test)]
#[path = "control_hover_tests.rs"]
mod control_hover_tests;

#[cfg(test)]
#[path = "controls_head_icon_tests.rs"]
mod controls_head_icon_tests;
