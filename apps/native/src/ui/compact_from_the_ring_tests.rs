//! a-full-context-is-compacted-from-the-ring.test.tsx, the seven cases the engine's own tests left: the ring drawn
//! beside the box (`control`), pressed, and its menu read as a screen reader hears it; and after a compaction, the ring
//! drawn from the conversation the window reads off disk (`ledger::Session::poll`). Expected words are Electron's,
//! written out.
use super::*;
use serde_json::{Value, json};

fn node<'a>(tree: &'a Value, key: &str) -> Option<&'a Value> {
    if tree["key"] == key {
        return Some(tree);
    }
    tree["children"].as_array()?.iter().find_map(|c| node(c, key))
}

fn states(n: &Value) -> Vec<String> {
    n["states"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()).unwrap_or_default()
}

/// A Claude Code conversation at 164k of 200k, `compact` listed for `listed`.
fn conversation(listed: &str) -> State {
    let mut s = State::default();
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: Teammate { id: "tm_wren".into(), name: "Wren".into(), role: String::new(), runtime: Some("claude".into()), model: Some("haiku".into()),
            account: None, busy: false, runs_in: "ask".into(), folder: None },
        conversation: Conversation { conversation_id: Some("m".into()), turns: vec![] },
        items: vec![], dir: std::path::PathBuf::new(), worker: None,
        snapshot: ledger::Snapshot {
            tip: "m".into(),
            context: Some(locust_core::context_usage::Reading { used: 164_000, window: 200_000, percent: 82 }),
            ..Default::default()
        },
        due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
    });
    let compact = locust_core::runtime_commands::CommandInfo { name: "compact".into(), description: "Clear conversation history but keep a summary".into(), argument_hint: String::new() };
    s.runtime_commands.by_runtime.insert(listed.into(), vec![compact]);
    s
}

fn ring(s: State) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, |s, _| col().children(crate::context_ring::menu(s, &Palette::new(true))).children(crate::context_ring::control(s, &Palette::new(true))), (500.0, 900.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

// The same ring in the real composer footer, with the app's view.
fn window(mut s: State) -> rune::Runtime<State> {
    s.browser.initialized = true;
    let mut rt = rune::Runtime::new(s, crate::view, (1200.0, 900.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn press_ring(rt: &mut rune::Runtime<State>) {
    let (x, y) = rt.find("context-ring").expect("the ring is drawn");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

/// The words inside the open menu, top to bottom.
fn menu_words(rt: &rune::Runtime<State>) -> Vec<String> {
    let all = rt.elements();
    let menu = all.iter().find(|e| e.key.as_deref() == Some("context-ring-menu")).expect("the menu is open").rect;
    let inside = |r: [f32; 4]| r[0] >= menu[0] - 0.5 && r[1] >= menu[1] - 0.5 && r[0] + r[2] <= menu[0] + menu[2] + 0.5 && r[1] + r[3] <= menu[1] + menu[3] + 0.5;
    all.iter().filter(|e| !e.exiting && inside(e.rect)).filter_map(|e| e.text.clone()).collect()
}

fn element(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} is drawn"))
}

// case: opens under the reading, the way the hover says it, with what it does
#[test]
fn opens_under_the_reading_the_way_the_hover_says_it_with_what_it_does() {
    let mut s = conversation("claude");
    s.ledger.as_mut().unwrap().snapshot.cost = Some(locust_core::benchmark::RunCost { usd: Some(1.2), ..Default::default() });
    let mut rt = ring(s);
    press_ring(&mut rt);
    assert_eq!(element(&rt, "context-ring-menu").role, "menu");
    let words = menu_words(&rt);
    assert!(words.iter().any(|w| w == "Context: 164k of 200k used, 82%"), "{words:?}");
    assert!(words.iter().any(|w| w == "This conversation: $1.20"), "{words:?}");
    assert!(words.iter().any(|w| w == "Compact now"), "{words:?}");
    assert!(words.iter().any(|w| w == "Summarize the conversation so far, so the turns ahead have room. Claude Code also does this on its own when the context is full."), "{words:?}");
    let tree = rt.accessibility_json();
    assert!(!states(node(&tree, "compact-now").expect("in the tree")).iter().any(|s| s == "disabled"));
}

// case: shows the reason in place of what it does when it waits
#[test]
fn shows_the_reason_in_place_of_what_it_does_when_it_waits() {
    let mut s = conversation("claude");
    s.ledger.as_mut().unwrap().snapshot.running = true;
    // A message already waits behind the running turn, as the box queues one.
    s.queue_rows.push(composer::QueuedRow {
        id: "q1".into(), key: "m".into(), text: "Then run the tests".into(), origin: composer::Origin::Person, attachments: vec![],
        issue: None, restored: false, held: None, retry_at: None, wait_for: None, tries: None, cloud_runtime: None, cloud_after: None,
    });
    let mut rt = ring(s);
    press_ring(&mut rt);
    let words = menu_words(&rt);
    assert!(words.iter().any(|w| w == "A message is already waiting for this turn to end. Compact after it goes."), "{words:?}");
    assert!(!words.iter().any(|w| w.starts_with("This conversation:")), "{words:?}");
    let tree = rt.accessibility_json();
    assert!(states(node(&tree, "compact-now").expect("in the tree")).iter().any(|s| s == "disabled"));
    // Pressed anyway, it sends nothing and the menu stays.
    let (x, y) = rt.find("compact-now").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(rt.state.runtime_commands.ring_open);
    assert_eq!(rt.state.queue_rows.len(), 1);
}

// case: is a button that opens a menu when Compact now can be offered
#[test]
fn is_a_button_that_opens_a_menu_when_compact_now_can_be_offered() {
    let mut rt = window(conversation("claude"));
    let button = element(&rt, "context-ring");
    assert_eq!(button.role, "button");
    assert_eq!(button.expanded, Some(false));
    // Composer.tsx:2742–2750 gets the button's accessible name from the named 14px image.
    let tree = rt.accessibility_json();
    assert_eq!(node(&tree, "context-ring").unwrap()["name"], "Context: 164k of 200k used, 82%");
    assert_eq!(element(&rt, "context-ring-disc").rect[2..], [14.0, 14.0]);
    assert_eq!(element(&rt, "context-ring-disc").label.as_deref(), Some("Context: 164k of 200k used, 82%"));
    assert!(rt.find("context-ring-menu").is_none(), "shut until pressed");
    press_ring(&mut rt);
    assert!(rt.find("context-ring-menu").is_some(), "pressed, it opens its menu");
    assert_eq!(element(&rt, "context-ring").expanded, Some(true));
}

// case: is a button while a turn is still starting, before it has a route of its own
#[test]
fn is_a_button_while_a_turn_is_still_starting_before_it_has_a_route_of_its_own() {
    // The window has sent the message and the engine has not yet answered with the turn: no turn of its own yet, so the
    // ring reads the conversation's runtime from its teammate.
    let mut s = conversation("claude");
    s.opening_teammate = Some("tm_wren".into());
    assert!(crate::composer_wiring::turn_running(&s));
    let mut rt = window(s);
    assert_eq!(element(&rt, "context-ring").role, "button");
    press_ring(&mut rt);
    assert!(menu_words(&rt).iter().any(|w| w == "Compact when this turn ends"), "{:?}", menu_words(&rt));
}

// case: stays a picture where it cannot
#[test]
fn stays_a_picture_where_it_cannot() {
    let mut rt = window(conversation("codex"));
    let picture = element(&rt, "context-ring");
    assert_eq!(picture.role, "img");
    assert!(!picture.focusable, "no padded press target");
    assert_eq!(picture.rect[2..], [14.0, 14.0], "only Electron's 14px SVG footprint");
    assert_eq!(element(&rt, "context-ring").label.as_deref(), Some("Context: 164k of 200k used, 82%"));
    press_ring(&mut rt);
    assert!(rt.find("context-ring-menu").is_none(), "pressing a picture opens nothing");
}

// ---- after a compaction: the conversation as the window reads it off disk.

struct Dir(std::path::PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn turn_file(dir: &std::path::Path, id: &str, parent: Option<&str>, events: &[(&str, Value)]) {
    let mut metadata = json!({"missionId": id, "prompt": "Go on", "runtime": "claude", "model": "haiku", "createdAt": "2026-10-19T06:00:00Z"});
    if let Some(parent) = parent {
        metadata["continuesFrom"] = json!({"missionId": parent});
    }
    let mut lines = vec![json!({"schemaVersion": 27, "recordType": "mission.created", "metadata": metadata})];
    for (n, (kind, payload)) in events.iter().enumerate() {
        lines.push(json!({"schemaVersion": 27, "recordType": "mission.event", "event": {"id": format!("{id}-{n}"), "sequence": n + 1, "occurredAt": "2026-10-19T06:00:00.000Z", "sourceAdapter": "claude", "type": kind, "payload": payload}}));
    }
    std::fs::write(dir.join(format!("{id}.jsonl")), lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
}

fn reported(used: u64) -> (&'static str, Value) {
    ("run.completed", json!({"usage": {"contextTokens": used, "contextWindow": 200_000}, "process": {}}))
}

fn compacted() -> Vec<(&'static str, Value)> {
    vec![
        ("adapter.diagnostic", json!({"code": "claude.context_compacted", "level": "info", "terminal": false, "message": "Claude Code summarized the conversation so far, as asked, and carries on from the summary."})),
        ("run.completed", json!({"usage": {"inputTokens": 10, "outputTokens": 400}, "process": {}})),
    ]
}

/// The conversation up to `tip`, read as the window reads it, and the ring's reading drawn from it (none when no ring);
/// what the conversation cost, which the ring says after a dash, left off.
fn ring_after(dir: &Dir, tip: &str) -> Option<String> {
    let mut worker = ledger::Session::new(dir.0.clone(), tip.into());
    let snapshot = worker.poll().unwrap();
    let mut s = conversation("claude");
    let pane = s.ledger.as_mut().unwrap();
    pane.conversation.conversation_id = Some(tip.into());
    pane.snapshot = snapshot;
    let rt = ring(s);
    rt.find("context-ring")?;
    let tree = rt.accessibility_json();
    node(&tree, "context-ring")?["name"].as_str().map(|t| t.split(" — ").next().unwrap_or_default().to_owned())
}

fn dir() -> Dir {
    let dir = Dir(std::env::temp_dir().join(format!("locust-compact-ring-{}-{}", std::process::id(), locust_core::invariants::unique_nanos())));
    std::fs::create_dir_all(&dir.0).unwrap();
    dir
}

// case: the ring no longer reads the conversation as it was before
#[test]
fn the_ring_no_longer_reads_the_conversation_as_it_was_before() {
    let dir = dir();
    turn_file(&dir.0, "m1", None, &[reported(164_000)]);
    assert_eq!(ring_after(&dir, "m1").as_deref(), Some("Context: 164k of 200k used, 82%"));
    // Compacted in the turn on screen.
    turn_file(&dir.0, "m2", Some("m1"), &compacted());
    assert_eq!(ring_after(&dir, "m2"), None);
    // Compacted in an earlier turn, and the turn on screen has reported nothing yet.
    turn_file(&dir.0, "m3", Some("m2"), &[]);
    assert_eq!(ring_after(&dir, "m3"), None);
}

// case: and reads again from the next turn that reports
#[test]
fn and_reads_again_from_the_next_turn_that_reports() {
    let dir = dir();
    turn_file(&dir.0, "m1", None, &[reported(164_000)]);
    turn_file(&dir.0, "m2", Some("m1"), &compacted());
    turn_file(&dir.0, "m3", Some("m2"), &[reported(18_000)]);
    assert_eq!(ring_after(&dir, "m3").as_deref(), Some("Context: 18k of 200k used, 9%"));
}

// case: Electron main c29efbfd1 missionView.ts:3900–3906,3932–3938; Thread.tsx:595–601; ThreadItems.tsx:1484–1489.
#[test]
fn a_compaction_is_one_ruled_notice_in_the_mounted_thread() {
    // Check both the live turn and the completed one. Once completed the
    // general final-turn fallback can otherwise hide a missed live receipt.
    for completed in [false, true] {
        assert_compaction_notice(completed);
    }
}

fn assert_compaction_notice(completed: bool) {
    let dir = dir();
    let mut events = compacted();
    if !completed {
        events.pop();
    }
    let said = events[0].1["message"].as_str().unwrap().to_owned();
    events.insert(1, events[0].clone());
    turn_file(&dir.0, "m", None, &events);
    let snapshot = ledger::Session::new(dir.0.clone(), "m".into()).poll().unwrap();
    let mut s = conversation("claude");
    let pane = s.ledger.as_mut().unwrap();
    pane.items = snapshot.items.clone();
    pane.snapshot = snapshot;
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    let mut rt = window(s);
    for _ in 0..8 { rt.frame(0.1); }
    let all = rt.elements();
    let notices = all.iter().filter(|el| !el.exiting && el.text.as_deref() == Some(&said)).collect::<Vec<_>>();
    assert_eq!(notices.len(), 1, "Electron shows the compaction sentence once in its own turn: projected {:?}; mounted {:?}",
        rt.state.ledger.as_ref().unwrap().items, notices.iter().map(|el| (&el.path, el.parent)).collect::<Vec<_>>());
    let notice = notices[0];
    let row = notice.parent.expect("the sentence is in a diagnostic row");
    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    let rule = CSS.split_once("\n.lc-diagnostic {").unwrap().1.split('}').next().unwrap();
    let edge = rule.split_once("border-left: ").unwrap().1.split("px").next().unwrap().parse::<f32>().unwrap();
    assert_eq!(all[row].border_width, edge, "the compaction is a ruled notice, not plain text");
    assert_eq!(all[row].border, crate::look::tokens(true).color("border-card"));
    let component = include_str!("../../../desktop/src/renderer/src/components/ThreadItems.tsx");
    let shield = component.split_once("export function DiagnosticLine(").unwrap().1
        .split_once("<Icon name=\"shield\" size={").unwrap().1.split('}').next().unwrap().parse::<f32>().unwrap();
    assert!(all.iter().any(|el| el.parent == Some(row) && el.rect[2..] == [shield, shield]),
        "Electron puts a shield beside the compaction sentence");
    assert_eq!(notice.text_color, Some(crate::look::tokens(true).color("text-muted")));
}

#[test]
fn job231_d_context_menu_caps_at_sixty_percent_of_a_short_window() {
    let mut s=conversation("claude");
    s.runtime_commands.ring_open=true;
    s.runtime_commands.breakdown=Some(locust_core::claude_context::ClaudeContextBreakdown {
        used:164_000,window:200_000,categories:(0..12).map(|i|locust_core::claude_context::ContextCategory{name:format!("Category {i}"),tokens:1000}).collect()
    });
    s.runtime_commands.breakdown_for=Some("m".into());
    let mut rt=rune::Runtime::new(s,|s,_|col().key("app-window").w_full().h_full().children(crate::context_ring::menu(s,&Palette::new(true))),
        (500.0,240.0),rune::Env::new(true,1.0));
    rt.frame(0.0);rt.settle_all();rt.frame(1.0);
    let menu=element(&rt,"context-ring-menu");
    assert!(menu.target[3]<=144.0+0.5,"{:?}",menu.target);
}
