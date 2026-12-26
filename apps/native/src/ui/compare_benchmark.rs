//! The comparison's own benchmark: Electron CompareBenchmark.tsx at 3f8b2e0b2.
use super::*;
use rune::TextStyle;
use crate::look::{controls::{self, Look, Tone}, type_};
use locust_core::benchmark::{benchmark_chart, benchmark_note, cost_cell, step_words};
use locust_core::compare::rerun_refusal_of;

// App.tsx:5330, used when setting the model did not change the teammate.
fn model_refused(name: &str) -> String {
    format!("{name}'s model could not be set. Nothing was changed.")
}

pub(super) struct SettingModel {
    key: String,
    comparison: String,
    teammate: String,
    store: crate::store::Store,
    work: rune::Latest<Result<(String, String), String>>,
}

// App.tsx:5317–5348. Keep the store authoritative, not just the drawn teammate. Notice when a
// press from an old frame points at another comparison, or a model is being set already.
fn use_model(s: &mut State, origin: &str, owner: &str, row: &BenchmarkRow) {
    if s.compare.active_id.as_deref() != Some(origin) || s.compare.benchmark_using.is_some() {
        return;
    }
    let Some(cmp) = s.compare.compares.iter().find(|cmp| cmp.compare_id == origin) else { return };
    if cmp.teammate_id.as_deref() != Some(owner)
        || has_column_instructions(cmp)
        || !s.teammates.iter().any(|tm| tm.id == owner)
    {
        return;
    }
    let Some(store) = s.data.clone() else { return };
    let work = s.people_panel.month_job.sibling();
    s.compare.benchmark_problem = None;
    work.request((store.clone(), owner.to_owned(), row.clone()), |(store, owner, row)| {
        let people = locust_core::people::team(&store)?;
        let target = people["teammates"].as_array()
            .and_then(|all| all.iter().find(|t| t["teammateId"].as_str() == Some(owner.as_str())))
            .ok_or("Unknown teammate")?;
        let mode = target["route"]["mode"].as_str().unwrap_or("accept-edits");
        let mut route = serde_json::json!({"runtime": row.runtime, "model": row.model, "mode": mode});
        if let Some(effort) = row.effort {
            route["effort"] = serde_json::json!(effort);
        }
        if !locust_core::people::is_teammate_route(&route) {
            return Err(model_refused(target["name"].as_str().unwrap_or("The teammate")));
        }
        locust_core::people::remember_route(&store, &owner, &route)?;
        let saved = locust_core::people::team(&store)?;
        if !saved["teammates"].as_array().is_some_and(|teammates| teammates.iter()
            .any(|t| t["teammateId"].as_str() == Some(owner.as_str()) && t["route"] == route))
        {
            return Err(model_refused(target["name"].as_str().unwrap_or("The teammate")));
        }
        Ok((row.runtime, row.model))
    });
    s.compare.benchmark_using = Some(SettingModel {
        key: row.key.clone(), comparison: origin.to_owned(), teammate: owner.to_owned(), store, work,
    });
}

pub(super) fn poll_use_model(s: &mut State) -> bool {
    if !s.compare.benchmark_using.as_ref().is_some_and(|set| !set.work.is_pending()) {
        return false;
    }
    let Some(set) = s.compare.benchmark_using.take() else { return false };
    if !s.data.as_ref().is_some_and(|store| store.root() == set.store.root() && store.electron() == set.store.electron()) {
        return true;
    }
    match set.work.take() {
        Some(Ok((runtime, model))) => {
            if let Some(t) = s.teammates.iter_mut().find(|tm| tm.id == set.teammate) {
                t.runtime = Some(runtime);
                t.model = Some(model);
                t.account = None;
            }
        }
        Some(Err(why)) => s.compare.benchmark_problem = Some((set.comparison, why)),
        None => {}
    }
    true
}

struct Run {
    id: String,
    state: String,
    done: bool,
}

// App.tsx:5395–5408: the state of the run, not the state of the rerun batch, and only
// terminal runs are the denominator of “answered N of M runs”.
fn describe_run(s: &State, cmp: &Compare, inputs: &BenchmarkRunInput) -> Run {
    let working = |id: &String| s.compare.snapshots.get(id).is_some_and(|snap| snap.running);
    let answering = cmp.slots.iter().flat_map(|col| &col.mission_ids).any(working);
    let judging = newest_judge_mission_ids(cmp.judge.as_ref()).iter().any(|id| {
        s.compare.snapshots.get(id).is_some_and(|snap| snap.running)
    });
    let over = cmp.rerun_of.is_none() || cmp.settled;
    let answered = inputs.answers.iter().filter(|answer| answer.answered).count();
    let state = if answering {
        "answering…".to_owned()
    } else if judging {
        "judging…".to_owned()
    } else if inputs.answers.iter().any(|answer| answer.of.is_some()) {
        "scored".to_owned()
    } else if !over {
        "waiting".to_owned()
    } else if answered < 2 {
        format!("not scored · {answered} of {} answered", inputs.answers.len())
    } else if cmp.judge.is_some() {
        "not scored · the judge gave no scores".to_owned()
    } else {
        "not scored".to_owned()
    };
    Run { id: cmp.compare_id.clone(), state, done: over && !answering && !judging }
}

fn owns_benchmark(s: &State, id: &str) -> bool {
    s.compare.active_id.as_deref() == Some(id)
}

fn open_benchmark_run(s: &mut State, id: &str, run: &str) {
    if owns_benchmark(s, id)
        && (id == run || s.compare.compares.iter().any(|cmp| cmp.compare_id == id && cmp.reruns.iter().any(|child| child == run)))
    {
        s.compare.active_id = Some(run.to_owned());
    }
}

fn note(l: &Look, words: impl Into<String>) -> El {
    text(words.into()).font(type_::LABEL).color(l.c("text-muted")).wrap()
}

// CompareBenchmark.tsx:147: free is the model's suffix plus zero/missing dollars, not a
// rendering of an unreported cost for every model.
fn cost(row: &BenchmarkRow) -> String {
    if row.model.to_ascii_lowercase().ends_with("-free") && row.cost.as_ref().and_then(|c| c.usd).unwrap_or(0.0) == 0.0 {
        "free".into()
    } else {
        cost_cell(row.cost.as_ref(), &row.model)
    }
}

pub(super) fn section(s: &State, origin: &Compare, p: &Palette, l: &Look) -> El {
    let prog = s.compare.rerun_progress.lock().unwrap_or_else(|e| e.into_inner())
        .iter().find(|pr| pr.origin_id == origin.compare_id).cloned();
    let three_judges = origin.judge.as_ref().is_some_and(|j| !j.panel.is_empty());
    let setups = has_column_instructions(origin);
    let same_start = origin.base.as_deref().map(|b| format!(", from commit {}", &b[..b.len().min(7)])).unwrap_or_default();
    let inputs = benchmark_runs_for(s, origin);
    let runs: Vec<_> = inputs.iter().filter_map(|input| {
        let cmp = if input.compare_id == origin.compare_id { origin } else {
            s.compare.compares.iter().find(|cmp| cmp.compare_id == input.compare_id)?
        };
        Some(describe_run(s, cmp, input))
    }).collect();
    let reran = runs.len() > 1;
    let mut rows = benchmark_rows(&inputs);
    // benchmark.ts:131 uses a stable sort: ties keep the comparison's recorded column order.
    let order = |key: &str| inputs.iter().flat_map(|run| &run.answers).position(|answer| answer.key == key);
    rows.sort_by_key(|row| (
        std::cmp::Reverse(row.score),
        row.span_ms.unwrap_or(u64::MAX),
        order(&row.key),
    ));
    let actions = |buttons| row().gap(l.t.px("space-2")).flex_wrap().center_y().children(buttons);

    let action_line = if let Some(why) = rerun_refusal_of(origin) {
        note(l, why)
    } else if let Some(pr) = &prog {
        let id = origin.compare_id.clone();
        actions(vec![
            row().gap(6.0) // shell.css:14748–14754
                .center_y().role("status")
                .child(crate::working_spark::working_spark(l, "benchmark-progress-spark"))
                .child(text(step_words(pr, three_judges)).font(type_::BODY).color(l.c("text-secondary"))),
            controls::button(l, "Stop", Tone::Neutral, false).key("benchmark-stop")
                .on_press(move |s: &mut State| {
                    if owns_benchmark(s, &id) { stop_benchmark_rerun(s); }
                }),
        ])
    } else {
        let id = origin.compare_id.clone();
        let run_action = move |times| {
            let id = id.clone();
            move |s: &mut State| {
                if owns_benchmark(s, &id) { start_benchmark_rerun(s, times); }
            }
        };
        // CompareBenchmark.tsx:81–82, App.tsx:5425 (3f8b2e0b2):
        // an unanswered start holds both actions. The cleanup refusal remains
        // pressable and explains why it cannot go, as before.
        let busy = s.compare.rerun_start.is_pending();
        let three = (if reran { controls::button(l, "Run 3 more times", Tone::Neutral, busy) }
             else { controls::primary_button(l, "Run 3 more times", busy) })
                .key("benchmark-run-3");
        let one = controls::button(l, "Run once more", Tone::Neutral, busy)
                .key("benchmark-run-1");
        actions(vec![
            if busy { three } else { three.on_press(run_action(3)) },
            if busy { one } else { one.on_press(run_action(1)) },
        ])
    };

    // .lc-benchmark, shell.css:14717–14723. It is a column under the answers, not a card.
    let inset = l.t.px("space-5");
    let mut section = col().key("compare-benchmark").role("group").label("Your benchmark")
        .w_full().max_w(720.0).self_start().px(inset * 2.0).pb(inset).gap(l.t.px("space-3"));
    let head = |words| text(words).font(type_::COMPARE_RECORD_LABEL).color(l.c("text-muted"));
    let problem = s.compare.benchmark_problem.as_ref().filter(|(id, _)| id == &origin.compare_id);
    let problem_line = |why: &str| text(why.to_owned()).key("benchmark-problem").role("status")
        .font(type_::BODY_INHERITED).color(l.c("amber-text")).wrap();

    if !reran {
        let judge = if three_judges { "the same three judges" } else { "the same judge" };
        let lead = if setups {
            format!("One run can be luck. Run the three setups again and keep the one whose scores hold: the same model and the same question{same_start}, each setup with its own instructions, scored by {judge} on the same points.")
        } else {
            format!("One run can be luck. Run this comparison again and see whether the scores hold: the same models, the same question{same_start}, scored by {judge} on the same points.")
        };
        section = section.child(head("YOUR BENCHMARK".to_owned()))
            .child(text(lead).key("benchmark-lead").font(type_::BENCHMARK_LEAD).color(l.c("text-secondary")).wrap().pretty_lines())
            .child(action_line);
        if let Some((_, why)) = problem { section = section.child(problem_line(why)); }
        // CompareBenchmark.tsx:97, shared/machine-words.ts:19–21.
        let platform = crate::os_hosts::node_platform();
        let tray = if platform == "darwin" { "menu bar" } else { "tray" };
        return section.child(note(l, format!("The runs go one after another and keep going with the window in the {tray}. They belong to this comparison, not to the conversation list."))
            .key("benchmark-tray-note"));
    }

    section = section.child(row().w_full().flex_wrap().center_y().justify_between()
        .gaps(l.t.px("space-2"), l.t.px("space-4"))
        .child(head(format!("YOUR BENCHMARK · {} RUNS", runs.len()))).child(action_line));
    if let Some((_, why)) = problem { section = section.child(problem_line(why)); }
    let scored_runs = runs.iter().filter(|run| run.state == "scored").count();
    let done_runs = runs.iter().filter(|run| run.done).count();
    let checked = rows.iter().any(|r| r.checked > 0);
    section = section.child(table(s, origin, &rows, done_runs, checked, p, l))
        .child(note(l, benchmark_note(scored_runs, checked)).key("benchmark-note"));
    if let Some(chart) = benchmark_chart(&rows) {
        section = section.child(crate::compare_chart::score_chart(&chart, l));
    }

    let choices = runs.iter().enumerate().map(|(idx, r)| {
        let label = if idx == 0 { "Run 1 · this one".into() } else { format!("Run {}", idx + 1) };
        let cid = r.id.clone();
        let origin_id = origin.compare_id.clone();
        pill(l, &label, r)
            .on_press(move |s: &mut State| open_benchmark_run(s, &origin_id, &cid))
    });
    let ask = if setups { "the same model the same question under each setup’s instructions" } else { "the same models the same question" };
    let judge = if three_judges { "the same three judges score" } else { "the same judge scores" };
    section.child(row().w_full().flex_wrap().gap(l.t.px("space-2")).role("group").label("Its runs").children(choices))
        .child(note(l, format!("Each run asks {ask}{same_start}, and {judge} it on the same points."))
            .key("benchmark-ending-note"))
}

fn pill(l: &Look, label: &str, run: &Run) -> El {
    // shell.css:14844–14862, tokens.css:586/588 (--lc-motion-hover / --lc-ease).
    let hover = rune::Curve::tween(crate::look::motion::CONTROL_HOVER_SECONDS, rune::Easing::EASE);
    row()
        .key(format!("benchmark-open-run-{}", run.id))
        .center_y().gap(8.0).px(10.0).py(4.0)
        .radius(crate::look::shape::BENCHMARK_RUN_PILL)
        .border(1.0, l.c("border-control")).border_layout().hover_border(l.c("border-strong"))
        .hover_group().hover_motion(hover, hover)
        .focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring")).role("button")
        .label(format!("{label} {}", run.state))
        .child(text(label.to_owned()).font(type_::LABEL).color(l.c("text-secondary")).group_color(l.c("text-primary")))
        .child(text(run.state.clone()).font(type_::BENCHMARK_RUN_STATE).color(l.c("text-muted")))
}

// .lc-table: shell.css:19045–19078, .lc-benchmark__score:14769–14775. Size columns at their
// widest unwrapped cell, including the real buttons, like the auto-width CSS table.
fn table(s: &State, origin: &Compare, rows: &[BenchmarkRow], done: usize, checked: bool, p: &Palette, l: &Look) -> El {
    let setups = has_column_instructions(origin);
    let tm = (!setups).then(|| origin.teammate_id.as_deref().and_then(|id| s.teammates.iter().find(|t| t.id == id))).flatten();
    let current_key = tm.and_then(|t| Some(format!("{}:{}", t.runtime.as_deref()?, t.model.as_deref()?)));
    let pending = s.compare.benchmark_using.as_ref().map(|set| set.key.as_str());
    let mut headers = vec![if setups { "Setup" } else { "Model" }, "Score", "Met every point"];
    if checked { headers.push("Check passed"); }
    headers.extend(["Time a task", "Cost a task"]);
    if tm.is_some() { headers.push(""); }
    let regular = type_::reply_table(&s.settings_panel.settings.reply_size).features("'tnum' 1");
    let semibold = TextStyle { weight: 600.0, ..regular };
    let medium = TextStyle { weight: 500.0, ..regular };
    let cell_px = l.t.px("space-3");
    let cell_py = l.t.px("space-2");
    let measure = |words: &str, style| rune::text::measure(words, &[], style, None).0;
    let mut widths: Vec<f32> = headers.iter().map(|h| measure(h, medium)).collect();
    let best = rows.iter().filter_map(|r| r.score).max();
    let alone = best.is_some_and(|b| rows.iter().filter(|r| r.score == Some(b)).count() == 1);

    let mut drawn_rows = Vec::new();
    for r in rows {
        let mut cells = Vec::new();
        let cold = l.c("text-secondary");
        let normal = l.c("text-primary");
        let missed = (r.runs < done).then(|| format!("answered {} of {done} runs", r.runs));
        let mut name = col().gap(l.t.px("space-1"))
            .child(text(r.name.clone()).font(medium).color(cold));
        let mut name_width = measure(&r.name, medium);
        if let Some(words) = missed {
            name_width = name_width.max(measure(&words, type_::LABEL));
            name = name.child(text(words).font(type_::LABEL).color(l.c("text-muted")));
        }
        cells.push((name.role("rowheader"), name_width));
        let cell = |words: String, style, color| {
            let w = measure(&words, style);
            (text(words).font(style).color(color), w)
        };
        let score = r.score.map_or_else(|| "not scored".to_owned(), |score| score.to_string());
        let score_color = if alone && best == r.score { l.c("green-text") } else { normal };
        cells.push(cell(score, semibold, score_color));
        let every = if r.scored == 0 { "—".to_owned() } else { format!("{} of {}", r.every_point, r.scored) };
        cells.push(cell(every, regular, normal));
        if checked {
            let (words, _) = check_passed_cell(r, p);
            let tone = if r.checked == 0 { "text-primary" } else if r.check_passed == r.checked { "green-text" } else { "amber-text" };
            cells.push(cell(words, regular, l.c(tone)));
        }
        cells.push(cell(r.span_ms.map_or_else(|| "—".to_owned(), ledger::duration_text), regular, normal));
        cells.push(cell(cost(r), regular, normal));
        if let Some(tm) = tm {
            if current_key.as_deref() == Some(r.key.as_str()) {
                cells.push(cell(format!("{}'s model", tm.name), type_::LABEL, l.c("text-muted")));
            } else {
                let label = format!("Use for {}", tm.name);
                let width = measure(&label, l.ty.body).max(measure("Setting…", l.ty.body)) + 2.0 * l.t.px("space-5");
                let words = if pending == Some(r.key.as_str()) { "Setting…".to_owned() } else { label };
                let mut button = controls::button(l, &words, Tone::Neutral, pending.is_some())
                    .key(format!("benchmark-use-{}", r.key));
                if pending.is_none() {
                    let id = origin.compare_id.clone();
                    let owner = tm.id.clone();
                    let r = r.clone();
                    button = button.on_press(move |s: &mut State| use_model(s, &id, &owner, &r));
                }
                cells.push((button, width));
            }
        }
        for (i, (_, w)) in cells.iter().enumerate() { widths[i] = widths[i].max(*w); }
        drawn_rows.push((r.key.clone(), cells));
    }

    let cell = |element: El, i: usize, edge: bool, role, right| {
        let mut c = col().w(widths[i] + cell_px * 2.0).shrink_weight(0.0).px(cell_px).py(cell_py).role(role)
            .child(if right { element.self_end() } else { element.self_start() });
        if edge {
            c = c.border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout();
        }
        c
    };
    let hdr = headers.iter().enumerate().fold(row().role("row"), |hdr, (i, name)| {
        let mut header = text(*name).font(medium).color(l.c("text-secondary"));
        if name.is_empty() && let Some(tm) = tm {
            header = header.label(format!("Use for {}", tm.name));
        }
        hdr.child(cell(header, i, true, "columnheader", false))
    });
    let last = drawn_rows.len().saturating_sub(1);
    let table = drawn_rows.into_iter().enumerate().fold(
        col().key("benchmark-table").role("table").self_start().child(hdr),
        |table, (row_ix, (key, cells))| {
            let tr = cells.into_iter().enumerate().fold(row().key(format!("benchmark-row-{key}")).role("row"),
                |tr, (i, (contents, _))| tr.child(cell(contents, i, row_ix != last || i == 0, "cell", tm.is_some() && i + 1 == widths.len())));
            table.child(tr)
        },
    );
    col().key("benchmark-table-scroll").w_full().min_w(0.0).my(cell_py).child(table).scroll_x()
}

#[cfg(test)]
#[path = "compare_benchmark_tests.rs"]
mod tests;
