//! CompareView.tsx:847–935: the judge's table, not a card around the verdicts.
use super::*;
use crate::look::controls::Look;
use locust_core::compare::CompareSlot;
use rune::TextStyle;

// shell.css:14612–14620: bounded point and verdict columns. Other cells are nowrap (19064–19071).
const POINT_MIN: f32 = 180.0;
const POINT_MAX: f32 = 320.0;
const VERDICT_MIN: f32 = 120.0;
const VERDICT_MAX: f32 = 260.0;

#[allow(clippy::too_many_arguments)]
pub(super) fn view(
    s: &State, scorecard: &Scorecard, slots: &[CompareSlot], names: &[String], spans: &[Option<String>],
    costs: &[Option<String>], checks: &[Option<JudgedCheck>], veiled: bool, p: &Palette, l: &Look,
) -> El {
    let shown: Vec<usize> = slots.iter().enumerate()
        .filter_map(|(i, slot)| scorecard.verdicts.contains_key(slot.slot.as_str()).then_some(i)).collect();
    let base = type_::reply_table(&s.settings_panel.settings.reply_size).features("'tnum' 1");
    let medium = TextStyle { weight: 500.0, ..base };
    let bold = TextStyle { weight: 600.0, ..base };
    let px = l.t.px("space-3");
    let py = l.t.px("space-2");
    let first = if scorecard.by_judge { "The judge’s points" } else { "What a good answer does" };

    let verdict_at = |i: usize, at: usize| scorecard.verdicts[slots[i].slot.as_str()].get(at).and_then(Option::as_ref);
    let caption = |words: &str, font| rune::text::measure(words, &[], font, None).0;
    let mut mins = std::iter::once(POINT_MIN.max(caption(first, medium) + 2.0 * px))
        .chain(shown.iter().map(|&i| VERDICT_MIN.max(caption(&names[i], medium) + 2.0 * px))).collect::<Vec<_>>();
    let mut widths = mins.clone();
    for (at, point) in scorecard.points.iter().enumerate() {
        let weight = scorecard.weights.as_ref().and_then(|w| w.get(at).copied()).unwrap_or(1);
        let badge = if weight > 1 {
            caption(&format!("×{weight}"), type_::BENCHMARK_RUN_STATE) + py
        } else { 0.0 };
        widths[0] = widths[0].max((caption(point, medium) + badge + 2.0 * px).min(POINT_MAX));
        for (n, &i) in shown.iter().enumerate() {
            if let Some(v) = verdict_at(i, at) {
                widths[n + 1] = widths[n + 1].max((caption(&v.why, type_::COMPARE_VERDICT_WHY) + 2.0 * px).min(VERDICT_MAX));
            }
        }
    }
    let scores: Vec<_> = shown.iter().map(|&i| score_of(
        scorecard.verdicts.get(slots[i].slot.as_str()).map(Vec::as_slice), scorecard.weights.as_deref(),
    )).collect();
    let best = scores.iter().map(|s| s.0).max();
    let alone = best.is_some_and(|b| scores.iter().filter(|s| s.0 == b).count() == 1);
    let score = |met, of| format!("{met} of {of}");
    let check_shown = shown.iter().any(|&i| checks[i].is_some());
    let span_shown = shown.iter().any(|&i| spans[i].is_some());
    let cost_shown = !veiled && shown.iter().any(|&i| costs[i].is_some());
    for (n, &i) in shown.iter().enumerate() {
        let (met, of) = scores[n];
        let mut receipt = caption(&score(met, of), bold);
        if check_shown { receipt = receipt.max(caption(&check_word(checks[i].as_ref()), base)); }
        if span_shown { receipt = receipt.max(caption(spans[i].as_deref().unwrap_or("—"), base)); }
        if cost_shown { receipt = receipt.max(caption(costs[i].as_deref().unwrap_or("—"), base)); }
        mins[n + 1] = mins[n + 1].max(receipt + 2.0 * px);
        widths[n + 1] = widths[n + 1].max(mins[n + 1]);
    }
    // The scroll wrapper may be narrower than the sum of the CSS minimums. Lose spare column room before scrolling.
    let room = s.compare.scroll.port[2].min(720.0) - l.t.px("space-5") * 4.0;
    let ideal = widths.iter().sum::<f32>();
    let minimum = mins.iter().sum::<f32>();
    if ideal > room && ideal > minimum {
        let fraction = ((room - minimum) / (ideal - minimum)).clamp(0.0, 1.0);
        for (width, floor) in widths.iter_mut().zip(mins) { *width = floor + (*width - floor) * fraction; }
    }
    let secondary = l.c("text-secondary");
    let primary = l.c("text-primary");
    let cell = |i, role, body| col().w(widths[i]).shrink_weight(0.0).px(px).py(py).role(role).child(body);
    let head = std::iter::once(first).chain(shown.iter().map(|&i| names[i].as_str())).enumerate()
        .fold(row().role("row"), |head, (i, words)| {
            head.child(cell(i, "columnheader", text(words.to_owned()).font(medium).color(secondary)))
        });
    let rule = |ink| el().w_full().h(1.0).fill(l.c(ink)); // shell.css:14699–14702,19064–19068
    let mut table = col().key("compare-scorecard-table").role("table").w(widths.iter().sum()).shrink_weight(0.0)
        .child(head).child(rule("border-hairline"));
    for (at, point) in scorecard.points.iter().enumerate() {
        let weight = scorecard.weights.as_ref().and_then(|w| w.get(at).copied()).unwrap_or(1);
        let mut prompt = row().wrap().center_y().gap(py).child(text(point.clone()).font(medium).color(secondary).shrink().wrap());
        if weight > 1 {
            prompt = prompt.child(text(format!("×{weight}")).font(type_::BENCHMARK_RUN_STATE).color(l.c("text-muted"))
                .help(format!("Counts {weight} times in the score")));
        }
        let mut line = row().role("row").child(cell(0, "rowheader", prompt));
        for (n, &i) in shown.iter().enumerate() {
            let slot = slots[i].slot.as_str();
            let key = format!("compare-verdict-{slot}-{at}");
            let verdict = verdict_at(i, at);
            let lead = match verdict {
                Some(v) => text(if v.met { "met" } else { "not met" })
                    .font(medium).color(l.c(if v.met { "green-text" } else { "red-text" })),
                None => text("not scored").font(base).color(l.c("text-muted")),
            };
            let mut signal = row().center_y().gap(py).child(lead.key(key.clone()));
            if let Some((met, of)) = verdict.and_then(|v| v.votes).filter(|(_, of)| *of > 1) {
                let label = format!("{met} of {of} judges said met");
                let dots = row().gap(3.0).role("img").label(label.clone()).help(label)
                    .children((0..of).map(|n| {
                        let hit = n < met;
                        el().key(format!("{key}-vote-{n}")).size(6.0, 6.0)
                            .radius(crate::look::shape::COMPARE_VOTE_DOT)
                            .border(1.0, l.c(if hit { "green-text" } else { "border-strong" }))
                            .fill(if hit { l.c("green-text") } else { rune::Color::TRANSPARENT })
                    }));
                signal = signal.child(dots);
            }
            let contents = col().gap(l.t.px("space-1")).child(signal).children(verdict.filter(|v| !v.why.is_empty())
                .map(|v| text(v.why.clone()).font(type_::COMPARE_VERDICT_WHY).color(secondary).wrap()));
            line = line.child(cell(n + 1, "cell", contents));
        }
        table = table.child(line);
        if at + 1 != scorecard.points.len() { table = table.child(rule("border-hairline")); }
    }
    let mut score_row = row().role("row").child(cell(0, "rowheader", text("Score").font(medium).color(secondary)));
    for (n, (met, of)) in scores.into_iter().enumerate() {
        score_row = score_row.child(cell(n + 1, "cell", text(score(met, of)).font(bold)
            .color(if alone && Some(met) == best { l.c("green-text") } else { primary })));
    }
    table = table.child(rule("border-control")).child(score_row);
    let receipt_row = |name, receipt: &dyn Fn(usize) -> (String, Color)| {
        shown.iter().enumerate().fold(row().role("row").child(cell(0, "rowheader", text(name).font(medium).color(secondary))),
            |r, (n, &i)| {
                let (words, color) = receipt(i);
                r.child(cell(n + 1, "cell", text(words).font(base).color(color)))
            })
    };
    if check_shown {
        table = table.child(receipt_row("Your check", &|i| {
            let check = checks[i].as_ref();
            let color = match check.map(|c| c.outcome) {
                Some(JudgedCheckOutcome::Passed) => p.green,
                None | Some(JudgedCheckOutcome::Running) => primary,
                _ => p.amber,
            };
            (check_word(check).to_owned(), color)
        }));
    }
    if span_shown { table = table.child(receipt_row("Time", &|i| (spans[i].as_deref().unwrap_or("—").into(), primary))); }
    if cost_shown { table = table.child(receipt_row("Spent", &|i| (costs[i].as_deref().unwrap_or("—").into(), primary))); }

    col().key("compare-scorecard").w_full().min_w(0.0).mt(l.t.px("space-1")).mb(l.t.px("space-3")).scroll_x()
        .child(table)
        .children(scorecard.by_judge.then(|| text("No points were written, so the judge set these from your request.")
            .font(type_::LABEL).color(l.c("text-muted")).wrap()))
}
