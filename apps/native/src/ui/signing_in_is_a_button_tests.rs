//! Electron's `main/signing-in-is-a-button.test.ts` and its `SignInButton.tsx`: Sign in, and on a signed-in row Sign in
//! again, which says first that it can leave the agent signed out, then opens the CLI's own account-changing command
//! and says what to do in the window that opened, until Locust's window is back in front.
use super::*;
use locust_core::agents::{Auth, Probe, sign_in_again_warning, sign_in_args, sign_in_command, sign_in_opened_line};

fn agent(id: &str, name: &str, auth: Auth, status: Probe) -> Found {
    Found {
        id: id.into(),
        display_name: name.into(),
        installed: true,
        version: Some("1.0.0".into()),
        auth,
        ready: status == Probe::Ready,
        status,
        unsupported_note: None,
        through_cli: id == "antigravity",
        checking: false,
    }
}
fn window(agents: Vec<Found>) -> rune::Runtime<State> {
    let mut s = State::default();
    s.settings_panel.agents = Some(agents);
    let mut rt = rune::Runtime::new(s, |s, _| section(s, &Palette::new(true)), (1100.0, 1400.0), rune::Env::new(true, 1.0));
    settle(&mut rt);
    rt
}
fn settle(rt: &mut rune::Runtime<State>) {
    for _ in 0..40 {
        rt.frame(0.016);
    }
}
fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}
fn words(rt: &rune::Runtime<State>) -> String {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join(" | ")
}

// case: signing in is a button > runs the words the install facts name, and nothing for OpenCode
#[test]
fn runs_the_words_the_install_facts_name_and_nothing_for_opencode() {
    let none: Vec<String> = Vec::new();
    assert_eq!(sign_in_args("muse", false), Some(vec!["login".to_owned()]));
    assert_eq!(sign_in_args("cursor", false), Some(vec!["login".to_owned()]));
    // Claude Code and Codex sign in from their own first screen.
    assert_eq!(sign_in_args("claude", false), Some(none.clone()));
    assert_eq!(sign_in_args("codex", false), Some(none));
    // The one runtime with no account has no sign-in to open.
    assert_eq!(sign_in_args("opencode", false), None);
    assert_eq!(sign_in_args("not-a-runtime", false), None);
}

// case: signing in is a button > signs in again with each CLI’s own command, read from its --help (Colin, 2026-10-02: change accounts)
#[test]
fn signs_in_again_with_each_clis_own_command_read_from_its_help() {
    let words = |w: &[&str]| Some(w.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
    assert_eq!(sign_in_args("claude", true), words(&["auth", "login"]));
    assert_eq!(sign_in_args("codex", true), words(&["login"]));
    assert_eq!(sign_in_args("cursor", true), words(&["login"]));
    assert_eq!(sign_in_args("muse", true), words(&["login"]));
    // Copilot's is its own /login, inside the window; Antigravity's too: /logout and /login inside `agy`.
    assert_eq!(sign_in_args("copilot", true), words(&[]));
    assert_eq!(sign_in_args("antigravity", true), words(&[]));
    assert_eq!(sign_in_command("antigravity", true).as_deref(), Some("run agy, then type /logout, then /login, and choose the account"));
    // Once its window is open, the row says the steps (0.656): `agy` opens signed in as it was.
    assert_eq!(sign_in_opened_line("antigravity", true), "In the window that opened, type /logout, then /login, and choose the account.");
    assert_eq!(sign_in_opened_line("antigravity", false), "Finish in the window that opened.");
    assert_eq!(sign_in_opened_line("codex", true), "Finish in the window that opened.");
    // No account at all: nothing, rather than a guess.
    assert_eq!(sign_in_args("opencode", true), None);
}

// case: signing in is a button > refuses a runtime discovery did not find, rather than guessing a path
#[test]
fn refuses_a_runtime_discovery_did_not_find_rather_than_guessing_a_path() {
    let mut opened = Vec::new();
    let said = open_sign_in("muse", |_| None, |path| {
        opened.push(path.to_owned());
        Ok(())
    });
    // runtime-sign-in.ts:73–76 and SignInButton.tsx:70 join the host's two exact sentences.
    assert_eq!(said, Err("Locust could not find this runtime on the machine. Install it first, then sign in.".to_owned()));
    assert!(opened.is_empty(), "nothing is opened without the path discovery found");
    // Found: the window opens against that very path.
    let mut at = None;
    assert_eq!(open_sign_in("muse", |p| (p == "muse").then(|| "/opt/muse/bin/muse".into()), |path| {
        at = Some(path.to_owned());
        Ok(())
    }), Ok(()));
    assert_eq!(at, Some(std::path::PathBuf::from("/opt/muse/bin/muse")));
}

#[test]
fn says_codex_signs_out_at_once_and_any_other_may_stay_signed_out() {
    assert_eq!(sign_in_again_warning("codex", "Codex CLI"), "Codex CLI signs out as soon as this opens, and stays signed out until you finish there.");
    assert_eq!(sign_in_again_warning("claude", "Claude Code"), "Until you finish signing in there, Claude Code may stay signed out.");
}

#[test]
fn a_signed_in_row_signs_in_again_only_after_saying_it_can_sign_you_out() {
    let mut rt = window(vec![
        agent("codex", "Codex CLI", Auth::Authenticated, Probe::Ready),
        agent("claude", "Claude Code", Auth::Unauthenticated, Probe::AuthRequired),
        // Signed in to nothing: OpenCode's free model has no account, so nothing to sign in to again.
        agent("opencode", "OpenCode", Auth::NotApplicable, Probe::Ready),
        // Ready, but its sign-in not read: Electron offers Sign in again only on `auth === 'authenticated'`.
        agent("cursor", "Cursor Agent", Auth::Unknown, Probe::Ready),
    ]);
    assert!(rt.find("agents-sign-in-again-codex").is_some(), "a ready, signed-in row offers Sign in again");
    assert!(rt.find("agents-sign-in-again-claude").is_none() && rt.find("agents-sign-in-claude").is_some(), "a signed-out row offers Sign in");
    assert!(rt.find("agents-sign-in-again-opencode").is_none(), "no account, no Sign in again");
    assert!(rt.find("agents-sign-in-again-cursor").is_none(), "a sign-in not read is not offered again");

    // Pressed: the warning and a choice, nothing opened yet.
    press(&mut rt, "agents-sign-in-again-codex");
    assert!(rt.state.agents_signed_in.is_empty());
    assert!(words(&rt).contains("Codex CLI signs out as soon as this opens, and stays signed out until you finish there."), "{}", words(&rt));
    // Cancel leaves it as it was.
    press(&mut rt, "agents-sign-in-again-cancel-codex");
    assert!(rt.state.agents_signed_in.is_empty() && rt.find("agents-sign-in-again-codex").is_some());
    assert!(!words(&rt).contains("signs out as soon as this opens"));

    // Open it runs the CLI's own command for changing accounts, and the row says to finish there.
    press(&mut rt, "agents-sign-in-again-codex");
    press(&mut rt, "agents-sign-in-again-open-codex");
    assert_eq!(rt.state.agents_signed_in, vec!["codex login".to_owned()]);
    assert!(rt.find("agents-sign-in-opened-codex").is_some() && rt.find("agents-sign-in-again-codex").is_none());
    assert!(words(&rt).contains("Finish in the window that opened."));
}

#[test]
fn a_first_sign_in_says_to_finish_in_the_window_until_locust_is_back_in_front() {
    let mut rt = window(vec![agent("claude", "Claude Code", Auth::Unauthenticated, Probe::AuthRequired)]);
    press(&mut rt, "agents-sign-in-claude");
    assert_eq!(rt.state.agents_signed_in, vec!["claude".to_owned()]);
    assert!(rt.find("agents-sign-in-opened-claude").is_some() && rt.find("agents-sign-in-claude").is_none());
    let at = match rt.state.agents_sign_in_rows.get("claude") {
        Some(SignInRow::Opened { at, again: false }) => *at,
        other => panic!("{other:?}"),
    };
    // Focus straight back, within the second the window takes to open, is the window opening, not the person returning.
    rt.update(|s, _| window_focused(s, at + std::time::Duration::from_millis(500)));
    assert!(rt.state.agents_sign_in_rows.contains_key("claude"));
    let sweeps = rt.state.settings_panel.agent_sweeps;
    rt.state.settings_panel.agents_gave_up = true;
    // Back later: the row offers its button again, and every agent is asked again with the budget back in full.
    rt.update(|s, _| window_focused(s, at + std::time::Duration::from_secs(1)));
    settle(&mut rt);
    assert!(rt.state.agents_sign_in_rows.is_empty());
    assert!(!rt.state.settings_panel.agents_gave_up, "asked again, budget back");
    assert!(rt.state.settings_panel.agent_sweeps <= sweeps);
    assert!(rt.find("agents-sign-in-claude").is_some());
}

#[test]
fn antigravity_signing_in_again_says_the_steps_inside_its_window() {
    let mut rt = window(vec![agent("antigravity", "Antigravity", Auth::Authenticated, Probe::Ready)]);
    press(&mut rt, "agents-sign-in-again-antigravity");
    assert!(words(&rt).contains("Until you finish signing in there, Antigravity may stay signed out."));
    press(&mut rt, "agents-sign-in-again-open-antigravity");
    assert_eq!(rt.state.agents_signed_in, vec!["agy".to_owned()]);
    assert!(words(&rt).contains("In the window that opened, type /logout, then /login, and choose the account."), "{}", words(&rt));
    // A focus with nothing opened asks nobody again.
    rt.update(|s, _| s.agents_sign_in_rows.clear());
    rt.state.settings_panel.agents_gave_up = true;
    rt.update(|s, _| window_focused(s, std::time::Instant::now() + std::time::Duration::from_secs(5)));
    assert!(rt.state.settings_panel.agents_gave_up);
}

#[test]
fn a_row_signed_in_before_locust_is_back_in_front_offers_sign_in_again_not_the_first_windows_line() {
    let mut rt = window(vec![agent("claude", "Claude Code", Auth::Unauthenticated, Probe::AuthRequired)]);
    press(&mut rt, "agents-sign-in-claude");
    assert!(rt.find("agents-sign-in-opened-claude").is_some());
    // Discovery answers signed in while the sign-in window still has the focus: the row is ready, and its line about
    // the first sign-in's window is not carried onto Sign in again.
    rt.update(|s, _| s.settings_panel.agents = Some(vec![agent("claude", "Claude Code", Auth::Authenticated, Probe::Ready)]));
    settle(&mut rt);
    assert!(rt.find("agents-sign-in-opened-claude").is_none(), "{}", words(&rt));
    assert!(rt.find("agents-sign-in-again-claude").is_some());
}

#[test]
fn only_a_ready_or_active_row_signs_in_again() {
    let mut s = State::default();
    s.limited_runtimes.insert("codex".into(), "resets at 5".into());
    s.settings_panel.agents = Some(vec![
        agent("codex", "Codex CLI", Auth::Authenticated, Probe::Ready),
        // Kilo is a preview row; Antigravity through its app is an experimental one.
        agent("kilo", "Kilo", Auth::Authenticated, Probe::Ready),
        Found { through_cli: false, ..agent("antigravity", "Antigravity", Auth::Authenticated, Probe::Ready) },
        agent("claude", "Claude Code", Auth::Authenticated, Probe::Ready),
    ]);
    let mut rt = rune::Runtime::new(s, |s, _| section(s, &Palette::new(true)), (1100.0, 1400.0), rune::Env::new(true, 1.0));
    settle(&mut rt);
    let all = words(&rt);
    // shell.css:26156-26181 paints each tag in sentence case; read it under its own row, not anywhere in the words.
    for (id, tag) in [("codex", "At limit"), ("kilo", "Preview"), ("antigravity", "Experimental")] {
        assert!(rt.elements().iter().any(|e| e.path.contains(&format!("/agents-status-{id}")) && e.text.as_deref() == Some(tag)),
            "{id} tag {tag}: {all}");
    }
    for id in ["codex", "kilo", "antigravity"] {
        assert!(rt.find(&format!("agents-sign-in-again-{id}")).is_none(), "{id}: {all}");
    }
    assert!(rt.find("agents-sign-in-again-claude").is_some());
}

fn sign_in_node(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

// case: SignInButton.tsx:102–112 — the short action names the button; the host command and explanation are its title.
#[test]
fn agent_sign_in_buttons_keep_only_the_short_name_and_say_the_exact_command_on_hover() {
    let rt = window(vec![
        agent("claude", "Claude Code", Auth::Unauthenticated, Probe::AuthRequired),
        agent("codex", "Codex CLI", Auth::Authenticated, Probe::Ready),
    ]);
    let first = sign_in_node(&rt, "agents-sign-in-claude");
    assert_eq!((first.role, first.label.as_deref(), first.help.as_deref()), (
        "button", Some("Sign in"), Some("Opens a window that runs: claude"),
    ));
    let again = sign_in_node(&rt, "agents-sign-in-again-codex");
    assert_eq!((again.role, again.label.as_deref(), again.help.as_deref()), (
        "button", Some("Sign in again"),
        Some("Opens a window that runs: codex login. Sign in there as this account or another; the agent uses whichever signed in last."),
    ));
}

// case: SignInButton.tsx:56–74,102–112 — only the active row disables, then refusal uses the command in place.
#[test]
fn a_real_sign_in_press_disables_only_its_row_until_the_failure_receipt_lands() {
    use std::{sync::{Arc, Mutex, mpsc}, time::Duration};
    const WHY: &str = "The sign-in window could not be opened. Run the command shown in a terminal.";
    let mut rt = window(vec![
        agent("claude", "Claude Code", Auth::Unauthenticated, Probe::AuthRequired),
        agent("codex", "Codex CLI", Auth::Unauthenticated, Probe::AuthRequired),
    ]);
    let (started, request) = mpsc::channel();
    let (answer, release) = mpsc::channel();
    let release = Arc::new(Mutex::new(release));
    let (wake, woke) = mpsc::channel();
    rt.update(|s, _| {
        s.settings_panel.agents_job.set_waker(Arc::new(move || { let _ = wake.send(()); }));
        s.agents_install.sign_in_fixture = Some(Arc::new(move |program, args| {
            started.send((program.to_owned(), args.to_vec())).unwrap();
            release.lock().unwrap().recv_timeout(Duration::from_secs(10)).unwrap()
        }));
    });
    settle(&mut rt);
    press(&mut rt, "agents-sign-in-claude");
    assert_eq!(request.recv_timeout(Duration::from_secs(10)).expect("the mounted Sign in opens its worker"), ("claude".to_owned(), vec![]));
    let tree = rt.accessibility_tree();
    let find = |key| tree.nodes.iter().find(|(_, node)| node.author_id() == Some(key)).unwrap().1.is_disabled();
    assert!(find("agents-sign-in-claude"), "the in-flight runtime's own button is disabled");
    assert!(!find("agents-sign-in-codex"), "a different runtime's own button is still ready");
    assert_eq!(sign_in_node(&rt, "agents-sign-in-claude").label.as_deref(), Some("Sign in"));
    press(&mut rt, "agents-sign-in-claude");
    assert!(request.try_recv().is_err(), "a disabled press does not start its terminal again");

    answer.send(Err(WHY.into())).unwrap();
    woke.recv_timeout(Duration::from_secs(10)).expect("the worker wakes the window");
    assert!(rt.update_if(|s, _| poll(s)), "the live agent poll applies the result");
    settle(&mut rt);
    assert!(rt.find("agents-sign-in-claude").is_none());
    let refusal = sign_in_node(&rt, "agents-sign-in-failed-claude");
    assert_eq!((refusal.text.as_deref(), refusal.help.as_deref()), (Some("run claude"), Some(WHY)));
    assert!(refusal.path.contains("/agents-row-claude/"), "the failed command stays in its own runtime row");
    assert!(rt.state.agents_sign_in_said.is_none(), "a global note is not the row's refusal");
    assert!(rt.find("agents-sign-in-codex").is_some());
}

// case: SignInButton.tsx:85–109 — only Open it in the current confirmation can start sign-in again.
#[test]
fn a_stale_open_it_press_cannot_sign_in_again_after_confirmation_disappears() {
    let mut rt = window(vec![agent("codex", "Codex CLI", Auth::Authenticated, Probe::Ready)]);
    rt.state.agents_install.sign_in_fixture = Some(std::sync::Arc::new(|_, _| {
        Err("the stale Open it press reached the fake sign-in host".into())
    }));

    press(&mut rt, "agents-sign-in-again-codex");
    assert!(matches!(rt.state.agents_sign_in_rows.get("codex"), Some(SignInRow::Confirm)));
    assert!(rt.state.agents_install.sign_ins.is_empty(), "the first press only asks");
    assert!(words(&rt).contains("Codex CLI signs out as soon as this opens, and stays signed out until you finish there."));

    // The confirmation was withdrawn after the pointer landed, before the next draw.
    let (x, y) = rt.find("agents-sign-in-again-open-codex").expect("Open it is on the warning");
    rt.pointer_down(x, y);
    rt.state.agents_sign_in_rows.remove("codex");
    rt.pointer_up(x, y);
    settle(&mut rt);

    assert!(rt.state.agents_install.sign_ins.is_empty(), "a stale Open it must not queue a sign-in job");
    assert!(!rt.state.agents_sign_in_rows.contains_key("codex"));
    assert!(rt.find("agents-sign-in-again-codex").is_some(), "the row asks before opening again");
}

const SIGN_IN_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const SIGN_IN_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/SignInButton.tsx");

fn css_decl(css: &'static str, selector: &str, property: &str) -> &'static str {
    css.split_once(&format!("\n{selector} {{")).unwrap().1.split_once('}').unwrap().0
        .lines().map(str::trim).find_map(|line| line.strip_prefix(&format!("{property}: ")))
        .unwrap().trim_end_matches(';')
}

fn px(value: &str) -> f32 {
    value.strip_suffix("px").unwrap().parse().unwrap()
}

fn token(value: &str) -> &str {
    value.strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap()
}

fn close(actual: f32, wanted: f32) {
    assert!((actual - wanted).abs() < 0.55, "{actual} != {wanted}");
}

fn child_label(rt: &rune::Runtime<State>, key: &str, label: &str) -> rune::ElementInfo {
    let parent = sign_in_node(rt, key);
    rt.elements().into_iter().find(|e| e.path.starts_with(&(parent.path.clone() + "/")) && e.text.as_deref() == Some(label)).unwrap()
}

fn first_sign_in_window(dark: bool) -> rune::Runtime<State> {
    let mut s = State::default();
    s.settings_panel.agents = Some(vec![
        agent("claude", "Claude Code", Auth::Unauthenticated, Probe::AuthRequired),
        agent("codex", "Codex CLI", Auth::Authenticated, Probe::Ready),
        agent("opencode", "OpenCode", Auth::NotApplicable, Probe::Ready),
    ]);
    let mut rt = rune::Runtime::with_text(s, |s, cx| section(s, &Palette::new(cx.system_dark())),
        (1100.0, 1400.0), rune::Env::new(dark, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
    settle(&mut rt);
    rt
}

// case: SignInButton.tsx:102-112; Screens.tsx:2481; shell.css:5820-5841 — initial action and hover.
#[test]
fn job153_idle_has_one_action_with_electrons_control_and_hover_in_both_themes() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    const RULE: &str = ".lc-runtimecell__install";
    let prop = |name| css_decl(SIGN_IN_CSS, RULE, name);
    let padding: Vec<_> = prop("padding").split_whitespace().map(px).collect();
    let border: Vec<_> = prop("border").split_whitespace().collect();
    let first = "agents-sign-in-claude";
    for dark in [true, false] {
        let look = crate::look::controls::Look::new(dark);
        let mut rt = first_sign_in_window(dark);
        assert!(rt.find("agents-copy-sign-in-claude").is_none(), "no duplicate copy control");
        assert!(rt.find("agents-sign-in-opencode").is_none(), "no sign-in command, no control");
        let action = sign_in_node(&rt, first);
        let label = child_label(&rt, first, "Sign in");
        let stroke = px(border[0]);
        assert_eq!(action.border_width, stroke);
        assert_eq!(action.border, look.c(token(border[2])));
        assert_eq!(action.radius, look.t.px(token(prop("border-radius"))));
        assert_eq!(action.fill, look.c(token(prop("background"))));
        assert_eq!(label.text_color, Some(look.c(token(prop("color")))));
        close(label.rect[0] - action.rect[0], padding[1] + stroke);
        close(label.rect[1] - action.rect[1], padding[0] + stroke);
        let (x, y) = rt.find(first).unwrap();
        rt.pointer_move(x, y);
        settle(&mut rt);
        let hover = |name| css_decl(SIGN_IN_CSS, ".lc-runtimecell__install:hover:not(:disabled)", name);
        let hot = sign_in_node(&rt, first);
        assert_eq!(hot.border, look.c(token(hover("border-color"))));
        assert_eq!(hot.fill, action.fill, "hover changes only stroke and ink");
        assert_eq!(child_label(&rt, first, "Sign in").text_color, Some(look.c(token(hover("color")))));
    }
}

// case: SignInButton.tsx:85-112; shell.css:5844-5882 — inline quiet confirm group.
#[test]
fn job153_confirm_wraps_at_the_css_cap_and_keeps_the_quiet_choices_right_aligned() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut rt = first_sign_in_window(true);
    press(&mut rt, "agents-sign-in-again-codex");
    let group = sign_in_node(&rt, "agents-sign-in-again-confirm-codex");
    let open = sign_in_node(&rt, "agents-sign-in-again-open-codex");
    let cancel = sign_in_node(&rt, "agents-sign-in-again-cancel-codex");
    assert_eq!((group.role, group.label.as_deref()), ("group", Some("Sign in to Codex CLI again")));
    assert!(SIGN_IN_TSX.contains("signs out as soon as this opens, and stays signed out until you finish there."));
    let warning = child_label(&rt, "agents-sign-in-again-confirm-codex", "Codex CLI signs out as soon as this opens, and stays signed out until you finish there.");
    let look = crate::look::controls::Look::new(true);
    let rule = |property| css_decl(SIGN_IN_CSS, ".lc-runtimecell__confirm", property);
    assert_eq!(group.rect[2], px(rule("max-width")));
    let gaps: Vec<_> = rule("gap").split_whitespace().map(|v| look.t.px(token(v))).collect();
    close(cancel.rect[0] - (open.rect[0] + open.rect[2]), gaps[1]);
    close(open.rect[1] - (warning.rect[1] + warning.rect[3]), gaps[0] + (cancel.rect[3] - open.rect[3]) / 2.0);
    close(cancel.rect[0] + cancel.rect[2], group.rect[0] + group.rect[2]);
    assert_eq!(open.fill, rune::Color::TRANSPARENT);
    assert_eq!(cancel.border_width, 0.0);
    assert!(open.focusable && cancel.focusable);
    let receipt_ink = css_decl(SIGN_IN_CSS, ".lc-runtimecell__signin", "color");
    assert_eq!(warning.text_color, Some(look.c(token(receipt_ink))));
    press(&mut rt, "agents-sign-in-again-cancel-codex");
    assert!(rt.find("agents-sign-in-again-confirm-codex").is_none());
    assert!(rt.find("agents-sign-in-again-codex").is_some());
}

// case: SignInButton.tsx:53-55; shell.css:6171-6175 — the opened hint is muted and a single line.
#[test]
fn job153_first_opened_hint_uses_the_muted_receipt_line_not_body_text() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut rt = first_sign_in_window(true);
    press(&mut rt, "agents-sign-in-claude");
    let receipt = sign_in_node(&rt, "agents-sign-in-opened-claude");
    let look = crate::look::controls::Look::new(true);
    let prop = |name| css_decl(SIGN_IN_CSS, ".lc-runtimecell__signin", name);
    assert_eq!(receipt.text.as_deref(), Some(sign_in_opened_line("claude", false).as_str()));
    assert_eq!(receipt.text_color, Some(look.c(token(prop("color")))));
    assert_eq!(prop("white-space"), "nowrap");
    close(receipt.rect[3], look.t.px(token(prop("font-size"))) * type_::LEADING);
}

#[test]
fn render_job153_settings_references() {
    let Some(dir) = std::env::var_os("LOCUST_JOB153_RUST_PICTURES").map(std::path::PathBuf::from) else { return };
    // The same empty accounts store as the reference; no account host is ever called.
    let _guard = crate::agent_accounts_card::test_guard();
    let root = std::env::temp_dir().join("job153-picture-accounts");
    std::fs::create_dir_all(&root).unwrap();
    let login: std::sync::Arc<locust_core::agent_accounts::Login> =
        std::sync::Arc::new(|_, _, _, _| panic!("a sign-in picture must not open a terminal"));
    crate::agent_accounts_card::use_accounts(locust_core::agent_accounts::Accounts::new(
        &root, login, Box::new(|| None), Box::new(|_, _| false),
    ));
    fn fixture(dark: bool, row: Option<SignInRow>) -> State {
        let mut s = State::default();
        crate::agents_section::scene(&mut s);
        s.appearance = Some(dark);
        s.settings_panel.agents = Some(vec![
            agent("claude", "Claude Code", Auth::Unauthenticated, Probe::AuthRequired),
            agent("codex", "Codex CLI", Auth::Authenticated, Probe::Ready),
        ]);
        if let Some(row) = row { s.agents_sign_in_rows.insert("codex".into(), row); }
        s
    }
    let states: [(&str, bool, fn() -> State); 5] = [
        ("idle-dark", true, || fixture(true, None)),
        ("idle-light", false, || fixture(false, None)),
        ("confirm", true, || fixture(true, Some(SignInRow::Confirm))),
        ("opened", true, || fixture(true, Some(SignInRow::Opened { again: true, at: std::time::Instant::now() }))),
        ("refused", true, || fixture(true, Some(SignInRow::Failed {
            again: true, why: "Locust could not find this runtime on the machine. Install it first, then sign in.".into(),
        }))),
    ];
    for (scene, dark, state) in states {
        let spec = rune::tooling::AppSpec {
            fonts: crate::look::FONTS, families: crate::look::FAMILIES,
            ..rune::tooling::AppSpec::new("SignInButton Settings evidence", (1215.0, 900.0), state, crate::view)
        };
        let img = dir.join(format!("signin-{scene}.png"));
        let crop = if scene.starts_with("idle-") { "agents-settings-list" } else { "agents-row-codex" };
        let args = ["--snap", img.to_str().unwrap(), "--crop", crop, "--theme", if dark { "dark" } else { "light" }, "--at", "0.2", "--scale", "1"];
        rune::tooling::headless(rune::App::new(spec).srgb_blend(true).font_smoothing(type_::SMOOTHING),
            rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
    }
}

// case: SignInButton.tsx:107 (`disabled={state === 'opening' ...}`); shell.css:5838–5841 — a button whose window is
// opening keeps Electron's muted :disabled ink, not the control's own.
#[test]
fn a_sign_in_whose_window_is_opening_wears_the_disabled_ink_in_both_themes() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let disabled = css_decl(SIGN_IN_CSS, ".lc-runtimecell__install:disabled", "color");
    let idle = css_decl(SIGN_IN_CSS, ".lc-runtimecell__install", "color");
    for dark in [true, false] {
        let look = crate::look::controls::Look::new(dark);
        let mut rt = first_sign_in_window(dark);
        rt.update(|s, _| { s.agents_sign_in_rows.insert("claude".into(), SignInRow::Opening { again: false }); });
        settle(&mut rt);
        let ink = child_label(&rt, "agents-sign-in-claude", "Sign in").text_color;
        assert_eq!(ink, Some(look.c(token(disabled))), "opening: {disabled}");
        assert_ne!(ink, Some(look.c(token(idle))), "not the ready control's {idle}");
    }
}

// The refusal had taken the button away until a restart: it is offered again once the person has been away and back.
#[test]
fn a_refused_sign_in_is_offered_again_when_the_window_is_back_in_front() {
    let mut rt = first_sign_in_window(true);
    rt.update(|s, _| {
        s.agents_sign_in_rows.insert("claude".into(), SignInRow::Failed { again: false, why: "no window".into() });
    });
    settle(&mut rt);
    assert!(rt.find("agents-sign-in-failed-claude").is_some());
    rt.update(|s, _| window_focused(s, std::time::Instant::now()));
    settle(&mut rt);
    assert!(rt.find("agents-sign-in-failed-claude").is_none());
    assert!(rt.state.agents_sign_in_rows.is_empty());
}

// case: SignInButton.tsx:56–61 — a refused sign-in leaves the runtime's command in `.lc-mono`, at the receipt's
// size (shell.css:6171–6175), with the reason on hover.
#[test]
fn a_refused_sign_in_shows_its_command_in_the_mono_face() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    assert!(SIGN_IN_TSX.contains(r#"<span className="lc-mono">{command}</span>"#));
    let mut rt = first_sign_in_window(true);
    rt.update(|s, _| {
        s.agents_sign_in_rows.insert("claude".into(), SignInRow::Failed { again: false, why: "no window".into() });
    });
    settle(&mut rt);
    let receipt = sign_in_node(&rt, "agents-sign-in-failed-claude");
    let said = receipt.text.clone().unwrap();
    assert_eq!(said, sign_in_command("claude", false).unwrap());
    let look = crate::look::controls::Look::new(true);
    let size = look.t.px(token(css_decl(SIGN_IN_CSS, ".lc-runtimecell__signin", "font-size")));
    let ty = rune::TextStyle { size, line_height: size * type_::LEADING, ..type_::BODY };
    let mono = rune::text::measure(&said, &[], ty.mono(), None).0;
    let sans = rune::text::measure(&said, &[], ty, None).0;
    assert!((mono - sans).abs() > 2.0, "the two faces must differ on {said:?} for this test to say anything");
    close(receipt.rect[2], mono);
}
