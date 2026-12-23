//! Import a conversation dialog (`apps/desktop/src/renderer/src/components/ImportDialog.tsx`).

use chrono::{DateTime, Utc};
use locust_core::session_import::{
    self, ImportRuntime, ImportSuccess, ImportableSession, OpenCodeRunner, SystemOpenCodeRunner,
};
use rune::{El, ScrollSpec, TextEdit, col, row, text, text_input};

use crate::look::controls::{self, Look, Tone};
use crate::{Latest, Palette, State, refresh_recent, type_};

pub(super) struct Panel {
    pub open: bool,
    pub sessions: Option<Vec<ImportableSession>>,
    pub problem: Option<String>,
    pub importing: Option<String>,
    pub query: TextEdit,
    pub open_after_import: Option<String>,
    pub list_job: Latest<(Vec<ImportableSession>, Vec<String>)>,
    pub import_job: Latest<Result<ImportSuccess, String>>,
    pub opencode_enabled: bool,
    generation: u64,
    /// The dialog the running import was pressed in: a later one is not shown its problem.
    importing_for: u64,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            open: false,
            sessions: None,
            problem: None,
            importing: None,
            query: TextEdit::new(""),
            open_after_import: None,
            list_job: Latest::default(),
            import_job: Latest::default(),
            opencode_enabled: false,
            generation: 0,
            importing_for: 0,
        }
    }
}

struct NoOpOpenCodeRunner;

impl OpenCodeRunner for NoOpOpenCodeRunner {
    fn run_opencode(&self, _args: &[&str]) -> Result<Option<String>, String> {
        Ok(None)
    }
}

pub(super) fn open(s: &mut State) {
    s.import_dialog.generation = s.import_dialog.generation.wrapping_add(1);
    s.import_dialog.open = true;
    s.import_dialog.sessions = None;
    s.import_dialog.problem = None;
    // One still landing from a dialog closed since keeps the buttons busy: a second would take its place unnamed.
    if !s.import_dialog.import_job.is_pending() {
        s.import_dialog.importing = None;
    }
    s.import_dialog.query.clear();
    s.import_dialog.query.focused = true;

    let (Some(store), Some(places)) = (s.data.clone(), s.session_places.clone()) else {
        s.import_dialog.sessions = Some(Vec::new());
        return;
    };
    let opencode_enabled = s.import_dialog.opencode_enabled;
    s.import_dialog.list_job.request((), move |()| {
        if opencode_enabled {
            session_import::list_all_for_window(&store, &places, &SystemOpenCodeRunner, None)
        } else {
            session_import::list_all_for_window(&store, &places, &NoOpOpenCodeRunner, None)
        }
    });
}

pub(super) fn close(s: &mut State) {
    s.import_dialog.open = false;
    s.import_dialog.query.focused = false;
    s.import_dialog.list_job.cancel();
    // An import under way is not called off: it is written all the same, and its conversation is named and opened when
    // it lands (App.tsx:11654-11662, whose handler outlives the dialog).
}

fn start_import(s: &mut State, generation: u64, session: ImportableSession) {
    // A stale row must not authorize an import from a different panel or a changed host list.
    let panel = &s.import_dialog;
    if !panel.open || panel.generation != generation || panel.importing.is_some() || session.folder_missing {
        return;
    }
    if !panel.sessions.as_ref().is_some_and(|sessions| sessions.contains(&session))
        || !matches_query(&session, &panel.query.text.trim().to_lowercase())
    {
        return;
    }
    let (Some(store), Some(places)) = (s.data.clone(), s.session_places.clone()) else {
        s.import_dialog.problem = Some("It could not be brought in.".into());
        return;
    };
    s.import_dialog.importing = Some(session.session_id.clone());
    s.import_dialog.problem = None;
    s.import_dialog.importing_for = generation;
    s.import_dialog.import_job.request((), move |()| {
        session_import::import_session(&store, &places, &session, None)
    });
}

pub(super) fn poll(s: &mut State) -> bool {
    let mut changed = false;
    if let Some((sessions, warnings)) = s.import_dialog.list_job.take() {
        changed = true;
        s.import_dialog.sessions = Some(sessions);
        if !warnings.is_empty() {
            s.import_dialog.problem = Some(warnings.join(" "));
        }
    }
    if let Some(result) = s.import_dialog.import_job.take() {
        changed = true;
        let here = s.import_dialog.importing_for == s.import_dialog.generation;
        s.import_dialog.importing = None;
        match result {
            Ok(outcome) => {
                if let Some(store) = &s.data {
                    let _ = crate::org::rename_mission(
                        store,
                        &mut s.org,
                        &outcome.first_mission_id,
                        &outcome.title,
                    );
                }
                s.import_dialog.open = false;
                s.import_dialog.query.focused = false;
                s.import_dialog.open_after_import = Some(outcome.mission_id);
                refresh_recent(s);
            }
            Err(message) if here => {
                s.import_dialog.problem = Some(message);
            }
            Err(_) => {}
        }
    }
    changed
}

/// "3m", "5h", "2d": as the sidebar says ages.
pub(crate) fn age_of(iso: &str, now_ms: i64) -> String {
    let parsed_ms = DateTime::parse_from_rfc3339(iso)
        .map(|dt| dt.timestamp_millis())
        .unwrap_or(now_ms);
    let minutes = (((now_ms - parsed_ms) as f64) / 60_000.0).round().max(0.0) as i64;
    if minutes < 60 {
        return format!("{}m", minutes.max(1));
    }
    let hours = ((minutes as f64) / 60.0).round() as i64;
    if hours < 48 {
        return format!("{hours}h");
    }
    let days = ((hours as f64) / 24.0).round() as i64;
    format!("{days}d")
}

fn runtime_display_name(rt: ImportRuntime) -> &'static str {
    locust_core::carry_on::display_name(rt.as_str())
}

fn matches_query(session: &ImportableSession, query: &str) -> bool {
    query.is_empty() || format!("{} {}", session.title, session.folder_name).to_lowercase().contains(query)
}

pub(super) fn view(s: &State, p: &Palette) -> El {
    view_at(s, p, Utc::now().timestamp_millis())
}

fn view_at(s: &State, p: &Palette, now_ms: i64) -> El {
    let l: Look = crate::window_glass::dialog_look(s, p.dark);
    let query = s.import_dialog.query.text.trim().to_lowercase();

    // ImportDialog.tsx:83–92; shell.css:10821–10829,22521–22523.
    // Chromium centers the inherited line box inside a single-line input.
    // Rune starts it at the top padding, so reserve the same room above and below.
    const SEARCH_HEIGHT: f32 = 34.0;
    let search_face = l.ty.control.lh(l.t.px("text-control") * type_::LEADING);
    let search_inset = (SEARCH_HEIGHT - search_face.line_height) / 2.0 - 1.0; // inside the card edge
    let mut card = col().w_full().gap(10.0).child(
        text_input(&s.import_dialog.query, search_face)
            .key("import-dialog-search")
            .label("Search sessions")
            .placeholder("Search by title or folder", l.c("text-muted"))
            .color(l.c("text-primary"))
            .w_full().h(SEARCH_HEIGHT).px(11.0).py(search_inset).single_line()
            .fill(l.c("bg-raised")).border(1.0, l.c("border-card")).border_layout()
            .radius(l.t.px("radius-button"))
            .focus_within_ring(1.0, 0.0, l.c("focus-edge"))
            .focus_within_glow(3.0, l.c("focus-glow"))
            .on_edit(|s: &mut State| &mut s.import_dialog.query),
    );
    if let Some(problem) = &s.import_dialog.problem {
        card = card.child(
            text(problem)
                .key("import-dialog-problem")
                .role("alert")
                .font(type_::BODY)
                .color(l.c("amber")).wrap(),
        );
    }

    match &s.import_dialog.sessions {
        None => {
            card = card.child(
                text("Looking for your Claude Code, Codex, OpenCode and Cursor Agent sessions…")
                    .key("import-dialog-loading")
                    .font(type_::BODY)
                    .color(l.c("text-muted")).wrap(),
            );
        }
        Some(sessions) => {
            let shown: Vec<&ImportableSession> = sessions
                .iter()
                .filter(|sess| matches_query(sess, &query))
                .collect();
            if shown.is_empty() {
                let empty_msg = if sessions.is_empty() {
                    "No sessions from the last 30 days to bring in. Ones already in Locust are not listed."
                } else {
                    "Nothing matches that."
                };
                card = card.child(
                    text(empty_msg)
                        .key("import-dialog-empty")
                        .font(type_::BODY)
                        .color(l.c("text-muted")).wrap(),
                );
            } else {
                // shell.css:22442: min(420px, 55vh). The app's Import scrim
                // (main.rs, dialog_scrim("import")) runs from under the title bar to the viewport's bottom
                // independently of the dialog, so its bottom edge is the viewport's height.
                let list_max = rune::memo::window_layout_with("dialog-scrim-import", |r| {
                    ((r[1] + r[3]) * 0.55).min(420.0)
                }).unwrap_or(420.0);
                let mut list = col()
                    .key("import-dialog-list")
                    .w_full()
                    .max_h(list_max)
                    .border(1.0, l.c("border-hairline")).border_layout().radius(crate::look::shape::IMPORT_DIALOG_VIEW_AT_IMPORT_DIALOG_LIST).clip_rounded(crate::look::shape::IMPORT_DIALOG_VIEW_AT_IMPORT_DIALOG_LIST)
                    .role("list")
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    });
                for (index, sess) in shown.into_iter().enumerate() {
                    let mut meta = format!(
                        "{} · {} · {}",
                        runtime_display_name(sess.runtime),
                        sess.folder_name,
                        age_of(&sess.updated_at, now_ms)
                    );
                    if sess.folder_missing {
                        meta.push_str(" · folder no longer available");
                    }
                    if sess.open_now {
                        meta.push_str(" · probably still open in a terminal");
                    }
                    let is_importing = s.import_dialog.importing.as_deref()
                        == Some(sess.session_id.as_str());
                    let disabled =
                        s.import_dialog.importing.is_some() || sess.folder_missing;
                    let btn_label = if is_importing {
                        "Importing…"
                    } else {
                        "Import"
                    };
                    let tip = if sess.folder_missing {
                        "Restore its folder and open this list again to continue this conversation."
                    } else if sess.open_now {
                        "It was written to in the last two minutes. Close it in the terminal first, or both will write to it."
                    } else {
                        "Bring it in. Your next message there continues this same session."
                    };
                    let session_clone = sess.clone();
                    let btn_key = format!("import-session-{}", sess.session_id);
                    let generation = s.import_dialog.generation;
                    let mut btn = controls::button(&l, btn_label, Tone::Neutral, disabled)
                        .border_layout()
                        .key(btn_key)
                        .help(tip);
                    if !disabled {
                        btn = btn.on_press(move |s: &mut State| {
                            start_import(s, generation, session_clone.clone());
                        });
                    }
                    let mut item = row().w_full().center_y().gap(10.0).px(10.0).py(8.0)
                        .key(format!("import-dialog-row-{index}")).role("listitem");
                    if index > 0 {
                        item = item.border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout();
                    }
                    if let Some(mark) = controls::agent_mark(&l, sess.runtime.as_str(), 14.0, l.c("text-primary")) {
                        item = item.child(mark.key(format!("import-dialog-mark-{index}")));
                    }
                    item = item.child(col().grow(1.0).min_w(0.0).gap(2.0)
                        .child(text(&sess.title).font(type_::COMPOSER_CHIP.lh(type_::COMPOSER_CHIP.size * type_::LEADING))
                            .color(l.c("text-primary")).truncate())
                        .child(text(meta).font(type_::REPLY_CODE_BADGE.tracking(0.0).lh(type_::REPLY_CODE_BADGE.size * type_::LEADING))
                            .color(l.c("text-muted")).help(&sess.cwd).truncate()))
                        .child(btn);
                    list = list.child(item);
                }
                card = card.child(list);
            }
        }
    }

    // The note's own 12px margin combines with the shared footer's 10px gap.
    let foot = row().w_full().center_y().gap(22.0)
        .child(text("Only the words come in; the steps it took stay in the session. Your next message continues it in its own folder.")
            .key("import-dialog-note").font(type_::BODY).color(l.c("text-muted")).grow(1.0).min_w(0.0).wrap())
        .child(controls::button(&l, "Close", Tone::Neutral, false).border_layout().key("import-dialog-close").on_press(close));
    crate::window_glass::frosted_surface(s, p.dark, controls::dialog(&l, "Import a conversation",
        Some(text("the last 30 days").font(type_::BODY).color(l.c("text-muted")).shrink().truncate()),
        card, foot, |x| x.key("import-dialog-x").on_press(close)))
        // shell.css:22428—Import overrides the shared 560px cap.
        .max_w(640.0).key("import-dialog")
}

#[cfg(test)]
#[path = "import_dialog_port_tests.rs"]
mod port_tests;
