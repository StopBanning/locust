//! Unmounted cloud setup dialog. The only effects are typed intents to its caller.
//! Referee: CloudSetupDialog.tsx at 3f8b2e0b2; shell.css:10661–10794,
//! :11262–11269 and :22748–22846.
use crate::look::{
    controls::{self, Look, Tone},
    icons, motion, shape, type_,
};
use locust_core::cloud_turns::CloudAgent;
use rune::{El, ScrollSpec, col, row, text};

const MARK_SIZE: f32 = 20.0; // shell.css:22811–22819
const DOT_SIZE: f32 = 8.0; // shell.css:22824–22829

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Ask,
    Making,
    Readying,
    Installing,
    SetupSignIn { waiting: bool },
    Ready,
    SignIn,
    SigningIn { step: SignStep, woke: bool },
    SignedIn { woke: bool },
    Permission,
    NotOnGitHub,
    Failed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SignStep {
    Waking,
    Installing,
    Opening,
    Waiting,
}

pub(super) struct Dialog<'a> {
    pub phase: Phase,
    pub repo: Option<&'a str>,
    pub agent: Option<CloudAgent>,
    pub computer: Option<&'a str>,
    pub message: &'a str,
    pub teammate: Option<&'a str>,
    pub machine: &'a str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    SetUp,
    SignIn,
    StopSignIn,
    Allow,
    CheckAgain,
    Close,
}

fn maker(agent: CloudAgent) -> &'static str {
    match agent {
        CloudAgent::Claude => "Claude",
        CloudAgent::Codex => "OpenAI",
    }
}
fn account(agent: CloudAgent) -> &'static str {
    match agent {
        CloudAgent::Claude => "Claude",
        CloudAgent::Codex => "ChatGPT",
    }
}
struct Step {
    now: String,
    done: String,
    takes: &'static str,
}
fn step(now: impl Into<String>, done: impl Into<String>, takes: &'static str) -> Step {
    Step {
        now: now.into(),
        done: done.into(),
        takes,
    }
}
fn rows(l: &Look, steps: Vec<Step>, at: usize, label: &str, reduced: bool) -> El {
    // CloudSetupDialog.tsx:66–84; shell.css:22792–22842.
    let mut list = col()
        .role("list")
        .label(label)
        .w_full()
        .pt(l.t.px("space-4"))
        .gap(l.t.px("space-4"))
        .border_sides([1., 0., 0., 0.], l.c("border-hairline"))
        .border_layout();
    for (i, step) in steps.into_iter().enumerate() {
        let done = i < at;
        let active = i == at;
        let words = if done { step.done } else { step.now };
        let mut mark = row()
            .size(MARK_SIZE, MARK_SIZE)
            .center()
            .radius(shape::disc_radius(MARK_SIZE))
            .a11y_hidden();
        if done {
            mark = mark
                .fill(l.c("green-tint"))
                .border(1., l.c("green-border"))
                .child(controls::glyph(
                    l,
                    &icons::CHECK,
                    12.,
                    Some(l.c("green-text")),
                ));
        } else {
            let dot = row()
                .size(DOT_SIZE, DOT_SIZE)
                .radius(shape::disc_radius(DOT_SIZE));
            let dot = if active {
                let dot = dot.fill(l.c("text-primary"));
                if reduced {
                    dot
                } else {
                    // shell.css:7632–7635,22831–22846.
                    let cycle = rune::Cycle {
                        period: motion::EXCHANGE_STRIP_PULSE_SECONDS,
                        phase: 0.,
                        stops: &[(0., 1.), (0.5, 0.28), (1., 1.)],
                        still: 1.,
                        fps: motion::EXCHANGE_STRIP_PULSE_FPS,
                    };
                    dot.key(format!("cloud-setup-active-dot-{i}")).looping(
                        rune::LoopSpec::shifted_cycle(
                            cycle,
                            &[(0., 0.), (1., 0.)],
                            rune::Easing::EASE_IN_OUT,
                        ),
                    )
                }
            } else {
                dot.border(1.5, l.c("text-faint"))
            };
            mark = mark.child(dot);
        }
        list = list.child(
            row()
                .key(format!("cloud-setup-step-{i}"))
                .role("listitem")
                .label(if active {
                    format!("{words}, current step")
                } else {
                    words.clone()
                })
                .gap(l.t.px("space-4"))
                .w_full()
                .center_y()
                .child(mark)
                .child(text(words).font(type_::BODY).grow(1.).wrap().color(l.c(
                    if done || active {
                        "text-primary"
                    } else {
                        "text-muted"
                    },
                )))
                .child(
                    text(if done {
                        "done"
                    } else if active {
                        step.takes
                    } else {
                        ""
                    })
                    .font(rune::TextStyle {
                        size: l.t.px("text-mono-caption"),
                        ..type_::ROSTER_AGE
                    })
                    .color(l.c("text-muted")),
                ),
        );
    }
    list
}

/// Pass the platform's machine word and a state reducer; never starts any host operation.
pub(super) fn view<S: 'static>(
    d: Dialog<'_>,
    dark: bool,
    reduced: bool,
    send: fn(&mut S, Action),
) -> El {
    use Action::{Allow, CheckAgain, Close, SetUp, StopSignIn};
    use Phase::*;
    let l = Look::new(dark);
    let repo = d
        .repo
        .and_then(|repo| repo.rsplit('/').next())
        .unwrap_or("this repository");
    let who = d.teammate.unwrap_or("Your teammate");
    let name = d.agent.map(CloudAgent::display_name).unwrap_or("OpenCode");
    let signing = matches!(d.phase, SigningIn { .. } | SetupSignIn { .. });
    let busy = matches!(d.phase, Making | Readying | Installing) || signing;
    let close = if signing { StopSignIn } else { Close };
    let note_style = rune::TextStyle {
        size: l.t.px("text-description"),
        ..type_::BODY
    }
    .lh(l.t.px("text-description") * type_::LEADING);
    let note = |s: String| {
        text(s)
            .font(note_style)
            .color(l.c("text-muted"))
            .wrap()
            .pretty_lines()
    };
    let lead = |s: String| {
        text(s)
            .font(type_::BODY)
            .color(l.c("text-secondary"))
            .wrap()
            .pretty_lines()
    };
    let action = |label: &str, intent: Action, primary: bool| {
        let b = if primary {
            controls::primary_button(&l, label, false)
        } else {
            controls::button(&l, label, Tone::Neutral, false)
        };
        b.key(format!("cloud-setup-{intent:?}"))
            .label(label)
            .role("button")
            .on_press(move |s: &mut S| send(s, intent))
    };

    let mut body = col().w_full().gap(18.);
    let mut foot = row()
        .key("cloud-setup-foot")
        .w_full()
        .gap(10.)
        .center_y()
        .pl(20.)
        .pr(16.)
        .py(12.)
        .fill(l.c("bg-raised"))
        .border_sides([1., 0., 0., 0.], l.c("border-hairline"))
        .border_layout();
    let footnote = |s: String| note(s).grow(1.).shrink().min_w(0.);
    if matches!(
        d.phase,
        Ask | Making | Readying | Installing | SetupSignIn { .. } | Ready
    ) {
        body = body.child(lead(format!("{who} will work on a computer GitHub runs for you, with {repo} on it, instead of on this {}. It keeps going when this {} sleeps, and nothing changes here until you apply it.", d.machine, d.machine)));
        let mut facts = row().w_full().gap(l.t.px("space-4"));
        for (label, words) in [
            ("SIZE", "2 CPUs · 8 GB memory"),
            ("FREE EACH MONTH", "60 hours, from GitHub"),
            ("AFTER THAT", "$0.18 an hour"),
        ] {
            facts = facts.child(
                col()
                    .w(0.)
                    .grow(1.)
                    .gap(l.t.px("space-2"))
                    .px(l.t.px("space-5"))
                    .py(l.t.px("space-4"))
                    .radius(l.t.px("radius-card"))
                    .border(1., l.c("border-card"))
                    .border_layout()
                    .fill(l.c("bg-raised"))
                    .child(
                        text(label)
                            .font(type_::ROSTER_AGE)
                            .color(l.c("text-muted"))
                            .wrap(),
                    )
                    .child(
                        text(words)
                            .font(type_::BODY)
                            .color(l.c("text-primary"))
                            .wrap(),
                    ),
            );
        }
        body = body.child(facts).child(note("It stops itself after 10 minutes with nothing to do. GitHub keeps the count and the bill: with no payment method on GitHub, it stops at the free hours instead of charging you.".into()));
        if let Some(agent) = d.agent {
            body = body.child(note(format!("{name} goes on it, signed in with your {} account: Locust opens {}'s own page in your browser, and you click Authorize. There is no code to copy.", account(agent), maker(agent))));
        }
        if d.phase != Ask {
            let mut steps = vec![
                step("Making the computer", "Computer made", "a few seconds"),
                step("Letting it set itself up", "Set up", "about 30 s"),
                step(
                    format!("Installing {name}"),
                    format!("{name} installed"),
                    if d.agent.is_none() {
                        "about 20 s"
                    } else {
                        "about 30 s"
                    },
                ),
            ];
            if let Some(agent) = d.agent {
                let (s, time) = if d.phase == (SetupSignIn { waiting: true }) {
                    (
                        format!("Click Authorize on {}'s page in your browser", maker(agent)),
                        "waiting for you",
                    )
                } else {
                    (
                        format!("Opening {}'s sign-in in your browser", maker(agent)),
                        "a few seconds",
                    )
                };
                steps.push(step(s, format!("Signed in to {name}"), time));
            }
            let at = match d.phase {
                Making => 0,
                Readying => 1,
                Installing => 2,
                SetupSignIn { .. } => 3,
                _ => steps.len(),
            };
            body = body.child(rows(&l, steps, at, "Setting up", reduced));
        }
    }
    if matches!(d.phase, SignIn | SigningIn { .. }) {
        if let Some(agent) = d.agent {
            body = body.child(lead(format!("{name} is not signed in on your cloud computer yet. Sign in once: Locust opens {}'s own sign-in page in your browser, and you click Authorize, as you would on this {}. There is no code to copy.", maker(agent), d.machine)))
                .child(note("The sign-in stays on that computer, and goes when the computer is deleted. Locust never sees it.".into()));
        }
    }
    if matches!(d.phase, SignedIn { .. }) {
        body = body.child(lead(format!("{name} is signed in on your cloud computer. It stays signed in there, and goes when the computer is deleted.")));
    }
    if let Some(agent) = d.agent {
        if let SigningIn { woke, .. } | SignedIn { woke } = d.phase {
            let mut steps = Vec::new();
            if woke {
                steps.push(step(
                    "Waking your cloud computer",
                    "Awake",
                    "about a minute and a half",
                ));
            }
            steps.extend([
                step(
                    format!("Getting {name} ready there"),
                    format!("{name} ready there"),
                    "a few seconds",
                ),
                step(
                    format!("Opening {}'s sign-in in your browser", maker(agent)),
                    format!("{}'s page opened", maker(agent)),
                    "a few seconds",
                ),
                step(
                    format!("Click Authorize on {}'s page", maker(agent)),
                    "Signed in",
                    "waiting for you",
                ),
            ]);
            let at = match d.phase {
                SigningIn {
                    step: SignStep::Waking,
                    ..
                } => 0,
                SigningIn { step, .. } => {
                    usize::from(woke)
                        + match step {
                            SignStep::Installing => 0,
                            SignStep::Opening => 1,
                            _ => 2,
                        }
                }
                _ => steps.len(),
            };
            body = body.child(rows(&l, steps, at, "Signing in", reduced));
        }
    }
    match d.phase {
        Ask => {
            foot = foot
                .child(footnote(
                    if d.agent.is_none() {
                        "About a minute, only the first time."
                    } else {
                        "About two minutes, only the first time."
                    }
                    .into(),
                ))
                .child(action("Set it up", SetUp, true))
                .child(action("Not now", Close, false))
        }
        Making | Readying | Installing => {
            foot = foot.child(footnote(
                "Setting up. About a minute, only the first time.".into(),
            ))
        }
        SetupSignIn { waiting } => {
            foot = foot
                .child(footnote(
                    if waiting {
                        "Finish in your browser, then come back here."
                    } else {
                        "Opening your browser."
                    }
                    .into(),
                ))
                .child(action("Stop", StopSignIn, false))
        }
        Ready | SignedIn { .. } => {
            foot = foot
                .child(footnote(if d.agent.is_none() {
                    format!("Ready. Send {who} a task and it runs there.")
                } else {
                    format!("Ready. Send {who} a task and {name} runs it there.")
                }))
                .child(action("Done", Close, true))
        }
        SignIn => {
            foot = foot.child(footnote("Once, for this computer.".into()));
            if let Some(agent) = d.agent {
                foot = foot.child(action(
                    &format!("Sign in with {}", account(agent)),
                    Action::SignIn,
                    true,
                ));
            }
            foot = foot.child(action("Not now", Close, false));
        }
        SigningIn { step, .. } => {
            foot = foot
                .child(footnote(
                    if step == SignStep::Waiting {
                        "Finish in your browser, then come back here."
                    } else {
                        "Getting the sign-in ready."
                    }
                    .into(),
                ))
                .child(action("Stop", StopSignIn, false))
        }
        Permission => {
            body = body.child(lead(d.message.into())).child(note("Allow it opens a terminal with a one-time code and GitHub's page in your browser. Enter the code there, then come back and check again. Locust never sees your GitHub sign-in.".into()));
            foot = foot
                .child(action("Allow it in GitHub", Allow, true))
                .child(action("Check again", CheckAgain, false))
                .child(action("Not now", Close, false));
        }
        NotOnGitHub | Failed => {
            body = body.child(lead(d.message.into()).role("alert"));
            if d.phase == Failed && d.repo.is_some() {
                foot = foot.child(action(
                    "Try again",
                    if d.computer.is_some() && d.agent.is_some() {
                        Action::SignIn
                    } else {
                        SetUp
                    },
                    true,
                ));
            }
            foot = foot.child(action(
                if d.phase == Failed { "Close" } else { "OK" },
                Close,
                false,
            ));
        }
    }

    // CloudSetupDialog.tsx:103–130 and shell.css:10705–10794.
    let radius = shape::CONTROLS_DIALOG_SURFACE;
    let mut head = row()
        .key("cloud-setup-head")
        .w_full()
        .min_h(56.)
        .gap(10.)
        .center_y()
        .pl(20.)
        .pr(12.)
        .py(12.)
        .border_sides([0., 0., 1., 0.], l.c("border-hairline"))
        .border_layout()
        .child(controls::glyph(&l, &icons::CLOUD, 15., Some(l.c("text-secondary"))).a11y_hidden())
        .child(
            text("Your cloud computer")
                .font(type_::WHATS_NEW_TITLE.tracking(-0.01 * type_::DIALOG_FRAME_TITLE_PX))
                .color(l.c("text-name")),
        );
    head = head.child(
        text(if d.repo.is_some() { repo } else { "" })
            .font(note_style)
            .color(l.c("text-muted"))
            .grow(1.)
            .shrink()
            .min_w(0.)
            .truncate(),
    );
    let mut x = row()
        .key("cloud-setup-x")
        .role("button")
        .label("Close")
        .size(28., 28.)
        .center()
        .radius(l.t.px("radius-button"))
        .disabled(busy && !signing)
        .child(
            controls::glyph(&l, &icons::CLOSE, 14., Some(l.c("text-muted")))
                .group_color(l.c("text-primary"))
                .a11y_hidden(),
        );
    if !busy || signing {
        let ease = crate::look::press::ease(motion::CONTROL_HOVER_SECONDS);
        x = x
            .focusable(true)
            .focus_ring(2., 2., l.c("focus-ring"))
            .hover_group()
            .hover(l.c("hover-surface-strong"))
            .hover_motion(ease, ease)
            .press(controls::over_to(
                l.c("hover-surface-strong"),
                l.c("lime-tint-strong"),
            ))
            .on_press(move |s: &mut S| send(s, close));
    }
    let mut frame = col()
        .key("cloud-setup-dialog")
        .role("dialog")
        .label("Your cloud computer")
        .w_full()
        .max_w(600.)
        .min_h(0.)
        .shrink()
        .fill(l.c("bg-raised-2"))
        .border(1., l.c("dialog-edge"))
        .border_layout()
        .radius(radius)
        .box_shadow(rune::Shadow {
            y: 1.,
            color: l.c("dialog-highlight"),
            inset: true,
            ..Default::default()
        });
    for shadow in l.t.shadows("shadow-palette") {
        frame = frame.box_shadow(shadow);
    }
    let frame = frame.child(
        col()
            .w_full()
            .min_h(0.)
            .shrink()
            .clip_rounded(radius)
            .child(head.child(x))
            .child(
                col()
                    .w_full()
                    .min_h(0.)
                    .shrink()
                    .padding(18.)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(body),
            )
            .child(foot),
    );
    // The app's future modal slot mounts this element above the active page, not over the title bar.
    // shell.css:10661–10711; shared entry curves are the same as the Routines dialog.
    let entry = |t: rune::Transition, curve: rune::Curve| {
        if reduced {
            rune::Transition::none()
        } else {
            rune::Transition::asymmetric(t, rune::Transition::none())
                .springs(rune::SpringPair::NONE)
                .entry_curve(curve)
        }
    };
    col()
        .key("cloud-setup-scrim")
        .pin(
            Some(0.),
            Some(l.t.px("titlebar-height")),
            Some(0.),
            Some(0.),
        )
        .px(l.t.px("space-8") / 2.)
        .py(l.t.px("space-8") / 2.)
        .center()
        .fill(l.c("overlay-scrim"))
        .backdrop_blur(l.t.px("scrim-blur"))
        .transition(entry(
            rune::Transition::opacity(),
            crate::look::motion::COMMAND_PALETTE_SCRIM_ENTRY,
        ))
        .child(
            frame.transition(entry(
                rune::Transition::opacity()
                    .combined(rune::Transition::offset(
                        0.,
                        crate::look::motion::COMMAND_PALETTE_ENTRY_Y,
                    ))
                    .combined(rune::Transition::scale(motion::COMMAND_PALETTE_ENTRY_SCALE)),
                crate::look::motion::ROUTINE_DIALOG_ENTRY,
            )),
        )
        .modal(false, move |s: &mut S| {
            if !busy || signing {
                send(s, close)
            }
        })
}

#[cfg(test)]
#[path = "cloud_setup_tests.rs"]
mod tests;
