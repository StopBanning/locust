//! An idle teammate's starters under the pointer, and the line under them when it cannot start, drawn headless against
//! IdleTeammate.tsx, App.tsx (`canStart`, `blocked`) and shell.css at main 3f8b2e0b2. Electron's idle-teammate tests pin
//! the starters' words (idle_teammate.rs); these measure what its code and stylesheet decide.
use super::*;
use crate::look::controls::Look;
use rune::{Color, ElementInfo, Env, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const APP_TSX: &str = include_str!("../../../desktop/src/renderer/src/App.tsx");
const IDLE_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/IdleTeammate.tsx");

fn rule(selector: &str) -> &'static str {
    let head = format!("\n{selector} {{");
    let at = SHELL.find(&head).unwrap_or_else(|| panic!("no {selector} rule in shell.css"));
    let open = at + head.len();
    &SHELL[open..open + SHELL[open..].find('}').unwrap()]
}

fn decl(selector: &str, prop: &str) -> &'static str {
    rule(selector)
        .split([';', '\n'])
        .map(str::trim)
        .find_map(|line| line.strip_prefix(&format!("{prop}:")))
        .map(str::trim)
        .unwrap_or_else(|| panic!("{selector} has no {prop}"))
}

fn token(v: &str) -> &str {
    v.trim().strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("{v} is not a token"))
}

fn same(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 2e-4 && (a.g - b.g).abs() < 2e-4 && (a.b - b.b).abs() < 2e-4 && (a.a - b.a).abs() < 2e-4
}

fn state() -> State {
    let mut s = State::default();
    s.demo = true;
    s.selected = 0;
    s.teammates = vec![Teammate {
        id: "tm_codec".into(),
        name: "Codec".into(),
        role: "Code & Migrations".into(),
        runtime: Some("codex".into()),
        model: None,
        account: None,
        busy: false,
        runs_in: "accept-edits".into(),
        folder: None,
    }];
    s.conversations.insert("tm_codec".into(), Conversation::default());
    s
}

fn draw(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, |s, _| crate::thread_view::thread_view(s, &Palette::new(true)), (1200.0, 1400.0), Env::new(true, 1.0));
    for _ in 0..10 {
        rt.frame(0.05);
    }
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key} on screen"))
}

/// Whether the last frame painted `key`'s own box in `fill` with a `border` edge: the elements list reports an
/// element's resting colours, so a hover's are read from what was drawn (as composer_send_controls_tests does).
fn paints_box(rt: &Runtime<State>, key: &str, fill: Color, border: Color) -> bool {
    let [lx, ly, lw, lh] = info(rt, key).rect;
    let (x, y) = (lx.round(), ly.round());
    let (w, h) = ((lx + lw).round() - x, (ly + lh).round() - y);
    let near = |a: [f32; 4], b: [f32; 4]| a.into_iter().zip(b).all(|(a, b)| (a - b).abs() < 0.001);
    rt.instances.iter().any(|i| near(i.rect, [x, y, w, h]) && near(i.fill, fill.premul(1.0)) && near(i.border, border.premul(1.0)))
}

/// The inks of everything the last frame painted inside `key`'s box but the box itself: its words' glyphs. (A faded
/// element is drawn in its own colours and faded as a layer, so the inks are its colours.)
fn inks_inside(rt: &Runtime<State>, key: &str) -> Vec<[f32; 4]> {
    let [x, y, w, h] = info(rt, key).rect;
    rt.instances
        .iter()
        .filter(|i| i.rect[0] >= x - 0.5 && i.rect[1] >= y - 0.5 && i.rect[0] + i.rect[2] <= x + w + 0.5 && i.rect[1] + i.rect[3] <= y + h + 0.5)
        .filter(|i| i.rect[2] < w - 1.0)
        .map(|i| i.fill)
        .collect()
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..20 {
        rt.frame(0.05);
    }
}

#[test]
fn a_starter_under_the_pointer_takes_the_control_ground_the_hover_edge_and_primary_words() {
    // `.lc-starter:hover:not(:disabled)` (shell.css:15479-15483): background, border-color and color all change.
    let l = Look::new(true);
    let hovered = ".lc-starter:hover:not(:disabled)";
    let mut rt = draw(state());
    let before = info(&rt, "idle-starter-0");
    assert!(same(before.fill, l.c(token(decl(".lc-starter", "background")))), "at rest: the raised ground");
    assert!(same(info(&rt, "idle-words-0").text_color.unwrap(), l.c(token(decl(".lc-starter", "color")))), "at rest: secondary");
    let edge = |rule: &str| l.c(token(decl(rule, "border").split_whitespace().nth(2).unwrap()));
    assert!(paints_box(&rt, "idle-starter-0", l.c(token(decl(".lc-starter", "background"))), edge(".lc-starter")), "drawn at rest");
    let r = before.rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    settle(&mut rt);
    assert!(info(&rt, "idle-starter-0").hover > 0.99, "under the pointer");
    let (ground, lit_edge) = (l.c(token(decl(hovered, "background"))), l.c(token(decl(hovered, "border-color"))));
    assert!(paints_box(&rt, "idle-starter-0", ground, lit_edge), "the control ground and the hover edge, as drawn");
    let primary = l.c(token(decl(hovered, "color"))).premul(1.0);
    let inks = inks_inside(&rt, "idle-words-0");
    assert!(!inks.is_empty() && inks.iter().all(|c| c.iter().zip(primary).all(|(a, b)| (a - b).abs() < 0.001)), "primary words, as drawn: {inks:?}");
    assert!(paints_box(&rt, "idle-starter-1", l.c(token(decl(".lc-starter", "background"))), edge(".lc-starter")), "the others keep the card edge");
}

#[test]
fn a_disabled_starter_does_not_answer_the_pointer() {
    // `:hover:not(:disabled)`: a starter that cannot be pressed keeps its look under the pointer.
    let l = Look::new(true);
    let mut s = state();
    s.opening_teammate = Some("tm_codec".into());
    let mut rt = draw(s);
    let r = info(&rt, "idle-starter-0").rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    settle(&mut rt);
    let edge = l.c(token(decl(".lc-starter", "border").split_whitespace().nth(2).unwrap()));
    assert!(paints_box(&rt, "idle-starter-0", l.c(token(decl(".lc-starter", "background"))), edge), "drawn as at rest");
    let secondary = l.c(token(decl(".lc-starter", "color"))).premul(1.0);
    let inks = inks_inside(&rt, "idle-words-0");
    assert!(!inks.is_empty() && inks.iter().all(|c| c.iter().zip(secondary).all(|(a, b)| (a - b).abs() < 0.001)), "secondary words: {inks:?}");
}

#[test]
fn while_a_run_is_going_the_line_names_the_running_turn_and_the_starters_wait() {
    // IdleTeammate.tsx:185-191 with App.tsx:9966 `canStart={busyRun === undefined}`: not able to start, and nothing
    // blocking, misleadingly says "Connect a runtime to start a mission." Native now says why the starters wait.
    assert!(IDLE_TSX.contains("'Connect a runtime to start a mission.'"));
    assert!(APP_TSX.contains("canStart={busyRun === undefined}"));
    let l = Look::new(true);
    let mut s = state();
    s.opening_teammate = Some("tm_codec".into());
    let rt = draw(s);
    let hint = info(&rt, "idle-hint");
    assert_eq!(hint.text.as_deref(), Some("A turn is already running."));
    assert!(same(hint.text_color.unwrap(), l.c(token(decl(".lc-footnote", "color")))), "muted, not red");
    assert!((info(&rt, "idle-starter-0").opacity - 0.5).abs() < 0.01, "the starters wait");
    // Able to start: the invitation.
    let rt = draw(state());
    assert_eq!(info(&rt, "idle-hint").text.as_deref(), Some("Pick one, or say what you need below."));
}

#[test]
fn a_teammate_at_work_in_another_conversation_can_be_given_a_starter() {
    // App.tsx:7359-7363 (3f8b2e0b2): `busyRun` is the run on screen and no other; each conversation takes its own turns.
    assert!(APP_TSX.contains("const busyRun = shownKey !== undefined && liveRunIsActive(runs.get(shownKey)) ? runs.get(shownKey) : undefined"));
    let mut s = state();
    s.teammates[0].busy = true;
    let rt = draw(s);
    assert_eq!(info(&rt, "idle-hint").text.as_deref(), Some("Pick one, or say what you need below."));
    assert!((info(&rt, "idle-starter-0").opacity - 1.0).abs() < 0.01, "the starters can be pressed");
}

#[test]
fn an_account_that_is_not_signed_in_is_named_in_red_and_the_starters_wait() {
    // App.tsx:9981 (3f8b2e0b2): a route on an added account that is not ready says so; agentAccounts.ts:28 names it, or
    // "Removed account"; IdleTeammate.tsx:185 `lc-tone-red` (`--lc-red-text`, shell.css:19132).
    assert!(APP_TSX.contains("`Sign in to ${accountName(who.route.account)} in Settings > AI agents before ${who.name} starts.`"));
    let l = Look::new(true);
    let red = l.c(token(decl(".lc-tone-red.lc-tone-red", "color")));
    let id = "account_work";
    let with_account = |account: Option<locust_core::agent_accounts::AccountState>| {
        let mut s = state();
        s.teammates[0].account = Some(id.into());
        s.agent_accounts.read_at = Some(std::time::Instant::now());
        s.agent_accounts.accounts = account
            .into_iter()
            .map(|state| locust_core::agent_accounts::Account { id: id.into(), agent: locust_core::agent_accounts::Agent::Codex, name: "Work Codex".into(), state })
            .collect();
        s
    };
    let rt = draw(with_account(Some(locust_core::agent_accounts::AccountState::Waiting)));
    let hint = info(&rt, "idle-hint");
    assert_eq!(hint.text.as_deref(), Some("Sign in to Work Codex in Settings > AI agents before Codec starts."));
    assert!(same(hint.text_color.unwrap(), red), "red words: {:?}", hint.text_color);
    assert!((info(&rt, "idle-starter-0").opacity - 0.5).abs() < 0.01);
    // Signed in: nothing blocks.
    let rt = draw(with_account(Some(locust_core::agent_accounts::AccountState::Ready)));
    assert_eq!(info(&rt, "idle-hint").text.as_deref(), Some("Pick one, or say what you need below."));
    // Removed: the account's name is gone.
    let rt = draw(with_account(None));
    assert_eq!(info(&rt, "idle-hint").text.as_deref(), Some("Sign in to Removed account in Settings > AI agents before Codec starts."));
    // Not read yet, as just after launch: nothing is known to be wrong.
    let mut s = with_account(None);
    s.agent_accounts.read_at = None;
    let rt = draw(s);
    assert_eq!(info(&rt, "idle-hint").text.as_deref(), Some("Pick one, or say what you need below."));
    assert!((info(&rt, "idle-starter-0").opacity - 1.0).abs() < 0.01, "the starters can be pressed");
}

#[test]
fn an_agent_that_is_not_signed_in_says_so_with_the_line_to_run() {
    // App.tsx:9994-9995 (3f8b2e0b2): `${named} is not signed in, so ${who.name} cannot start yet.` and, where the agent
    // has a sign-in line, ` Sign in from Settings > AI agents, or ${command} in a terminal.`; shared/runtimes.ts:10 names
    // codex "Codex CLI"; shared/runtime-install.ts:72 and :207 make its line "run codex"; ours is the login command itself.
    assert!(APP_TSX.contains("`${named} is not signed in, so ${who.name} cannot start yet. Sign in from Settings > AI agents, or ${command} in a terminal.`"));
    let l = Look::new(true);
    let mut s = state();
    s.home.boot.probes = vec![crate::boot_view::BootProbe {
        id: "codex".into(),
        bin: "codex".into(),
        product: "Codex CLI".into(),
        at: 0,
        outcome: Some("needs-signin"),
        version: None,
    }];
    let rt = draw(s);
    let hint = info(&rt, "idle-hint");
    assert_eq!(
        hint.text.as_deref(),
        Some("Codex CLI is not signed in, so Codec cannot start yet. Sign in from Settings > AI agents, or run codex login in a terminal.")
    );
    assert!(same(hint.text_color.unwrap(), l.c(token(decl(".lc-tone-red.lc-tone-red", "color")))));
    assert!((info(&rt, "idle-starter-0").opacity - 0.5).abs() < 0.01);
}

#[test]
fn a_starter_pressed_after_a_run_began_but_before_the_next_frame_does_nothing() {
    // IdleTeammate.tsx:177: the button is `disabled` the moment a run starts or the agent is blocked, so a press then
    // never reaches `onStarter`; the drawn button here can be a frame old, so its press asks again.
    let mut rt = draw(state());
    let r = info(&rt, "idle-starter-0").rect;
    rt.state.draft.replace_text("left as it was");
    rt.state.opening_teammate = Some("tm_codec".into());
    rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(0.016);
    assert_eq!(rt.state.draft.text, "left as it was", "nothing was sent");

    let mut rt = draw(state());
    let r = info(&rt, "idle-starter-0").rect;
    rt.state.draft.replace_text("left as it was");
    rt.state.home.boot.probes = vec![crate::boot_view::BootProbe {
        id: "codex".into(),
        bin: "codex".into(),
        product: "Codex CLI".into(),
        at: 0,
        outcome: Some("needs-signin"),
        version: None,
    }];
    rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(0.016);
    assert_eq!(rt.state.draft.text, "left as it was", "nothing was sent to a blocked agent");

    // The same press with nothing in the way does send: the starter, and nothing of the person's.
    let mut rt = draw(state());
    let r = info(&rt, "idle-starter-0").rect;
    let starter = info(&rt, "idle-starter-0").label.expect("a starter says what it sends");
    rt.state.demo = false;
    rt.state.selected_ready = true;
    rt.state.route_can_run = true;
    rt.state.test_send = Some(std::sync::Arc::new(|_, _| Err("The fixture starts nothing.".into())));
    rt.state.attached = vec!["mine.md".into()];
    rt.state.draft.replace_text("left as it was");
    rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(0.016);
    assert_eq!(rt.state.flight.as_ref().and_then(|f| f.message.clone()), Some(starter), "the starter went");
    assert_eq!(rt.state.draft.text, "left as it was", "and the box is the person's");
    assert_eq!(rt.state.attached, ["mine.md"]);
}

#[test]
fn a_starter_pressed_while_a_turn_is_starting_does_nothing() {
    // IdleTeammate.tsx:177: `disabled` while a run is live. Here the teammate is not marked busy yet, but this window
    // has just sent a turn (it is in flight): the drawn starter is a frame old and its press asks again.
    let mut rt = draw(state());
    let r = info(&rt, "idle-starter-0").rect;
    rt.state.draft.replace_text("left as it was");
    let teammate_id = rt.state.teammates[0].id.clone();
    rt.state.flight = Some(Flight { teammate_id, conversation_id: None, header: None, after_tip: None, message: Some("Go".into()) });
    rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(0.016);
    assert_eq!(rt.state.draft.text, "left as it was", "a second turn was sent while one was starting");
}
