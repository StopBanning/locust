//! The CRT discovery receipt, from BootScreen.tsx and shell.css:19296–19852 at Electron 3f8b2e0b2.
use super::*;
use crate::boot_view::{BootPhase, BootRow, BootView};
use crate::look::controls::Look;

// CSS uses 12.5px / 400 mono. The shared 12px is the nearest size; keep the 12.5px body's leading.
const TERMINAL: rune::TextStyle = type_::LABEL.mono().lh(12.5 * type_::LEADING);
const SCREEN: [f32; 2] = [724.0, 500.0];
const INSET: Option<f32> = Some(0.0);

pub(super) fn view(s: &State, p: &Palette, boot: &BootView) -> El {
    let l = Look::new(p.dark);
    // SplashApp.tsx:68–70 uses Full for the loading window. The saved
    // preference decides whether to show it, not which splash to draw.
    let tube = if s.home.boot_started.is_some() { "full" } else { s.settings_panel.settings.tube.as_str() };
    let settling = matches!(boot.phase, BootPhase::Settling | BootPhase::Settled | BootPhase::Dissolving);
    let dissolving = boot.phase == BootPhase::Dissolving;
    let moving = moving_tube(s.reduced_motion.get(), boot.phase);
    // shell.css:19886–19888 overrides the generic BootScreen inset for SplashApp.
    let pane = row().key("boot-pane").w_full().h_full().grow(1.0).min_h(0.0).center();
    if boot.phase == BootPhase::Gone {
        return pane;
    }

    // Screen, lockup and terminal: CSS :19311–19496. The status area is always bounded by its glass.
    let glass = col().key("boot-glass").w_full().h(SCREEN[1]).shrink().min_h(0.0)
        .radius(crate::look::shape::BOOT_SCREEN_BOOT_GLASS).clip_rounded(crate::look::shape::BOOT_SCREEN_BOOT_GLASS).border(1.0, l.c("boot-screen-cold")).border_layout()
        .radial_gradient(
            [0.5, 0.4], [SCREEN[0] * 1.3, SCREEN[1]],
            [(0.0, l.c("boot-screen-hot")), (0.58, l.c("boot-screen-mid")), (1.0, l.c("boot-screen-cold"))],
        )
        .box_shadow(rune::Shadow { spread: 1.0, color: l.c("boot-glow-soft"), inset: true, ..Default::default() })
        .box_shadow(rune::Shadow { y: 2.0, blur: 14.0, color: l.c("boot-screen-cold"), inset: true, ..Default::default() })
        .child(col().key("boot-lockup-row").pt(26.0).pb(20.0).px(24.0).center_y().child(lockup(&l)))
        .child(el().key("boot-divider").h(1.0).mx(22.0).linear_gradient(
            std::f32::consts::FRAC_PI_2,
            [(0.0, l.c("boot-frame").alpha(0.0)), (0.5, l.c("boot-frame")), (1.0, l.c("boot-frame").alpha(0.0))],
        ))
        .child(terminal(&l, boot, settling, moving))
        .children((tube != "off").then(|| scan_lines(&l)))
        .children((tube != "off").then(|| sweep(&l, moving)))
        .child(el().key("boot-vignette").pin(INSET, INSET, INSET, INSET).a11y_hidden()
            .box_shadow(rune::Shadow { blur: 80.0, spread: 26.0, color: l.c("boot-screen-cold"), inset: true, ..Default::default() }))
        .children((tube != "off" && tube != "subtle").then(|| glare(&l)));
    let glass = if moving && tube != "off" && tube != "subtle" {
        glass.looping(boot_cycle(crate::look::motion::BOOT_GLASS_FLICKER_SECONDS, &[(0.0, 1.0), (0.48, 0.94), (0.49, 1.0), (0.73, 0.975), (0.74, 1.0), (1.0, 1.0)]))
    } else {
        glass
    };

    let bezel = col().key("boot-bezel").w_full().max_w(758.0).shrink().min_h(0.0)
        .padding(16.0).radius(crate::look::shape::BOOT_SCREEN_BOOT_BEZEL).border(1.0, l.c("border-hairline")).border_layout()
        .linear_gradient(170f32.to_radians(), [(0.08, l.c("boot-bezel-hi")), (1.0, l.c("boot-bezel-lo"))])
        .child(glass)
        .child(el().key("boot-led").pin(None, None, Some(22.0), Some(4.0))
            .size(5.0, 5.0).radius(crate::look::shape::BOOT_SCREEN_BOOT_LED).fill(l.c("green")).a11y_hidden());
    let bezel = l.t.shadows("shadow-window").into_iter().fold(bezel, El::box_shadow);
    // A tap dismisses this surface only. It cannot cancel probes or reuse an old app-wide Close action.
    let pane = pane.opacity(if dissolving { 0.0 } else { 1.0 })
        // shell.css:19304, tokens.css:601–602 (CSS ease).
        .opacity_motion(rune::Curve::tween(crate::look::motion::BOOT_LINE_APPEAR_SECONDS, rune::Easing::cubic(0.25, 0.1, 0.25, 1.0)))
        .child(bezel);
    if s.reduced_motion.get() { pane.instant_changes().on_press(skip) } else { pane.on_press(skip) }
}

fn skip(s: &mut State) {
    if crate::pages::is(s, crate::pages::Page::Boot) {
        crate::home_panel::finish_boot(s);
    }
}

fn moving_tube(reduced_motion: bool, phase: BootPhase) -> bool {
    !reduced_motion && phase != BootPhase::Dissolving && phase != BootPhase::Gone
}

fn boot_cycle(period: f32, stops: &'static [(f32, f32)]) -> rune::LoopSpec {
    let cycle = rune::Cycle { period, phase: 0.0, stops, still: 1.0, fps: crate::look::motion::BOOT_CYCLE_FPS };
    rune::LoopSpec::cycle(cycle).while_unfocused()
}

fn lockup(l: &Look) -> El {
    use crate::look::icons::{LOCUST_MARK, LOCUST_WORDMARK};
    // The same traced SVGs as Electron. Use the tube phosphor instead of a browser-only SVG filter.
    // The solid interior of the black SVG after the filter at shell.css:19438–19443 is #b8fa15
    // (pinned Electron 44.7.0, 1x, tube off). Unlike --lc-lime it stays phosphor in both themes.
    let ink = rune::color::hex("#b8fa15").expect("boot phosphor colour");
    col().key("boot-lockup").w_full().max_w(392.0).center_y().gap(13.0)
        .px(52.0).pt(20.0).pb(22.0).radius(l.t.px("radius-card"))
        .fill(l.c("boot-lockup")).border(1.0, l.c("boot-frame")).border_layout()
        .child(logo(&LOCUST_MARK, 158.0, 176.0 / 307.0, ink).key("boot-mark").a11y_hidden())
        .child(logo(&LOCUST_WORDMARK, 286.0, 39.0 / 284.0, ink).key("boot-wordmark").role("img").label("Locust"))
}

fn logo(icon: &'static rune::Icon, w: f32, aspect: f32, ink: Color) -> El {
    let h = w * aspect;
    col().w_full().max_w(w).h(h).min_h(h).center()
        .child(rune::icon(icon, w).color(ink).my(-(w - h) / 2.0))
}

fn scan_lines(l: &Look) -> El {
    let mut lines = rune::Shape::new().view_box(SCREEN[0], SCREEN[1]);
    for y in (0..500).step_by(3).map(|y| y as f32) {
        lines = lines.fill(vec![[0.0, y], [SCREEN[0], y], [SCREEN[0], y + 1.0], [0.0, y + 1.0]], l.c("boot-scan"));
    }
    rune::canvas(lines).key("boot-scan").pin(INSET, INSET, INSET, INSET).a11y_hidden()
}

fn sweep(l: &Look, moving: bool) -> El {
    let ink = l.c("boot-sweep");
    let band = el().key("boot-sweep").pin(INSET, INSET, INSET, None).h(SCREEN[1] * 0.26)
        .linear_gradient(std::f32::consts::PI, [(0.0, ink.alpha(0.0)), (0.5, ink), (1.0, ink.alpha(0.0))])
        .a11y_hidden();
    if moving {
        band.looping(rune::LoopSpec::slide(crate::look::motion::BOOT_SCAN_SWEEP_SECONDS, [0.0, -0.12], [0.0, 1.12]).easing(rune::Easing::LINEAR).while_unfocused())
    } else {
        band
    }
}

fn glare(l: &Look) -> El {
    let glow = l.c("boot-glow-soft");
    el().key("boot-glare").absolute(-0.2 * SCREEN[0], -0.4 * SCREEN[1]).w_frac(0.9).h(1.2 * SCREEN[1])
        .rotate(18f32.to_radians()).opacity(0.12).a11y_hidden()
        .linear_gradient(std::f32::consts::FRAC_PI_2, [(0.0, glow), (0.6, glow.alpha(0.0))])
}

fn terminal(l: &Look, boot: &BootView, settling: bool, moving: bool) -> El {
    // CSS :19478–19559: preserve the row heights; scrolling, not shrinking, makes the newest lines visible.
    let mut lines = col().w_full().gap(2.0).px(28.0).pt(16.0).pb(20.0);
    if !settling {
        for line in &boot.preamble {
            lines = lines.child(row().key(format!("boot-pre-{}", line.key)).h(20.0).min_h(20.0).gap(9.0)
                .child(text(line.key.clone()).font(TERMINAL).color(l.c("lime")).w(92.0))
                .child(text(line.value.clone()).font(TERMINAL).color(l.c("text-secondary")).grow(1.0).min_w(0.0).truncate())
                .children(line.tag.as_ref().map(|tag| {
                    text(tag.clone()).font(TERMINAL).color(l.c(if line.tone == "green" { "green-text" } else { "text-muted" }))
                })));
        }
    }
    for probe in &boot.rows {
        lines = lines.child(runtime_row(l, probe, settling, moving));
    }
    if boot.rows.is_empty() || !boot.all_answered {
        let caret = el().key("boot-block").size(7.0, 13.0).fill(l.c("lime")).a11y_hidden();
        let caret = if moving {
            caret.looping(boot_cycle(crate::look::motion::BOOT_CARET_BLINK_SECONDS, &[(0.0, 1.0), (0.49, 1.0), (0.50, 0.0), (1.0, 0.0)]))
        } else { caret };
        lines = lines.child(row().key("boot-progress").h(20.0).min_h(20.0).gap(7.0).center_y()
            .child(text(boot.progress.clone()).font(TERMINAL).color(l.c("lime")))
            .child(caret));
    }
    if settling && !boot.summary.is_empty() {
        lines = lines.child(text(boot.summary.clone()).key("boot-summary").font(TERMINAL)
            .pt(12.0).max_h(44.0).align(Align::Center).color(l.c("lime-text")).wrap());
    }
    let viewport = col().key("boot-terminal").w_full().grow(1.0).min_h(0.0).role("status")
        .scroll(ScrollSpec { stick_bottom: true });
    let viewport = if settling { viewport.justify_center() } else { viewport };
    viewport.child(lines)
}

fn runtime_row(l: &Look, probe: &BootRow, settling: bool, moving: bool) -> El {
    // CSS :19562–19717: a fixed command slot, status dot and leader only at settle, no light for an absence.
    let (dot, result_ink) = match probe.tone {
        "ready" => ("green", "green-text"),
        "needs-signin" => ("amber", "amber-text"),
        "error" => ("red", "red-text"),
        _ => ("neutral", "text-muted"),
    };
    let mut line = row().key(format!("boot-row-{}", probe.bin)).h(20.0).min_h(20.0).gap(8.0).center_y();
    if settling {
        line = line.child(el().key(format!("boot-dot-{}", probe.bin)).size(6.0, 6.0)
            .radius(crate::look::shape::BOOT_SCREEN_RUNTIME_ROW_BOOT_DOT).offset(0.0, 2.0).fill(l.c(dot)).a11y_hidden())
            // CSS collapses the prompt to zero width but preserves its flex gap (:19623–19629).
            .child(el().w(0.0).a11y_hidden());
    } else {
        line = line.child(text("$").font(TERMINAL).max_w(10.0).color(l.c("lime")).a11y_hidden());
    }
    let (name, ink) = if !settling { (&probe.bin, "lime") } else {
        (&probe.product, if probe.tone == "missing" { "text-muted" } else { "text-secondary" })
    };
    line = line.child(text(name.clone()).key(format!("boot-name-{}", probe.bin))
        .font(TERMINAL).w(112.0).color(l.c(ink)).truncate());
    if settling {
        // The collapsed --version also leaves its gap.
        line = line.child(el().w(0.0).a11y_hidden())
            .child(text("·".repeat(40)).font(TERMINAL.tracking(2.0)).color(l.c("neutral"))
            .grow(1.0).min_w(0.0).truncate().a11y_hidden());
    } else {
        line = line.child(text("--version").font(TERMINAL).max_w(84.0).color(l.c("text-muted")).a11y_hidden());
    }
    if !settling && probe.result.is_none() {
        let wait = el().key(format!("boot-wait-{}", probe.bin)).size(7.0, 12.0).fill(l.c("lime"))
            .opacity(0.8).a11y_hidden();
        let wait = if moving { wait.looping(boot_cycle(crate::look::motion::BOOT_WAIT_PULSE_SECONDS, &[(0.0, 1.0), (0.5, 0.3), (1.0, 1.0)])) } else { wait };
        let held = if probe.stalled { format!("still waiting · {}", probe.elapsed) } else { probe.elapsed.clone() };
        line = line.child(wait).child(text(held).font(TERMINAL).color(l.c("text-muted")));
    }
    line.children(probe.result.as_ref().map(|result| {
        text(result.clone()).key(format!("boot-result-{}", probe.bin)).font(TERMINAL).color(l.c(result_ink))
    }))
}

#[cfg(test)]
#[path = "boot_screen_tests.rs"]
mod tests;
