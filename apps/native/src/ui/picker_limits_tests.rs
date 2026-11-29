use super::*;
use locust_core::engine::{Model, Models};
use rune::{Env, Runtime};

const TARGET: &str = "tm_agy";
const MODEL: &str = "gemini-3.8-flash";
const AGY_ROW: &str = "model-antigravity-gemini-3.8-flash";
const CODEX_ROW: &str = "model-codex-gpt-6.1-sol";
const NO_TIME: &str = "weekly limit reached, resets 01:48";
const OUT: &str = "Antigravity's quota is used up · resets 2026-11-22T05:28:22Z";

fn ms(at: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(at).unwrap().timestamp_millis()
}

fn open(why: &str) -> Runtime<State> {
    let mut s = State::default();
    s.model_menu = Some(TARGET.into());
    s.teammates.push(Teammate {
        id: TARGET.into(), name: "Scout".into(), role: "Code".into(), runtime: Some("antigravity".into()),
        model: Some(MODEL.into()), account: None, busy: false, runs_in: "ask".into(), folder: None,
    });
    s.selected = 0;
    s.conversations.insert(TARGET.into(), Conversation::default());
    s.limited_runtimes = HashMap::from([
        ("antigravity".into(), why.into()), ("codex".into(), NO_TIME.into()),
    ]);
    let agent = |id: &str, model: &str, name: &str| Models {
        runtime: id.into(), model: None, effort: None, teammate: None,
        models: vec![Model { id: model.into(), name: name.into(), efforts: vec![] }],
    };
    s.models.insert(TARGET.into(), vec![
        agent("antigravity", MODEL, "Gemini 3.8 Flash"),
        agent("codex", "gpt-6.1-sol", "GPT-6.1-Sol"),
    ]);
    let mut rt = Runtime::new(s, |s, _| thread_view(s, &Palette::new(true)), (1200.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn at_limit(rt: &Runtime<State>, row: &str) -> bool {
    let ([x, y, w, h], _) = rt.presented(row).unwrap_or_else(|| panic!("missing picker row {row}"));
    rt.elements().iter().any(|e| {
        let [ex, ey, ew, eh] = e.rect;
        !e.exiting && (x..=x+w).contains(&(ex+ew/2.0)) && (y..=y+h).contains(&(ey+eh/2.0))
            && e.text.as_deref() == Some("AT LIMIT")
    })
}

fn tick(rt: &mut Runtime<State>, now_ms: i64) {
    rt.update(|s, tx| { poll(s, now_ms, tx); });
    rt.frame(0.0);
}

fn land(rt: &mut Runtime<State>, reading: &str) {
    // The same result slot as a real /usage call. Wait for Latest to land it,
    // not for wall-clock time to happen to pass. No CLI or account is used.
    let (tx, rx) = std::sync::mpsc::channel();
    rt.state.picker_usage_job.set_waker(std::sync::Arc::new(move || { let _ = tx.send(()); }));
    let reading = reading.to_owned();
    rt.state.picker_usage_job.request((), move |()| Some(reading));
    rx.recv_timeout(Duration::from_secs(5)).expect("the fixture lands its usage answer");
    tick(rt, ms("2026-11-17T20:11:00Z"));
}

#[test]
fn fresh_usage_clears_only_antigravity_while_the_same_picker_stays_open() {
    let mut rt = open(OUT);
    assert!(at_limit(&rt, AGY_ROW));
    // Electron main/a-limit-lifts-when-the-account-says-so.test.ts:33 and shared limit-lifts.ts.
    land(&mut rt, "Gemini: 5-hour window 40% left · Gemini: weekly window 40% left");
    assert!(!at_limit(&rt, AGY_ROW));
    assert!(at_limit(&rt, CODEX_ROW), "not a reading for this account");
    assert_eq!(rt.state.model_menu.as_deref(), Some(TARGET));
}

#[test]
fn an_open_picker_keeps_the_badge_when_any_window_is_empty_or_no_window_is_known() {
    let mut rt = open(OUT);
    // Electron main/a-limit-lifts-when-the-account-says-so.test.ts:38,43.
    land(&mut rt, "Gemini: 5-hour window 100% left · Claude and GPT: weekly window 0% left");
    assert!(at_limit(&rt, AGY_ROW));
    land(&mut rt, "as of 2026-11-18T01:00:00.000Z");
    assert!(at_limit(&rt, AGY_ROW));
}

#[test]
fn the_open_picker_arms_a_wake_and_lifts_the_badge_at_its_exact_reset() {
    let mut rt = open(OUT);
    // Electron main/a-limit-lifts-when-the-account-says-so.test.ts:48,53,58,64.
    // One logical second remains; even an idle window has to check it again.
    tick(&mut rt, ms("2026-11-22T05:28:21Z"));
    assert!(at_limit(&rt, AGY_ROW));
    assert_eq!(rt.wake_deadline(), Some(1.0));
    tick(&mut rt, ms("2026-11-22T05:28:22Z"));
    assert!(!at_limit(&rt, AGY_ROW));
    assert!(at_limit(&rt, CODEX_ROW), "an unreadable local-time reset does not lift");
    assert_eq!(rt.state.model_menu.as_deref(), Some(TARGET));
}

#[test]
fn a_closed_pickers_positive_answer_cannot_clear_the_reopened_picker() {
    let mut rt = open(OUT);
    rt.update(|s, _| s.model_menu = None);
    land(&mut rt, "Gemini: weekly window 100% left");
    assert_eq!(rt.state.limited_runtimes.get(ANTIGRAVITY).map(String::as_str), Some(OUT));

    rt.update(|s, _| {
        s.model_menu = Some(TARGET.into());
        opened(s);
    });
    tick(&mut rt, ms("2026-11-17T20:11:00Z"));
    assert!(at_limit(&rt, AGY_ROW), "not an answer for the new request");
}
