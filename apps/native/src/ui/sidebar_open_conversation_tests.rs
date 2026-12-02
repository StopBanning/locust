//! Open and starting conversation rows in the sidebar (`App.tsx:8263-8362`, `status.ts:1528-1533` `listedAsMission`,
//! `shell.css:19913-19941` `.lc-conv` / `.lc-conv.is-active` at `3f8b2e0b2`): a conversation appears highlighted in the
//! sidebar the moment its first message is sent (not only after it finishes), stays listed while open before `recent`
//! refreshes, deduplicates once `recent` lists it, and drops if a send was refused before receiving an id.
use super::*;
use rune::{Env, FontSmoothing, Key, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn rule(selector: &str) -> &'static str {
    let at = SHELL_CSS
        .rfind(&format!("\n{selector} {{"))
        .unwrap_or_else(|| panic!("shell.css has no {selector}"));
    let rest = &SHELL_CSS[at..];
    &rest[..rest.find('}').expect("closed rule")]
}

fn decl<'a>(rule: &'a str, name: &str) -> &'a str {
    rule.lines()
        .map(str::trim)
        .filter_map(|l| l.strip_prefix(&format!("{name}:")))
        .last()
        .unwrap_or_else(|| panic!("no {name} in {rule}"))
        .trim()
        .trim_end_matches(';')
}

fn token_px(name: &str) -> f32 {
    let at = TOKENS_CSS
        .find(&format!("--lc-{name}:"))
        .unwrap_or_else(|| panic!("tokens.css has no {name}"));
    let rest = &TOKENS_CSS[at + name.len() + 6..];
    rest[..rest.find(';').expect(";")]
        .trim()
        .trim_end_matches("px")
        .parse()
        .unwrap()
}

fn draw_window(s: State, smoothing: FontSmoothing) -> Runtime<State> {
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    rt.set_font_smoothing(smoothing);
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

// case: keeps a run that has a mission id, settled or not
#[test]
fn keeps_a_run_that_has_a_mission_id_settled_or_not() {
    assert!(listed_as_mission(Some("mission_1"), false));
    assert!(listed_as_mission(Some("mission_1"), true));
    let mut s = State::default();
    ledger_scene(&mut s, false, false);
    s.demo = false;
    if let Some(pane) = s.ledger.as_mut() {
        pane.items = vec![ledger::Item::User("Settled open conversation".into())];
        pane.snapshot.items = pane.items.clone();
    }
    let rows = recent_as_missions(&s);
    assert_eq!(rows.len(), 5, "the 4 recent rows plus the settled open conversation");
    let open = rows.iter().find(|r| r.mission_id == "synthetic-ledger").expect("open row listed");
    assert_eq!(open.title, "Settled open conversation");
    assert_eq!(open.phase, "completed");
}

// case: keeps a run that is still starting, because that is how a teammate reads as working
#[test]
fn keeps_a_run_that_is_still_starting_because_that_is_how_a_teammate_reads_as_working() {
    assert!(listed_as_mission(None, true));
    let mut s = State::default();
    empty_scene(&mut s);
    s.flight = Some(Flight {
        teammate_id: "codec".into(),
        conversation_id: None,
        header: Some(s.teammates[0].clone()),
        after_tip: None,
        message: Some("Start a fresh check".into()),
    });
    let rows = recent_as_missions(&s);
    assert_eq!(rows.len(), 5, "the 4 recent rows plus the starting conversation");
    assert_eq!(rows[0].mission_id, "pending:codec", "starting row sorts first");
    assert_eq!(rows[0].title, "Start a fresh check");
    assert_eq!(rows[0].phase, "running");
    assert_eq!(rows[0].owner_id.as_deref(), Some("codec"));
}

// case: drops a refused send, which settled without ever being given a mission id
#[test]
fn drops_a_refused_send_which_settled_without_ever_being_given_a_mission_id() {
    assert!(!listed_as_mission(None, false));
    let mut s = State::default();
    empty_scene(&mut s);
    // Refused send: settled without a mission id (flight has no id and no active message/send).
    s.flight = Some(Flight {
        teammate_id: "codec".into(),
        conversation_id: None,
        header: Some(s.teammates[0].clone()),
        after_tip: None,
        message: None,
    });
    let rows = recent_as_missions(&s);
    assert_eq!(rows.len(), 4, "a refused send without an id must not appear in the sidebar");
    assert!(!rows.iter().any(|r| r.mission_id.starts_with("pending:")));
}

#[test]
fn a_conversation_appears_in_the_sidebar_the_moment_its_first_message_is_sent() {
    let conv_rule = rule(".lc-conv");
    let active_rule = rule(".lc-conv.is-active");
    let expected_h: f32 = decl(conv_rule, "height").trim_end_matches("px").parse().unwrap();
    assert_eq!(decl(conv_rule, "border-radius"), "var(--lc-radius-control)");
    let expected_radius = token_px("radius-control");
    assert_eq!(decl(active_rule, "background"), "var(--lc-bg-selected)");
    let expected_bg = crate::look::controls::Look::new(true).c("bg-selected");

    for smoothing in [FontSmoothing::Off, FontSmoothing::On] {
        let mut s = State::default();
        empty_scene(&mut s);
        s.demo = false;
        s.sending = rune::Latest::default().debounce(std::time::Duration::from_secs(60));
        s.engine = Some(Kind::Native);
        s.selected_ready = true;
        s.route_can_run = true;
        s.nothing_installed = false;
        // Clear any existing running rows so we prove the brand-new send alone drives shimmer.
        for row in &mut s.recent {
            row.state = "completed".into();
        }
        let mut rt = draw_window(s, smoothing);
        assert_eq!(recent_as_missions(&rt.state).len(), 4, "four rows before sending");
        assert!(!shimmering(&rt.state), "nothing shimmers before sending");

        // Send the first message of a new conversation through the composer (no turn has finished yet).
        let (cx, cy) = rt.find("composer").expect("composer input");
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.paste("Audit the sidebar row immediately.");
        rt.frame(0.016);
        rt.key(Key::Enter.into());
        rt.frame(0.016);
        rt.frame(0.016);

        assert!(rt.state.flight.is_some(), "send is in flight");
        assert_eq!(recent_as_missions(&rt.state).len(), 5, "the new conversation is listed at once");
        assert!(shimmering(&rt.state), "the newly sent row shimmers immediately");

        let els: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
        let row = els
            .iter()
            .find(|e| e.key.as_deref() == Some("recent-pending:codec"))
            .expect("starting row drawn in the sidebar");
        assert_eq!(row.rect[3], expected_h, "height matches shell.css .lc-conv");
        assert_eq!(row.radius, expected_radius, "radius matches shell.css .lc-conv");
        assert_eq!(row.fill, expected_bg, "open starting row is highlighted with --lc-bg-selected");

        let title = els
            .iter()
            .find(|e| e.key.as_deref() == Some("conversation-title-pending:codec"))
            .expect("title drawn on the starting row");
        assert!(title.rect[2] > 0.0 && title.rect[3] > 0.0, "title measured in {smoothing:?}: {:?}", title.rect);
        assert!(
            title.text.as_deref() == Some("Audit the sidebar row immediately.")
                || title.label.as_deref() == Some("Audit the sidebar row immediately."),
            "title carries the sent prompt: {title:?}"
        );

        // Listed FIRST, above sample-1.
        let sample_1 = els
            .iter()
            .find(|e| e.key.as_deref() == Some("recent-sample-1"))
            .expect("sample-1 row");
        assert!(row.rect[1] < sample_1.rect[1], "starting row stands above older rows: {:?} vs {:?}", row.rect, sample_1.rect);

        // Cancel the background job cleanly so nothing leaks.
        rt.state.sending.cancel();
    }
}

#[test]
fn open_ledger_row_deduplicates_once_recent_contains_it() {
    let mut s = State::default();
    ledger_scene(&mut s, true, false);
    if let Some(pane) = s.ledger.as_mut() {
        pane.items = vec![ledger::Item::User("Inspect this synthetic fixture.".into())];
        pane.snapshot.items = pane.items.clone();
    }
    assert_eq!(recent_as_missions(&s).len(), 5, "listed while absent from s.recent");
    s.recent.push(ConversationRow {
        id: "synthetic-ledger".into(),
        teammate: "Codec".into(),
        title: "Inspect this synthetic fixture.".into(),
        started_by: "native".into(),
        state: "running".into(),
        updated: "2026-11-08T21:25:00.000Z".into(),
    });
    let rows = recent_as_missions(&s);
    assert_eq!(rows.len(), 5, "never duplicated once s.recent carries the mission id");
    assert_eq!(rows.iter().filter(|r| r.mission_id == "synthetic-ledger").count(), 1);
}

// case: an open or starting conversation sorts above the newest row in `s.recent` (`conversationList.ts:45-47, 61-69, 78-80`, `Sidebar.tsx:554`, `App.tsx:8348`)
#[test]
fn open_or_starting_conversation_sorts_above_the_newest_recent_row() {
    // 1. Starting conversation vs. a running row that already holds the newest timestamp in `s.recent`.
    let make_starting = || {
        let mut s = State::default();
        empty_scene(&mut s);
        s.recent[0].state = "running".into(); // sample-1 has the newest updated timestamp (2026-11-08T21:23:37.380Z).
        s.flight = Some(Flight {
            teammate_id: "codec".into(),
            conversation_id: None,
            header: Some(s.teammates[0].clone()),
            after_tip: None,
            message: Some("Brand new starting turn".into()),
        });
        s
    };
    let rows = recent_as_missions(&make_starting());
    assert_eq!(rows[0].mission_id, "pending:codec", "starting row must sort above the newest running recent row");
    assert_eq!(rows[1].mission_id, "sample-1", "newest running recent row follows right below it");
    for smoothing in [FontSmoothing::Off, FontSmoothing::On] {
        let rt = draw_window(make_starting(), smoothing);
        let els: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
        let pending = els
            .iter()
            .find(|e| e.key.as_deref() == Some("recent-pending:codec"))
            .expect("starting row drawn");
        let newest = els
            .iter()
            .find(|e| e.key.as_deref() == Some("recent-sample-1"))
            .expect("newest running recent row drawn");
        assert!(
            pending.rect[1] < newest.rect[1],
            "starting row draws above newest running recent row ({smoothing:?}): {:?} vs {:?}",
            pending.rect,
            newest.rect
        );
    }

    // 2. Settled open conversation with no own timestamp yet vs. newest completed row in `s.recent`.
    let mut settled = State::default();
    ledger_scene(&mut settled, false, false);
    settled.demo = false;
    for row in &mut settled.recent {
        row.state = "completed".into();
    }
    if let Some(pane) = settled.ledger.as_mut() {
        pane.snapshot.timings.clear();
        pane.snapshot.turn_metas.clear();
        pane.snapshot.live = None;
        pane.items = vec![ledger::Item::User("Settled open conversation".into())];
        pane.snapshot.items = pane.items.clone();
    }
    let rows = recent_as_missions(&settled);
    assert_eq!(rows[0].mission_id, "synthetic-ledger", "open conversation sorts above the newest recent row");
    assert_eq!(rows[1].mission_id, "sample-1");
}

// case: drops a settled run whose mission id is empty (`listedAsMission`, `status.ts:1528-1533`)
#[test]
fn drops_a_settled_run_with_an_empty_mission_id() {
    assert!(!listed_as_mission(Some(""), false), "empty mission id on a settled run must not be listed");
    assert!(listed_as_mission(Some(""), true), "an active run with an empty mission id stays listed while starting");
    let mut s = State::default();
    ledger_scene(&mut s, false, false);
    s.demo = false;
    if let Some(pane) = s.ledger.as_mut() {
        pane.snapshot.tip.clear();
        pane.conversation.conversation_id = Some(String::new());
        pane.snapshot.turn_metas.clear();
    }
    let rows = recent_as_missions(&s);
    assert_eq!(rows.len(), 4, "settled open pane with empty mission id is not listed");
}
