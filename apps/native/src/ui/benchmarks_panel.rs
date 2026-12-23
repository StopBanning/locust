use super::*;
use locust_core::benchmark::{
    AcrossRow, BenchmarkEntry, across_benchmarks, benchmark_leader, benchmark_models_line,
    cost_cell, leader_parts, ordered_benchmarks,
};
use locust_core::compare::RerunStep;
use locust_core::ledger::duration_text;

pub(super) fn open(s: &mut State) {
    crate::pages::show(s, crate::pages::Page::Benchmarks);
}

pub(super) fn view(s: &State, p: &Palette) -> El {
    let entries = crate::compare_view::benchmark_entries(s);
    draw(s, p, &entries, chrono::Utc::now().timestamp_millis())
}

/// The actual screen and the preview use the same order, including the clock passed to shortAgo.
fn draw(s: &State, p: &Palette, entries: &[BenchmarkEntry], now_ms: i64) -> El {
    use crate::conversation_board::{SCREEN_META, SCREEN_TITLE};
    let l = crate::look::controls::Look::of(p);
    let ordered = ordered_benchmarks(entries);
    let total_runs: usize = entries.iter().map(|e| e.runs).sum();
    let meta = match entries.len() {
        0 => "none yet".into(),
        1 => format!("1 benchmark · {total_runs} runs"),
        n => format!("{n} benchmarks · {total_runs} runs"),
    };

    // ScreenHeader: 3f8b2e0b2 shell.css:11529–11536, :25967–25971 and :26130–26135.
    let header = row().key("benchmarks-header").w_full().h(60.0)
        .px(l.t.px("space-7")).gap(l.t.px("space-5")).center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout()
        .fill(l.c("bg-chrome"))
        .child(text("Benchmarks").key("benchmarks-title").font(SCREEN_TITLE).color(l.c("text-primary")))
        .child(text(meta).key("benchmarks-meta").font(SCREEN_META).color(l.c("text-muted")));

    let body = if entries.is_empty() {
        // .lc-empty and its paragraphs: 3f8b2e0b2 shell.css:3342–3378, :5776–5781 and :3020–3025.
        // Reserve the standard 10px scrollbar on both edges, even with no scroll (shell.css:18082–18085).
        let note = type_::BODY.lh(type_::BODY.size * 1.6);
        col().key("benchmarks-empty").w_full().items_center()
            .px(l.t.px("space-6") + 10.0).py(l.t.px("space-8"))
            .child(text("A benchmark is a comparison its judge scored, run again: the same models on the same question, scored on the same points, so one lucky run does not decide which model a teammate uses.")
                .key("benchmarks-empty-explanation").font(type_::BODY).color(l.c("text-muted")).pretty_lines())
            .child(text("Compare two models, ask a judge to score them, then press Run 3 more times.")
                .key("benchmarks-empty-how").font(note).color(l.c("text-muted")).max_w(ch(note, 46.0)).pretty_lines())
    } else {
        // .lc-benchmarks and its two cards (3f8b2e0b2 shell.css:17505–17520): both have the same outer margins.
        let row_slices: Vec<&[locust_core::benchmark::BenchmarkRow]> =
            entries.iter().map(|e| e.rows.as_slice()).collect();
        let across = across_benchmarks(&row_slices);
        let mut body = col().key("benchmarks-body").w_full().px(l.t.px("space-7")).pb(l.t.px("space-6"));
        if !across.is_empty() {
            body = body.child(render_across(&across, &s.settings_panel.settings.reply_size, &l));
        }
        let list = setting_card(&l).key("benchmarks-list").clip_rounded(l.t.px("radius-card"));
        body.child(ordered.iter().enumerate().fold(list, |list, (i, entry)| {
            list.child(render_row(s, entry, now_ms, i == 0, &l))
        }))
    };

    col().key("benchmarks-screen").role("region").label("Benchmarks").grow(1.0).h_full().fill(p.bg)
        .child(header)
        .child(col().grow(1.0).w_full().scroll(ScrollSpec { stick_bottom: false }).child(body))
}

fn ch(font: rune::TextStyle, n: f32) -> f32 {
    rune::text::measure("0", &[], font, None).0 * n
}

// .lc-settingcard (3f8b2e0b2 shell.css:12472–12479) under .lc-benchmarks (:17509 and :17514).
fn setting_card(l: &crate::look::controls::Look) -> El {
    col().w_full().mt(l.t.px("space-4")).radius(l.t.px("radius-card"))
        .fill(l.c("bg-raised")).border(1.0, l.c("border-card")).border_layout()
}

struct AcrossCell {
    words: String,
    weight: f32,
    ink: &'static str,
    role: &'static str,
}

fn across_cell(words: impl Into<String>, weight: f32, ink: &'static str, role: &'static str) -> AcrossCell {
    AcrossCell { words: words.into(), weight, ink, role }
}

fn across_rows(rows: &[AcrossRow], checked: bool) -> Vec<Vec<AcrossCell>> {
    let best = rows.iter().filter_map(|r| r.score).max();
    let alone = best.is_some_and(|b| rows.iter().filter(|r| r.score == Some(b)).count() == 1);
    let mut headers = vec!["Model", "Benchmarks", "Score", "Met every point"];
    if checked {
        headers.push("Check passed");
    }
    headers.extend(["Time a task", "Cost a task"]);
    let head = headers.into_iter().map(|name| across_cell(name, 500.0, "text-secondary", "columnheader")).collect();
    std::iter::once(head).chain(rows.iter().map(|r| {
        let value = |words| across_cell(words, 400.0, "text-primary", "cell");
        let every = if r.scored == 0 { "—".into() } else { format!("{} of {}", r.every_point, r.scored) };
        let mut row = vec![
            across_cell(r.name.clone(), 500.0, "text-secondary", "rowheader"),
            value(r.benchmarks.to_string()),
            across_cell(
                r.score.map_or_else(|| "not scored".into(), |score| score.to_string()),
                600.0,
                if alone && r.score == best { "green-text" } else { "text-primary" },
                "cell",
            ),
            value(every),
        ];
        if checked {
            let (words, ink) = if r.checked == 0 {
                ("—".into(), "text-primary")
            } else {
                let ink = if r.check_passed == r.checked { "green-text" } else { "amber-text" };
                (format!("{} of {}", r.check_passed, r.checked), ink)
            };
            row.push(across_cell(words, 400.0, ink, "cell"));
        }
        row.extend([
            value(r.span_ms.map_or_else(|| "—".into(), duration_text)),
            value(cost_cell(r.cost.as_ref(), &r.model)),
        ]);
        row
    })).collect()
}

fn render_across(rows: &[AcrossRow], reply_size: &str, l: &crate::look::controls::Look) -> El {
    let checked = rows.iter().any(|r| r.checked > 0);
    let rows = across_rows(rows, checked);
    let font = type_::reply_table(reply_size).features("'tnum' 1");
    let px = l.t.px("space-3");
    let py = l.t.px("space-2");
    let mut widths = vec![0.0f32; rows[0].len()];
    // .lc-table takes its width from the unwrapped cells, not fractions of the screen.
    for cells in &rows {
        for (cell, width) in cells.iter().zip(&mut widths) {
            let face = rune::TextStyle { weight: cell.weight, ..font };
            *width = width.max(rune::text::measure(&cell.words, &[], face, None).0 + 2.0 * px);
        }
    }
    let mut table = col().key("benchmarks-table").role("table").w(widths.iter().sum());
    let tail = rows.len() - 1;
    for (i, cells) in rows.into_iter().enumerate() {
        let key = if i == 0 { "across-header".to_owned() } else { format!("across-row-{i}") };
        let line = cells.into_iter().zip(&widths).enumerate().fold(row().key(key).role("row"), |line, (j, (cell, width))| {
            line.child(text(cell.words).key(format!("across-cell-{i}-{j}"))
                .w(*width).px(px).py(py).no_wrap().role(cell.role)
                .font(rune::TextStyle { weight: cell.weight, ..font }).color(l.c(cell.ink)))
        });
        table = table.child(line);
        // The last tbody row drops only the td rules; its row-header th keeps its border.
        let width = if i == tail { widths[0] } else { widths.iter().sum() };
        table = table.child(el().key(format!("across-rule-{i}")).w(width).h(1.0).fill(l.c("border-hairline")).a11y_hidden());
    }

    let note = format!(
        "Each model's score is the average of its scores in the benchmarks it ran in, each benchmark counted once. Met every point{} its runs in all of them.",
        if checked { " and Check passed count" } else { " counts" }
    );
    // .lc-benchmarks__across, .lc-compare__recordlabel, .lc-compare__judgenote: 3f8b2e0b2 shell.css:17514, :14524, :14555.
    setting_card(l).key("benchmarks-across").role("region").label("Across your benchmarks")
        .padding(l.t.px("space-4")).gap(py)
        .child(text("ACROSS YOUR BENCHMARKS")
            .font(l.ty.label.tracking(l.ty.label.size * 0.06)).color(l.c("text-muted")))
        .child(col().key("benchmarks-table-scroll").w_full().min_w(0.0).mt(py).mb(py).scroll_x().child(table))
        .child(text(note).key("benchmarks-across-note").font(type_::LABEL).color(l.c("text-muted")).wrap())
}

fn chip(l: &crate::look::controls::Look) -> El {
    row().gap(l.t.px("space-2")).px(l.t.px("space-2")).py(2.0).center_y()
        .radius(l.t.px("radius-control")).border(1.0, l.c("border-strong")).border_layout()
}

fn render_row(s: &State, entry: &BenchmarkEntry, now_ms: i64, first: bool, l: &crate::look::controls::Look) -> El {
    use crate::look::{controls::glyph, icons::{CHEVRON_RIGHT, TARGET}};
    let models_line = benchmark_models_line(&entry.models);
    let judge_part = entry.judge_name.as_deref().map(|n| format!(" · judged by {n}")).unwrap_or_default();
    let changes_part = if entry.changes { " · changes files" } else { "" };
    let meta = format!("{models_line} · {} runs{judge_part}{changes_part}", entry.runs);
    let ink_muted = l.c("text-muted");
    let chip_key = format!("benchmark-chip-{}", entry.compare_id);
    let green = l.c("green-text");
    let desc = type_::BODY;
    let caption = type_::SIDEBAR_MONO_CAPTION.lh(type_::SIDEBAR_MONO_CAPTION.size * type_::LEADING);

    let chip_el = if let Some(prog) = &entry.progress {
        let prefix = if prog.of == 1 { "running once more".into() } else { format!("running again, {} of {}", prog.run, prog.of) };
        let step = match prog.step {
            RerunStep::Checking => "waiting for checks",
            RerunStep::Judging => "judging",
            RerunStep::Answering => "answering",
        };
        let words = format!("{prefix} · {step}");
        chip(l).role("status").label(words.clone())
            .child(crate::working_spark::working_spark(l, format!("{chip_key}-spark")))
            .child(text(words).font(desc.mono()).color(l.c("text-secondary")).no_wrap())
    } else if let Some(leader) = benchmark_leader(&entry.rows) {
        let (who, tie) = leader_parts(&leader.names);
        let mut names = row().gap(0.3 * desc.size).center_y()
            .child(text(who).key("benchmark-leader").font(desc).color(l.c("text-secondary"))
                .max_w(ch(desc, 26.0)).truncate());
        if tie {
            names = names.child(text("tie").key("benchmark-tie").font(desc).color(l.c("text-secondary")).no_wrap());
        }
        let score = desc.mono().features("'tnum' 1");
        chip(l)
            .help(format!("{}: the best score, out of 100, averaged over the runs the judge scored", leader.names.join(", ")))
            .child(names)
            .child(el().key("benchmark-meter").size(44.0, 4.0).radius(crate::look::shape::BENCHMARKS_PANEL_RENDER_ROW_BENCHMARK_METER).clip_rounded(crate::look::shape::BENCHMARKS_PANEL_RENDER_ROW_BENCHMARK_METER)
                .fill(l.c("border-card")).a11y_hidden()
                .child(el().key("benchmark-meter-fill").size(44.0 * leader.score as f32 / 100.0, 4.0)
                    .radius(crate::look::shape::BENCHMARKS_PANEL_RENDER_ROW_BENCHMARK_SCORE).fill(green)))
            .child(text(leader.score.to_string()).key("benchmark-score").font(score).color(green)
                .min_w(ch(score, 3.0)).align(rune::Align::End).no_wrap())
    } else {
        chip(l).child(text("not scored yet").font(desc.mono()).color(ink_muted).no_wrap())
    };

    let cid = entry.compare_id.clone();
    let owner = entry.teammate_id.as_ref().and_then(|id| s.teammates.iter().find(|t| &t.id == id));
    let face = owner.map_or_else(
        || glyph(l, &TARGET, 14.0, Some(ink_muted)).key("benchmark-target"),
        |t| crate::look::faces::worn_face(s, &format!("benchmark-{}", entry.compare_id), &t.id, &t.name, s.looks.get(&t.id), 22.0, l),
    );
    let ago = crate::rail::short_ago(Some(&entry.last_at), now_ms).unwrap_or_default();
    let question = rune::TextStyle { weight: 500.0, ..type_::SIDEBAR_HEAD }.lh(14.0 * type_::LEADING);
    // 3f8b2e0b2 shell.css:17522–17586. One button, which rechecks its id before leaving the list.
    let mut row = row().key(format!("benchmark-row-{cid}")).w_full().px(l.t.px("space-4")).py(l.t.px("space-3"))
        .gap(l.t.px("space-3")).center_y().hover_group_focus().hover(l.c("bg-raised-2"))
        .focus_highlight(l.c("bg-raised-2")).cursor(rune::Cursor::Pointer).focusable(true)
        .role("button").label(entry.question.clone());
    if !first {
        row = row.border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-card")).border_layout();
    }
    row.child(el().key("benchmark-face").size(22.0, 22.0).self_start().mt(1.0).center().child(face))
        .child(col().grow(1.0).min_w(0.0).shrink().gap(2.0)
            .child(text(entry.question.clone()).key("benchmark-question").font(question)
                .color(l.c("text-name")).help(entry.question.clone()).truncate())
            .child(text(meta).key("benchmark-row-meta").font(caption).color(ink_muted).truncate()))
        .child(chip_el.key(chip_key))
        .child(text(ago).key("benchmark-ago").font(caption).color(ink_muted)
            .min_w(ch(caption, 3.0)).align(rune::Align::End).no_wrap())
        .child(glyph(l, &CHEVRON_RIGHT, 14.0, Some(ink_muted)).key("benchmark-chevron").group_color(l.c("text-primary")))
        .on_press_tx(move |s: &mut State, tx| open_comparison(s, &cid, tx))
}

/// App.tsx openBenchmark: select the kept answer's latest mission, or the first mission, then open the comparison.
fn open_comparison(s: &mut State, cid: &str, tx: &mut Tx) {
    if !crate::pages::is(s, crate::pages::Page::Benchmarks) {
        return;
    }
    let Some(origin) = s.compare.compares.iter().find(|c| c.compare_id == cid && c.rerun_of.is_none() && !c.reruns.is_empty())
    else {
        return;
    };
    let mission = origin.kept.as_ref().and_then(|kept| origin.slots.iter().find(|slot| slot.slot == kept.slot))
        .and_then(|slot| slot.mission_ids.last())
        .or_else(|| origin.slots.iter().find_map(|slot| slot.mission_ids.first()));
    if let Some(item) = mission.and_then(|id| s.recent.iter().find(|row| &row.id == id)).cloned() {
        crate::open_recent(s, item, tx);
    }
    crate::sidebar::open_comparison(s, cid);
    // App.tsx:5468–5469 and CompareBenchmark.tsx:61–66: reveal this section once.
    tx.scroll_key_to("compare-benchmark", 0.0);
}

#[cfg(test)]
#[path = "benchmarks_port_tests.rs"]
mod benchmarks_port_tests;

#[cfg(test)]
mod benchmark_job97_tests {
    use super::*;
    use rune::{Env, FontSmoothing, Runtime, render::KIND_GLYPH};

    // case: shell.css:3010–3015 — `.lc-empty__how` stops at 46ch, so on a wide screen it wraps well short of the panel.
    #[test]
    fn the_empty_how_note_stops_at_46ch_on_a_wide_screen() {
        let _scope = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        let mut rt = Runtime::with_text(State::default(),
            |s, cx| draw(s, &Palette::new(cx.system_dark()), &[], 1_791_799_200_000),
            (1200.0, 600.0), Env::new(true, 1.0), fonts);
        rt.frame(0.0);
        rt.frame(0.016);
        let how = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("benchmarks-empty-how")).expect("the how note");
        let note = type_::BODY.lh(type_::BODY.size * 1.6);
        assert!(how.rect[2] <= ch(note, 46.0) + 0.01, "46ch cap: {:?} against {}", how.rect, ch(note, 46.0));
        assert!(how.rect[3] > note.line_height * 1.5, "the note wraps at the cap: {:?}", how.rect);
    }

    #[test]
    fn both_empty_benchmark_paragraphs_wrap_without_an_orphaned_last_word() {
        // case: BenchmarksScreen.tsx:128–135 and shell.css:5776–5781 apply pretty
        // wrapping to both paragraphs. At a narrow width Chromium never leaves
        // just "uses." or "times." on the last line where ordinary wrapping does.
        const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
        let paragraph = CSS.split_once(".lc-empty p {").unwrap().1.split_once('}').unwrap().0;
        assert!(paragraph.contains("text-wrap: pretty"));
        let mut checked = 0;
        for dark in [true, false] {
            for smoothing in [FontSmoothing::Off, FontSmoothing::On] {
                let _scope = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
                let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
                fonts.set_font_smoothing(smoothing);
                let mut rt = Runtime::with_text(State::default(),
                    |s, cx| draw(s, &Palette::new(cx.system_dark()), &[], 1_791_799_200_000),
                    (277.0, 420.0), Env::new(dark, 1.0), fonts);
                let tail_glyphs = |rt: &Runtime<State>, key: &str, step: f32| {
                    let [x, y, w, h] = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key))
                        .expect("the empty Benchmark explanation").rect;
                    assert!(h > step * 1.5, "the test must wrap the paragraph");
                    // Use glyph centres: ascenders and descenders can straddle a line,
                    // but its centre belongs to only one paragraph and line box.
                    rt.instances.iter().filter(|i| i.params[1] == KIND_GLYPH).filter(|i| {
                        let [gx, gy, gw, gh] = i.rect;
                        let gx = gx + gw * 0.5;
                        let gy = gy + gh * 0.5;
                        gx >= x && gx < x + w && gy >= y + h - step && gy < y + h
                    }).count()
                };
                rt.frame(0.0);
                let explanation = tail_glyphs(&rt, "benchmarks-empty-explanation", type_::BODY.line_height);
                let how = tail_glyphs(&rt, "benchmarks-empty-how", type_::BODY.size * 1.6);
                assert!(explanation > "uses.".len(), "the explanation leaves a one-word last line ({explanation} glyphs)");
                assert!(how > "times.".len(), "the directions leave a one-word last line ({how} glyphs)");
                checked += 1;
            }
        }
        assert_eq!(checked, 4);
    }
}
