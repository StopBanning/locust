//! Opening a conversation swaps the thread at once (App.tsx `openLedgerRow` / `onSelectTeammate`: React replaces the
//! thread's items in one render, with no transition). Rune fades every element it mounts or removes in an animated
//! change, so an opening that does not settle its commit drew the conversation left behind under the one opened, and
//! two model names over each other in the message box, for a fifth of a second (seen 18 Dec on exec 3cd29e85e).
use super::*;

fn listed(s: &mut State, id: &str, title: &str) -> ConversationRow {
    s.ledger_summaries.insert(
        id.into(),
        ledger::Summary {
            mission_id: id.into(),
            title: title.into(),
            runtime: "codex".into(),
            model: "gpt-5".into(),
            created_at: "2026-12-18T00:00:00Z".into(),
            updated: "2026-12-18T00:00:00Z".into(),
            ..Default::default()
        },
    );
    ConversationRow {
        id: id.into(),
        teammate: "Codex".into(),
        title: title.into(),
        started_by: "ledger".into(),
        state: "completed".into(),
        updated: "2026-12-18T00:00:00Z".into(),
    }
}

// case: App.tsx openLedgerRow — a listed conversation replaces the thread in one render
#[test]
fn opening_a_listed_conversation_lands_at_once() {
    let mut s = State::default();
    team_scene(&mut s);
    s.demo = false;
    let row = listed(&mut s, "mission-a", "First");
    let mut tx = Tx::default();
    open_recent(&mut s, row, &mut tx);
    assert!(tx.settles(), "opening a listed conversation must not fade the one left behind under it");
}

// case: App.tsx onSelectTeammate — a teammate's conversation replaces the screen in one render
#[test]
fn opening_a_teammates_conversation_lands_at_once() {
    let mut s = State::default();
    team_scene(&mut s);
    s.demo = false;
    let mut tx = Tx::default();
    select_teammate(&mut s, "codec", &mut tx);
    assert!(tx.settles(), "choosing a teammate must not fade the screen left behind under theirs");
}

// case: App.tsx followRouteOf — the mode menu of the conversation left behind does not stay open over the next one
#[test]
fn opening_a_listed_conversation_closes_the_mode_menu() {
    let mut s = State::default();
    team_scene(&mut s);
    s.demo = false;
    s.mode_menu = true;
    let row = listed(&mut s, "mission-b", "Second");
    open_recent(&mut s, row, &mut Tx::default());
    assert!(!s.mode_menu, "the mode menu stayed open over the conversation just opened");
}

// case: JumpToBottom.tsx — the way back down belongs to the thread it sits in, not to the one left behind
#[test]
fn opening_another_conversation_does_not_carry_the_way_back_down() {
    let mut s = State::default();
    team_scene(&mut s);
    s.demo = false;
    let first = listed(&mut s, "mission-c", "Scrolled up");
    open_recent(&mut s, first, &mut Tx::default());
    s.thread_away = true;
    let second = listed(&mut s, "mission-d", "Short");
    open_recent(&mut s, second, &mut Tx::default());
    assert!(!s.thread_away, "the jump-to-bottom button followed the person into a conversation they never scrolled");
}

// Thread.tsx:1630–1638 and useFollowBottom.ts:92: a changed conversation
// jumps to the new conversation's last words, without keeping the scroll
// position of the old conversation or animating its way down.
#[test]
fn job207_switching_a_scrolled_conversation_shows_the_newest_words_on_the_first_frame() {
    let mut s = State::default();
    crate::scenes::thread_busy_164_scene::dark(&mut s);
    let row = listed(&mut s, "mission-job207-second", "Another history");
    let header = recent_header(&s, &s.ledger_summaries[&row.id], None);
    let items = (0..30).flat_map(|n| [
        ledger::Item::User(format!("New history question {n}.")),
        ledger::Item::Assistant { item_id: format!("new-history-{n}"), text: (0..5).map(|k| format!("New answer {n}, paragraph {k}.")).collect::<Vec<_>>().join("\n\n"), r#final: true },
    ]).chain(std::iter::once(ledger::Item::User("Newest words in the other history.".into()))).collect::<Vec<_>>();
    s.parked_ledgers.push(LedgerPane {
        cold_tip: None, header,
        conversation: Conversation { conversation_id: Some(row.id.clone()), turns: Vec::new() },
        items, dir: std::path::PathBuf::new(), worker: None,
        snapshot: ledger::Snapshot::default(),
        due: f64::INFINITY, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
    });
    s.recent.insert(0, row);
    let mut rt = Box::new(rune::Runtime::with_text(
        s, crate::view, (1219.0, 800.0), rune::Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES),
    ));
    let element = |rt: &rune::Runtime<State>, key: &str| {
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect(key)
    };
    for _ in 0..20 { rt.frame(0.016); }
    let view = element(&rt, "messages").rect;
    rt.wheel(view[0] + view[2] / 2.0, view[1] + view[3] / 2.0, 100000.0);
    // The actual thread's wheel soft-stop travels to its edge; wait for
    // this user gesture, not for the first frame of the subsequent switch.
    for _ in 0..80 { rt.frame(0.016); }
    let first = element(&rt, "mission_j164_1/ledger-item-0-person-bubble");
    assert!(first.visible[3] > 0.0, "the reader really is at the top before switching: {:?}", first.rect);
    let (x, y) = rt.find("recent-mission-job207-second").expect("the other conversation's sidebar row");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    let view = element(&rt, "messages").rect;
    let newest = element(&rt, "mission-job207-second/ledger-item-60-person-bubble");
    assert!(newest.rect[1] >= view[1] && newest.rect[1] + newest.rect[3] <= view[1] + view[3] + 1.0
        && newest.visible[3] >= newest.rect[3] - 1.0, "the new history's last words must be wholly visible on the first frame: {:?} {view:?}", newest.rect);
}
