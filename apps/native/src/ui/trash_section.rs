//! Settings › Privacy & data › Trash (Electron `Screens.tsx` `TrashControl`).

use super::*;
use locust_core::trash::{self, TrashedMission};

#[derive(Clone, Debug, Default)]
pub(crate) struct TrashUiState {
    pub held: Option<Result<Vec<TrashedMission>, String>>,
    pub armed: bool,
    pub message: Option<String>,
}

pub(super) fn reload(s: &mut State) {
    let Some(store) = s.data.clone() else {
        s.settings_panel.privacy.trash.held = None;
        return;
    };
    let result = store
        .ledger_dir()
        .map_err(|_| trash::ERR_READ.to_string())
        .and_then(|dir| trash::list_trashed_missions(&dir));
    if result.as_ref().is_ok_and(|list| list.is_empty()) {
        s.settings_panel.privacy.trash.armed = false;
    }
    s.settings_panel.privacy.trash.held = Some(result);
}

fn privacy_open(s: &State) -> bool {
    crate::pages::is(s, crate::pages::Page::Settings) && crate::settings_panel::shown_page(s) == Some(crate::settings_pages::SettingsPageId::Privacy)
}

#[derive(Clone)]
struct HeldStamp(TrashedMission);

impl HeldStamp {
    fn new(entry: &TrashedMission) -> Self { Self(entry.clone()) }
    fn matches(&self, entry: &TrashedMission) -> bool { &self.0 == entry }
}

fn current_trash(s: &State) -> Option<&[TrashedMission]> {
    s.settings_panel.privacy.trash.held.as_ref()
        .and_then(|held| held.as_ref().ok()).map(Vec::as_slice)
}

fn store_root(s: &State) -> Option<&std::path::Path> {
    s.data.as_ref().map(|store| store.root())
}

fn restore_one(s: &mut State, shown: &HeldStamp, drawn_root: Option<&std::path::Path>) {
    if !privacy_open(s) || store_root(s) != drawn_root
        || !current_trash(s).is_some_and(|held| held.iter().any(|item| shown.matches(item)))
    {
        return;
    }
    let mission_id = &shown.0.mission_id;
    s.settings_panel.privacy.trash.message = None;
    let Some(store) = s.data.clone() else {
        s.settings_panel.privacy.trash.message = Some(trash::ERR_RESTORE.into());
        return;
    };
    let Ok(dir) = store.ledger_dir() else {
        s.settings_panel.privacy.trash.message = Some(trash::ERR_RESTORE.into());
        return;
    };
    match trash::restore_mission_or_err(&dir, mission_id) {
        Ok(()) => {
            locust_core::diagnostic_log::this_session().restored(store.root(), mission_id);
            s.settings_panel.privacy.trash.message = Some("Put back.".into());
            crate::backup_section::reload(s);
            load_team(s);
        }
        Err(msg) => {
            s.settings_panel.privacy.trash.message = Some(msg);
            reload(s);
        }
    }
}

fn empty_all(s: &mut State, clicks: u32, reviewed: &[HeldStamp], drawn_root: Option<&std::path::Path>, confirm: bool) {
    if !privacy_open(s) || store_root(s) != drawn_root {
        return;
    }
    if s.settings_panel.privacy.trash.armed != confirm {
        return;
    }
    // A stale button may have the same count while its actual conversations have changed.
    if !current_trash(s).is_some_and(|held| {
        !held.is_empty() && held.len() == reviewed.len()
            && reviewed.iter().zip(held).all(|(seen, item)| seen.matches(item))
    }) {
        return;
    }
    if !confirm {
        s.settings_panel.privacy.trash.armed = true;
        return;
    }
    // Screens.tsx:1023–1030: a repeated pointer click is not a second decision.
    if clicks > 1 {
        return;
    }
    s.settings_panel.privacy.trash.armed = false;
    s.settings_panel.privacy.trash.message = None;
    let Some(store) = s.data.clone() else {
        s.settings_panel.privacy.trash.message = Some(trash::ERR_EMPTY.into());
        return;
    };
    let reviewed: Vec<_> = reviewed.iter().map(|seen| seen.0.clone()).collect();
    match trash::empty_reviewed(&store, &reviewed) {
        Ok(gone) => {
            s.settings_panel.privacy.trash.message = Some(match (gone, reviewed.len().saturating_sub(gone)) {
                (gone, 0) => format!("Deleted {gone} for good."),
                (0, _) => "Nothing was deleted. The list changed: look at it again.".into(),
                (gone, 1) => format!("Deleted {gone} for good. 1 is still here: it changed, or could not be deleted."),
                (gone, kept) => format!("Deleted {gone} for good. {kept} are still here: they changed, or could not be deleted."),
            });
            crate::backup_section::reload(s);
            load_team(s);
        }
        Err(msg) => {
            s.settings_panel.privacy.trash.message = Some(msg);
            reload(s);
        }
    }
}

fn format_deleted_at(iso: &str) -> String {
    if iso.len() >= 16 {
        iso[..16].replace('T', " ")
    } else {
        iso.to_owned()
    }
}

fn mission_label(entry: &TrashedMission) -> String {
    match entry.prompt.as_deref() {
        Some(prompt) if !prompt.trim().is_empty() => {
            prompt.lines().next().unwrap_or(&entry.mission_id).to_owned()
        }
        _ => entry.mission_id.clone(),
    }
}

pub(super) fn section(s: &State, p: &Palette) -> El {
    use crate::look::controls::{Look, Tone, button};
    use crate::settings_panel::components::{note, setting_lede, settings_box};

    let l = Look::of(p);
    let state = &s.settings_panel.privacy.trash;
    let drawn_root = store_root(s).map(std::path::Path::to_path_buf);
    // Screens.tsx:3754–3761 and shell.css:25628–25636,25728–25754.
    let mut trash = col().w_full()
        .child(text("Trash").role("heading").level(2).font(type_::TITLE.lh(type_::BODY.line_height)).color(p.text).mb(4.0))
        .child(setting_lede(&l, "trash-lede", "Deleting a conversation takes it out of every list at once. The record itself waits here, so a deletion you did not mean can be undone.").mb(10.0));

    let explanation = match &state.held {
        None => Some("Reading the trash…".to_owned()),
        // What could not be read is not empty: only the reason is shown, below.
        Some(Err(_)) => None,
        Some(Ok(list)) if list.is_empty() => {
            Some("Nothing deleted. A conversation you delete waits here until you empty it.".to_owned())
        }
        Some(Ok(list)) => {
            let count = list.len();
            let suffix = if count == 1 { "" } else { "s" };
            Some(format!("{count} deleted conversation{suffix}, kept until you empty this."))
        }
    };
    let mut body = col().w_full().min_w(0.0).items_start().gap(8.0);
    if let Some(words) = explanation { body = body.child(note(&l, words).my(12.0)); }

    if let Some(Ok(list)) = &state.held && !list.is_empty() {
        // shell.css:6116–6153: unboxed rows on a shared first baseline, ellipsis and quiet mono date.
        let mut rows = col().key("trash-list").w_full().min_w(0.0).gap(8.0).mt(12.0).mb(12.0);
        for entry in list {
            let id = entry.mission_id.clone();
            let what = mission_label(entry);
            let when = format_deleted_at(&entry.deleted_at);
            let pointer_restore = HeldStamp::new(entry);
            let keyboard_restore = pointer_restore.clone();
            let pointer_root = drawn_root.clone();
            let keyboard_root = drawn_root.clone();
            rows = rows.child(
                row().key(format!("trash-row-{id}")).w_full().items_baseline().min_w(0.0).gap(12.0)
                    .child(text(what).key(format!("trash-title-{id}")).font(type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING)).color(p.text).shrink().min_w(0.0).truncate())
                    .child(text(when).key(format!("trash-date-{id}")).font(type_::BODY.mono()).color(p.muted))
                    .child(button(&l, "Put back", Tone::Neutral, false)
                        .key(format!("trash-restore-{id}")).px(13.0)
                        .on_press(move |s: &mut State| restore_one(s, &pointer_restore, pointer_root.as_deref()))
                        .on_key(move |s: &mut State, key, tx| {
                            if key.key != Key::Enter || key.mods != Default::default() { return false; }
                            if !tx.key_repeat() { restore_one(s, &keyboard_restore, keyboard_root.as_deref()); }
                            true
                        })),
            );
        }
        body = body.child(rows);

        let count = list.len();
        let reviewed: Vec<_> = list.iter().map(HeldStamp::new).collect();
        let key_reviewed = reviewed.clone();
        let key_root = drawn_root.clone();
        let confirm = state.armed;
        let label = if confirm { format!("Delete {count} for good?") } else { "Empty the trash".into() };
        let label_key = if confirm { "trash-empty-confirm" } else { "trash-empty" };
        // Keep one button identity as its child label changes: DOM click detail is counted
        // against a single target for both halves. Existing window drives click the child keys.
        let hover = rune::Curve::tween(crate::look::motion::CONTROL_HOVER_SECONDS, rune::Easing::EASE);
        body = body.child(row().key("trash-empty-action").role("button").label(label.clone()).self_start()
            .focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring")).center_y()
            .h(30.0).px(13.0).radius(l.t.px("radius-control"))
            .fill(l.c("red-tint")).border(1.0, l.c("red-border"))
            .hover(l.c("hover-surface")).hover_border(l.c("hover-border")).hover_motion(hover, hover)
            .press_scale(crate::look::motion::SEGMENT_PRESS_SCALE).press_motion(rune::Anim::INSTANT)
            .child(text(label).key(label_key).font(type_::BODY).color(l.c("red-text")))
            .on_press_tx(move |s: &mut State, tx: &mut Tx| empty_all(s, tx.press_clicks(), &reviewed, drawn_root.as_deref(), confirm))
            .on_key(move |s: &mut State, key, tx| {
                if key.key != Key::Enter || key.mods != Default::default() { return false; }
                if !tx.key_repeat() { empty_all(s, 0, &key_reviewed, key_root.as_deref(), confirm); }
                true
            }));
    }

    let error = state.held.as_ref().and_then(|list| list.as_ref().err());
    if let Some(msg) = error.or(state.message.as_ref()) {
        body = body.child(setting_lede(&l, "trash-message", msg.clone()).my(12.0));
    }

    trash = trash.child(body);
    settings_box(&l, "trash-section", trash)
}
