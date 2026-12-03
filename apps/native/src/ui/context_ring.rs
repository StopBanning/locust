//! The context ring beside the composer: how full the model's context is, drawn from the engine's reading.
use super::*;

// ContextRing.tsx: use a vector icon so the fractional stroke is not snapped
// to a CSS border width on a 1x display.
const DISC_SIZE: f32 = 14.0;
static CONTEXT_TRACK: rune::Icon = rune::Icon {
    name: "context-track",
    view: DISC_SIZE,
    body: r#"<circle cx="7" cy="7" r="6.25" fill="none" stroke="currentColor" stroke-width="1.5"/>"#,
};

fn slice_ink(l: &crate::look::controls::Look, percent: u64) -> Color {
    if percent >= 80 {
        l.c("amber")
    } else {
        l.c("contextring-fill")
    }
}

pub(super) fn control(s: &State, p: &Palette) -> Option<El> {
    let reading = s.ledger.as_ref()?.snapshot.context.as_ref()?;
    let l = crate::look::controls::Look::new(p.dark);
    let tone = slice_ink(&l, reading.percent);
    let mut shape = rune::Shape::new();
    if let Some(path) = locust_core::context_usage::pie_slice_path(reading.percent as f64, 7.0, 4.5) {
        for points in locust_core::bot_spec::parse_svg_subpaths(&path) {
            let mut path = rune::Path::new();
            for (index, point) in points.iter().enumerate() {
                let point = [point[0] as f32, point[1] as f32];
                path = if index == 0 { path.move_to(point) } else { path.line_to(point) };
            }
            shape = shape.fill_path(&path.close(), tone);
        }
    }
    let sentence = locust_core::context_usage::ring_sentence(reading, s.ledger.as_ref().and_then(|ledger| ledger.snapshot.cost.as_ref()));
    // ContextRing.tsx: the ring alone in the box's foot, 14 square; what it reads is its name and its hover title
    // (`aria-label`, `title`), never words beside it (Colin's look of 28 Nov, docs/LIVE-ROWS-2026-11-28.md row 49).
    let ring = row()
        .key("context-ring")
        .center()
        .child(
            row().size(DISC_SIZE, DISC_SIZE).a11y_hidden()
                .child(crate::look::controls::glyph(&l, &CONTEXT_TRACK, DISC_SIZE, Some(l.c("contextring-track"))).key("context-ring-track"))
                .child(rune::canvas(shape).absolute(0.0, 0.0).size(DISC_SIZE, DISC_SIZE).a11y_hidden()),
        )
        .label(sentence.clone())
        .help(sentence);
    // Without a compact offer Electron renders the bare picture. Keep its
    // actual 14px footprint; no button padding or hover background.
    if crate::runtime_commands_ui::offer(s).is_none() && !crate::runtime_commands_ui::compact_settings_possible(s) {
        return Some(ring.role("img"));
    }
    // Composer.tsx:2742–2750 uses both .lc-control and .lc-contextring__button.
    // The shared hover wash therefore still applies (shell.css:9110), with the ring's own 3px inset.
    Some(ring.role("button").padding(3.0).radius(999.0).hover(l.c("hover-surface"))
        .focusable(true).focus_ring(2.0, 1.0, l.c("border-strong"))
        .expanded(s.runtime_commands.ring_open)
        .on_press(|s: &mut State| s.runtime_commands.ring_open = !s.runtime_commands.ring_open))
}

/// What the pressed ring opens (ContextRingMenu): drawn over the box, at the foot's right, so the box never moves.
pub(super) fn menu(s: &State, p: &Palette) -> Option<El> {
    crate::runtime_commands_ui::menu(s, p)
}

/// `ContextRingMenu`'s breakdown: Claude Code's estimate by category, said to be its estimate, each row with how much
/// of the window it takes, free space last; then the advice, when one category the person can change matters.
pub(super) fn breakdown(s: &State, l: &crate::look::controls::Look) -> Option<El> {
    use locust_core::claude_context::{context_advice, context_categories, context_tokens};
    let breakdown = s.runtime_commands.breakdown.as_ref()?;
    // ContextRing.tsx:120–128 and shell.css:25024–25032. Only the figures, not the names, are mono.
    let size = type_::AWAY_LINE.size;
    let labels = type_::AWAY_LINE.family(rune::Family::Sans).lh(size * type_::LEADING);
    let mut rows = col().key("context-breakdown-rows").w_full().gap(l.t.px("space-3")).py(l.t.px("space-3"));
    for (i, category) in context_categories(breakdown).into_iter().enumerate() {
        let free = category.name.eq_ignore_ascii_case("free space");
        let share = (category.tokens as f64 / breakdown.window as f64).min(1.0) as f32;
        let ink = if free { l.c("text-muted") } else { l.c("contextring-fill") };
        rows = rows.child(
            col().w_full().gap(l.t.px("space-2"))
                .child(
                    row().w_full().justify_between().gap(l.t.px("space-3"))
                        .child(text(category.name.clone()).key(format!("context-category-{i}"))
                            .font(labels).color(l.c("text-primary")).shrink().min_w(0.0).wrap())
                        .child(text(context_tokens(category.tokens)).key(format!("context-count-{i}"))
                            .font(labels.mono()).color(l.c("text-muted"))),
                )
                .child(el().key(format!("context-track-{i}")).w_full().h(3.0)
                    .clip_rounded(l.t.px("radius-control")).fill(l.c("hover-surface")).a11y_hidden()
                    .child(el().key(format!("context-fill-{i}")).w_frac(share).h(3.0)
                        .fill(ink).opacity(if free { 0.4 } else { 1.0 }))),
        );
    }
    let mut part = col().key("context-breakdown").w_full().role("group").label("Context by category")
        .px(l.t.px("space-5")).py(l.t.px("space-3"))
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-control")).border_layout()
        .child(text("Estimated by Claude Code").key("context-estimate")
            .font(type_::BODY).color(l.c("text-muted")))
        .child(rows);
    if let Some(advice) = context_advice(breakdown) {
        part = part.child(text(advice).key("context-breakdown-advice")
            .font(labels.lh(size * 1.5)).color(l.c("text-muted")).wrap());
    }
    Some(part)
}

#[cfg(test)]
#[path = "context_ring_breakdown_tests.rs"]
mod breakdown_tests;

#[cfg(test)]
#[path = "compact_from_the_ring_tests.rs"]
mod compact_from_the_ring_tests;

#[cfg(test)]
#[path = "context_ring_look_tests.rs"]
mod look_tests;

#[cfg(test)]
mod renderer_tests {
    use super::*;

    #[test]
    fn the_drawn_ring_uses_the_conversations_cost_and_hides_subscription_only_cost() {
        let mut s = State::default();
        s.ledger = Some(LedgerPane {
            cold_tip: None,
            header: Teammate { id: "tm_wren".into(), name: "Wren".into(), role: String::new(),
                runtime: Some("claude".into()), model: None, account: None, busy: false,
                runs_in: "ask".into(), folder: None },
            conversation: Conversation { conversation_id: Some("m".into()), turns: vec![] },
            items: vec![], dir: std::path::PathBuf::new(), worker: None,
            snapshot: ledger::Snapshot {
                context: Some(locust_core::context_usage::Reading { used: 236757, window: 1000000, percent: 24 }),
                cost: Some(locust_core::benchmark::RunCost { plan: true, ..Default::default() }),
                ..Default::default()
            },
            due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
        });
        let mut rt = rune::Runtime::new(s, |s, _| control(s, &Palette::new(true)).unwrap(),
            (600.0, 100.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let words = |rt: &rune::Runtime<State>| rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join(" ");
        let said = |rt: &rune::Runtime<State>| rt.elements().into_iter().find(|e| e.key.as_deref() == Some("context-ring")).and_then(|e| e.label).unwrap_or_default();
        assert_eq!(said(&rt), "Context: 237k of 1.0M used, 24%");
        assert_eq!(words(&rt), "", "the ring says it as its name and its hover, never words beside it");
        rt.update(|s, _| s.ledger.as_mut().unwrap().snapshot.cost.as_mut().unwrap().usd = Some(0.4));
        rt.frame(0.0);
        assert_eq!(said(&rt), "Context: 237k of 1.0M used, 24% — This conversation: $0.40");
    }
}

#[cfg(test)]
#[path = "context_ring_port_tests.rs"]
mod port_tests;
