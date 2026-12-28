//! Composer.tsx:407,1063–1090,1160–1232 through the actual Home window and composer.
use super::*;
use locust_core::agents::{Auth, Found, Probe};

fn agent(id: &str, name: &str, status: Probe) -> Found {
    let ready = status == Probe::Ready;
    let installed = status != Probe::Missing;
    let auth = match status {
        Probe::Ready => Auth::Authenticated,
        Probe::AuthRequired => Auth::Unauthenticated,
        _ => Auth::Unknown,
    };
    Found {
        id: id.into(), display_name: name.into(), installed, ready, auth, status,
        version: ready.then(|| "1.0.0".into()), checking: false,
        through_cli: false, unsupported_note: None,
    }
}

fn home(run: impl FnOnce(&mut State)) -> rune::Runtime<State> {
    let mut s = State::default();
    crate::home_panel::home_reference_scene(&mut s);
    run(&mut s);
    let mut rt = rune::Runtime::new(s, crate::view, (1215.0, 800.0), rune::Env::new(true, 1.0));
    for t in [0.0, 0.15, 0.3] { rt.frame(t); }
    rt
}

fn says(rt: &rune::Runtime<State>, expected: &str) {
    let a11y = rt.accessibility_tree();
    let box_ = a11y.nodes.iter().find(|(_, n)| n.author_id() == Some("composer"))
        .map(|(_, n)| n).expect("the mounted Home composer");
    assert_eq!(box_.placeholder(), Some(expected), "the actual composer placeholder");
}

// case: Composer.tsx:407,1178; App.tsx:4222–4233,9544–9551,11153 distinguishes a fallback route from a picked teammate.
#[test]
fn fresh_home_does_not_show_the_fallback_route_as_a_picked_teammate() {
    let rt = home(|s| {
        s.conversations.get_mut("codec").unwrap().conversation_id = Some("earlier_codec".into());
        s.conversations.get_mut("scout").unwrap().conversation_id = Some("earlier_scout".into());
    });
    let target = composer_target(&rt.state).unwrap();
    assert_eq!((target.teammate.id.as_str(), target.conversation_id()), (LEDGER_TARGET, None));
    says(&rt, "Write a message…");
}

// case: App.tsx:4222–4233; the workroom can have a fallback route without an addressed teammate.
#[test]
fn home_does_not_address_the_roster_selection() {
    let rt = home(|s| s.selected = 2);
    assert_eq!(composer_target(&rt.state).unwrap().teammate.id, LEDGER_TARGET);
    says(&rt, "Write a message…");
}

// case: App.tsx:740,10838; Home keeps its box after an unowned conversation leaves no teammate picked (Colin, 17 Dec).
#[test]
fn home_keeps_its_message_box_when_no_teammate_is_picked() {
    let rt = home(|s| s.selected = usize::MAX);
    assert_eq!(composer_target(&rt.state).unwrap().teammate.id, LEDGER_TARGET);
    says(&rt, "Write a message…");
}

// App.tsx:10838: the box is on the workroom screen whether there is a team or not. A new person has none.
#[test]
fn home_has_its_message_box_with_no_team_at_all() {
    let rt = home(|s| { s.teammates.clear(); s.conversations.clear(); });
    says(&rt, "Write a message…");
}

// case: Composer.tsx:1178; an unnamed conversation uses the generic invitation.
#[test]
fn the_composer_does_not_address_an_unowned_header_as_a_teammate() {
    let rt = home(|s| s.teammates[0].id = LEDGER_TARGET.into());
    says(&rt, "Write a message…");
}

fn codec_busy(s: &mut State) {
    s.seen_live.push("live_codec".into());
    s.mission_owners.insert("live_codec".into(), "codec".into());
}

// Electron 3f8b2e0b2 App.tsx:7362: only a run on screen makes a message wait, and Home has none, so somebody working
// elsewhere changes nothing in its invitation, nor do words waiting for them.
#[test]
fn the_home_invitation_does_not_queue_for_a_teammate_working_elsewhere() {
    let rt = home(codec_busy);
    assert!(!composer_queue_waiting(&rt.state));
    says(&rt, "Write a message…");
    let rt = home(|s| {
        codec_busy(s);
        s.queue_rows.push(composer::QueuedRow {
            id: "first".into(), key: "live_codec".into(), wait_for: None, text: "One more thing".into(),
            origin: composer::queue::Origin::Person, attachments: vec![], issue: None,
            restored: false, held: None, retry_at: None, tries: None, cloud_runtime: None, cloud_after: None,
        });
    });
    says(&rt, "Write a message…");
}

// case: Composer.tsx:410–412; somebody else's run does not change the fresh route's invitation.
#[test]
fn the_home_invitation_does_not_queue_for_someone_elses_run() {
    let rt = home(|s| { codec_busy(s); s.selected = 2; });
    assert!(!composer_queue_waiting(&rt.state));
    says(&rt, "Write a message…");
}

// case: Composer.tsx:1164; Codex Cloud overrides the named or busy invitation.
#[test]
fn the_home_codex_cloud_destination_overrides_the_local_busy_invitation() {
    let rt = home(|s| { codec_busy(s); s.cloud.codex.on = true; });
    says(&rt, "Describe a task for Codex Cloud…");
}

// case: Composer.tsx:1164; Claude Cloud describes Claude's cloud rather than the teammate.
#[test]
fn the_home_claude_cloud_destination_reads_the_same_pick_as_send() {
    let rt = home(|s| {
        s.cloud.on = true;
        pick_composer_model(s, LEDGER_TARGET, TurnPick { model: "sonnet".into(), runtime: Some("claude".into()), account: None, effort: None });
    });
    assert!(crate::claude_cloud_panel::claude_picked(&rt.state));
    says(&rt, "Describe a task for Claude’s cloud…");
}

// case: Composer.tsx:1168–1169; an unsupported selected route is named before looking elsewhere.
#[test]
fn the_home_refusal_names_the_selected_agent_not_a_ready_alternative() {
    let rt = home(|s| {
        s.route_can_run = false;
        s.settings_panel.agents = Some(vec![agent("claude", "Claude Code", Probe::Ready), agent("codex", "Codex CLI", Probe::Ready)]);
    });
    says(&rt, "Locust cannot run Codex CLI fully yet — pick another model to start…");
}

// case: Composer.tsx:1168–1169; no reading for the selected route leaves the neutral refusal.
#[test]
fn the_home_refusal_without_a_selected_reading_stays_generic() {
    let rt = home(|s| { s.route_can_run = false; s.settings_panel.agents = Some(Vec::new()); });
    says(&rt, "Locust cannot run that AI agent fully yet — pick another model to start…");
}

// case: Composer.tsx:1179–1180; the first discovery in flight precedes the absent-agent fallback.
#[test]
fn the_home_invitation_says_discovery_is_looking_before_installing() {
    let (send, recv) = std::sync::mpsc::channel::<()>();
    let rt = home(|s| {
        s.selected_ready = false;
        s.nothing_installed = true;
        s.settings_panel.agents = None;
        s.settings_panel.agents_job.request(recv, |recv| { let _ = recv.recv(); Ok(Vec::new()) });
    });
    says(&rt, "Looking for the AI agents on this machine…");
    drop(send);
}

// case: Composer.tsx:1183–1191; a usable alternative wins over sign-in and installed-but-silent wording.
#[test]
fn the_home_invitation_names_a_working_alternative() {
    let rt = home(|s| s.settings_panel.agents = Some(vec![
        agent("codex", "Codex CLI", Probe::AuthRequired), agent("claude", "Claude Code", Probe::Ready),
    ]));
    says(&rt, "Claude Code is ready — pick it in the model menu…");
}

// case: Composer.tsx:1192–1202; "and sign in" requires an actual auth request.
#[test]
fn the_home_invitation_says_sign_in_only_after_an_auth_request() {
    let rt = home(|s| s.settings_panel.agents = Some(vec![agent("codex", "Codex CLI", Probe::AuthRequired)]));
    says(&rt, "Install an AI agent and sign in to start…");
}

// case: Composer.tsx:1206–1231; still checking is not a final silent result.
#[test]
fn the_home_invitation_says_checking_for_an_installed_agent_while_rechecks_remain() {
    let rt = home(|s| s.settings_panel.agents = Some(vec![agent("codex", "Codex CLI", Probe::ProbeFailed)]));
    says(&rt, "Checking the AI agents on this machine…");
}

// case: Composer.tsx:1223–1227; an exhausted installed probe uses singular wording.
#[test]
fn the_home_invitation_counts_one_silent_installed_agent() {
    let rt = home(|s| {
        s.settings_panel.agents_gave_up = true;
        s.settings_panel.agents = Some(vec![agent("codex", "Codex CLI", Probe::ProbeFailed)]);
    });
    says(&rt, "An AI agent is installed but not answering — Check again above…");
}

// case: Composer.tsx:1223–1228; only the installed silent agents count, not every known one.
#[test]
fn the_home_invitation_counts_multiple_silent_agents_and_not_missing_ones() {
    let rt = home(|s| {
        s.settings_panel.agents_gave_up = true;
        s.settings_panel.agents = Some(vec![agent("codex", "Codex CLI", Probe::ProbeFailed),
            agent("claude", "Claude Code", Probe::Offline), agent("opencode", "OpenCode", Probe::Missing)]);
    });
    says(&rt, "2 AI agents are installed but not answering — Check again above…");
}

// case: Composer.tsx:1232; after discovery finds nothing installed the box says to install, not sign in.
#[test]
fn the_home_invitation_says_install_when_no_agent_is_there() {
    let rt = home(|s| {
        s.nothing_installed = true;
        s.settings_panel.agents = Some(vec![agent("codex", "Codex CLI", Probe::Missing)]);
    });
    says(&rt, "Install an AI agent to start…");
}

fn compare_invitation(started: usize, expected: &str) {
    use locust_core::compare::{Compare, CompareRoute, CompareSlot, CompareSlotId};
    let mut s = State::default();
    crate::home_panel::home_reference_scene(&mut s);
    let slots = [CompareSlotId::A, CompareSlotId::B, CompareSlotId::C].into_iter().enumerate()
        .map(|(i, slot)| CompareSlot {
            slot,
            route: CompareRoute::new("codex", format!("model_{i}")),
            mission_ids: (i < started).then(|| format!("turn_{i}")).into_iter().collect(),
            refused: (i >= started).then(|| "Did not start".into()),
            retried: vec![],
            folder: None,
        }).collect();
    crate::pages::show(&mut s, crate::pages::Page::Compare);
    s.compare.active_id = Some("compare".into());
    s.compare.compares.push(Compare {
        compare_id: "compare".into(), teammate_id: None, prompt: "Compare these answers".into(),
        created_at: "2026-11-11T00:00:00Z".into(), slots, changes: false, changes_in: None,
        blind: false, kept: None, judge: None, base: None, rerun_of: None, reruns: vec![],
        settled: true, point_drafts: vec![],
    });
    let mut rt = rune::Runtime::new(s, crate::view, (1215.0, 800.0), rune::Env::new(true, 1.0));
    for t in [0.0, 0.15, 0.3] { rt.frame(t); }
    let tree = rt.accessibility_tree();
    let (_, follow) = tree.nodes.iter()
        .find(|(_, n)| n.author_id() == Some("composer")).expect("the message box under the comparison");
    assert_eq!(follow.placeholder(), Some(expected), "the real follow-up counts only columns that started");
}

// case: Composer.tsx:1163–1164 says "Ask a follow-up…" when only one comparison column started.
#[test]
fn one_started_comparison_column_uses_the_singular_invitation() {
    compare_invitation(1, "Ask a follow-up…");
}

// case: Composer.tsx:1163–1164 says "Ask both…" for two started comparison columns.
#[test]
fn two_started_comparison_columns_say_ask_both() {
    compare_invitation(2, "Ask both…");
}

// case: Composer.tsx:1163–1164 names the number if all three comparison columns started.
#[test]
fn three_started_comparison_columns_name_the_count() {
    compare_invitation(3, "Ask all 3…");
}

// case: Composer.tsx:1181–1182; a failed discovery uses its own invitation, not the empty-list install wording.
#[test]
fn the_home_invitation_reports_an_actual_discovery_failure() {
    use locust_core::discovery_service::{DiscoveryService, Seams};
    let mut rt = home(|s| {
        s.settings_panel.agents = None;
        agents_section::use_discovery(DiscoveryService::new(Seams {
            probe: Box::new(|| panic!("isolated discovery failure without starting an agent")),
            now: Box::new(|| 0),
            ttl_ms: 10_000,
            held: Box::new(|| None),
        }));
    });
    rt.update(|s, _| agents_section::request(s));
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    // A Latest job stops being pending on the worker, before its receipt is taken by the window.
    while !rt.state.settings_panel.agents_discovery_error && std::time::Instant::now() < until {
        rt.update(|s, _| { agents_section::poll(s); });
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(rt.state.settings_panel.agents_discovery_error, "the failed discovery receipt reached the window poll");
    rt.frame(0.4);
    says(&rt, "Locust could not look for AI agents on this machine…");
    assert!(rt.state.settings_panel.agents.is_none(), "failure is not a successful empty list");
}

// case: Electron main c29efbfd1 App.tsx:2982,742–746,4224–4235,9550–9557,11159; Composer.tsx:1184.
#[test]
fn fresh_home_does_not_address_the_first_teammate_in_the_composer() {
    let mut rt = home(|_| {});
    let component = include_str!("../../../desktop/src/renderer/src/components/Composer.tsx");
    let generic = component.split_once("teammateName === undefined ? '").unwrap().1.split('\'').next().unwrap();
    says(&rt, generic);
    let (x, y) = rt.find("home-card-codec").expect("the visible teammate card");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..12 { rt.frame(0.1); }
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Conversation));
    let addressed = component.split_once("`Message ${teammateName}").unwrap().1.split('`').next().unwrap();
    says(&rt, &format!("Message Codec{addressed}"));
    let (x, y) = rt.find("sidebar-home-button").or_else(|| rt.find("rail-home-button")).expect("the Home control");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..12 { rt.frame(0.1); }
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Home));
    says(&rt, generic);
}

// case: Electron App.tsx:7416–7424,11153–11161; Composer.tsx:1087,1164–1178. A queue is not a running view.
#[test]
fn home_with_an_unaddressed_queue_keeps_the_neutral_composer_invitation() {
    let electron = include_str!("../../../desktop/src/renderer/src/components/Composer.tsx");
    let app = include_str!("../../../desktop/src/renderer/src/App.tsx");
    assert!(electron.contains("const workingNow = running || busyWith !== undefined"));
    assert!(app.contains("const busyRun = shownKey !== undefined && liveRunIsActive(runs.get(shownKey))"));
    assert!(app.contains("busyWith={busyRun === undefined ? undefined"));
    let neutral = electron.split_once("teammateName === undefined ? '").unwrap().1.split('\'').next().unwrap();
    let rt = home(|s| {
        let route = &mut s.teammates[s.selected];
        route.id = LEDGER_TARGET.into();
        s.seen_live.push("elsewhere".into());
        s.mission_owners.insert("elsewhere".into(), LEDGER_TARGET.into());
        s.queue_rows.push(composer::QueuedRow {
            id: "held-draft".into(), key: "elsewhere".into(), text: "Send after that run".into(),
            origin: composer::queue::Origin::Person, attachments: vec![], issue: None,
            wait_for: None, restored: false, held: None, retry_at: None, tries: None, cloud_runtime: None, cloud_after: None,
        });
    });
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Home));
    let target = composer_target(&rt.state).expect("Home still has a route");
    assert_eq!(target.teammate.id, LEDGER_TARGET, "the route does not address a teammate");
    assert_eq!(target.conversation_id(), None, "no running conversation is shown");
    // App.tsx:7366: a message waits behind the run ON SCREEN and no other, so Home waits for nothing and shows no queue.
    assert!(!composer_queue_waiting(&rt.state), "a run elsewhere never holds Home's box");
    assert!(queue_front(&rt.state).is_none(), "the draft waiting elsewhere is not shown here");
    says(&rt, neutral);
}

fn working_codec(dark: bool) -> State {
    let mut s = State::default();
    crate::scenes::ledger_live_scene(&mut s);
    seed_picture_agents(&mut s);
    s.settings_panel.agents.as_mut().unwrap().iter_mut().find(|agent| agent.id == "codex")
        .unwrap().display_name = "Codex CLI".into();
    pages::show(&mut s, pages::Page::Conversation);
    s.appearance = Some(dark);
    s.browser.initialized = true;
    s.home.splash_open = false;
    let pane = s.ledger.as_mut().unwrap();
    pane.due = f64::INFINITY;
    pane.items = vec![ledger::Item::User("Check the build output".into())];
    pane.snapshot.items = pane.items.clone();
    pane.snapshot.turn_metas = vec![ledger::Metadata {
        mission_id: pane.snapshot.tip.clone(),
        runtime: "codex".into(),
        model: "gpt-6.1-sol".into(),
        ..Default::default()
    }];
    let running = [crate::scenes::live_event("tool.started", serde_json::json!({
        "itemId":"tool", "name":"shell", "toolKind":"command_execution", "command":"sleep 20 && echo done"
    }))];
    crate::scenes::live_from(&mut s, &running, 0);
    s
}

fn mounted_working(s: State) -> Box<rune::Runtime<State>> {
    let dark = s.appearance.unwrap_or(true);
    let mut rt = Box::new(rune::Runtime::new(s, crate::view, (1215.0, 800.0), rune::Env::new(dark, 1.0)));
    let (sans, mono) = crate::look::FAMILIES;
    rt.set_font_families(sans, mono);
    for t in [0.0, 0.15, 0.3] { rt.frame(t); }
    assert!(composer_running(&rt.state), "this composer really is waiting for the shown working turn");
    rt
}

// case: Electron 3f8b2e0b2 Composer.tsx:1076–1079,1153–1156; App.tsx:7363,11081–11087.
#[test]
fn the_working_composer_names_codec_and_says_when_the_message_goes() {
    let rt = mounted_working(working_codec(true));
    assert_eq!(composer_target(&rt.state).unwrap().teammate.name, "Codec");
    assert!(queue_front(&rt.state).is_none());
    says(&rt, "Say what is next — it goes to Codec when this finishes…");
}

// case: Electron 3f8b2e0b2 App.tsx:4389,7363,11082–11083; Composer.tsx:1154–1155.
#[test]
fn the_working_unowned_composer_names_the_active_agent_not_the_next_pick() {
    let mut state = working_codec(false);
    let pane = state.ledger.as_mut().unwrap();
    pane.header.id = LEDGER_TARGET.into();
    pane.header.name = "Conversation title, not a recipient".into();
    state.selected = usize::MAX;
    state.flight = None;
    pick_composer_model(&mut state, LEDGER_TARGET, TurnPick {
        model: "sonnet".into(), runtime: Some("claude".into()), account: None, effort: None,
    });
    let rt = mounted_working(state);
    let target = composer_target(&rt.state).unwrap();
    assert_eq!(target.pick(&rt.state).unwrap().runtime.as_deref(), Some("claude"));
    assert_eq!(target.ledger.unwrap().snapshot.turn_metas.last().unwrap().runtime, "codex");
    says(&rt, "Say what is next — it goes to Codex CLI when this finishes…");
}

// case: Electron 3f8b2e0b2 App.tsx:11083; an active run without a runtime is "this teammate".
#[test]
fn the_working_unowned_composer_without_a_run_route_uses_this_teammate() {
    let mut state = working_codec(false);
    let pane = state.ledger.as_mut().unwrap();
    pane.header.id = LEDGER_TARGET.into();
    pane.header.runtime = None;
    pane.snapshot.turn_metas.clear();
    state.selected = usize::MAX;
    state.flight = None;
    let rt = mounted_working(state);
    says(&rt, "Say what is next — it goes to this teammate when this finishes…");
}

// case: Electron 3f8b2e0b2 Composer.tsx:1154–1156; App.tsx:11084–11087.
#[test]
fn the_working_composer_keeps_the_edit_invitation_once_a_message_is_queued() {
    let mut state = working_codec(true);
    state.queue_rows.push(composer::QueuedRow {
        id: "codec-follow-up".into(), key: "synthetic-ledger".into(), wait_for: None,
        text: "Read the result next".into(), origin: composer::queue::Origin::Person,
        attachments: vec![], issue: None, restored: false, held: None, retry_at: None, tries: None, cloud_runtime: None, cloud_after: None,
    });
    let rt = mounted_working(state);
    assert_eq!(queue_front(&rt.state).unwrap().id, "codec-follow-up");
    says(&rt, "Edit the queued message to change it…");
}


// case: Electron 3f8b2e0b2 App.tsx:4389,11083 displays the run's runtime ID until discovery supplies its name.
#[test]
fn the_unowned_composer_names_the_runtime_id_when_discovery_has_not_named_it() {
    let mut state = working_codec(true);
    state.ledger.as_mut().unwrap().header.id = LEDGER_TARGET.into();
    state.selected = usize::MAX;
    state.flight = None;
    state.settings_panel.agents = None;
    let rt = mounted_working(state);
    says(&rt, "Say what is next — it goes to codex when this finishes…");
}
