//! Inspector.tsx and the pinned shell.css: test the aside's actual paint and presses, not a modal fixture.
use super::*;
use crate::tests::TempDir;
use rune::{ElementInfo, Env, Runtime};
use serde_json::json;

fn draw(state: &State, _: &mut Cx<State>) -> El {
    col().w_full().h_full()
        .children(control(state, &Palette::new(true)))
        .children(panel(state, &Palette::new(true)))
}

fn view(state: State) -> Runtime<State> {
    let mut rt = Runtime::new(state, draw, (500.0, 700.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

fn node<'a>(items: &'a [ElementInfo], key: &str) -> &'a ElementInfo {
    items.iter().find(|n| n.key.as_deref() == Some(key) && !n.exiting).unwrap_or_else(|| panic!("no {key}"))
}

fn words(items: &[ElementInfo]) -> String {
    items.iter().filter_map(|n| n.text.as_deref()).collect::<Vec<_>>().join(" ")
}

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1.0, "drawn {actual}, Electron {expected}");
}

pub(super) fn sample() -> (TempDir, State) {
    let mut state = State::default();
    team_scene(&mut state);
    let ledger_dir = TempDir::new();
    let at = "2026-11-23T10:00:00.000Z";
    let run = "m_port_receipt";
    let event = |id: &str, sequence: u64, kind: &str, payload: serde_json::Value| {
        json!({
            "schemaVersion":24, "recordType":"mission.event", "occurredAt":at,
            "event": {"id":id, "sequence":sequence, "type":kind, "sourceAdapter":"codex", "occurredAt":at, "payload":payload}
        })
    };
    ledger_dir.write(run, &[
        json!({
            "schemaVersion":24, "recordType":"mission.created", "occurredAt":at,
            "metadata": {
                "missionId":run, "runId":"run_port", "prompt":"Read README", "runtime":"codex",
                "model":"gpt-6.1-sol","cliVersion":"0.153.0","createdAt":at,
                "sandbox":"read-only","mode":"ask","requestedRouteId":"codex:account-default",
                "resolvedRouteId":"codex-account:default","command":{"cwd":"/workspace/sample/"}
            }
        }),
        event("opened", 1, "run.started", json!({})),
        event("tool-start", 2, "tool.started", json!({"itemId":"read-1","name":"read","toolKind":"read","command":"README.md"})),
        event("tool-end", 3, "tool.completed", json!({"itemId":"read-1","name":"read","toolKind":"read","command":"README.md"})),
        event("ended", 4, "run.completed", json!({})),
    ]);
    let mut worker = ledger::Session::new(ledger_dir.0.clone(), run.into());
    let snapshot = worker.poll().expect("the local receipt");
    state.ledger = Some(LedgerPane {
        header: state.teammates[0].clone(),
        conversation: Conversation { conversation_id: Some(run.into()), turns: vec![] },
        items: snapshot.items.clone(),
        dir: ledger_dir.0.clone(),
        worker: Some(worker),
        snapshot,
        cold_tip: None,
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    (ledger_dir, state)
}

// case: is called what it is about, not "inspector" (0.361)
#[test]
fn the_activity_press_draws_a_chrome_aside_named_about_this_reply() {
    let mut state = State::default();
    team_scene(&mut state);
    let mut rt = view(state);
    assert!(rt.find("inspector-panel").is_none(), "closed before a press");
    click(&mut rt, "inspector-open");
    let items = rt.elements();
    let l = Look::new(true);
    let aside = node(&items, "inspector-panel");
    assert_eq!((aside.role, aside.label.as_deref()), ("complementary", Some("About this reply")));
    let said = items.iter().flat_map(|e| [&e.text, &e.label]).filter_map(|t| t.as_deref()).collect::<Vec<_>>().join(" ");
    assert!(!said.to_ascii_lowercase().contains("inspector"), "{said}");
    // shell.css:9320–9340, tokens.css:222,612: 344pt chrome, with left hairline and a 60pt header.
    near(aside.rect[2], 344.0);
    assert_eq!(aside.fill, l.c("bg-chrome"));
    assert_eq!(aside.border, l.c("border-hairline"));
    let head = node(&items, "inspector-head");
    near(head.rect[0] - aside.rect[0], 1.0);
    near(head.rect[2], 343.0);
    near(head.rect[3], 60.0);
    assert_eq!(head.border, l.c("border-hairline"));
    let title = node(&items, "inspector-title");
    near(title.rect[0] - head.rect[0], 14.0);
    assert_eq!(title.text.as_deref(), Some("About this reply"));
    assert!(words(&items).contains("What happened No events yet."));
}

#[test]
fn the_icon_closes_only_this_aside() {
    let (_dir, mut state) = sample();
    state.inspector_open = true;
    let mut rt = view(state);
    let items = rt.elements();
    let button = node(&items, "inspector-close");
    let icon = node(&items, "inspector-close-icon");
    assert_eq!((button.role, button.label.as_deref()), ("button", Some("Close About this reply")));
    assert_eq!((button.rect[2], button.rect[3], icon.rect[2], icon.rect[3]), (28.0, 28.0, 14.0, 14.0));
    assert_eq!(button.fill, Color::TRANSPARENT);
    assert!(button.text.is_none());
    click(&mut rt, "inspector-close");
    assert!(!rt.state.inspector_open);
    assert!(rt.find("inspector-panel").is_none());
    assert!(rt.find("inspector-open").is_some(), "the Activity control stays available");
    assert_eq!(rt.state.ledger.as_ref().unwrap().conversation.conversation_id.as_deref(), Some("m_port_receipt"));
}

#[test]
fn pressing_a_tab_keeps_only_its_selected_ink_and_opens_its_facts() {
    let (_dir, mut state) = sample();
    state.inspector_open = true;
    let mut rt = view(state);
    let items = rt.elements();
    let l = Look::new(true);
    let strip = node(&items, "inspector-tabs");
    assert_eq!((strip.role, strip.label.as_deref()), ("tablist", Some("About this reply")));
    let a = node(&items, Tab::Activity.key());
    let d = node(&items, Tab::Details.key());
    assert_eq!((a.fill, a.border, a.border_width), (l.c("bg-bubble-user"), l.c("border-card"), 1.0));
    assert_eq!((d.fill, d.border), (Color::TRANSPARENT, Color::TRANSPARENT));
    assert!(a.item_selected);
    assert!(!d.item_selected);
    assert_eq!((a.role, d.role), ("tab", "tab"));
    near(a.rect[0] - strip.rect[0], 12.0);
    near(a.rect[1] - strip.rect[1], 10.0);
    near(d.rect[0] - (a.rect[0] + a.rect[2]), 4.0);
    near(a.radius, 7.0);

    click(&mut rt, Tab::Details.key());
    let items = rt.elements();
    assert_eq!(rt.state.inspector_tab, Tab::Details);
    assert_eq!(node(&items, Tab::Details.key()).fill, l.c("bg-bubble-user"));
    assert_eq!(node(&items, Tab::Activity.key()).fill, Color::TRANSPARENT);
    let label = node(&items, "inspector-fact-Runtime");
    let value = node(&items, "inspector-value-Runtime");
    assert_eq!(label.text.as_deref(), Some("Runtime"));
    assert_eq!(value.text.as_deref(), Some("Codex 0.153.0"));
    // Inspector.tsx:199,203,205,207 gives the raw values, not their friendly display.
    for (key, expected) in [
        ("Runtime", "codex 0.153.0"), ("Model", "gpt-6.1-sol"),
        ("Account", "codex-account:default"), ("Run", "m_port_receipt"),
    ] {
        assert_eq!(node(&items, &format!("inspector-value-{key}")).help.as_deref(), Some(expected));
    }
    assert_eq!(label.text_color, Some(l.c("text-secondary")));
    assert_eq!(value.text_color, Some(l.c("text-secondary")));
    let widest = ["Runtime", "Model", "Account", "Run", "Sandbox", "Events", "Usage"]
        .into_iter().map(|text| rune::text::measure(text, &[], type_::FACT_LABEL, None).0).fold(0.0, f32::max);
    near(label.rect[2], widest);
    near(value.rect[0] - label.rect[0] - label.rect[2], 16.0);
}

#[test]
fn recorded_activity_runs_down_a_seven_point_gutter_instead_of_boxes() {
    let (_dir, mut state) = sample();
    state.inspector_open = true;
    let rt = view(state);
    let items = rt.elements();
    let l = Look::new(true);
    let rail = node(&items, "inspector-signal-rail");
    assert_eq!(rail.fill, Color::TRANSPARENT);
    let dots: Vec<_> = items.iter().filter(|el| el.key.as_deref() == Some("inspector-event-dot")).collect();
    assert!(dots.len() >= 2, "the ledger supplies its start and actual read");
    let first = dots[0];
    assert_eq!((first.rect[2], first.rect[3], first.radius), (7.0, 7.0, 3.5));
    // missionView.ts orders the latest event first. Finished is blue; the read and start are muted.
    assert_eq!(node(&items, "inspector-event-name").text.as_deref(), Some("Finished"));
    assert_eq!(first.fill, l.c("blue-text"));
    assert_eq!(dots[1].fill, l.c("text-muted"));
    assert!(words(&items).contains("Started on Codex CLI"), "missionView.ts:4632–4635,4737–4744");
    let event = node(&items, "inspector-event-name");
    let meta = node(&items, "inspector-event-meta");
    assert_eq!(event.text_color, Some(l.c("text-primary")));
    assert_eq!(meta.text_color, Some(l.c("text-muted")));
    near(event.rect[0] - (first.rect[0] + first.rect[2]), 10.0);
    let line = node(&items, "inspector-event-line");
    assert_eq!(line.fill, l.c("border-strong"));
    near(line.rect[2], 1.0);
    near(line.rect[1] + line.rect[3], dots[1].rect[1]);
}

#[test]
fn the_receipt_tab_holds_the_real_phase_and_ledger_readability() {
    let (_dir, mut state) = sample();
    state.inspector_open = true;
    let mut rt = view(state);
    click(&mut rt, Tab::Receipt.key());
    let items = rt.elements();
    let value = node(&items, "inspector-value-Ledger");
    assert_eq!(value.text.as_deref(), Some("record readable"));
    assert_eq!(value.text_color, Some(Look::new(true).c("green-text")));
    assert_eq!(node(&items, "inspector-value-Phase").text.as_deref(), Some("completed"));
    assert_eq!(node(&items, "inspector-value-Checkpoints").text.as_deref(), Some("none written"));
}

#[test]
fn an_unread_receipt_says_it_is_being_read_or_waiting_for_the_run() {
    let mut s = State::default();
    team_scene(&mut s);
    s.inspector_open = true;
    s.inspector_tab = Tab::Receipt;
    let mut rt = view(s);
    assert!(words(&rt.elements()).contains("Reading this run’s receipt from the ledger…"));
    assert!(!words(&rt.elements()).contains("No events yet."));
    rt.update(|s, _| s.opening_teammate = Some("codec".into()));
    rt.frame(0.05);
    assert!(words(&rt.elements()).contains("The receipt is written when this run finishes: its phase, checkpoints, event count and whether the ledger verifies."));
}
