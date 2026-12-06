//! Electron pins the ring's words and interactions in a-full-context-is-compacted-from-the-ring.test.tsx
//! and the-context-menu-shows-what-fills-it.test.tsx. These separate checks cover CSS and the live press guard.
use super::*;

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn rule(selector: &str) -> &str {
    let prefix = format!("\n{selector} {{");
    CSS.rsplit_once(&prefix).unwrap_or_else(|| panic!("missing {selector} in Electron CSS")).1.split('}').next().unwrap()
}

fn declaration<'a>(body: &'a str, property: &str) -> &'a str {
    body.split(';').find_map(|part| {
        let (name, value) = part.trim().split_once(':')?;
        (name.trim() == property).then(|| value.trim())
    }).unwrap_or_else(|| panic!("missing {property} in {body}"))
}

fn px(s: &str) -> f32 {
    s.trim_end_matches("px").parse().unwrap()
}

fn dark(name: &str) -> Color {
    let (dark, _) = TOKENS.split_once(":root[data-theme='light']").unwrap();
    let token = format!("--lc-{name}:");
    let value = dark.lines().find_map(|l| l.trim().strip_prefix(&token)).unwrap();
    crate::look::parse_color(value.trim().trim_end_matches(';')).unwrap()
}

fn with_context(running: bool) -> State {
    let mut s = State::default();
    s.browser.initialized = true;
    s.appearance = Some(true);
    if crate::pages::is(&s, crate::pages::Page::Home) {
        crate::pages::show(&mut s, crate::pages::Page::Conversation);
    }
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: Teammate {
            id: "wren".into(), name: "Wren".into(), role: String::new(), runtime: Some("claude".into()),
            model: Some("haiku".into()), account: None, busy: false, runs_in: "ask".into(), folder: None,
        },
        conversation: Conversation { conversation_id: Some("m".into()), turns: vec![] },
        items: vec![], dir: Default::default(), worker: None,
        snapshot: ledger::Snapshot {
            tip: "m".into(), running,
            context: Some(locust_core::context_usage::Reading { used: 164_000, window: 200_000, percent: 82 }),
            cost: Some(locust_core::benchmark::RunCost { usd: Some(1.2), ..Default::default() }),
            ..Default::default()
        },
        due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
    });
    s.runtime_commands.by_runtime.insert("claude".into(), vec![locust_core::runtime_commands::CommandInfo {
        name: "compact".into(), description: String::new(), argument_hint: String::new(),
    }]);
    s
}

fn window(s: State) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, crate::view, (1200.0, 900.0), rune::Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut rune::Runtime<State>) {
    for _ in 0..25 {
        rt.frame(0.016);
    }
}

fn part(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect(key)
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).expect(key);
    assert!(rt.element_at(x, y).is_some_and(|hit| hit.path().contains(key)), "hit the real {key}");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

// Composer.tsx:2742–2750 mounts the ring below the box. The later footer rules in
// shell.css:25141–25161 override the earlier :9110 and :9183–9195 button rules.
#[test]
fn a_pressable_ring_uses_the_under_box_seat_and_hover_wash() {
    let mut rt = window(with_context(false));
    let button = part(&rt, "context-ring");
    let disc = part(&rt, "context-ring-track");
    let footer = rule(".lc-composer__under .lc-contextring__button");
    let pad: Vec<_> = declaration(footer, "padding").split_whitespace().map(px).collect();
    let min_h = px(declaration(footer, "min-height"));
    assert_eq!(button.rect[2..], [disc.rect[2] + 2.0 * pad[1], (disc.rect[3] + 2.0 * pad[0]).max(min_h)]);
    assert!(button.focusable);
    assert_eq!(button.radius, px(declaration(footer, "border-radius")));
    assert_eq!(button.fill, Color::TRANSPARENT);
    let (x, y) = rt.find("context-ring").unwrap();
    rt.pointer_move(x, y);
    settle(&mut rt);
    let hover = rule(".lc-composer__under .lc-contextring__button:hover:not(:disabled)");
    let token = declaration(hover, "background").strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap();
    // ElementInfo.fill is the underlying fill. Rune paints hover as a separate instance.
    let button = part(&rt, "context-ring");
    assert!(button.hover > 0.99);
    let expected = dark(token).a;
    assert!(rt.instances.iter().any(|instance| {
        instance.rect.iter().zip(button.rect).all(|(a, b)| (*a - b).abs() < 0.6)
            && (instance.fill[3] - expected).abs() < 0.001
    }), "the drawn hover layer uses Electron's hover surface");
}

// No Electron geometry test. shell.css:9202–9217,13389–13453,18270–18275; ContextRing.tsx:114–143.
#[test]
fn the_open_menu_draws_the_ruled_reading_and_the_collapse_action() {
    let mut rt = window(with_context(false));
    press(&mut rt, "context-ring");
    let menu = part(&rt, "context-ring-menu");
    let head = part(&rt, "context-menu-head");
    let reading = part(&rt, "context-menu-reading");
    let cost = part(&rt, "context-menu-cost");
    let item = part(&rt, "compact-now");
    let icon = part(&rt, "compact-icon");
    assert_eq!(menu.rect[2], px(declaration(rule(".lc-menu--right"), "width")));
    assert_eq!(menu.radius, px(declaration(rule(".lc-menu"), "border-radius")));
    assert_eq!(menu.fill, dark("bg-raised-2"));
    assert_eq!(menu.border, dark("border-strong"));
    assert_eq!(head.border, dark("border-hairline"));
    assert_eq!(reading.text_color, Some(dark("text-primary")));
    assert_eq!(cost.text_color, Some(dark("text-muted")));
    assert!(cost.rect[1] > reading.rect[1]);
    assert_eq!(item.role, "menuitem");
    assert_eq!(icon.rect[2..], [14.0, 14.0]);
    assert!((icon.rect[0] - item.rect[0] - 12.0).abs() < 0.1);
    assert!((icon.rect[1] - item.rect[1] - 12.0).abs() < 0.1);
    assert_eq!(part(&rt, "compact-detail").text_color, Some(dark("text-muted")));
}

// No Electron geometry test. ContextRing.tsx:120–128; shell.css:25024–25032.
#[test]
fn context_estimates_keep_their_figure_ink_and_free_space_fades() {
    let mut s = with_context(false);
    s.runtime_commands.breakdown = Some(locust_core::claude_context::ClaudeContextBreakdown {
        categories: vec![
            locust_core::claude_context::ContextCategory::new("Messages", 24_500),
            locust_core::claude_context::ContextCategory::new("Free space", 175_500),
        ],
        used: 24_500,
        window: 200_000,
    });
    let mut rt = window(s);
    press(&mut rt, "context-ring");
    let group = part(&rt, "context-breakdown");
    let name = part(&rt, "context-category-0");
    let count = part(&rt, "context-count-0");
    let track = part(&rt, "context-track-0");
    let used = part(&rt, "context-fill-0");
    let free = part(&rt, "context-fill-1");
    assert_eq!(name.text.as_deref(), Some("Messages"));
    assert_eq!(count.text.as_deref(), Some("24.5k"));
    assert_eq!(name.text_color, Some(dark("text-primary")));
    assert_eq!(count.text_color, Some(dark("text-muted")));
    assert_eq!(group.border, dark("border-control"));
    assert_eq!(track.rect[3], px(declaration(rule(".lc-contextbreakdown__track"), "height")));
    assert_eq!(track.fill, dark("hover-surface"));
    assert_eq!(used.fill, dark("contextring-fill"));
    assert_eq!(free.fill, dark("text-muted"));
    assert!((free.opacity - 0.4).abs() < 0.01);
}

// case: waits in line behind a running turn, as a message sent then does (Orca does the same)
#[test]
fn compact_waits_in_line_behind_a_running_turn() {
    let mut rt = window(with_context(true));
    press(&mut rt, "context-ring");
    assert_eq!(part(&rt, "compact-name").text.as_deref(), Some("Compact when this turn ends"));
    assert_eq!(part(&rt, "compact-detail").text.as_deref(),
        Some("Waits until Claude Code finishes this turn, then summarizes the conversation so far."));
    assert!(part(&rt, "compact-now").focusable);
    // The demo store is intentionally in-memory, so this tests the real queue path without disk or an agent.
    rt.state.demo = true;
    press(&mut rt, "compact-now");
    assert!(!rt.state.runtime_commands.ring_open);
    assert_eq!(rt.state.queue_rows.len(), 1);
    assert_eq!(rt.state.queue_rows[0].text, "/compact");
}

// No Electron stale-press test. ContextRing.tsx:131 disables this press; Composer.tsx:2729–2734 queues only a live offer.
#[test]
fn compact_refuses_a_press_when_a_message_beats_it_to_the_queue() {
    let mut rt = window(with_context(true));
    press(&mut rt, "context-ring");
    let (x, y) = rt.find("compact-now").unwrap();
    rt.pointer_down(x, y);
    // Change state after pointer-down, before a frame can disable the old item.
    rt.state.queue_rows.push(composer::QueuedRow {
        id: "q1".into(), key: "m".into(), text: "Already waiting".into(), origin: composer::Origin::Person, attachments: vec![],
        issue: None, restored: false, held: None, retry_at: None, tries: None,
    });
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(rt.state.runtime_commands.ring_open, "the stale press is refused, not dispatched");
    assert_eq!(rt.state.queue_rows.len(), 1);
    assert_eq!(rt.state.queue_rows[0].text, "Already waiting");
}
