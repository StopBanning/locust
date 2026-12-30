//! Busy and quiet free-model offers in the thread (`a-busy-free-model-offers-the-next`, `a-free-model-that-says-nothing-is-offered-another`).
use super::*;
use locust_core::connectors_off::{self, FREE_START_RUNTIME, LimitModelWhy, RetiredMission};

fn parse_rfc3339_ms(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s).ok().map(|dt| dt.timestamp_millis())
}

fn opencode_models(s: &State, teammate_id: &str) -> Vec<locust_core::engine::Model> {
    s.models
        .get(teammate_id)
        .or_else(|| s.models.get(CARRY_TARGET))
        .into_iter()
        .flatten()
        .find(|a| a.runtime == "opencode")
        .map(|a| a.models.clone())
        .unwrap_or_default()
}

/// The message goes back in the box, to send there: its words above what is being written, its files with the ones
/// waiting. Electron's `setHandBack` (App.tsx:6427-6434) writes over both.
pub(super) fn hand_back(s: &mut State, prompt: &str) {
    let (words, files) = locust_core::attachments::split_attachments(prompt);
    hand_back_words(s, &words);
    composer::drafts::add_unique_files(&mut s.attached, files);
}

/// Words the person typed go back as they are, above what is being written.
pub(super) fn hand_back_words(s: &mut State, words: &str) {
    let there = s.draft.text == words || s.draft.text.starts_with(&format!("{words}\n\n"));
    if !words.is_empty() && !there {
        let both = composer::Drafts::restored_text(words, &s.draft.text);
        s.draft.replace_text(both);
    }
    s.draft.focused = true;
}

/// App.tsx:6427-6434: stops the run, puts the chat box on the next model and hands the message back with its files.
fn apply_switch(s: &mut State, teammate_id: &str, next_runtime: &str, next_model: &str, prompt: &str) {
    stop(s);
    s.picks.insert(
        teammate_id.to_owned(),
        TurnPick {
            runtime: Some(next_runtime.to_owned()),
            model: next_model.to_owned(),
            effort: None,
            account: None,
        },
    );
    if !prompt.is_empty() {
        hand_back(s, prompt);
    }
}

/// `.lc-diagnostic__action` (shell.css:10630-10651): the press inside a busy provider's own note, under its words
/// (ThreadItems.tsx:1470-1478).
pub(super) fn busy_press(s: &State, p: &Palette) -> Option<El> {
    let pane = s.ledger.as_ref()?;
    let turn = pane.snapshot.turn_metas.last().filter(|_| turn_running(s) && pane.snapshot.busy_note.is_some())?;
    let teammate = pane.header.id.clone();
    let next = locust_core::route_rows::next_free_model(&turn.runtime, Some(&turn.model), &opencode_models(s, &teammate), &[])?.id.clone();
    let prompt = turn.prompt.clone();
    let label = format!("Stop and switch to {}", locust_core::teammate_tooltip::route_model_name("opencode", &next));
    let l = crate::look::controls::Look::of(p);
    let press = move |s: &mut State, _: &mut Tx| apply_switch(s, &teammate, "opencode", &next, &prompt);
    Some(row().key("busy-free-offer")
        // Rune draws a border over the padding; the stylesheet's takes a point of its own on each side.
        .h(crate::look::shape::FREE_OFFER_NOTE_PRESS_HEIGHT).px(1.0 + l.t.px("space-4")).center_y()
        .radius(crate::look::shape::FREE_OFFER_NOTE_PRESS_PILL)
        .fill(l.c("bg-control")).border(1.0, l.c("border-control"))
        .hover(l.c("hover-surface")).hover_border(l.c("border-hover")).hover_motion(rune::Anim::INSTANT, rune::Anim::INSTANT)
        .child(text(label.clone()).font(type_::BODY).color(l.c("text-primary")))
        .focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring")).role("button").label(label)
        .on_press_tx(press.clone())
        .on_key(crate::sidebar::enter_on_conversation_button(press)))
}

/// Which ended free run can offer to put its prompt back in the composer.
pub(super) fn failed_free_model(s: &State) -> Option<(&ledger::Metadata, LimitModelWhy)> {
    if turn_running(s) || s.sending.is_pending() {
        return None;
    }
    let pane = s.ledger.as_ref()?;
    let turn = pane.snapshot.turn_metas.last()?;
    if turn.runtime != FREE_START_RUNTIME
        || !turn.model.starts_with("opencode/")
        || !turn.model.ends_with("-free")
        || s.picks.get(&pane.header.id).is_some_and(|pick| pick.model != turn.model)
    {
        return None;
    }
    let ledger::RunEnd::Failed { message, at_limit } = pane.snapshot.run_end.as_ref()? else {
        return None;
    };
    let why = if connectors_off::model_retired(message) {
        LimitModelWhy::Retired
    } else if connectors_off::model_unavailable(message) {
        LimitModelWhy::Down
    } else if *at_limit {
        LimitModelWhy::Limit
    } else {
        return None;
    };
    Some((turn, why))
}

#[cfg(test)]
thread_local! { static LIMIT_HISTORY_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

pub(super) fn limit_replacement(s: &State, now_ms: i64) -> Option<(LimitModelWhy, String)> {
    let (turn, why) = failed_free_model(s)?;
    let teammate = &s.ledger.as_ref()?.header.id;
    let mut models = opencode_models(s, teammate);
    let unavailable = s.ledger_summaries.unavailable_free.get_or_init(|| {
        let history: Vec<_> = s.ledger_summaries.values().filter_map(|summary| {
            #[cfg(test)]
            LIMIT_HISTORY_VISITS.with(|n| n.set(n.get() + 1));
            RetiredMission::from_summary(summary)
        }).collect();
        connectors_off::unavailable_free_models(&history)
    });
    let down: std::collections::HashSet<_> = models.iter()
        .filter(|model| unavailable.get(&model.id).is_some_and(|&at| connectors_off::free_model_is_still_down(at, now_ms)))
        .map(|model| model.id.clone()).collect();
    let next = if why == LimitModelWhy::Retired {
        models.retain(|model| model.id != turn.model);
        connectors_off::free_start_model(
            &turn.runtime, &models, &crate::thread_view::free_models_answered_here(s), &down,
        )?
    } else {
        let down: Vec<_> = down.into_iter().collect();
        locust_core::route_rows::next_free_model(&turn.runtime, Some(&turn.model), &models, &down)?.id.clone()
    };
    Some((why, next))
}

fn limit_offer(s: &State, p: &Palette, column_width: f32, now_ms: i64) -> Option<El> {
    let (why, next) = limit_replacement(s, now_ms)?;
    let pane = s.ledger.as_ref()?;
    let turn = pane.snapshot.turn_metas.last()?;
    let teammate = pane.header.id.clone();
    let tip = turn.mission_id.clone();
    let prompt = turn.prompt.clone();
    let label = format!("Switch to {}", connectors_off::opencode_model_display_name(&next));
    let look = crate::look::controls::Look::of(p);
    let press = crate::rerun_note::press(&look, None, &label, false)
            .key("limit-model-switch")
            .on_press(move |s: &mut State| {
                if !failed_free_model(s).is_some_and(|(turn, _)| turn.mission_id == tip) {
                    return;
                }
                s.picks.insert(teammate.clone(), TurnPick {
                    runtime: Some(FREE_START_RUNTIME.into()),
                    model: next.clone(),
                    effort: None,
                    account: Some(None),
                });
                hand_back(s, &prompt);
            });
    let note = crate::rerun_note::view(&look, Some(connectors_off::limit_model_offer_sentence(Some(why)).to_string()), press);
    Some(crate::rerun_note::in_column(note.key("limit-model-offer"), column_width))
}

pub(super) fn view(s: &State, p: &Palette, column_width: f32) -> Option<El> {
    view_at(s, p, column_width, chrono::Utc::now().timestamp_millis())
}

fn view_at(s: &State, p: &Palette, column_width: f32, now_ms: i64) -> Option<El> {
    let pane = s.ledger.as_ref()?;
    if !turn_running(s) {
        return limit_offer(s, p, column_width, now_ms);
    }
    let teammate_id = pane.header.id.clone();
    let last_meta = pane.snapshot.turn_metas.last();
    let runtime = last_meta
        .map(|m| m.runtime.clone())
        .or_else(|| s.picks.get(&teammate_id).and_then(|pk| pk.runtime.clone()))
        .or_else(|| pane.header.runtime.clone())
        .unwrap_or_default();
    let model = last_meta
        .map(|m| m.model.clone())
        .or_else(|| s.picks.get(&teammate_id).map(|pk| pk.model.clone()))
        .or_else(|| pane.header.model.clone())
        .unwrap_or_default();
    let prompt = last_meta
        .map(|m| m.prompt.clone())
        .unwrap_or_default();

    let started_at = last_meta
        .map(|m| m.created_at.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(pane.snapshot.started_at.as_str());
    let turn_start_idx = pane
        .snapshot
        .items
        .iter()
        .rposition(|i| matches!(i, ledger::Item::User(_)))
        .map_or(0, |at| at + 1);
    let turn_items = &pane.snapshot.items[turn_start_idx..];

    let models = opencode_models(s, &teammate_id);
    let next = locust_core::route_rows::next_free_model(&runtime, Some(&model), &models, &[]);

    // Said and offered in the provider's own note (`busy_press`).
    if pane.snapshot.busy_note.is_some() && next.is_some() {
        return None;
    }

    let has_work = turn_items.iter().any(|i| {
        matches!(
            i,
            ledger::Item::Assistant { .. }
                | ledger::Item::Tool { .. }
                | ledger::Item::Plan { .. }
                | ledger::Item::Thought { .. }
                | ledger::Item::Trace(_)
                | ledger::Item::Limit { .. }
        )
    });
    if !has_work && let Some(next) = next {
        let began_ms = parse_rfc3339_ms(started_at);
        let mut events = vec![locust_core::route_rows::QuietEvent {
            kind: "run.started".into(),
            at_ms: began_ms,
            code: None,
        }];
        for item in turn_items {
            if let ledger::Item::Note { .. } = item {
                events.push(locust_core::route_rows::QuietEvent {
                    kind: "adapter.diagnostic".into(),
                    at_ms: began_ms,
                    code: None,
                });
            }
        }
        if locust_core::route_rows::quiet_free_run(Some(&runtime), Some(&model), &events, now_ms) {
            let label = format!("Stop and switch to {}", locust_core::teammate_tooltip::route_model_name("opencode", &next.id));
            let current_name = locust_core::teammate_tooltip::route_model_name(&runtime, &model);
            let sentence = format!(
                "{current_name} has said nothing in two minutes. Free models get busy; your message goes back in the chat box, to send there."
            );
            let l = crate::look::controls::Look::of(p);
            let next = next.id.clone();
            let press = crate::rerun_note::press(&l, None, &label, false).key("quiet-free-offer-action").label(label)
                .on_press(move |s: &mut State| apply_switch(s, &teammate_id, "opencode", &next, &prompt));
            return Some(crate::rerun_note::in_column(
                crate::rerun_note::view(&l, Some(sentence), press).key("quiet-free-offer"), column_width));
        }
    }

    // A turn gone quiet says so on its live line ("no word for N min", Stop): messages.rs `quiet_minutes`.
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    fn text_in(rt: &Runtime<State>, key: &str) -> Vec<String> {
        let ([x, y, w, h], _) = rt.presented(key).unwrap_or_else(|| panic!("no element {key} on screen"));
        rt.elements()
            .into_iter()
            .filter_map(|e| {
                let (cx, cy) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
                (cx >= x && cx <= x + w && cy >= y && cy <= y + h).then_some(e.text?)
            })
            .collect()
    }

    fn render_offer(
        runtime: &str,
        model: &str,
        started_at: &str,
        items: Vec<ledger::Item>,
        now_ms: i64,
    ) -> Runtime<State> {
        let mut s = State::default();
        s.models.insert(
            "tm_1".into(),
            vec![engine::Models {
                runtime: "opencode".into(),
                model: None,
                effort: None,
                teammate: None,
                models: vec![
                    engine::Model { id: "opencode/glm-5.3-flash-free".into(), name: "GLM 5.3 Flash Free".into(), efforts: vec![] },
                    engine::Model { id: "opencode/beam-free".into(), name: "Beam Free".into(), efforts: vec![] },
                    engine::Model { id: "opencode/deepseek-v4.1-flash-free".into(), name: "DeepSeek V4.1 Flash Free".into(), efforts: vec![] },
                    engine::Model { id: "opencode/big-pickle-free".into(), name: "Big Pickle Free".into(), efforts: vec![] },
                ],
            }],
        );
        let mut snap = ledger::Snapshot::default();
        snap.running = true;
        snap.started_at = started_at.into();
        snap.items = items;
        snap.turn_metas.push(ledger::Metadata {
            mission_id: "m1".into(),
            prompt: "Where can I keep savings for three years?".into(),
            runtime: runtime.into(),
            model: model.into(),
            created_at: started_at.into(),
            ..Default::default()
        });
        s.ledger = Some(LedgerPane {
            cold_tip: None,
            header: Teammate {
                id: "tm_1".into(),
                name: "Wren".into(),
                role: "Code".into(),
                runtime: Some(runtime.into()),
                model: Some(model.into()),
                account: None,
                busy: true,
                runs_in: "local".into(),
                folder: None,
            },
            conversation: Conversation::default(),
            items: snap.items.clone(),
            dir: std::path::PathBuf::new(),
            worker: None,
            snapshot: snap,
            due: f64::INFINITY,
            loading: false,
            after_tip: None,
            after_tip_deadline: None,
            backoff: 0.0,
        });
        thread_local! {
            static NOW_MS: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
        }
        NOW_MS.with(|c| c.set(now_ms));
        fn test_view(s: &State, _cx: &mut Cx<State>) -> El {
            let p = Palette::new(true);
            let now = NOW_MS.with(|c| c.get());
            let items = &s.ledger.as_ref().unwrap().items;
            col().w_full().h_full().children(view_at(s, &p, 720.0, now))
                .children((!items.is_empty()).then(|| crate::messages::message_column(items, "Wren", &p, s)))
        }
        let mut rt = Runtime::new(s, test_view, (800.0, 400.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    /// Read real diagnostic events, rather than constructing a Note that has lost its code.
    fn recorded_busy(code: &str) -> ledger::Snapshot {
        use serde_json::json;
        const ID: &str = "synthetic_busy";
        let dir = std::env::temp_dir().join(format!("locust-job128-busy-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
        std::fs::create_dir(&dir).unwrap();
        let records = [
            json!({"schemaVersion":27,"recordType":"mission.created","metadata":{
                "missionId":ID,"runtime":"opencode","model":"opencode/glm-5.3-flash-free",
                "createdAt":"2026-09-26T19:00:00.000Z","prompt":"Where can I keep savings for three years?"}}),
            json!({"schemaVersion":27,"recordType":"mission.event","event":{
                "sequence":1,"type":"run.started","sourceAdapter":"opencode","occurredAt":"2026-09-26T19:00:00.000Z",
                "payload":{}}}),
            json!({"schemaVersion":27,"recordType":"mission.event","event":{
                "sequence":2,"type":"adapter.diagnostic","sourceAdapter":"opencode","occurredAt":"2026-09-26T19:00:01.000Z",
                "payload":{"code":code,"level":"warning","message":"The model's provider answered: unavailable. OpenCode is trying again on its own."}}}),
        ];
        let bytes = records.iter().map(|r| format!("{r}\n")).collect::<String>();
        std::fs::write(dir.join(format!("{ID}.jsonl")), bytes).unwrap();
        let snap = ledger::Session::new(dir.clone(), ID.into()).with_headless_replay(None, true).poll().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(snap.running, "the diagnostic is read from a live turn");
        snap
    }

    fn render_recorded_busy(code: &str) -> Runtime<State> {
        let snap = recorded_busy(code);
        let mut rt = render_offer("opencode", "opencode/glm-5.3-flash-free", "2026-09-26T19:00:00.000Z", vec![], 0);
        rt.update(move |s, _| {
            let pane = s.ledger.as_mut().unwrap();
            pane.items = snap.items.clone();
            pane.snapshot = snap;
        });
        rt.frame(0.016);
        rt
    }

    // apps/desktop/src/renderer/src/a-busy-free-model-offers-the-next.test.tsx:65–70
    // case: is marked busy only for a provider that is turning requests away
    #[test]
    fn a_busy_provider_offer_uses_the_recorded_code_not_the_retry_sentence() {
        for (code, offered) in [("opencode.provider_busy.runtime_error", true), ("opencode.runtime_error", false)] {
            let rt = render_recorded_busy(code);
            assert_eq!(rt.find("busy-free-offer").is_some(), offered, "{code}: the provider code alone controls the switch");
        }
    }

    // apps/desktop/src/renderer/src/a-free-model-that-says-nothing-is-offered-another.test.tsx:85–93
    // case: is wired: the window offers it for the run on screen, with the busy model’s own press
    #[test]
    fn the_shown_quiet_turn_switches_its_route_and_returns_its_own_prompt() {
        let began = chrono::DateTime::parse_from_rfc3339("2026-11-01T05:00:00.000Z").unwrap().timestamp_millis();
        let mut rt = render_offer("opencode", "opencode/deepseek-v4.1-flash-free", "2026-11-01T05:00:00.000Z",
            vec![], began + locust_core::route_rows::QUIET_FREE_MS);
        rt.update(|s, _| s.draft.replace_text("unrelated draft"));
        rt.frame(0.016);
        let (x, y) = rt.find("quiet-free-offer-action").expect("quiet switch on the shown turn");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        let pick = rt.state.picks.get("tm_1").expect("switch is wired to the displayed teammate");
        assert_eq!(pick.runtime.as_deref(), Some("opencode"));
        assert_eq!(pick.model, "opencode/glm-5.3-flash-free");
        assert_eq!(rt.state.draft.text, "Where can I keep savings for three years?\n\nunrelated draft");
        assert!(rt.state.draft.focused);
    }

    // a-busy-free-model-offers-the-next.test.tsx
    #[test]
    fn carries_the_offer_as_a_button_under_its_words_and_only_the_busy_one_does() {
        let rt_busy = render_recorded_busy("opencode.provider_busy.runtime_error");
        assert!(rt_busy.find("busy-free-offer").is_some());
        assert_eq!(text_in(&rt_busy, "busy-free-offer"), vec!["Stop and switch to Beam Free"]);

        let rt_other = render_recorded_busy("opencode.runtime_error");
        assert!(rt_other.find("busy-free-offer").is_none());
    }

    #[test]
    fn clicking_the_offer_stops_the_run_switches_the_route_and_hands_the_message_back() {
        let mut rt = render_recorded_busy("opencode.provider_busy.runtime_error");
        let (x, y) = rt.find("busy-free-offer").expect("busy offer button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        let pick = rt.state.picks.get("tm_1").expect("route switched");
        assert_eq!(pick.runtime.as_deref(), Some("opencode"));
        assert_eq!(pick.model, "opencode/beam-free");
        assert_eq!(rt.state.draft.text, "Where can I keep savings for three years?");
    }

    // App.tsx:6430-6433: `setHandBack({ text: split.text, attachments: split.attachments })`.
    #[test]
    fn a_message_sent_with_a_file_comes_back_with_the_file_not_with_its_listing_in_the_words() {
        let sent = locust_core::attachments::with_attachments("Compare these.", &["/made-up/table.csv".to_owned()]);
        assert_ne!(sent, "Compare these.");
        let mut rt = render_recorded_busy("opencode.provider_busy.runtime_error");
        rt.update(move |s, _| s.ledger.as_mut().unwrap().snapshot.turn_metas.last_mut().unwrap().prompt = sent);
        rt.frame(0.016);
        let (x, y) = rt.find("busy-free-offer").expect("busy offer button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        assert_eq!(rt.state.draft.text, "Compare these.");
        assert_eq!(rt.state.attached, ["/made-up/table.csv"]);
    }

    #[test]
    fn stopping_and_switching_keeps_what_is_being_written_and_its_files() {
        let sent = locust_core::attachments::with_attachments("Compare these.", &["/made-up/table.csv".to_owned()]);
        let mut rt = render_recorded_busy("opencode.provider_busy.runtime_error");
        rt.update(move |s, _| {
            s.ledger.as_mut().unwrap().snapshot.turn_metas.last_mut().unwrap().prompt = sent;
            s.draft.replace_text("half a thought");
            s.attached = vec!["/made-up/mine.txt".into()];
        });
        rt.frame(0.016);
        let (x, y) = rt.find("busy-free-offer").expect("busy offer button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        assert_eq!(rt.state.draft.text, "Compare these.\n\nhalf a thought");
        assert_eq!(rt.state.attached, ["/made-up/mine.txt", "/made-up/table.csv"]);
    }

    // a-free-model-that-says-nothing-is-offered-another.test.tsx
    #[test]
    fn names_the_quiet_model_says_where_the_message_goes_and_offers_the_next_one() {
        let began = chrono::DateTime::parse_from_rfc3339("2026-11-01T05:00:00.000Z").unwrap().timestamp_millis();
        let rt_quiet = render_offer(
            "opencode",
            "opencode/deepseek-v4.1-flash-free",
            "2026-11-01T05:00:00.000Z",
            vec![],
            began + locust_core::route_rows::QUIET_FREE_MS,
        );
        assert!(rt_quiet.find("quiet-free-offer").is_some());
        let words = text_in(&rt_quiet, "quiet-free-offer").join(" ");
        assert!(words.contains("DeepSeek V4.1 Flash Free has said nothing in two minutes."));
        assert!(words.contains("your message goes back in the chat box"));
        assert!(words.contains("Stop and switch to GLM 5.3 Flash Free"));

        // A busy provider's own note holds the same press (Thread.tsx:296), so it is not offered twice.
        let mut rt_noted = rt_quiet;
        rt_noted.update(|s, _| s.ledger.as_mut().unwrap().snapshot.busy_note = Some("The model's provider answered: unavailable.".into()));
        for _ in 0..40 { rt_noted.frame(1.0 / 60.0); }
        assert!(rt_noted.find("quiet-free-offer").is_none());

        let rt_early = render_offer(
            "opencode",
            "opencode/deepseek-v4.1-flash-free",
            "2026-11-01T05:00:00.000Z",
            vec![],
            began + locust_core::route_rows::QUIET_FREE_MS - 1,
        );
        assert!(rt_early.find("quiet-free-offer").is_none());
    }

    #[test]
    fn the_offer_does_not_put_the_message_in_the_box_twice() {
        // The words are already back in the box (handed back before); pressing the offer leaves them there once.
        let mut rt = render_recorded_busy("opencode.provider_busy.runtime_error");
        rt.update(|s, _| s.draft.replace_text("Where can I keep savings for three years?"));
        rt.frame(0.016);
        let (x, y) = rt.find("busy-free-offer").expect("busy offer button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        assert_eq!(rt.state.draft.text, "Where can I keep savings for three years?");
    }
}

#[cfg(test)]
#[path = "free_offer_limit_tests.rs"]
mod limit_tests;

#[cfg(test)]
#[path = "free_model_offer_tests.rs"]
mod free_model_offer_tests;

#[cfg(test)]
#[path = "provider_error_once_tests.rs"]
mod provider_error_once_tests;
