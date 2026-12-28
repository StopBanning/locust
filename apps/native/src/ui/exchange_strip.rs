use super::*;
use locust_core::relay::{
    ExchangeMission, ExchangeOverview, ExchangePeerMessage, exchange_across, exchange_of,
};

/// A participant's route as the composer chip spells it (`route_chrome` over `model_display_name`): the account's own
/// default is the runtime's name alone ("Codex"), any other model by its name ("Codex / GPT-6 Luna"). Electron's strip
/// still says "Codex / default" and a raw id for other runtimes, the one surface 0.723's declutter missed; a route reads
/// one way everywhere here.
pub(super) fn participant_route(runtime: &str, model: &str) -> String {
    use locust_core::teammate_tooltip::{model_display_name, route_chrome};
    route_chrome(runtime, model, &model_display_name(runtime, model), " / ")
}

pub(super) fn compute(s: &State) -> Option<(ExchangeOverview, u32)> {
    let pane = s.ledger.as_ref()?;
    let tip_id = if pane.snapshot.tip.is_empty() {
        pane.conversation.conversation_id.as_deref()?
    } else {
        pane.snapshot.tip.as_str()
    };
    let live_set: std::collections::HashSet<&str> =
        s.seen_live.iter().map(String::as_str).collect();
    let owner_name = |tid: Option<&str>| -> Option<String> {
        let tid = tid?;
        s.teammates.iter().find(|t| t.id == tid).map(|t| t.name.clone())
    };
    // Only a turn that wrote to another, or one of this conversation's own, can be part of the exchange: the rest of the
    // list is not copied each time the window is built.
    let own = |id: &str| id == tip_id || pane.snapshot.turn_metas.iter().any(|m| m.mission_id == id);
    let mut missions: Vec<ExchangeMission> = s
        .ledger_summaries
        .values()
        .filter(|sum| !sum.peer_links.is_empty() || own(&sum.mission_id))
        .map(|sum| {
            let links = sum
                .peer_links
                .iter()
                .map(|l| ExchangePeerMessage {
                    message_id: l.message_id.clone(),
                })
                .collect();
            let live = live_set.contains(sum.mission_id.as_str()) || sum.running;
            let owner_id = s.mission_owners.get(&sum.mission_id).cloned();
            ExchangeMission {
                mission_id: sum.mission_id.clone(),
                runtime: sum.runtime.clone(),
                model: sum.model.clone(),
                cost: sum.cost.clone(),
                peer_messages: links,
                started_by_hop: sum.started_by_hop,
                teammate_name: owner_name(owner_id.as_deref()),
                teammate_id: owner_id,
                live,
                run_id: live.then(|| sum.mission_id.clone()),
            }
        })
        .collect();
    if !missions.iter().any(|m| m.mission_id == tip_id)
        && let Some(tip_meta) = pane.snapshot.turn_metas.last()
    {
        let links = pane
            .snapshot
            .peer_links
            .iter()
            .filter(|(mid, _)| mid == &tip_meta.mission_id)
            .map(|(_, l)| ExchangePeerMessage {
                message_id: l.message_id.clone(),
            })
            .collect();
        let live = live_set.contains(tip_meta.mission_id.as_str()) || pane.snapshot.running;
        let owner_id = s.mission_owners.get(&tip_meta.mission_id).cloned();
        missions.push(ExchangeMission {
            mission_id: tip_meta.mission_id.clone(),
            runtime: tip_meta.runtime.clone(),
            model: tip_meta.model.clone(),
            cost: pane.snapshot.cost.clone(),
            peer_messages: links,
            started_by_hop: tip_meta.started_by_hop,
            teammate_name: owner_name(owner_id.as_deref()),
            teammate_id: owner_id,
            live,
            run_id: live.then(|| tip_meta.mission_id.clone()),
        });
    }
    let chain_ids: Vec<String> = pane
        .snapshot
        .turn_metas
        .iter()
        .map(|m| m.mission_id.clone())
        .collect();
    let chain_refs: Vec<&str> = chain_ids.iter().map(String::as_str).collect();
    let overview = if chain_refs.len() > 1 {
        exchange_across(&chain_refs, &missions)
    } else {
        exchange_of(tip_id, &missions)
    }?;
    Some((overview, s.relay_hop_cap))
}

#[cfg(test)]
pub(super) fn view(s: &State, p: &Palette) -> Option<El> {
    view_in(s, p, None)
}

pub(super) fn view_in(s: &State, p: &Palette, cx: Option<&Cx<State>>) -> Option<El> {
    let (exchange, cap) = compute(s)?;
    let tip_key = s.ledger.as_ref().map(|pane| pane.snapshot.tip.clone()).unwrap_or_default();
    // shell.css:3541 / tokens.css:679: the strip uses the normal whole-window clamp,
    // even beside a thread using the compact measure. The parent can still narrow it.
    let width = cx.and_then(|cx| cx.layout_with("app-body", |r| crate::thread_view::thread_width(r[2], false)))
        .unwrap_or(crate::thread_view::THREAD_MAX - 48.0);
    Some(strip(s, p, &exchange, cap, &tip_key, width))
}

fn strip(s: &State, p: &Palette, exchange: &ExchangeOverview, cap: u32, tip_key: &str, width: f32) -> El {
    use crate::look::{controls::{glyph, button, Look, Tone}, icons};
    let l = Look::of(p);
    let muted = l.c("text-muted");
    let faint = l.c("text-faint");
    let primary = l.c("text-primary");
    let secondary = l.c("text-secondary");
    let mono = type_::SIDEBAR_MONO_CAPTION.lh(type_::SIDEBAR_MONO_CAPTION.size * type_::LEADING);
    let separator = || text("·").font(mono).color(faint);
    let body = l.ty.body;
    let live = !exchange.live_run_ids.is_empty();
    let open = live || s.exchange_open.as_deref() == Some(tip_key);
    let cost = locust_core::benchmark::cost_line(exchange.cost.as_ref());
    let cap_noun = if cap == 1 { "reply" } else { "replies" };
    let hops_line = format!("{} of {cap} automatic {cap_noun}", exchange.hops);
    let frame = || row().key("exchange-strip").instant_changes().w_full().max_w(width).self_center()
        .center_y().gaps(l.t.px("space-3"), l.t.px("space-4")).flex_wrap()
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout();
    let users = || glyph(&l, &icons::USERS, 12.0, Some(muted)).key("exchange-users").a11y_hidden();

    if !open {
        // ExchangeStrip.tsx:41–66 and shell.css:3497–3523: collapsed status at the
        // same width, bare, no headline, with wrapping mono facts.
        let names = exchange.participants.iter().map(|part| part.name.as_str()).collect::<Vec<_>>().join(" · ");
        let faint_dots = |words: &str| words.match_indices('·')
            .map(|(at, ch)| rune::Span::new(at, at + ch.len()).color(faint)).collect::<Vec<_>>();
        let cost_words = |c: &str| {
            let words = format!("· {c}");
            text(words.clone()).key("exchange-cost").font(mono).color(muted).group_color(primary).spans(faint_dots(&words))
        };
        let line = row().flex_wrap().items_baseline().gap(6.0).grow(1.0).min_w(0.0)
            .child(text(names.clone()).font(mono).color(muted).group_color(primary).spans(faint_dots(&names)))
            .child(separator())
            .child(text(hops_line).key("exchange-budget").font(mono).color(muted).group_color(primary));
        let line = if let Some(c) = cost.as_deref() { line.child(cost_words(c)) } else { line };
        let open_key = tip_key.to_owned();
        return frame().px(l.t.px("space-4")).py(l.t.px("space-2")).hover_group()
            .hover_motion(rune::Curve::Instant, rune::Curve::Instant)
            .role("status").label("Exchange").expanded(false).focusable(true)
            .focus_ring(2.0, 2.0, l.c("focus-ring")).cursor(rune::Cursor::Pointer)
            .child(users().group_color(primary))
            .child(line)
            .child(glyph(&l, &icons::CHEVRON_RIGHT, 12.0, Some(muted)).key("exchange-expand-icon").group_color(primary).a11y_hidden())
            .on_press(move |s: &mut State| s.exchange_open = Some(open_key.clone()));
    }

    let mut who = row().flex_wrap().center_y().gap(l.t.px("space-2")).min_w(0.0);
    for (idx, part) in exchange.participants.iter().enumerate() {
        let mut cell = row().center_y().gap(l.t.px("space-2"));
        if idx > 0 { cell = cell.child(separator()); }
        let pulsing = part.live && !s.reduced_motion.get();
        // A stopped CSS animation has no trailing frames. Give Rune's live track
        // a different identity from the still mark, which has the same geometry.
        let key = if pulsing { format!("exchange-mark/{idx}/pulse") } else { format!("exchange-mark/{idx}/still") };
        let mark = el().key(key).size(6.0, 6.0)
            .radius(crate::look::shape::EXCHANGE_STRIP_MARK)
            .fill(if part.live { l.c("lime-text") } else { muted });
        let mark = if pulsing {
            // shell.css:471–493,7641–7644,19115–19117; CSS's default ease
            // applies between each pair of keyframes. Y remains fixed.
            let opacity = rune::Cycle {
                period: crate::look::motion::EXCHANGE_STRIP_PULSE_SECONDS,
                phase: 0.0,
                stops: &[(0.0, 1.0), (0.5, 0.28), (1.0, 1.0)],
                still: 1.0,
                fps: crate::look::motion::EXCHANGE_STRIP_PULSE_FPS,
            };
            mark.looping(rune::LoopSpec::shifted_cycle(opacity, &[(0.0, 0.0), (1.0, 0.0)], rune::Easing::EASE))
        } else { mark };
        let exact = format!("{} / {}", locust_core::engine::runtime_name(&part.runtime), part.model);
        who = who.child(cell.child(mark)
            .child(text(part.name.clone()).font(body).color(primary))
            .child(text(participant_route(&part.runtime, &part.model)).key(format!("exchange-route/{idx}"))
                .font(mono).color(muted).help(exact)));
    }
    let mut strip = frame().px(l.t.px("space-4")).py(l.t.px("space-2")).role("status").label("Exchange");
    if !live {
        // ExchangeStrip.tsx:73–81, shell.css:3525–3531. The bare HTML button
        // keeps Chromium's 1px block and 6px inline padding. Its icon stays
        // on the inline baseline (3px below the box top in the pinned capture).
        strip = strip.child(row().key("exchange-collapse").self_end().role("button")
            .h(type_::BODY.line_height + 2.0).px(6.0).pt(3.0).items_start()
            .label("Collapse the exchange").expanded(true).focusable(true)
            .focus_ring(2.0, 2.0, l.c("focus-ring")).cursor(rune::Cursor::Pointer)
            .child(glyph(&l, &icons::CHEVRON_DOWN, 12.0, Some(muted)).key("exchange-collapse-icon").a11y_hidden())
            .on_press(|s: &mut State| s.exchange_open = None));
    }
    let label = rune::TextStyle { weight: 600.0, ..type_::LABEL };
    strip = strip.child(row().center_y().gap(l.t.px("space-2")).child(users())
        .child(text("Exchange").font(label).color(secondary))).child(who).child(el().grow(1.0));
    let mut facts = row().key("exchange-facts").center_y().gap(l.t.px("space-2"))
        .child(text(hops_line).key("exchange-budget").font(mono).color(muted)
            .help("Automatic replies used of the budget set in Settings"));
    if let Some(c) = cost {
        facts = facts.child(separator()).child(text(c).key("exchange-cost").font(mono).color(muted)
            .help("Everything every run in this exchange reported spending"));
    }
    strip = strip.child(facts);
    if live {
        let run_ids = exchange.live_run_ids.clone();
        let label = if s.exchange_stopping { "Stopping…".to_owned() }
            else if run_ids.len() == 1 { "Stop the run".to_owned() }
            else { format!("Stop {} runs", run_ids.len()) };
        let mut stop = button(&l, &label, Tone::Danger, s.exchange_stopping).key("exchange-stop")
            .help("Stop every run in this exchange. Nothing is deleted; the records stay.");
        if !s.exchange_stopping {
            stop = stop.on_press(move |s: &mut State| stop_exchange(s, run_ids.clone()));
        }
        strip = strip.child(stop);
    }
    strip
}

/// App.tsx:4810–4821 at 3f8b2e0b2: Promise.all of the live ids captured by the
/// press. A refusal is one answer, not a reason to skip other runs. The
/// global busy state survives switching conversations while it waits.
fn stop_exchange(s: &mut State, run_ids: Vec<String>) {
    if s.exchange_stopping || run_ids.is_empty() { return; }
    s.exchange_stopping = true;
    s.exchange_stop_job.request(run_ids, |ids| {
        // Same engine road as before, but neither the UI nor one slow
        // participant may hold up dispatch to the others.
        let _ = std::panic::catch_unwind(|| std::thread::scope(|scope| {
            for id in ids {
                scope.spawn(move || { let _ = locust_core::engine_api::api().stop(&id); });
            }
        }));
        // Latest must land an answer even when one provider refuses/panics.
        // The window owns no result except the end of this batch.
    });
}

pub(super) fn poll(s: &mut State) -> bool {
    if s.exchange_stop_job.take().is_none() { return false; }
    s.exchange_stopping = false;
    true
}

#[cfg(test)]
#[path = "screens_say_less_tests.rs"]
mod screens_say_less_tests;

#[cfg(test)]
#[path = "exchange_walk_tests.rs"]
mod exchange_walk_tests;

#[cfg(test)]
mod parity_tests {
    use super::*;
    use rune::{ElementInfo, Env, FontSmoothing, Runtime};

    pub(super) fn fixture(live: bool) -> State {
        let mut s = State::default();
        s.relay_hop_cap = 6;
        for (mid, id, name, running, hop) in [
            ("m_a", "tm_a", "Wren", false, None),
            ("m_b", "tm_b", "Atlas", live, Some(1)),
        ] {
            s.mission_owners.insert(mid.into(), id.into());
            s.teammates.push(Teammate { id: id.into(), name: name.into(), role: String::new(), runtime: None, model: None,
                account: None, busy: false, runs_in: "ask".into(), folder: None });
            s.ledger_summaries.insert(mid.into(), ledger::Summary {
                mission_id: mid.into(), runtime: "codex".into(), model: "account-default".into(),
                started_by_hop: hop, running,
                peer_links: vec![ledger::PeerLink { message_id: "w1".into(), ..Default::default() }],
                ..Default::default()
            });
        }
        s.ledger = Some(LedgerPane {
            cold_tip: None, header: s.teammates[0].clone(),
            conversation: Conversation { conversation_id: Some("m_a".into()), turns: vec![] },
            items: vec![], dir: std::path::PathBuf::new(), worker: None,
            snapshot: ledger::Snapshot {
                tip: "m_a".into(),
                turn_metas: vec![ledger::Metadata { mission_id: "m_a".into(), runtime: "codex".into(), ..Default::default() }],
                ..Default::default()
            },
            due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
        });
        s
    }

    fn window(s: State, dark: bool, smoothing: FontSmoothing) -> Runtime<State> {
        let _families = rune::text::with_families("Figtree", "Geist Mono");
        let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        fonts.set_font_smoothing(smoothing);
        let mut rt = Runtime::with_text(s, |s, cx| col().w_full().children(view(s, &Palette::new(cx.system_dark()))),
            (1050.0, 360.0), Env::new(dark, 1.0), fonts);
        rt.frame(0.0);
        rt
    }

    fn keyed(rt: &Runtime<State>, key: &str) -> ElementInfo {
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("the strip must draw {key}"))
    }

    fn spoken(rt: &Runtime<State>, words: &str) -> ElementInfo {
        rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(words))
            .unwrap_or_else(|| panic!("the strip must say {words:?}"))
    }

    fn pressed(rt: &mut Runtime<State>, key: &str) {
        let [x, y, w, h] = keyed(rt, key).rect;
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        rt.frame(0.018);
    }

    fn face_size(rt: &Runtime<State>, node: &ElementInfo) -> f32 {
        let tree: Vec<serde_json::Value> = serde_json::from_str(&rt.a11y_json()).unwrap();
        tree.iter().find(|entry| entry["p"] == node.path).and_then(|entry| entry["s"].as_f64()).unwrap() as f32
    }

    #[test]
    fn the_workroom_exchange_uses_the_window_clamp_in_all_three_states() {
        // case: App.tsx:10466–10474 mounts ExchangeStrip above the thread;
        // shell.css:3533–3545 uses tokens.css's normal --lc-thread-max-width, not the compact reply width.
        let token = crate::look::tokens(true).raw("thread-max-width");
        let mut args = token.strip_prefix("clamp(").unwrap().strip_suffix(')').unwrap().split(',').map(str::trim);
        let px = |literal: &str| literal.strip_suffix("px").unwrap().parse::<f32>().unwrap();
        let min = px(args.next().unwrap());
        let rate = args.next().unwrap().strip_suffix("vw").unwrap().parse::<f32>().unwrap() / 100.0;
        let max = px(args.next().unwrap());
        assert!(args.next().is_none());
        for (viewport, open, live, compact) in [(1100.0, false, false, true), (1219.0, true, false, false), (1360.0, false, true, false)] {
            let mut s = fixture(live);
            crate::pages::show(&mut s, crate::pages::Page::Conversation);
            if open { s.exchange_open = Some("m_a".into()); }
            if compact { s.layout_compact.set(true); }
            let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
            let mut rt = Runtime::with_text(s, crate::view, (viewport, 800.0), Env::new(true, 1.0), fonts);
            for _ in 0..45 { rt.frame(0.016); }
            let body = keyed(&rt, "app-body");
            let [_, _, width, _] = keyed(&rt, "exchange-strip").rect;
            let expected = (body.rect[2] * rate).clamp(min, max);
            assert!((width - expected).abs() < 0.1, "open={open} live={live} compact={compact}: {width} vs {expected}");
            if open {
                // ExchangeStrip.tsx:73–81 and shell.css:3525–3531 leave
                // Chromium's button padding intact. Pinned computed padding
                // is 1px 6px; the 12px inline SVG sits 3px under that box's top.
                let t = crate::look::tokens(true);
                let leading = t.raw("leading-prose").parse::<f32>().unwrap();
                let fold = keyed(&rt, "exchange-collapse").rect;
                let icon = keyed(&rt, "exchange-collapse-icon").rect;
                assert!((fold[2] - (icon[2] + 12.0)).abs() < 0.1, "the UA's two 6px insets: {fold:?}");
                assert!((fold[3] - (t.px("text-description") * leading + 2.0)).abs() < 0.1, "the UA's 1px insets outside the body line: {fold:?}");
                assert!((icon[0] - fold[0] - 6.0).abs() < 0.1 && (icon[1] - fold[1] - 3.0).abs() < 0.1,
                    "inline chevron occupies its authored baseline slot: {icon:?} in {fold:?}");
            }
        }
    }

    // case: ExchangeStrip.tsx:41–86; shell.css:3497–3545. Both states keep the
    // unfilled thread-width frame; the folded state has icons, not a heading.
    #[test]
    fn the_real_folded_strip_expands_and_collapses_with_its_icons_and_hairline() {
        for dark in [true, false] {
            for smooth in [FontSmoothing::On, FontSmoothing::Off] {
                let t = crate::look::tokens(dark);
                let mut rt = window(fixture(false), dark, smooth);
                let band = keyed(&rt, "exchange-strip");
                assert_eq!((band.rect[0], band.rect[2]), (105.0, 840.0));
                assert_eq!(band.fill.a, 0.0, "the strip is transparent");
                assert_eq!((band.border_width, band.border), (1.0, t.color("border-hairline")));
                assert_eq!(band.expanded, Some(false));
                assert_eq!(band.label.as_deref(), Some("Exchange"));
                assert_eq!(keyed(&rt, "exchange-users").rect[2], 12.0);
                assert_eq!(keyed(&rt, "exchange-expand-icon").rect[2], 12.0);
                assert!(!rt.elements().iter().any(|e| e.text.as_deref() == Some("Exchange")));
                pressed(&mut rt, "exchange-strip");
                let control = keyed(&rt, "exchange-collapse");
                assert_eq!(control.label.as_deref(), Some("Collapse the exchange"));
                assert_eq!(control.expanded, Some(true));
                assert!(rt.find("exchange-expand-icon").is_none(), "the open band has no forward chevron");
                pressed(&mut rt, "exchange-collapse");
                assert_eq!(keyed(&rt, "exchange-strip").expanded, Some(false));
            }
        }
    }

    // case: ExchangeStrip.tsx:55–65, shell.css:3511–3523,9323–9325.
    // The folded budget and icons brighten; its separator keeps faint ink.
    #[test]
    fn the_folded_words_brighten_without_a_surface_or_bright_separator() {
        let mut rt = window(fixture(false), true, FontSmoothing::Off);
        let t = crate::look::tokens(true);
        let budget = keyed(&rt, "exchange-budget");
        let paints = |rt: &Runtime<State>, rect: [f32; 4], ink: rune::Color| {
            let rgba = ink.premul(1.0);
            rt.instances.iter().any(|g| g.params[1] == rune::render::KIND_GLYPH
                && g.rect[0] >= rect[0] - 0.75 && g.rect[1] >= rect[1] - 0.75
                && g.rect[0] + g.rect[2] <= rect[0] + rect[2] + 0.75
                && g.rect[1] + g.rect[3] <= rect[1] + rect[3] + 0.75
                && g.fill.iter().zip(rgba).all(|(a, b)| (a - b).abs() < 0.006))
        };
        assert!(paints(&rt, budget.rect, t.color("text-muted")), "the folded budget is painted muted at rest");
        let [x, y, w, h] = budget.rect;
        rt.pointer_move(x + w / 2.0, y + h / 2.0);
        for _ in 0..30 { rt.frame(0.02); }
        assert!(paints(&rt, budget.rect, t.color("text-primary")), "the folded budget is painted primary on hover");
        assert_eq!(keyed(&rt, "exchange-strip").fill.a, 0.0);
        assert!(paints(&rt, spoken(&rt, "·").rect, t.color("text-faint")), "the separator stays faint on hover");
        assert!(!rt.animating, "a finished folded exchange does not animate at rest");
    }

    // case: shell.css:3547–3588,25913–25952; ExchangeStrip.tsx:90–117.
    // The display route stays decluttered; its hover name is exact.
    #[test]
    fn the_open_labels_names_and_routes_use_distinct_styles_and_exact_help() {
        let mut s = fixture(false);
        s.exchange_open = Some("m_a".into());
        let rt = window(s, true, FontSmoothing::On);
        let t = crate::look::tokens(true);
        let label = spoken(&rt, "Exchange");
        let name = spoken(&rt, "Wren");
        let route = keyed(&rt, "exchange-route/0");
        assert_eq!(face_size(&rt, &label), 12.0);
        assert_eq!(face_size(&rt, &name), 13.0);
        assert_eq!(face_size(&rt, &route), 11.5);
        assert_eq!(label.text_color, Some(t.color("text-secondary")));
        assert_eq!(name.text_color, Some(t.color("text-primary")));
        assert_eq!(route.text.as_deref(), Some("Codex"));
        assert_eq!(route.help.as_deref(), Some("Codex / account-default"));
        let budget = keyed(&rt, "exchange-budget");
        assert_eq!(budget.help.as_deref(), Some("Automatic replies used of the budget set in Settings"));
    }

    // case: ExchangeStrip.tsx:91,121–130, shell.css:478–493,7641–7644,16055.
    // Live runs pulse in lime and carry a danger-labelled, explained Stop.
    #[test]
    fn the_live_mark_pulses_and_the_red_stop_disappears_when_the_run_ends() {
        let mut rt = window(fixture(true), true, FontSmoothing::Off);
        let t = crate::look::tokens(true);
        let stop = keyed(&rt, "exchange-stop");
        assert_eq!((stop.fill, stop.border), (t.color("red-tint"), t.color("red-border")));
        assert_eq!(stop.help.as_deref(), Some("Stop every run in this exchange. Nothing is deleted; the records stay."));
        let mark_key = rt.elements().into_iter().find(|e| e.fill == t.color("lime-text")
            && e.key.as_deref().is_some_and(|k| k.starts_with("exchange-mark/"))).unwrap().key.unwrap();
        let first = keyed(&rt, &mark_key);
        rt.frame(0.3);
        let next = keyed(&rt, &mark_key);
        assert!(first.loop_phase.is_some() && next.loop_phase.is_some(), "the live mark breathes");
        assert_ne!(first.loop_phase, next.loop_phase, "the live mark's frame advances");
        // The app receives the system flag in Cx as well as copying it into State.
        rt.set_system_reduced_motion(true);
        rt.state.reduced_motion.set(true);
        rt.invalidate();
        rt.frame(0.0);
        let still = mark_key.trim_end_matches("/pulse").to_owned() + "/still";
        let still = keyed(&rt, &still);
        assert_eq!(still.fill, t.color("lime-text"));
        assert_eq!(still.loop_phase, None, "reduced motion keeps the lime mark still");
        for _ in 0..30 { rt.frame(0.02); }
        assert!(!rt.animating && rt.wake_deadline().is_none(),
            "a held live mark has no requested frame or motion wake");
        rt.set_system_reduced_motion(false);
        rt.state.reduced_motion.set(false);
        rt.state.ledger_summaries.get_mut("m_b").unwrap().running = false;
        rt.invalidate();
        for _ in 0..30 { rt.frame(0.02); }
        assert!(rt.find("exchange-stop").is_none());
        assert!(compute(&rt.state).unwrap().0.live_run_ids.is_empty(), "the fixture is finished");
        assert!(!rt.animating && rt.wake_deadline().is_none(),
            "a finished strip has no frame or motion wake: animating={}, wake={:?}",
            rt.animating, rt.wake_deadline());
    }
}

// The real strip presses the engine road; this fixture makes the engine's answer wait without
// making a real run, a network call, or a test-wide engine install in the parent harness.
#[cfg(test)]
mod job210_exchange_stop_tests {
    use super::*;
    use std::sync::{Arc, Mutex, mpsc};
    use std::thread::ThreadId;
    use std::time::Duration;
    use locust_core::engine_api::EngineApi;

    struct HeldStop {
        window: ThreadId,
        observed: mpsc::Sender<(String, ThreadId)>,
        releases: HashMap<String, Mutex<mpsc::Receiver<()>>>,
        finished: mpsc::Sender<String>,
    }

    impl EngineApi for HeldStop {
        fn presentation_snapshot(&self) -> Option<std::sync::Arc<locust_core::engine_api::PresentationReads>> {
            Some(locust_core::engine_api::PresentationReads::from_local(self))
        }
        fn send(&self, _: native::Send, _: native::Origin) -> Result<locust_core::engine::Started, String> {
            panic!("Stop must not send another turn")
        }
        fn stop(&self, id: &str) -> Result<String, String> {
            let here = std::thread::current().id();
            self.observed.send((id.to_owned(), here)).unwrap();
            if here == self.window {
                // The old synchronous call fails the test immediately, not by freezing its own test harness.
                return Err("The window must not wait for this host.".into());
            }
            self.releases.get(id).expect("Stop is for a live member of this exchange only")
                .lock().unwrap().recv_timeout(Duration::from_secs(30)).expect("test releases each Stop");
            self.finished.send(id.to_owned()).unwrap();
            if id == "m_a" { Err("The run already ended.".into()) } else { Ok("Stop requested".into()) }
        }
        fn running(&self) -> Vec<String> { ["m_a", "m_b", "unrelated"].into_iter().map(str::to_owned).collect() }
        fn owns(&self, id: &str) -> bool { self.running().iter().any(|seen| seen == id) }
        fn waiting(&self) -> Vec<locust_core::approval::Request> { vec![] }
        fn decide(&self, _: &str, _: locust_core::approval::Decision, _: Option<String>) -> Result<(), String> { unreachable!() }
        fn answer(&self, _: &str, _: Vec<(String, Vec<String>)>) -> Result<(), String> { unreachable!() }
        fn save_rule_and_decide(&self, _: &locust_core::approval::Request, _: locust_core::approval_rules::RuleEffect) -> Result<(), String> { unreachable!() }
        fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> { unreachable!() }
        fn shut_down(&self) {}
        fn wait_for_shutdown(&self) {}
        fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { vec![] }
    }

    fn press(rt: &mut rune::Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("the strip does not draw {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.02);
    }
    fn stop_row(rt: &rune::Runtime<State>) -> rune::ElementInfo {
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("exchange-stop")).unwrap()
    }

    // case: App.tsx:4810–4821, ExchangeStrip.tsx:121–130: the two cancel requests go together,
    // Stop stays off until BOTH answer (even a refusal), and the window never waits on them.
    #[test]
    fn job210_exchange_stop_keeps_the_window_alive_until_every_answer() {
        const CHILD: &str = "LOCUST_EXCHANGE_STOP_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let name = format!("{}::job210_exchange_stop_keeps_the_window_alive_until_every_answer", module_path!());
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", name.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
                .env(CHILD, "1").output().unwrap();
            let stdout = String::from_utf8_lossy(&child.stdout);
            assert!(child.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&child.stderr));
            return;
        }
        let here = std::thread::current().id();
        let (seen, observed) = mpsc::channel();
        let (allow_a, held_a) = mpsc::channel();
        let (allow_b, held_b) = mpsc::channel();
        let (finish, finished) = mpsc::channel();
        let engine = Arc::new(HeldStop {
            window: here, observed: seen,
            releases: HashMap::from([("m_a".into(), Mutex::new(held_a)), ("m_b".into(), Mutex::new(held_b))]),
            finished: finish,
        });
        locust_core::engine_api::install(engine).unwrap();
        let (wake, woke) = mpsc::channel();
        let mut s = parity_tests::fixture(true);
        s.ledger_summaries.get_mut("m_a").unwrap().running = true;
        s.reduced_motion.set(true);
        // No other data jobs are needed for this mounted strip test. Use the real setup and poll
        // so the mutation that detaches the job from its window is observable.
        s.demo = true;
        s.browser.initialized = true;
        crate::setup_presentation(&mut s, Arc::new(move || { let _ = wake.send(()); }), false);
        let mut rt = rune::Runtime::new(s, |s, _| {
            col().w_full().children(view(s, &Palette::new(true)))
                .child(rune::text_input(&s.draft, type_::BODY).key("held-exchange-draft").w(320.0)
                    .on_edit(|s: &mut State| &mut s.draft))
        }, (1050.0, 360.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        assert_eq!(stop_row(&rt).label.as_deref(), Some("Stop 2 runs"));
        // Discard any setup wake before the action is asked.
        while woke.try_recv().is_ok() {}
        press(&mut rt, "exchange-stop");
        let first = observed.recv_timeout(Duration::from_secs(30)).expect("the first Stop must be requested");
        assert_ne!(first.1, here, "the Stop press may not wait on the window thread");
        let second = observed.recv_timeout(Duration::from_secs(30)).expect("the second Stop starts before the first answers");
        assert_ne!(second.1, here, "every Stop waits away from the window");
        let mut ids = [first.0, second.0];
        ids.sort();
        assert_eq!(ids, ["m_a", "m_b"], "only the two exact live mission ids stop");
        assert_eq!(stop_row(&rt).label.as_deref(), Some("Stopping…"));
        assert!(!stop_row(&rt).focusable);
        press(&mut rt, "exchange-stop");
        assert!(observed.try_recv().is_err(), "a second press sends nothing");
        // Real text entry while both stop answers are held, not just a flag.
        press(&mut rt, "held-exchange-draft");
        rt.key(rune::Key::Text("still typing".into()).into());
        rt.frame(0.02);
        assert_eq!(rt.state.draft.text, "still typing");
        assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("still typing")));
        allow_a.send(()).unwrap();
        assert_eq!(finished.recv_timeout(Duration::from_secs(30)).unwrap(), "m_a");
        rt.update_if(|s, tx| crate::poll_data(s, 0.2, tx));
        rt.frame(0.02);
        assert_eq!(stop_row(&rt).label.as_deref(), Some("Stopping…"), "the first answer is not the end of the batch");
        while woke.try_recv().is_ok() {}
        allow_b.send(()).unwrap();
        assert_eq!(finished.recv_timeout(Duration::from_secs(30)).unwrap(), "m_b");
        // The result itself must wake the window. No key or periodic poll is needed.
        woke.recv_timeout(Duration::from_secs(30)).expect("the final answer must wake this window");
        rt.update_if(|s, tx| crate::poll_data(s, 0.3, tx));
        rt.frame(0.02);
        assert_eq!(stop_row(&rt).label.as_deref(), Some("Stop 2 runs"));
        assert!(stop_row(&rt).focusable, "a refused Stop does not hold the control forever");
        assert!(observed.try_recv().is_err(), "nothing was stopped twice");
    }
}
