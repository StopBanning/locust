use super::*;
use rune::{Cx, Env, Runtime};

struct Page {
    phase: Phase,
    agent: Option<CloudAgent>,
    actions: Vec<Action>,
}

fn draw(p: &Page, _: &mut Cx<Page>) -> El {
    col().w_full().h_full().child(view(Dialog {
        phase: p.phase, repo: Some("acme/hearth"), agent: p.agent, computer: Some("locust-hearth-x7q9"),
        message: if p.phase == Phase::Permission { "GitHub has not let Locust make codespaces yet. Allow it once in your browser, then send again." } else { "Signing Claude Code in was stopped." },
        teammate: Some("Wren"), machine: "PC",
    }, true, true, |p: &mut Page, action| p.actions.push(action)))
}

fn mount(phase: Phase, agent: Option<CloudAgent>) -> Runtime<Page> {
    let mut rt = Runtime::new(
        Page {
            phase,
            agent,
            actions: vec![],
        },
        draw,
        (1219., 800.),
        Env::new(true, 1.),
    );
    rt.frame(0.);
    rt
}

fn shown(rt: &Runtime<Page>) -> String {
    rt.elements()
        .into_iter()
        .filter_map(|e| e.text)
        .collect::<Vec<_>>()
        .join(" ")
}

fn says(rt: &Runtime<Page>, lines: &[&str]) {
    let result = shown(rt);
    for line in lines {
        assert!(result.contains(line), "{line:?} missing from {result:?}");
    }
}
fn press(rt: &mut Runtime<Page>, intent: Action) {
    let key = format!("cloud-setup-{intent:?}");
    let [x, y, w, h] = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(&key))
        .unwrap_or_else(|| panic!("button {key} absent"))
        .rect;
    rt.pointer_down(x + w / 2., y + h / 2.);
    rt.pointer_up(x + w / 2., y + h / 2.);
    rt.frame(0.016);
}

// CloudSetupDialog.tsx:169–178,219–225.
#[test]
// case: says it will open its maker's own page, and that there is no code to copy, before anything opens
fn job188_cloud_setup_sign_in_says_what_it_will_open() {
    let mut claude = mount(Phase::SignIn, Some(CloudAgent::Claude));
    says(
        &claude,
        &[
            "Claude Code is not signed in on your cloud computer yet. Sign in once: Locust opens Claude's own sign-in page in your browser, and you click Authorize, as you would on this PC. There is no code to copy.",
            "The sign-in stays on that computer, and goes when the computer is deleted. Locust never sees it.",
            "Sign in with Claude",
            "Not now",
        ],
    );
    assert!(claude.state.actions.is_empty());
    press(&mut claude, Action::SignIn);
    assert_eq!(claude.state.actions, [Action::SignIn]);
    says(
        &mount(Phase::SignIn, Some(CloudAgent::Codex)),
        &[
            "Locust opens OpenAI's own sign-in page in your browser",
            "Sign in with ChatGPT",
        ],
    );
}

// CloudSetupDialog.tsx:62–72,226–231.
#[test]
// case: shows each step as it happens, then that the rest is the person's, with Stop
fn job188_cloud_setup_sign_in_shows_its_steps_and_stop() {
    let opening = mount(
        Phase::SigningIn {
            step: SignStep::Opening,
            woke: false,
        },
        Some(CloudAgent::Claude),
    );
    says(
        &opening,
        &[
            "Claude Code ready there",
            "Opening Claude's sign-in in your browser",
            "Stop",
        ],
    );
    assert!(!shown(&opening).contains("Waking"));
    let mut waiting = mount(
        Phase::SigningIn {
            step: SignStep::Waiting,
            woke: true,
        },
        Some(CloudAgent::Claude),
    );
    says(
        &waiting,
        &[
            "Claude's page opened",
            "Click Authorize on Claude's page",
            "waiting for you",
            "Finish in your browser, then come back here.",
            "Awake",
        ],
    );
    press(&mut waiting, Action::StopSignIn);
    assert_eq!(waiting.state.actions, [Action::StopSignIn]);
}

// CloudSetupDialog.tsx:179–184,232–237.
#[test]
// case: says when it is signed in, and what happens next
fn job188_cloud_setup_says_when_signed_in() {
    says(
        &mount(Phase::SignedIn { woke: false }, Some(CloudAgent::Codex)),
        &[
            "Codex is signed in on your cloud computer. It stays signed in there, and goes when the computer is deleted.",
            "Ready. Send Wren a task and Codex runs it there.",
            "Done",
        ],
    );
}

// CloudSetupDialog.tsx:194,246–255.
#[test]
// case: offers it again after a failure, on the same computer
fn job188_cloud_setup_refusal_retries_sign_in_not_create() {
    let mut rt = mount(Phase::Failed, Some(CloudAgent::Claude));
    says(&rt, &["Signing Claude Code in was stopped.", "Try again"]);
    press(&mut rt, Action::SignIn);
    assert_eq!(rt.state.actions, [Action::SignIn]);
}

// CloudSetupDialog.tsx:146–165,198–204.
#[test]
// case: says the agent goes on it, signed in with the account, and nothing to copy
fn job188_cloud_setup_first_computer_explains_agent_and_account() {
    says(
        &mount(Phase::Ask, Some(CloudAgent::Claude)),
        &[
            "Wren will work on a computer GitHub runs for you, with hearth on it, instead of on this PC.",
            "Claude Code goes on it, signed in with your Claude account: Locust opens Claude's own page in your browser, and you click Authorize. There is no code to copy.",
            "About two minutes, only the first time.",
        ],
    );
}

// CloudSetupDialog.tsx:45–60,205–212.
#[test]
// case: ends its steps with the sign-in, and waits on the person there with Stop
fn job188_cloud_setup_first_computer_waits_on_the_person() {
    says(
        &mount(
            Phase::SetupSignIn { waiting: true },
            Some(CloudAgent::Codex),
        ),
        &[
            "Computer made",
            "Set up",
            "Codex installed",
            "Click Authorize on OpenAI's page in your browser",
            "waiting for you",
            "Stop",
        ],
    );
    let open_code = mount(Phase::Installing, None);
    says(&open_code, &["Installing OpenCode"]);
    assert!(!shown(&open_code).contains("Signing in"));
}

// CloudSetupDialog.tsx:146–158,198–204.
#[test]
// case: says what it is and what it costs before anything is made
fn job188_cloud_setup_says_cost_before_consent() {
    let mut rt = mount(Phase::Ask, None);
    says(
        &rt,
        &[
            "Wren will work on a computer GitHub runs for you, with hearth on it, instead of on this PC.",
            "60 hours, from GitHub",
            "$0.18 an hour",
            "GitHub keeps the count and the bill",
            "it stops at the free hours instead of charging you",
            "Set it up",
            "Not now",
        ],
    );
    assert!(rt.state.actions.is_empty());
    press(&mut rt, Action::SetUp);
    assert_eq!(rt.state.actions, [Action::SetUp]);
}

// CloudSetupDialog.tsx:73–90,167.
#[test]
// case: shows each step as it happens, the one under way marked
fn job188_cloud_setup_marks_the_step_under_way() {
    let rt = mount(Phase::Installing, None);
    says(&rt, &["Computer made", "Set up", "Installing OpenCode"]);
    let current: Vec<_> = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.label)
        .filter(|label| label.ends_with(", current step"))
        .collect();
    assert_eq!(current, ["Installing OpenCode, current step"]);
}

// CloudSetupDialog.tsx:186–193,238–244.
#[test]
// case: asks for GitHub's permission in the person's own browser
fn job188_cloud_setup_requests_permission_without_opening_anything() {
    let mut rt = mount(Phase::Permission, None);
    says(
        &rt,
        &[
            "Allow it in GitHub",
            "Locust never sees your GitHub sign-in",
        ],
    );
    assert!(rt.state.actions.is_empty());
    press(&mut rt, Action::Allow);
    press(&mut rt, Action::CheckAgain);
    assert_eq!(rt.state.actions, [Action::Allow, Action::CheckAgain]);
}

// CloudSetupDialog.tsx:107–127; Escape follows the close control, without closing an active setup.
#[test]
fn job188_cloud_setup_escape_stops_sign_in_but_does_not_abort_creation() {
    let mut busy = mount(Phase::Making, None);
    busy.key(rune::Key::Escape.into());
    busy.frame(0.016);
    assert!(busy.state.actions.is_empty());
    let mut waiting = mount(
        Phase::SigningIn {
            step: SignStep::Waiting,
            woke: false,
        },
        Some(CloudAgent::Codex),
    );
    waiting.key(rune::Key::Escape.into());
    waiting.frame(0.016);
    assert_eq!(waiting.state.actions, [Action::StopSignIn]);
}

// shell.css:10661–10718,10753–10769,11262–11269,22748–22750.
#[test]
fn job188_cloud_setup_preserves_the_shared_modal_geometry() {
    let rt = mount(Phase::Ask, None);
    let l = Look::new(true);
    let e = rt.elements();
    let get = |key| e.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
    let frame = get("cloud-setup-dialog");
    let scrim = get("cloud-setup-scrim");
    let icon = get("cloud-setup-x");
    assert_eq!(frame.rect[2], 600.);
    assert_eq!(frame.fill, l.c("bg-raised-2"));
    assert_eq!(frame.border, l.c("dialog-edge"));
    assert_eq!(scrim.rect[1], l.t.px("titlebar-height"));
    assert_eq!(scrim.fill, l.c("overlay-scrim"));
    assert_eq!(icon.rect[2..], [28., 28.]);
    assert_eq!(get("cloud-setup-foot").fill, l.c("bg-raised"));
}

// CloudSetupDialog.tsx:167,184,194,205–218,245–254.
#[test]
fn job188_cloud_setup_progress_and_non_github_keep_distinct_actions() {
    says(
        &mount(Phase::Readying, None),
        &["Computer made", "Letting it set itself up"],
    );
    says(
        &mount(Phase::Ready, None),
        &[
            "OpenCode installed",
            "Ready. Send Wren a task and it runs there.",
            "Done",
        ],
    );
    let mut outside = mount(Phase::NotOnGitHub, None);
    says(&outside, &["OK"]);
    press(&mut outside, Action::Close);
    assert_eq!(outside.state.actions, [Action::Close]);
    for (step, words) in [
        (SignStep::Waking, "Waking your cloud computer"),
        (SignStep::Installing, "Getting Claude Code ready there"),
    ] {
        let rt = mount(
            Phase::SigningIn { step, woke: true },
            Some(CloudAgent::Claude),
        );
        says(&rt, &[words, "Getting the sign-in ready.", "Stop"]);
    }
}
