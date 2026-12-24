//! Composer.tsx's model and effort, driven through the native thread view.
use super::*;
use locust_core::engine::{Model, Models};
use rune::{Env, Runtime};
use serde_json::{Value, json};

const LEVELS: &[&str] = &["low", "medium", "high", "xhigh"];

fn ready(runtime: &str, model: &str) -> State {
    let mut s = State::default();
    s.teammates.push(Teammate {
        id: "tm_codec".into(), name: "Codec".into(), role: "Code".into(),
        runtime: Some(runtime.into()), model: Some(model.into()), account: None, busy: false,
        runs_in: "ask".into(), folder: None,
    });
    s.selected = 0;
    s.conversations.insert("tm_codec".into(), Conversation::default());
    s.settings_panel.agents = Some(vec![locust_core::agents::Found {
        id: runtime.into(), display_name: runtime.into(), installed: true, version: None,
        auth: locust_core::agents::Auth::Authenticated, ready: true, status: locust_core::agents::Probe::Ready,
        unsupported_note: None, through_cli: false, checking: false,
    }]);
    s
}

fn ownerless(runtime: &str, model: &str, effort: Option<&str>, running: bool) -> State {
    let mut s = ready(runtime, model);
    let mut header = s.teammates.remove(0);
    header.id = LEDGER_TARGET.into();
    let metadata = ledger::metadata(&json!({
        "recordType": "mission.created",
        "metadata": {"missionId": "mission_chip", "runtime": runtime, "model": model, "effort": effort}
    })).unwrap();
    s.ledger = Some(LedgerPane {
        cold_tip: None, header, conversation: Conversation { conversation_id: Some("mission_chip".into()), turns: vec![] },
        items: vec![], dir: Default::default(), worker: None, snapshot: ledger::Snapshot {
            tip: "mission_chip".into(), turn_metas: vec![metadata], running, ..Default::default()
        }, due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
    });
    s
}

// The compact door listing gives names. The teammate listing includes levels.
fn catalogue(s: &mut State, model: &Value, teammate_listing: bool) {
    let owner = s.ledger.as_ref().map(|p| p.header.id.as_str()).unwrap_or("tm_codec");
    s.models.insert(owner.to_owned(), vec![Models {
        teammate: teammate_listing.then(|| "Codec".into()), runtime: model["runtime"].as_str().unwrap().into(),
        model: Some(model["id"].as_str().unwrap().into()), effort: None,
        models: vec![Model {
            id: model["id"].as_str().unwrap().into(), name: model["displayName"].as_str().unwrap().into(),
            efforts: if teammate_listing {
                model["supportedEfforts"].as_array().unwrap().iter().map(|e| e.as_str().unwrap().into()).collect()
            } else {
                vec![]
            },
        }],
    }]);
}

fn draw(s: State, models: &[Value]) -> Vec<String> {
    locust_core::models::keep_for_the_chip(models); // test-thread fixture only
    let mut rt = Runtime::new(s, |s, _| thread_view(s, &Palette::new(true)), (1000.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let ([x, y, w, h], _) = rt.presented("model-chip").unwrap();
    let words = rt.elements().into_iter()
        .filter(|e| (x..=x+w).contains(&(e.rect[0]+e.rect[2]/2.0)) && (y..=y+h).contains(&(e.rect[1]+e.rect[3]/2.0)))
        .filter_map(|e| e.text).collect();
    locust_core::models::keep_for_the_chip(&[]);
    words
}

fn claude_default() -> Value {
    json!({"runtime":"claude", "id":"account-default", "displayName":"Account default", "supportedEfforts":LEVELS})
}

fn codex_model() -> Value {
    json!({"runtime":"codex", "id":"gpt-6.1-sol", "displayName":"GPT-6.1-Sol", "supportedEfforts":LEVELS})
}

// case: reads as the runtime alone until then, and never as its id
// a-default-route-names-its-model.test.tsx:48; Composer.tsx:1655,1661,3010
#[test]
fn a_conversation_without_a_teammate_names_claude_and_the_runs_high_effort() {
    let mut s = ownerless("claude", "account-default", Some("high"), true);
    catalogue(&mut s, &claude_default(), false);
    assert_eq!(draw(s, &[claude_default()]), ["Claude", "· High"]);
}

// case: names the model the default turned out to be, once a run has said
// a-default-route-names-its-model.test.tsx:36; Composer.tsx:3019–3023
#[test]
fn a_default_that_has_answered_names_the_runtime_and_its_model() {
    let mut s = ownerless("claude", "account-default", Some("high"), false);
    s.resolved_model_names.insert("claude:account-default".into(), "claude-opus-5-5".into());
    assert_eq!(draw(s, &[claude_default()]), ["Claude", "/", "Opus 5.5", "· High"]);
}

// case: takes the runtime's spelling of the same name
// a-model-has-one-name.test.ts:18; App.tsx:8145–8171 restores the chosen teammate's effort.
#[test]
fn codec_names_its_own_model_and_the_level_it_was_given() {
    let model = codex_model();
    let mut s = ready("codex", "gpt-6.1-sol");
    s.people_panel.team = json!({"teammates":[{"teammateId":"tm_codec", "route":{
        "runtime":"codex", "model":"gpt-6.1-sol", "mode":"ask", "effort":"high"
    }}]});
    catalogue(&mut s, &model, true);
    assert_eq!(draw(s, &[model]), ["GPT-6.1-Sol", "· High"]);
}

// case: joins them the way the reference does
// routeChipReading.test.ts:6. Composer.tsx draws no scope suffix.
#[test]
fn the_composer_draws_the_named_model_with_the_turns_level_and_fast() {
    let haiku = json!({"runtime":"claude", "id":"haiku", "displayName":"Haiku 5.5", "supportedEfforts":LEVELS});
    assert_eq!(draw(ready("claude", "haiku"), &[haiku]), ["Haiku 5.5", "· Medium"]);
    let opus = json!({"runtime":"claude", "id":"opus", "displayName":"Opus 5.5", "supportedEfforts":["medium","high","high-fast"]});
    let mut s = ready("claude", "opus");
    s.picks.insert("tm_codec".into(), TurnPick { model: "opus".into(), effort: Some("high-fast".into()), runtime: None, account: None });
    assert_eq!(draw(s, &[opus]), ["Opus 5.5", "· High · Fast"]);
}

// case: leaves the name alone when there is no effort to state
// routeChipReading.test.ts:11. Composer.tsx:1635,1665 requires a catalogue reply.
#[test]
fn the_chip_does_not_claim_a_level_before_the_catalogue_answers() {
    let mut s = ready("claude", "haiku");
    s.picks.insert("tm_codec".into(), TurnPick { model: "haiku".into(), effort: Some("high".into()), runtime: None, account: None });
    assert_eq!(draw(s, &[]), ["Haiku 5.5"]);
}

// No separate Electron case. Composer.tsx:1638,1663.
#[test]
fn a_catalogue_that_answers_with_no_levels_says_fixed() {
    let model = json!({"runtime":"claude", "id":"claude-opus-4-5", "displayName":"Opus 4.5", "supportedEfforts":[]});
    let s = ownerless("claude", "claude-opus-4-5", Some("high"), true);
    assert_eq!(draw(s, &[model]), ["Opus 4.5", "· Fixed"]);
}

// case: splits a trailing Free off the name
// the-chip-keeps-free.test.ts:14 and Composer.tsx:3028
#[test]
fn free_is_a_separate_tag_next_to_the_name() {
    let id = "opencode/muse-spark-1.3-contributor-free";
    let model = json!({"runtime":"opencode", "id":id, "displayName":"Muse Spark 1.3 Contributor Free", "supportedEfforts":[]});
    assert_eq!(draw(ownerless("opencode", id, None, false), &[model]), ["Muse Spark 1.3 Contributor", "Free", "· Fixed"]);
}

// No separate Electron case. Composer.tsx:3013–3018 does not put a different sign-in's model on an added account.
#[test]
fn an_added_account_does_not_borrow_the_default_model_of_the_computer() {
    use locust_core::agent_accounts::{Account, AccountState, Agent};
    let mut s = ready("claude", "account-default");
    let account = "account_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    s.teammates[0].account = Some(account.into());
    s.agent_accounts.accounts.push(Account { id: account.into(), agent: Agent::Claude, name: "max".into(), state: AccountState::Ready });
    s.settings_panel.settings.account_on_chip = true;
    s.resolved_model_names.insert("claude:account-default".into(), "claude-opus-5-5".into());
    assert_eq!(draw(s, &[claude_default()]), ["Claude · max", "· Medium"]);
}

// No separate Electron case. Composer.tsx:1613–1617 follows the live route.
#[test]
fn the_chip_reads_the_running_route_even_if_the_next_turn_was_picked() {
    let mut s = ownerless("claude", "account-default", Some("high"), true);
    s.picks.insert(LEDGER_TARGET.into(), TurnPick { model: "haiku".into(), effort: Some("low".into()), runtime: None, account: None });
    assert_eq!(draw(s, &[claude_default()]), ["Claude", "· High"]);
}

fn owned_with_prior(effort: Option<&str>, running: bool) -> State {
    let mut s = ownerless("codex", "gpt-6.1-sol", effort, running);
    s.ledger.as_mut().unwrap().header.id = "tm_codec".into();
    s.people_panel.team = json!({"teammates":[{"teammateId":"tm_codec", "route":{
        "runtime":"codex", "model":"gpt-6.1-sol", "mode":"ask", "effort":"low"
    }}]});
    s
}

// App.tsx:7426–7448 restores owner's effort when an Electron header has none.
// native.rs:2841–2847 keeps a recorded effort on native follow-ups.
#[test]
fn a_finished_conversation_keeps_its_effort_ahead_of_the_teammates_next_default() {
    let model = codex_model();
    let mut native = owned_with_prior(Some("high"), false);
    catalogue(&mut native, &model, true);
    assert_eq!(draw(native, &[model.clone()]), ["GPT-6.1-Sol", "· High"]);

    let mut electron = owned_with_prior(None, false);
    catalogue(&mut electron, &model, true);
    assert_eq!(draw(electron, &[model]), ["GPT-6.1-Sol", "· Low"]);
}

// No separate Electron case. Composer.tsx:1617,1653–1655.
#[test]
fn the_teammates_next_level_is_not_shown_for_the_running_model() {
    let model = codex_model();
    let mut s = owned_with_prior(None, true);
    catalogue(&mut s, &model, true);
    assert_eq!(draw(s, &[model]), ["GPT-6.1-Sol", "· Medium"]);
}

// No separate Electron case. App.tsx:2705–2722 requests the catalogue on discovery.
#[test]
fn the_visible_composer_requests_a_catalogue_only_until_the_worker_has_read_it() {
    struct Root(std::path::PathBuf);
    impl Drop for Root {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    let dir = Root(std::env::temp_dir().join(format!("locust-composer-catalogue-{}", locust_core::invariants::unique_nanos())));
    std::fs::create_dir_all(dir.0.join("desktop")).unwrap();
    let mut s = ownerless("claude", "account-default", None, false);
    s.engine = Some(Kind::Native);
    s.data = Some(store::Store::new(dir.0.join("native"), dir.0.join("desktop")).unwrap());
    s.settings_panel.agents.as_mut().unwrap()[0].ready = false;
    assert!(!request_native_thread_models(&mut s, |_, _| panic!("not while checking")));

    s.settings_panel.agents.as_mut().unwrap()[0].ready = true;
    let mut read = Vec::new();
    assert!(request_native_thread_models(&mut s, |s, id| {
        assert_eq!(id, LEDGER_TARGET);
        let model = claude_default();
        catalogue(s, &model, false);
        read.push(model);
    }));
    assert!(!request_native_thread_models(&mut s, |_, _| panic!("the worker answered")));
    assert_eq!(draw(s, &read), ["Claude", "· Medium"]);
}

// The window's own poll asks for that catalogue (main.rs `poll` -> request_native_thread_models). My lane check of job 36
// removed the call there, and the test above, which calls the seam itself, still passed.
#[test]
fn the_windows_poll_asks_for_the_visible_composers_catalogue() {
    struct Root(std::path::PathBuf);
    impl Drop for Root {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    thread_local! {
        static ASKED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    let dir = Root(std::env::temp_dir().join(format!("locust-poll-catalogue-{}", locust_core::invariants::unique_nanos())));
    std::fs::create_dir_all(dir.0.join("desktop")).unwrap();
    let mut s = ownerless("claude", "account-default", None, false);
    s.engine = Some(Kind::Native);
    s.data = Some(store::Store::new(dir.0.join("native"), dir.0.join("desktop")).unwrap());
    s.settings_panel.agents.as_mut().unwrap()[0].ready = true;
    // A stand-in, so the poll never starts a real read of this computer's models.
    MODEL_REQUEST.with(|r| r.set(Some(|_, id| ASKED.with(|a| a.borrow_mut().push(id)))));
    // Set up already, so the poll installs no browser tools for the whole test process (the dot's flag, 29 Nov).
    s.browser.initialized = true;
    let mut rt = Runtime::new(s, |_, _| rune::col(), (400.0, 300.0), Env::new(true, 1.0));
    rt.update(|s, tx| {
        crate::poll(s, 0.0, tx);
    });
    MODEL_REQUEST.with(|r| r.set(None));
    assert_eq!(ASKED.with(|a| a.borrow().clone()), [LEDGER_TARGET.to_owned()], "the poll asked for the composer's catalogue");
}

fn unpicked(discovery: Option<&[(&str, bool, locust_core::agents::Probe)]>) -> State {
    let mut s = ready("codex", "gpt-5.6-sol");
    s.teammates[0].runtime = None;
    s.teammates[0].model = None;
    s.settings_panel.agents = discovery.map(|rows| rows.iter().map(|&(id, ready, status)| locust_core::agents::Found {
        id: id.into(), display_name: id.into(), installed: status != locust_core::agents::Probe::Missing,
        version: None, auth: locust_core::agents::Auth::Unknown, ready, status, unsupported_note: None,
        through_cli: false, checking: false,
    }).collect());
    s
}

fn expect_initial_route(s: State, runtime: &str, words: &str) {
    let route = crate::group_settings_dialog::current_composer_route(&s).expect("an unset route has a picker default");
    assert_eq!(route.runtime, runtime);
    assert_eq!(route.model, locust_core::models::ACCOUNT_DEFAULT);
    assert_eq!(draw(s, &[]), [words]);
}

// case: names the runtime the first-run screen recommends, not one that is absent
// status.test.ts:1144–1146
#[test]
fn initial_chip_names_the_recommended_runtime_when_both_are_missing() {
    use locust_core::agents::Probe::Missing;
    // status.ts chooses OpenCode. Composer.tsx:2980,3020 still says No AI agent
    // once discovery has returned and none can run; the recommendation is not readiness.
    expect_initial_route(unpicked(Some(&[("codex", false, Missing), ("opencode", false, Missing)])), "opencode", "No AI agent");
}

// case: names nothing else when discovery has not reported at all
// status.test.ts:1148–1150
#[test]
fn initial_chip_names_opencode_without_a_discovery_receipt() {
    let mut s = unpicked(None);
    catalogue(&mut s, &codex_model(), true); // A stale cached model list is not discovery.
    expect_initial_route(s, "opencode", "OpenCode");
}

// case: still prefers a runtime that can actually run right now
// status.test.ts:1152–1154
#[test]
fn initial_chip_uses_ready_status_and_ready_bit_not_just_installed() {
    use locust_core::agents::Probe::{AuthRequired, Missing, Ready};
    expect_initial_route(unpicked(Some(&[("claude", true, AuthRequired), ("codex", true, Ready), ("opencode", false, Missing)])), "codex", "Codex");
}

// case: and among those, Claude Code first, then Codex, then OpenCode
// status.test.ts:1161–1166
#[test]
fn initial_chip_prefers_claude_then_codex_then_opencode_then_other_supported_agent() {
    use locust_core::agents::Probe::{Missing, Ready};
    expect_initial_route(unpicked(Some(&[("opencode", true, Ready), ("codex", true, Ready), ("claude", true, Ready)])), "claude", "Claude");
    expect_initial_route(unpicked(Some(&[("opencode", true, Ready), ("codex", true, Ready), ("claude", false, Missing)])), "codex", "Codex");
    expect_initial_route(unpicked(Some(&[("codex", false, Missing), ("opencode", true, Ready), ("claude", false, Missing)])), "opencode", "OpenCode");
    expect_initial_route(unpicked(Some(&[("gemini", true, Ready), ("cursor", true, Ready), ("opencode", false, Missing)])), "cursor", "Cursor");
}

struct FirstFrameProfile(std::path::PathBuf);

impl Drop for FirstFrameProfile {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn open_argon_from_history(dark: bool, recorded: Option<&str>) -> (FirstFrameProfile, native::hooks::Guard, Runtime<State>) {
    open_argon_with_context(dark, recorded, false)
}

fn open_argon_with_context(dark: bool, recorded: Option<&str>, different_folder: bool) -> (FirstFrameProfile, native::hooks::Guard, Runtime<State>) {
    let id = "mission_argon_effort";
    let date = chrono::Utc::now().to_rfc3339();
    let root = FirstFrameProfile(std::env::temp_dir().join(format!("locust-effort-open-{}", locust_core::invariants::unique_nanos())));
    let electron = root.0.join("desktop");
    let dir = electron.join("mission-ledger");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(electron.join("teammates.json"), json!({"missionOwners":{(id):"tm_codec"}}).to_string()).unwrap();
    let store = store::Store::new(root.0.join("native"), electron.clone()).unwrap();
    let folder = different_folder.then(|| {
        let old = root.0.join("look-1218b");
        let new = root.0.join("dogfood");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        native::set_open_folder(&store, &old).unwrap();
        let known = locust_core::folders::use_folder(&store, &new, &date).unwrap();
        (old, known.id)
    });
    let header = json!({
        "schemaVersion":27, "recordType":"mission.created", "ledgerSequence":1, "occurredAt":date,
        "metadata":{"missionId": id, "runId":"run_argon", "runtime":"codex", "model":"gpt-6.1-sol",
            "effort":recorded, "mode":different_folder.then_some("auto"),
            "workspaceId":folder.as_ref().map(|(_, id)| id), "prompt":"Argon's saved conversation", "createdAt":date, "sandbox":"workspace-write"}
    });
    let done = json!({
        "schemaVersion":27, "recordType":"mission.event", "ledgerSequence":2, "occurredAt":date,
        "event":{"id":"run_argon:1", "runId":"run_argon", "missionId":id, "sequence":1,
            "occurredAt":date, "sourceAdapter":"codex", "type":"run.completed", "payload":{}}
    });
    std::fs::write(dir.join(format!("{id}.jsonl")), format!("{header}\n{done}\n")).unwrap();
    let hook = native::hooks::install(store.clone(), None);
    let mut s = ready("codex", "gpt-6.1-sol");
    s.teammates[0].name = "Argon".into();
    s.data = Some(store);
    if let Some((old, _)) = folder {
        s.home.folder_path = Some(old.to_string_lossy().into_owned());
        s.teammates[0].runs_in = "accept-edits".into();
        s.page_modes.insert(pages::Page::Home, "accept-edits".into());
    }
    s.demo = true;
    s.appearance = Some(dark);
    s.browser.initialized = true;
    s.people_panel.team = json!({"teammates":[{"teammateId":"tm_codec","route":{"runtime":"codex","model":"gpt-6.1-sol","effort":"medium"}}]});
    catalogue(&mut s, &codex_model(), true);
    let summary = locust_core::history_cache::HistoryCache::new().list_recent_summaries(&dir, 2).unwrap().pop().expect("read the saved run's lightweight history");
    s.ledger_summaries.insert(id.into(), summary);
    // A list lands with each row's owner beside it (`land_recent`); the press reads that, never the file.
    s.mission_owners.insert(id.into(), "tm_codec".into());
    s.mission_owners_known = true;
    s.recent.push(ConversationRow { id:id.into(), teammate:"Argon".into(), title:"Argon's saved conversation".into(), started_by:"ledger".into(), state:"completed".into(), updated:date });
    pages::show(&mut s, pages::Page::Home);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(s, crate::view, (1215.0, 800.0), Env::new(dark, 1.0), fonts);
    rt.set_srgb_blend(true);
    rt.set_font_smoothing(crate::look::type_::SMOOTHING);
    rt.frame(0.0);
    let (x,y) = rt.find("conversation-open-mission_argon_effort").expect("listed Argon conversation");
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    rt.frame(0.04);
    assert!(rt.state.ledger.as_ref().is_some_and(|pane| pane.loading && pane.snapshot.tip.is_empty()), "capture the first mounted frame, before the detailed ledger arrives");
    (root, hook, rt)
}

fn effort_chip_words(rt: &Runtime<State>) -> Vec<String> {
    let ([x,y,w,h], _) = rt.presented("model-chip").expect("composer chip on the first thread frame");
    rt.elements().into_iter().filter(|e| !e.exiting
        && (x..=x+w).contains(&(e.rect[0]+e.rect[2]/2.0))
        && (y..=y+h).contains(&(e.rect[1]+e.rect[3]/2.0)))
        .filter_map(|e| e.text).collect()
}

// App.tsx@3f8b2e0b2:7619–7626 opens from the saved history and follows its route
// before reading the detailed turns. :4339–4357 restores that conversation's held effort;
// :7448 supplies the teammate route when opening; a held per-conversation choice wins in the setup effect.
#[test]
fn a_cold_open_shows_the_conversations_effort_before_the_detailed_record_arrives() {
    for dark in [true, false] {
        let (_root, _hook, mut rt) = open_argon_from_history(dark, Some("high"));
        assert_eq!(effort_chip_words(&rt), ["GPT-6.1-Sol", "· High"], "no frame with Argon's Medium default");
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while rt.state.ledger.as_ref().unwrap().loading {
            assert!(std::time::Instant::now() < deadline, "the detailed ledger did not land");
            rt.update(|s, tx| { ledger_tick(s, 1.0, tx); });
            std::thread::sleep(Duration::from_millis(2));
            rt.frame(0.016);
            assert_eq!(effort_chip_words(&rt), ["GPT-6.1-Sol", "· High"], "landing the record must not change the level");
        }
        let pane = rt.state.ledger.as_ref().unwrap();
        assert!(!pane.loading);
        assert_eq!(pane.snapshot.tip, "mission_argon_effort");
        assert_eq!(pane.snapshot.turn_metas.last().and_then(|m| m.effort.as_deref()), Some("high"));
    }
}

#[test]
fn a_cold_open_without_recorded_effort_falls_back_to_its_own_teammate() {
    let (_root, _hook, rt) = open_argon_from_history(true, None);
    assert_eq!(effort_chip_words(&rt), ["GPT-6.1-Sol", "· Medium"]);
}

// App.tsx@3f8b2e0b2:4304–4310: while a run starts, keep its own setup,
// not a history entry on a different route or the settled turn it followed.
#[test]
fn a_first_frame_does_not_read_effort_from_a_different_route_or_the_parent_of_a_pending_turn() {
    let (_root, _hook, mut rt) = open_argon_from_history(true, Some("high"));
    let changed = |rt: &mut Runtime<State>| {
        rt.frame(0.016);
        assert_eq!(effort_chip_words(rt), ["GPT-6.1-Sol", "· Medium"]);
    };
    rt.update(|s, _| s.ledger_summaries.get_mut("mission_argon_effort").unwrap().runtime = "claude".into());
    changed(&mut rt);
    rt.update(|s, _| {
        let row = s.ledger_summaries.get_mut("mission_argon_effort").unwrap();
        row.runtime = "codex".into();
        row.model = "another-model".into();
    });
    changed(&mut rt);
    rt.update(|s, _| {
        s.ledger_summaries.get_mut("mission_argon_effort").unwrap().model = "gpt-6.1-sol".into();
        s.ledger.as_mut().unwrap().after_tip = Some("mission_argon_effort".into());
    });
    changed(&mut rt);
}

fn first_frame_element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("first frame mounts {key}"))
}

// Electron 3f8b2e0b2 App.tsx:7446–7447,7619–7626: opening follows the mode
// on its recovered history row, before asking for the full transcript.
#[test]
fn a_cold_open_draws_the_saved_mode_before_the_full_conversation() {
    let (_root, _hook, rt) = open_argon_with_context(true, Some("high"), true);
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Loading conversation…")));
    assert_eq!(first_frame_element(&rt, "mode-chip").label.as_deref(), Some("Mode: Auto"));
    assert_eq!(effort_chip_words(&rt), ["GPT-6.1-Sol", "· High"]);
}

// Electron 3f8b2e0b2 App.tsx:7551–7556 takes the destination from the history
// row, then :7471–7473 refreshes the shared folder used in :9375 and :10877.
#[test]
fn a_cold_open_uses_the_saved_folder_in_the_footer_before_the_full_conversation() {
    let (_root, _hook, rt) = open_argon_with_context(true, Some("high"), true);
    assert_eq!(first_frame_element(&rt, "folder-chip").label.as_deref(), Some("dogfood"));
}

#[test]
fn a_cold_open_uses_the_saved_folder_in_the_title_before_the_full_conversation() {
    let (_root, _hook, rt) = open_argon_with_context(false, Some("high"), true);
    assert_eq!(first_frame_element(&rt, "titlebar-workspace-name").text.as_deref(), Some("dogfood"));
}

// Electron 3f8b2e0b2 App.tsx:4304–4310,7426–7427: a starting run uses its own
// setup, not the restored route of the record that it follows.
#[test]
fn a_pending_follow_up_does_not_borrow_the_parent_history_chrome() {
    let (_root, _hook, mut rt) = open_argon_with_context(true, Some("high"), true);
    rt.update(|s, _| s.ledger.as_mut().unwrap().after_tip = Some("mission_argon_effort".into()));
    rt.frame(0.016);
    assert_eq!(first_frame_element(&rt, "mode-chip").label.as_deref(), Some("Mode: Edit"));
    assert_eq!(first_frame_element(&rt, "folder-chip").label.as_deref(), Some("look-1218b"));
    assert_eq!(effort_chip_words(&rt), ["GPT-6.1-Sol", "· Medium"]);
}

#[test]
#[ignore = "Visual fixture: LOCUST_JOB158_EFFORT_PNG and LOCUST_JOB158_THEME"]
fn render_job158_effort_on_the_first_opened_frame() {
    let Ok(path) = std::env::var("LOCUST_JOB158_EFFORT_PNG") else { return };
    let dark = std::env::var("LOCUST_JOB158_THEME").as_deref() != Ok("light");
    let different_folder = std::env::var_os("LOCUST_JOB160_OPEN_CONTEXT").is_some();
    let (_root, _hook, mut rt) = open_argon_with_context(dark, Some("high"), different_folder);
    // Let the page-change fade paint, without polling the deliberately held transcript read.
    // The mounted regression above still checks the chip on the very first opened frame.
    for _ in 0..36 { rt.frame(1.0 / 60.0); }
    assert!(rt.state.ledger.as_ref().unwrap().loading);
    let gpu = rune::render::Gpu::try_new(rune::render::Gpu::instance(), None).unwrap();
    let (w,h) = (1215,800);
    let format = if rt.srgb_blend() { rune::render::OFFSCREEN_FORMAT.remove_srgb_suffix() } else { rune::render::OFFSCREEN_FORMAT };
    let mut painter = rune::render::Renderer::new(&gpu.device, format);
    painter.set_srgb_blend(rt.srgb_blend());
    let target = rune::render::Offscreen::with_format(&gpu.device, w, h, format);
    painter.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
    painter.prepare(&gpu.device, &gpu.queue, &mut rt.text.atlas, &rt.instances, (w,h));
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    painter.draw(&mut encoder, &target.view, rt.clear_color());
    target.copy(&mut encoder);
    painter.submit(&gpu.queue, encoder);
    rune::render::write_png(std::path::Path::new(&path), w, h, &target.read(&gpu.device)).unwrap();
    let ([x,y,w,h],_) = rt.presented("model-chip").unwrap();
    std::fs::write(format!("{path}.json"), json!({"chip":[x,y,w,h],"words":effort_chip_words(&rt)}).to_string()).unwrap();
}
