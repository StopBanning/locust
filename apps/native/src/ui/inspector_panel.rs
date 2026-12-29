//! Reply route/provenance, permissions, artifacts, receipt, and recovery inspector
//! (Electron `renderer/src/components/Inspector.tsx`, PARITY row 26).

use super::*;
use std::path::{Path, PathBuf};
use crate::look::controls::Look;
use locust_core::ran_on::{folder_name, ran_on_line};
use locust_core::inspector::{
    self, RunReport, SignalTone, checkpoint_label, no_artifacts_line,
    short_mission_id,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tab {
    #[default]
    Activity,
    Details,
    Artifacts,
    Receipt,
}

impl Tab {
    const ALL: [Self; 4] = [Self::Activity, Self::Details, Self::Artifacts, Self::Receipt];

    fn label(self) -> &'static str {
        match self {
            Self::Activity => "Activity",
            Self::Details => "Details",
            Self::Artifacts => "Artifacts",
            Self::Receipt => "Receipt",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Activity => "inspector-tab-activity",
            Self::Details => "inspector-tab-details",
            Self::Artifacts => "inspector-tab-artifacts",
            Self::Receipt => "inspector-tab-receipt",
        }
    }
}

pub(super) fn control(s: &State, p: &Palette) -> Option<El> {
    selected_conversation(s)?;
    let l = crate::look::controls::Look::of(p);
    // M3: the header icons' one look, fade and press (look::controls::head_glyph), `aria-pressed` while open.
    let icon = crate::look::controls::head_glyph(
        &l,
        &crate::look::icons::ACTIVITY,
        "Activity".to_owned(),
        "Activity: what this conversation's runs did".to_owned(),
        s.inspector_open,
        false,
    )
    .key("inspector-open")
    .checked(s.inspector_open)
    .on_press(|s: &mut State| {
        s.inspector_open = !s.inspector_open;
        if s.inspector_open {
            s.inspector_artifact_refusal = None;
            crate::review_changes::leave(s);
            crate::changes_panel::close(s);
            s.terminal.open = false;
        }
    });
    Some(icon)
}

fn report_for_state(s: &State, worker: &ledger::Session, index: usize) -> Option<RunReport> {
    let workspace = crate::thread_view::conversation_folder(s).map(|path| path.to_string_lossy().into_owned());
    worker.inspector_report(index, workspace.as_deref())
}

fn selected_index(s: &State, count: usize) -> usize {
    let last = count.saturating_sub(1);
    s.inspector_turn.unwrap_or(last).min(last)
}

fn tone_color(tone: SignalTone, l: &Look) -> Color {
    // shell.css:19011–19034 sets the tone on the dot. Violet has no CSS rule; it inherits the body's ink.
    l.c(match tone {
        SignalTone::Muted => "text-muted",
        SignalTone::Green => "green-text",
        SignalTone::Blue => "blue-text",
        SignalTone::Amber => "amber-text",
        SignalTone::Red => "red-text",
        SignalTone::Live | SignalTone::Violet => "text-primary",
    })
}

fn prose(l: &Look, size: &str, weight: f32) -> rune::TextStyle {
    let size = l.t.px(size);
    rune::TextStyle { size, weight, ..type_::BODY }.lh(size * type_::LEADING)
}

fn field_label(l: &Look, said: &str, mono: bool) -> El {
    let style = prose(l, "text-description", 600.0);
    text(said).font(if mono { style.mono() } else { style }).color(l.c("text-secondary"))
}

fn empty(l: &Look, said: &str) -> El {
    text(said).font(prose(l, "text-description", 400.0)).color(l.c("text-muted")).wrap()
}

fn receipt_wait(l: &Look, running: bool) -> El {
    // Inspector.tsx:263–277: a live report is not written yet; a stored one may still be loading.
    empty(l, if running {
        "The receipt is written when this run finishes: its phase, checkpoints, event count and whether the ledger verifies."
    } else {
        "Reading this run’s receipt from the ledger…"
    })
}

/// shell.css:2826–2849 and 25915–25954. The late field-label override wins over the
/// original .lc-receipt dt rule: sentence case, 12/600 UI, secondary instead of stamped mono.
fn detail_grid(l: &Look, facts: Vec<(&str, String, bool, &str)>, titles: &[(&str, String)]) -> El {
    let label_style = type_::FACT_LABEL.lh(type_::FACT_LABEL.size * type_::LEADING);
    let description = prose(l, "text-description", 400.0);
    let label_width = facts.iter().map(|(label, _, _, _)| rune::text::measure(label, &[], label_style, None).0)
        .fold(0.0, f32::max);
    let max_value = crate::look::controls::ch_width(description,60.0);
    // Inspector.tsx gives the dl .lc-receipt--flush (no padding) and leaves its one-em margins.
    let mut grid = col().key("inspector-facts").w_full().mt(description.size).mb(description.size).gap(l.t.px("space-3"));
    for (label, value, mono, colour) in facts {
        let mut shown = text(value).font(if mono { description.mono() } else { description }).color(l.c(colour))
            .grow(1.0).shrink().max_w(max_value).wrap_anywhere().key(format!("inspector-value-{label}"));
        if let Some((_, title)) = titles.iter().find(|(name, _)| *name == label) {
            shown = shown.help(title.clone());
        }
        grid = grid.child(row().w_full().gap(l.t.px("space-6"))
            .child(text(label).w(label_width).pt(2.0).font(label_style).color(l.c("text-secondary")).key(format!("inspector-fact-{label}")))
            .child(shown));
    }
    grid
}

// Inspector.tsx requests size 13, but shell.css:9361–9366 gives the SVG the final 14px and stroke-width 2.
static CLOSE: rune::Icon = rune::Icon {
    name: "inspector-close", view: 24.0,
    body: r#"<path d="m7 7 10 10M17 7 7 17" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

fn inspector_head(l: &Look) -> El {
    // shell.css:9358,9368–9371, tokens.css:600,602. Both the wash and the glyph
    // interpolate on the hover clock, then the control stops requesting frames.
    let hover = rune::Curve::tween(crate::look::motion::CONTROL_HOVER_SECONDS, rune::Easing::EASE);
    row()
        .key("inspector-head")
        .w_full()
        .h(60.0)
        .center_y()
        .gap(l.t.px("space-4"))
        .px(14.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout()
        .child(
            text("About this reply")
                .key("inspector-title")
                .font(prose(l, "text-body", 500.0))
                .color(l.c("text-primary"))
                .grow(1.0),
        )
        .child(
            row().key("inspector-close")
                .size(28.0, 28.0)
                .justify_center().center_y()
                .radius(l.t.px("radius-button"))
                .hover(l.c("hover-surface-strong")).hover_group().hover_motion(hover, hover)
                .role("button").label("Close About this reply")
                .focusable(true).cursor(rune::Cursor::Pointer)
                .child(rune::icon(&CLOSE, 14.0).color(l.c("text-muted"))
                    .group_color(l.c("text-primary")).key("inspector-close-icon"))
                .on_press(|s: &mut State| s.inspector_open = false),
        )
}

fn inspector_tabs(selected: Tab, l: &Look) -> El {
    let mut tabs = row().key("inspector-tabs").w_full().gap(l.t.px("space-2")).px(l.t.px("space-5")).py(10.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout()
        .role("tablist").label("About this reply").focus_group();
    for tab in Tab::ALL {
        let active = selected == tab;
        tabs = tabs.child(
            row().key(tab.key()).px(10.0).py(5.0)
                .fill(if active { l.c("bg-bubble-user") } else { Color::TRANSPARENT })
                .border(1.0, if active { l.c("border-card") } else { Color::TRANSPARENT }).border_layout()
                .radius(l.t.px("radius-control"))
                .role("tab").label(tab.label()).focus_selected(active).focusable(true)
                .cursor(rune::Cursor::Pointer)
                .child(text(tab.label()).font(prose(l, "text-description", 400.0))
                    .color(l.c(if active { "text-primary" } else { "text-muted" })))
                .on_press_tx(move |s: &mut State, tx| {
                    s.inspector_tab = tab;
                    // .lc-tab.is-active (shell.css:9395–9399) switches without a paint transition.
                    tx.instant();
                }),
        );
    }
    tabs
}

/// Inspector.tsx:141–151 / shell.css:9420–9461. The gutter's line reaches the next row, through the
/// row's bottom padding. .lc-rail__dot gets is-pulsing in JSX, but the pinned stylesheet's animation
/// selector is .lc-dot.is-pulsing, not .lc-rail__dot.is-pulsing, so the computed dot is still.
fn signal_rail(report: &RunReport, l: &Look) -> El {
    let mut rail = col().key("inspector-signal-rail").w_full();
    for event in &report.signal_rail {
        rail = rail.child(
            row().key(format!("rail-{}", event.key)).w_full().gap(10.0)
                .child(col().w(7.0).items_center()
                    .child(el().size(7.0, 7.0).radius(crate::look::shape::INSPECTOR_PANEL_SIGNAL_RAIL_INSPECTOR_EVENT_LINE).fill(tone_color(event.tone, l)).key("inspector-event-dot"))
                    .child(el().w(1.0).grow(1.0).fill(l.c("border-strong")).key("inspector-event-line")))
                .child(col().grow(1.0).shrink().min_w(0.0).pb(l.t.px("space-5"))
                    .child(text(event.name.clone()).font(prose(l, "text-description", 400.0))
                        .color(l.c("text-primary")).wrap_anywhere().key("inspector-event-name"))
                    .child(text(event.meta.clone()).font(prose(l, "text-mono-caption", 400.0).mono())
                        .color(l.c("text-muted")).wrap_anywhere().key("inspector-event-meta"))),
        );
    }
    rail
}

const FILE_GONE: &str = "That file is not there. The teammate named it but did not write it.";
const FILE_OUTSIDE: &str = "That file is outside the folders your teammates work in, and no teammate wrote it or handed it over, so Locust will not open it.";
const FILE_UNREACHABLE: &str = "That file could not be shown. It is still where it was written.";

// Inspector.tsx:239–255; main/index.ts:6574–6621, reveals, never opens.
// Unlike a display name, a mission's admitted cwd is authority. A copy
// can be outside the current conversation's folder. Do not guess which
// folder a historical or remote path meant, and do not follow links out.
fn artifact_on_disk(s: &State, mission: &str, path: &str) -> Result<PathBuf, &'static str> {
    if path.trim().is_empty() { return Err("There is no file to show."); }
    if crate::messages::cloud_files_here(s, mission) == Some(false) { return Err(FILE_GONE); }
    let meta = s.ledger.as_ref().and_then(|pane| pane.worker.as_ref())
        .and_then(|worker| worker.inspector_metadata(mission)).ok_or(FILE_UNREACHABLE)?;
    // A ledger may be imported or damaged: its cwd alone cannot grant
    // access. Require a folder the host knows (including the host's
    // compare root). A retained old record without cwd can identify its
    // folder by the stored workspace id, never by the current selection.
    let known_folders = s.data.as_ref().and_then(|store| locust_core::folders::load(store).ok())
        .unwrap_or_default();
    let mut allowed: Vec<PathBuf> = s.teammates.iter().filter_map(|t| t.folder.as_deref())
        .chain(s.home.folder_path.as_deref()).map(PathBuf::from).collect();
    allowed.extend(known_folders.iter().map(|folder| PathBuf::from(&folder.path)));
    let copy_root = s.data.as_ref().map(locust_core::compare_copies::compare_root);
    if let Some(store) = &s.data {
        if let Ok(ledger) = store.ledger_dir() { allowed.push(ledger); }
        allowed.push(store.electron().join("mission-ledger"));
    }
    let cwd = meta.cwd.as_deref().filter(|path| !path.is_empty()).or_else(|| {
        let id = meta.workspace_id.as_deref()?;
        known_folders.iter().find(|folder| folder.id == id).map(|folder| folder.path.as_str())
    }).map(Path::new).filter(|path| path.is_absolute());

    use locust_core::file_authority::{rooted_file,checked_regular_file,ReadRefusal};
    let refusal=|why:ReadRefusal|match why {
        ReadRefusal::Outside|ReadRefusal::LinkedOut=>FILE_OUTSIDE,
        _=>FILE_GONE,
    };
    let disk_root = |cwd: &Path, known: &[PathBuf]| -> Result<PathBuf, &'static str> {
        let held=rooted_file(cwd,known).map_err(refusal)?;
        if !held.file.metadata().map_err(|_|FILE_GONE)?.is_dir(){return Err(FILE_GONE);}
        Ok(held.path)
    };
    let wanted = Path::new(path);
    let real = if wanted.is_relative() {
        let cwd = cwd.ok_or(FILE_UNREACHABLE)?;
        let mut known = allowed.clone();
        if let Some(root) = &copy_root { known.push(root.clone()); }
        let root = disk_root(cwd, &known)?;
        let requested = cwd.join(wanted);
        if !crate::file_menu::contains(cwd, &requested) { return Err(FILE_OUTSIDE); }
        let real = checked_regular_file(&requested,&known).map_err(refusal)?;
        if !crate::file_menu::contains(&root, &real) { return Err(FILE_OUTSIDE); }
        real
    } else if let Some(copy) = &copy_root
        && crate::file_menu::contains(copy, wanted) {
        // The copy's root alone is not authority for another column.
        let cwd = cwd.ok_or(FILE_UNREACHABLE)?;
        let root = disk_root(cwd, std::slice::from_ref(copy))?;
        if !crate::file_menu::contains(cwd, wanted) { return Err(FILE_OUTSIDE); }
        let real = checked_regular_file(wanted,std::slice::from_ref(copy)).map_err(refusal)?;
        if !crate::file_menu::contains(&root, &real) { return Err(FILE_OUTSIDE); }
        real
    } else {
        // Electron's host also accepts an absolute named file in another
        // known workspace. No current conversation folder is guessed.
        checked_regular_file(wanted,&allowed).map_err(refusal)?
    };
    Ok(real)
}

fn show_artifact(s: &mut State, dir: &Path, mission: &str, path: &str) {
    if !s.inspector_open || s.inspector_tab != Tab::Artifacts
        || s.ledger.as_ref().is_none_or(|pane| pane.dir != dir)
        || s.file_view.is_some() || crate::beside::beside_shown(s) || s.review.is_some()
    { return; }
    // The press target may be from the last paint: never act on a
    // different report, or an artifact no longer in that report.
    let Some(worker) = s.ledger.as_ref().and_then(|pane| pane.worker.as_ref()) else { return; };
    let index = selected_index(s, worker.inspector_headers().count());
    if report_for_state(s, worker, index).is_none_or(|report| report.mission_id != mission
        || !report.artifacts.iter().any(|art| art.path == path)) { return; }
    let file = match artifact_on_disk(s, mission, path) {
        Ok(file) => file,
        Err(why) => { s.inspector_artifact_refusal = Some((dir.to_owned(), mission.to_owned(), why.to_owned())); return; }
    };
    #[cfg(test)]
    { s.inspector_artifact_refusal = crate::activity_drawers::reveal_finished_file(&file).err().map(|why| (dir.to_owned(), mission.to_owned(), why)); }
    #[cfg(not(test))]
    {
        let dir = dir.to_owned();
        let mission = mission.to_owned();
        let visit = s.page_visit;
        crate::desktop_open_ui::request(s, move || crate::activity_drawers::reveal_finished_file(&file), move |s, result| {
            if s.page_visit == visit && s.ledger.as_ref().is_some_and(|pane| pane.dir == dir) {
                s.inspector_artifact_refusal = result.err().map(|why| (dir, mission, why));
            }
        });
    }
}

pub(super) fn panel(s: &State, p: &Palette) -> Option<El> { panel_with_tabs(s,p,false) }
pub(super) fn panel_with_tabs(s: &State, p: &Palette, scroll_tabs:bool) -> Option<El> {
    if !s.inspector_open {
        return None;
    }
    // Last in the file panel's order (App.tsx): an open file, the conversation beside and Review changes each come first.
    if s.file_view.is_some() || crate::beside::beside_shown(s) || s.review.is_some() {
        return None;
    }
    selected_conversation(s)?;
    let worker = s.ledger.as_ref().and_then(|pane| pane.worker.as_ref());
    let headers: Vec<_> = worker.into_iter().flat_map(|w| w.inspector_headers()).collect();
    let selected_idx = selected_index(s, headers.len());
    let report = worker.and_then(|w| report_for_state(s, w, selected_idx));
    let l = Look::of(p);
    let header = inspector_head(&l);
    let tabs = inspector_tabs(s.inspector_tab, &l);
    let tabs = if scroll_tabs {tabs.scroll_x()} else {tabs};
    let mut body = col().key("inspector-scroll").w_full().grow(1.0).min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false }).px(14.0).pt(14.0).pb(18.0);

    if report.is_none() {
        if s.inspector_tab == Tab::Activity {
            body = body.child(field_label(&l, "What happened", true).key("inspector-activity-heading").mb(10.0));
        }
        body = body.child(if s.inspector_tab == Tab::Receipt {
            receipt_wait(&l, turn_running(s))
        } else {
            empty(&l, "No events yet.")
        });
    } else {
        if headers.len() > 1 {
            let mut switcher = row().w_full().gap(4.0).flex_wrap().mb(10.0);
            for (idx, r) in headers.iter().enumerate() {
                let on = idx == selected_idx;
                let label = format!("Turn {} · {}", idx + 1, inspector::runtime_display_name(&r.runtime));
                switcher = switcher.child(
                    text(label)
                        .key(format!("inspector-turn-{idx}"))
                        .font(type_::LABEL)
                        .color(if on { p.text } else { p.secondary })
                        .px(8.0)
                        .py(4.0)
                        .fill(if on { p.selected } else { p.field })
                        .radius(crate::look::shape::INSPECTOR_PANEL_BUTTON)
                        .on_press_tx(move |s: &mut State, tx| {
                            s.inspector_turn = Some(idx);
                            // Like the adjacent tabs, a report's own rows
                            // replace the previous report immediately.
                            tx.instant();
                        }),
                );
            }
            body = body.child(switcher);
        }

        let report = report.as_ref().expect("selected report");
        match s.inspector_tab {
            Tab::Activity => {
                body = body.child(field_label(&l, "What happened", true).key("inspector-activity-heading").mb(10.0));
                if report.signal_rail.is_empty() {
                    body = body.child(empty(&l, "No events yet."));
                } else {
                    body = body.child(signal_rail(report, &l));
                }

                if let Some(note) = &report.recovery_note {
                    body = body.child(
                        col()
                            .key("inspector-recovery")
                            .w_full()
                            .gap(4.0)
                            .padding(8.0)
                            .fill(p.field)
                            .radius(crate::look::shape::INSPECTOR_PANEL_INSPECTOR_RECOVERY)
                            .child(text("Recovery").font(type_::LABEL).color(p.amber))
                            .child(
                                text(note.clone())
                                    .font(type_::LABEL)
                                    .color(p.text)
                                    .wrap(),
                            ),
                    );
                }

                if let Some(may) = &report.may_do {
                    // Inspector.tsx:156–181, shell.css:9464–9511. Keep each recorded permission and rest note unchanged.
                    let verdict_type = prose(&l, "text-description", 400.0);
                    let verdict_width = may.rows.iter().map(|row| rune::text::measure(row.verdict, &[], verdict_type, None).0)
                        .fold(0.0, f32::max);
                    let mut rows = col().w_full().gap(7.0);
                    for row_item in &may.rows {
                        let tone = if row_item.verdict == "deny" { "red-text" } else if row_item.wide { "amber-text" } else { "green-text" };
                        rows = rows.child(row().w_full().gap(l.t.px("space-7"))
                            .child(text(row_item.verdict).w(verdict_width).font(verdict_type).color(l.c(tone)))
                            .child(text(row_item.text.clone()).font(verdict_type).color(l.c("text-secondary")).grow(1.0).shrink().wrap()));
                    }
                    body = body.child(col().key("inspector-permissions").w_full().mt(l.t.px("space-3"))
                        .padding(l.t.px("space-5")).fill(l.c("bg-raised")).radius(crate::look::shape::INSPECTOR_PANEL_INSPECTOR_PERMISSIONS).border(1.0, l.c("border-card")).border_layout()
                        .child(row().w_full().center_y().gap(l.t.px("space-4")).mb(9.0)
                            .child(field_label(&l, "What it may do", false).grow(1.0).shrink())
                            .child(text(report.sandbox_label).font(prose(&l, "text-mono-caption", 400.0).mono())
                                .color(l.c("text-muted")).shrink().wrap_anywhere()))
                        .child(rows)
                        .child(text(format!(
                            "Locust sets the folder, the tool and these limits when the mission starts; nothing here changes while it runs. {}",
                            may.rest
                        )).font(prose(&l, "text-mono-caption", 400.0).mono().lh(l.t.px("text-mono-caption") * 1.5))
                            .color(l.c("text-muted")).wrap().mt(l.t.px("space-5"))));
                }
            }
            Tab::Details => {
                let secondary = "text-secondary";
                body = body.child(detail_grid(&l, vec![
                    ("Runtime", report.runtime_label.clone(), false, secondary),
                    ("Model", report.model.clone(), false, secondary),
                    ("Account", report.account.clone(), false, secondary),
                    ("Run", short_mission_id(&report.mission_id), true, secondary),
                    ("Sandbox", report.sandbox_label.to_owned(), false, secondary),
                    ("Events", if report.events_truncated {
                        locust_core::inspector::events_line(report)
                    } else {
                        format!("{} recorded in this view", report.event_count)
                    }, false, secondary),
                    (report.cost_label, report.cost_line.clone(), true, secondary),
                ], &[
                    ("Runtime", format!("{} {}", report.runtime, report.cli_version.as_deref().unwrap_or("")).trim().to_owned()),
                    ("Model", report.model.clone()),
                    ("Account", report.resolved_route_id.clone()),
                    ("Run", report.mission_id.clone()),
                ]));
            }
            Tab::Artifacts => {
                if report.artifacts.is_empty() {
                    let sandbox_opt = (!report.sandbox.is_empty()).then_some(report.sandbox.as_str());
                    body = body.child(
                        text(no_artifacts_line(sandbox_opt, report.running, false).to_owned())
                            .font(type_::LABEL)
                            .color(p.muted)
                            .wrap(),
                    );
                } else {
                    for (i, art) in report.artifacts.iter().enumerate() {
                        let name = format!("Show {} in the file manager", art.shown);
                        let (dir, mission, path) = (s.ledger.as_ref().unwrap().dir.clone(),
                            report.mission_id.clone(), art.path.clone());
                        // Inspector.tsx:235–255; shell.css:18033–18060,
                        // 2168–2199. Reuse the Activity card's own reveal control.
                        let row_key = format!("inspector-artifact-row-{mission}-{i}");
                        let show = crate::activity_drawers::foot_icon(&l, format!("inspector-artifact-show-{mission}-{i}"),
                            name, &crate::look::icons::FOLDER).mr(l.t.px("space-4"))
                            .cursor(rune::Cursor::Pointer)
                            .on_press_tx(move |s: &mut State, tx| {
                                show_artifact(s, &dir, &mission, &path);
                                tx.instant();
                            });
                        let mut line = row().key(row_key).w_full().center_y().gap(l.t.px("space-4")).py(l.t.px("space-3"))
                            .child(text(art.shown.clone()).help(art.path.clone())
                                .font(type_::SIDEBAR_MONO_CAPTION).color(l.c("text-secondary"))
                                .grow(1.0).shrink().min_w(0.0).truncate())
                            .children(art.status.as_ref().map(|st| text(st.clone())
                                .font(type_::SIDEBAR_MONO_CAPTION).color(l.c("text-muted"))))
                            .child(show);
                        if i + 1 != report.artifacts.len() {
                            line = line.border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout();
                        }
                        body = body.child(line);
                    }
                    if let Some((dir, mission, why)) = &s.inspector_artifact_refusal
                        && s.ledger.as_ref().is_some_and(|pane| &pane.dir == dir)
                        && mission == &report.mission_id
                    {
                        body = body.child(text(why.clone()).font(type_::BODY)
                            .color(l.c("amber-text")).wrap().role("status").key("inspector-artifact-refusal"));
                    }
                }
            }
            Tab::Receipt => {
                if report.running {
                    body = body.child(receipt_wait(&l, true));
                } else {
                    let cwd = s.ledger.as_ref().and_then(|pane| {
                        pane.snapshot.turn_metas.iter()
                            .find(|turn| turn.mission_id == report.mission_id)?
                            .cwd.as_deref()
                    });
                    let folder = folder_name(cwd);
                    let platform = match std::env::consts::OS {
                        "macos" => "darwin",
                        "windows" => "win32",
                        other => other,
                    };
                    let cp_line = if report.checkpoints_count == 0 {
                        "none written".to_owned()
                    } else if let Some(epoch) = report.last_checkpoint_epoch {
                        format!("{} · last {}", report.checkpoints_count, checkpoint_label(epoch))
                    } else {
                        report.checkpoints_count.to_string()
                    };
                    let secondary = "text-secondary";
                    let verified = if report.integrity_issue_count == 0 { "green-text" } else { "amber-text" };
                    body = body.child(detail_grid(&l, vec![
                        ("Phase", report.phase.clone(), false, secondary),
                        ("Ran on", ran_on_line(platform, folder.as_deref()), true, secondary),
                        ("Checkpoints", cp_line, false, secondary),
                        ("Events", report.event_count.to_string(), false, secondary),
                        ("Ledger", report.ledger_label.to_owned(), false, verified),
                    ], &[]));
                }
            }
        }
    }

    Some(
        col()
            .key("inspector-panel")
            .w(l.t.px("inspector-width"))
            .h_full()
            .fill(l.c("bg-chrome"))
            .border_sides([0.0, 0.0, 0.0, 1.0], l.c("border-hairline")).border_layout()
            .role("complementary").label("About this reply")
            .child(header)
            .child(tabs)
            .child(body),
    )
}

#[cfg(test)]
#[path = "inspector_panel_receipt_tests.rs"]
mod receipt_tests;

#[cfg(test)]
#[path = "inspector_panel_port_tests.rs"]
mod port_tests;

#[cfg(test)]
mod redraw_tests {
    use super::*;

    // case: Inspector.tsx:102–114, shell.css:9345–9371 and tokens.css:600,602, at Electron 3f8b2e0b2.
    #[test]
    fn the_close_icon_wash_fades_in_both_directions_then_the_inspector_rests() {
        let css = include_str!("../../../desktop/src/renderer/src/shell.css");
        let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
        let css = css.split_once(".lc-inspector__close {").unwrap().1.split_once('}').unwrap().0;
        assert!(css.contains("transition: background var(--lc-motion-hover) var(--lc-ease), color var(--lc-motion-hover) var(--lc-ease)"));
        let millis = tokens.split_once("--lc-motion-hover: ").unwrap().1.split_once("ms;").unwrap().0.parse::<f64>().unwrap();
        let seconds = millis / 1000.0;

        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        for dark in [true, false] {
            let (_dir, mut state) = port_tests::sample();
            state.inspector_open = true;
            let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
            let mut rt = rune::Runtime::with_text(state,
                |s, cx| panel(s, &Palette::new(cx.system_dark())).expect("open inspector"),
                (500.0, 700.0), rune::Env::new(dark, 1.0), fonts);
            rt.frame(0.0);
            let amount = |rt: &rune::Runtime<State>| {
                rt.elements().into_iter().find(|e| e.key.as_deref() == Some("inspector-close")).expect("drawn close control").hover
            };
            let (x, y) = rt.find("inspector-close").expect("close control on the panel");
            assert_eq!(amount(&rt), 0.0);
            assert!(!rt.frame(0.0), "without hover the panel does not ask for another frame");

            rt.pointer_move(x, y);
            rt.frame(0.0);
            assert!(rt.frame(seconds / 4.0), "the close button asks for an intermediate hover-in frame");
            let entering = amount(&rt);
            assert!(entering > 0.0 && entering < 1.0, "close hover eases in instead of snapping: {entering}");
            rt.frame(seconds);
            assert_eq!(amount(&rt), 1.0);
            assert!(!rt.frame(seconds / 4.0), "holding a finished hover costs no frames");

            rt.pointer_move(480.0, 680.0);
            rt.frame(0.0);
            assert!(rt.frame(seconds / 4.0), "the close button asks for an intermediate hover-out frame");
            let leaving = amount(&rt);
            assert!(leaving > 0.0 && leaving < 1.0, "close hover eases out instead of snapping: {leaving}");
            rt.frame(seconds);
            assert_eq!(amount(&rt), 0.0);
            assert!(!rt.frame(seconds / 4.0), "a finished fade-out costs no frames");
        }
    }
}
