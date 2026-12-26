//! Four new synthetic picture subjects; each light scene uses the same data.
//! No store, provider, keychain, or live engine is consulted by their builders.
use super::*;
use locust_core::agents::{Auth, Found, Probe};
use locust_core::compare::{Compare, CompareRoute, CompareSlot, CompareSlotId};
use locust_core::room_exchange::LiveTurn;
use locust_core::room_store::{PublicRoom, RoomPost};
use std::collections::BTreeMap;

const FIRST: &str = "2026-12-20T12:00:00Z";
const SECOND: &str = "2026-12-20T12:00:03Z";
const THIRD: &str = "2026-12-20T12:00:06Z";
const NOW: i64 = 1_797_768_012_000;

fn found(id: &str, name: &str, ready: bool) -> Found {
    Found {
        id: id.into(), display_name: name.into(), installed: ready, ready,
        version: ready.then(|| "1.0.0".into()),
        auth: if ready { Auth::Authenticated } else { Auth::Unknown },
        status: if ready { Probe::Ready } else { Probe::Missing },
        unsupported_note: None, through_cli: false, checking: false,
    }
}

fn blank(s: &mut State, page: crate::pages::Page, dark: bool) {
    s.demo = true;
    s.appearance = Some(dark);
    s.data = None;
    s.home.splash_open = false;
    s.home.splash_entries.clear();
    s.teammates.clear();
    s.conversations.clear();
    s.recent.clear();
    s.selected = usize::MAX;
    s.status = "Ready".into();
    s.status_tone = StatusTone::Muted;
    s.scene_live_now_ms = Some(NOW);
    crate::pages::show(s, page);
}

// FirstLaunch.tsx:418–432,505,646–652: the first connected account
// makes the empty team's templates available, with discovery already answered.
pub(crate) fn first_ready(s: &mut State) {
    blank(s, crate::pages::Page::Home, true);
    s.settings_panel.agents = Some(vec![
        found("codex", "Codex", true),
        found("claude", "Claude Code", false),
        found("opencode", "OpenCode", false),
    ]);
}

pub(crate) fn first_ready_light(s: &mut State) {
    first_ready(s);
    s.appearance = Some(false);
}

fn room_roster(s: &mut State) {
    blank(s, crate::pages::Page::Rooms, true);
    s.teammates = [("tm_moss", "Moss", "codex"), ("tm_pip", "Pip", "opencode")]
        .into_iter().map(|(id, name, runtime)| Teammate {
            id: id.into(), name: name.into(), runtime: Some(runtime.into()),
            role: "Engineer".into(), model: None, account: None, busy: false,
            runs_in: "ask".into(), folder: None,
        }).collect();
    s.settings_panel.agents = Some(vec![
        found("codex", "Codex", true), found("opencode", "OpenCode", true),
    ]);
}

// RoomScreen.tsx 774–797: the real form has two picked chips and a draft name.
pub(crate) fn room_form(s: &mut State) {
    room_roster(s);
    s.rooms.active = crate::room_screen::RoomView::New;
    s.rooms.readable = true;
    s.rooms.create_picks = vec!["tm_moss".into(), "tm_pip".into()];
    s.rooms.create_name.text = "Release plan".into();
}
pub(crate) fn room_form_light(s: &mut State) {
    room_form(s);
    s.appearance = Some(false);
}

// RoomScreen.tsx:1003–1009,1107–1212; roomExchange.ts: a pair of settled
// answers followed by a linked automatic reply that's still using a tool.
pub(crate) fn room_exchange(s: &mut State) {
    room_roster(s);
    s.rooms.readable = true;
    let post = RoomPost {
        post_id: "post_release".into(), text: "What should we check before the release?".into(),
        at: FIRST.into(),
        missions: BTreeMap::from([("tm_moss".into(),"m_moss".into()),("tm_pip".into(),"m_pip".into())]),
        queued: vec![], starting: vec![], refused: BTreeMap::new(), to: vec![],
    };
    s.rooms.rooms = vec![PublicRoom {
        room_id: "room_release".into(), name: "Release plan".into(),
        teammate_ids: vec!["tm_moss".into(),"tm_pip".into()],
        created_at: FIRST.into(), posts: vec![post], tasks: vec![],
    }];
    s.rooms.active = crate::room_screen::RoomView::Room("room_release".into());
    s.relay_hop_cap = 6;
    for (mission, owner, runtime, model, at, answer, running, hop, peer) in [
        ("m_moss", "tm_moss", "codex", "gpt-6.1-sol", FIRST, "Run the unit tests and check the release notes.", false, None, "wm_release_1"),
        ("m_pip", "tm_pip", "opencode", "deepseek-v4.1-flash-free", SECOND, "Then build a clean package from the same commit.", false, None, "wm_release_1"),
        ("m_moss_follow", "tm_moss", "codex", "gpt-6.1-sol", THIRD, "", true, Some(1), "wm_release_2"),
    ] {
        let mut links = vec![ledger::PeerLink { message_id: peer.into(), ..Default::default() }];
        if mission == "m_pip" {
            links.push(ledger::PeerLink { message_id: "wm_release_2".into(), ..Default::default() });
        }
        s.mission_owners.insert(mission.into(), owner.into());
        s.ledger_summaries.insert(mission.into(), ledger::Summary {
            mission_id: mission.into(), runtime: runtime.into(), model: model.into(),
            created_at: at.into(), running, started_by_hop: hop, peer_links: links,
            ..Default::default()
        });
        s.rooms.transcripts.insert(mission.into(), crate::room_screen::RoomTranscriptView {
            phase: if running { "running" } else { "completed" }.into(),
            answer_text: answer.into(), started_at: at.into(), runtime: runtime.into(), model: model.into(),
            live: running.then(|| LiveTurn {
                register: "tool".into(), label: Some("release-notes.md".into()),
                action: None, detail: None, started_at: at.into(), thinking: false,
            }),
            ..Default::default()
        });
        if running {
            s.seen_live.push(mission.into());
            if let Some(mate) = s.teammates.iter_mut().find(|mate| mate.id == owner) { mate.busy = true; }
        }
    }
}
pub(crate) fn room_exchange_light(s: &mut State) {
    room_exchange(s);
    s.appearance = Some(false);
}

// CompareView.tsx:345–421,611 (columns and Keep); seed two
// complete answer snapshots using the same comparison store's public shapes.
pub(crate) fn compare_answers(s: &mut State) {
    blank(s, crate::pages::Page::Compare, true);
    let prompt = "How should we test a release?";
    let mut slots = Vec::new();
    for (slot, mission, runtime, model, label, reply) in [
        (CompareSlotId::A, "m_release_a", "codex", "gpt-6.1-sol", "Codex", "Start with unit tests. Then run the integration suite against a clean build."),
        (CompareSlotId::B, "m_release_b", "opencode", "deepseek-v4.1-flash-free", "OpenCode", "Build the exact release commit and try it on a fresh profile before publishing."),
    ] {
        let mut route = CompareRoute::new(runtime, model);
        route.label = Some(label.into());
        slots.push(CompareSlot { slot, route, mission_ids: vec![mission.into()], refused: None, retried: vec![], folder: None });
        s.compare.snapshots.insert(mission.into(), ledger::Snapshot {
            tip: mission.into(), started_at: FIRST.into(),
            items: vec![ledger::Item::Assistant { item_id: format!("{mission}_answer"), text: reply.into(), r#final: true }],
            ..Default::default()
        });
    }
    s.compare.compares = vec![Compare {
        compare_id: "cmp_release".into(), teammate_id: None, prompt: prompt.into(),
        created_at: FIRST.into(), slots, changes: false, changes_in: None, blind: false,
        kept: None, judge: None, base: None, rerun_of: None, reruns: vec![], settled: false,
        point_drafts: vec![],
    }];
    s.compare.loaded = true;
    s.compare.active_id = Some("cmp_release".into());
}
pub(crate) fn compare_answers_light(s: &mut State) {
    compare_answers(s);
    s.appearance = Some(false);
}

#[cfg(test)]
mod tests {
    use super::*;

    // One large State per non-inlined call, as the real picture registration
    // is invoked. No screenshot locks are created by this test.
    #[inline(never)]
    fn check_scene(name: &str, dark: bool, keys: &[&str], words: &[&str]) {
        let (_, build) = crate::SCENES.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("no scene {name}"));
        let mut state = State::default();
        build(&mut state);
        assert_eq!(state.appearance, Some(dark));
        assert!(state.demo && state.data.is_none());
        let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        let mut rt = Box::new(rune::Runtime::with_text(state, crate::view, (1215.0,800.0), rune::Env::new(dark,1.0), fonts));
        for _ in 0..8 { rt.frame(0.125); }
        let elements = rt.elements();
        for key in keys {
            let e = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{name}: no drawn {key}"));
            assert!(e.rect[2] > 0.0 && e.rect[3] > 0.0, "{name}: empty {key}");
        }
        for word in words {
            assert!(elements.iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains(word))), "{name}: no drawn words {word:?}");
        }
    }

    #[test]
    fn job232_picture_first_ready_draws_account_and_new_team_in_both_themes() {
        for (name, dark) in [("home-first-ready", true), ("home-first-ready-light", false)] {
            check_scene(name, dark, &["home-templates", "home-agents", "agents-ready-version-codex"], &["Start with a team"]);
        }
    }
    #[test]
    fn job232_picture_room_form_draws_both_picked_teammates_and_name_in_both_themes() {
        for (name, dark) in [("room-form", true), ("room-form-light", false)] {
            check_scene(name, dark, &["room-create-name", "room-create-tick-tm_moss", "room-create-tick-tm_pip"], &["Room name"]);
        }
    }
    #[test]
    fn job232_picture_room_exchange_draws_the_real_live_reply_in_both_themes() {
        for (name, dark) in [("room-exchange", true), ("room-exchange-light", false)] {
            check_scene(name, dark, &["room-post-post_release","room-exchange-post_release", "room-exchange-live-post_release-replying_m_moss_follow"], &["Run the unit tests", "Using a tool"]);
        }
    }
    #[test]
    fn job232_picture_compare_draws_two_completed_answers_in_both_themes() {
        for (name, dark) in [("compare-two-answers", true), ("compare-two-answers-light", false)] {
            check_scene(name, dark, &["compare-col-a", "compare-col-b", "compare-keep-a", "compare-keep-b"], &["Start with unit tests", "Build the exact release commit"]);
        }
    }
}
