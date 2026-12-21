//! The way back down, offered only while the person is away from the bottom.
//! Port of `apps/desktop/src/renderer/src/components/JumpToBottom.tsx`.

use super::*;

pub(super) const LABEL_IDLE: &str = "Go to the newest message";
pub(super) const LABEL_WORKING: &str = "Still working. Go to the newest message";

pub(super) fn aria_label(working: bool) -> &'static str {
    if working { LABEL_WORKING } else { LABEL_IDLE }
}

/// `@keyframes lcDots` (shell.css:10461-10464 at 3f8b2e0b2): 0.35 at the start, whole at 40%, back to 0.35 by 80%,
/// over `1.2s` (`.lc-dots span`, :10450), each dot 0.2 s after the one before (:10453-10458); 0.7 and still under
/// reduced motion (:10466-10470).
pub(super) const DOTS: Cycle = Cycle { period: crate::look::motion::THINKING_DOT_CYCLE_SECONDS, phase: 0.0, stops: &[(0.0, 0.35), (0.4, 1.0), (0.8, 0.35), (1.0, 0.35)], still: 0.7, fps: crate::look::motion::THINKING_DOT_CYCLE_FPS };

fn thinking_dots(color: Color) -> El {
    // The transform stops share the opacity stops (shell.css:10461–10464).
    const BOB: &[(f32, f32)] = &[(0.0, 0.0), (0.4, -2.0), (0.8, 0.0), (1.0, 0.0)];
    let dot = |delay: f32| {
        el().size(4.0, 4.0)
            .radius(crate::look::shape::JUMP_TO_BOTTOM_THINKING_DOTS_MARK)
            .fill(color)
            .looping(rune::LoopSpec::shifted_cycle(
                Cycle { phase: delay / DOTS.period, ..DOTS }, BOB, rune::Easing::EASE_IN_OUT,
            ))
    };
    row()
        .key("jump-to-bottom-dots")
        .gap(3.0)
        .center()
        .child(dot(crate::look::motion::THINKING_FIRST_DOT_DELAY_SECONDS))
        .child(dot(crate::look::motion::THINKING_SECOND_DOT_DELAY_SECONDS))
        .child(dot(crate::look::motion::THINKING_THIRD_DOT_DELAY_SECONDS))
}

/// The button as this window draws it. In Liquid glass it is frosted (shell.css:25495) and its halo, the window's
/// ground, is gone: `--lc-bg-window: transparent` (shell.css:25404).
pub(super) fn offered(s: &State, p: &Palette) -> Option<El> {
    let liquid = crate::window_glass::liquid(s);
    button(s.thread_away, crate::turn_running(s), s.jump_hover, !liquid, p)
        .map(|jump| crate::window_glass::frosted_surface(s, p.dark, jump))
}

#[cfg(test)]
pub(super) fn view(shown: bool, working: bool, hovered: bool, p: &Palette) -> Option<El> {
    button(shown, working, hovered, true, p)
}

fn button(shown: bool, working: bool, hovered: bool, halo: bool, p: &Palette) -> Option<El> {
    if !shown {
        return None;
    }
    let l = crate::look::controls::Look::new(p.dark);
    let icon_color = l.c(if hovered { "text-primary" } else { "text-muted" });
    let border_color = l.c(if hovered { "border-hover" } else { "border-button" });
    // Electron's shell.css draws both while a run works and lets `:hover` and `:focus-visible` swap them: the chevron
    // comes back where the button is about to be pressed, by pointer or by Tab.
    let chevron = crate::look::controls::glyph(&l, &crate::look::icons::CHEVRON_DOWN, 14.0, Some(icon_color))
        .key("jump-to-bottom-chevron");
    let content: Vec<El> = if working {
        vec![
            chevron.group_opacity(0.0, 1.0),
            row().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().child(thinking_dots(icon_color).group_opacity(1.0, 0.0)),
        ]
    } else {
        vec![chevron]
    };
    // `.lc-jumpdown` (shell.css:19140-19165): `bottom: var(--lc-space-4)` over the end of the conversation, ringed by a
    // 4 halo of the window's ground and the window's shadow, so it reads as above the text.
    let mut jump = el().key("jump-to-bottom")
        .pin(None, None, None, Some(l.t.px("space-4")));
    if halo {
        jump = jump.box_shadow(rune::Shadow { spread: 4.0, color: l.c("bg-window"), ..rune::Shadow::default() });
    }
    for shadow in l.t.shadows("shadow-window") {
        jump = jump.box_shadow(shadow);
    }
    Some(
        jump
            .size(30.0, 30.0)
            .radius(crate::look::shape::JUMP_TO_BOTTOM_TILE)
            .center()
            .fill(l.c("bg-raised-2"))
            .border(1.0, border_color)
            .role("button")
            .label(aria_label(working))
            .focusable(true)
            .focus_ring(2.0, 2.0, l.c("focus-ring"))
            .hover_group_focus()
            .children(content)
            .on_hover_change(|s: &mut State, over, _| {
                s.jump_hover = over;
            })
            .on_press_tx(|s: &mut State, tx: &mut Tx| {
                s.thread_away = false;
                s.jump_hover = false;
                tx.scroll_to_bottom("messages");
            }),
    )
}

/// Thread.tsx:1685,2194 (3f8b2e0b2): the button is inside the padded
/// scroller. Native puts it over the scroller, so the overlay anchor must
/// include the viewport's end padding (shell.css:728) as well as :19142.
pub(super) fn in_thread(jump: El, p: &Palette) -> El {
    let l = crate::look::controls::Look::new(p.dark);
    let inset = l.t.px("space-7") + l.t.px("space-4");
    jump.pin(None, None, None, Some(inset))
}

#[cfg(test)]
#[path = "jump_way_down_tests.rs"]
mod jump_way_down_tests;

#[cfg(test)]
#[path = "jump_to_bottom_port_tests.rs"]
mod jump_to_bottom_port_tests;
