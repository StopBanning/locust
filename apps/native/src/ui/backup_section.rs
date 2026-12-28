//! Privacy & data settings sections: storage report, retention, and backup/restore
//! (Electron `Screens.tsx` `RetentionControl` + `BackupControl`; PARITY row 115).

use super::*;
use chrono::{Local, Utc};
#[cfg(not(test))]
use locust_core::engine_api;
use locust_core::profile_backup::{self, BackupCounts, BackupReading};
use locust_core::retention::{self, PruneResult, StorageReport};
use locust_core::store::Store;
use std::path::PathBuf;

const RETENTION_CHOICES: [i64; 3] = [30, 90, 365];

#[derive(Clone, Debug, Default)]
pub(crate) enum RetentionUiState {
    #[default]
    Idle,
    Preview {
        days: i64,
        summary: String,
        ids: Vec<String>,
    },
    Done(String),
    Error(String),
}

#[derive(Clone, Debug, Default)]
pub(crate) enum BackupUiState {
    #[default]
    Idle,
    BackedUp(String),
    Preview {
        reading: BackupReading,
        current: BackupCounts,
    },
    Restarting,
    Error(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PrivacyWork { Retention, Backup, Read, Restore }

enum PrivacyAnswer {
    Retention(RetentionUiState),
    Backup(BackupUiState),
}

pub(crate) struct PrivacyPanelState {
    pub storage: Option<Result<StorageReport, String>>,
    storage_job: rune::Latest<StorageReading>,
    storage_root: Option<PathBuf>,
    record_path: Option<String>,
    #[cfg(test)]
    storage_reader: Option<std::sync::Arc<dyn Fn(&Store) + Send + Sync>>,
    pub retention_days: i64,
    pub retention: RetentionUiState,
    pub backup: BackupUiState,
    pub trash: crate::trash_section::TrashUiState,
    pending: Option<PrivacyWork>,
    job: rune::Latest<PrivacyAnswer>,
}

impl Default for PrivacyPanelState {
    fn default() -> Self {
        Self {
            storage: None,
            storage_job: Default::default(),
            storage_root: None,
            record_path: None,
            #[cfg(test)]
            storage_reader: None,
            retention_days: 90,
            retention: RetentionUiState::Idle,
            backup: BackupUiState::Idle,
            trash: crate::trash_section::TrashUiState::default(),
            pending: None,
            job: Default::default(),
        }
    }
}

pub(super) fn restore_notice_banner(s: &State, p: &Palette) -> Option<El> {
    let outcome = s.last_restore.as_ref()?;
    // App.tsx:10787–10792; shell.css:4977–4985,10609–10617,19015–19021.
    let l = crate::look::controls::Look::of(p);
    let tone = l.c(if outcome.ok { "green-text" } else { "amber-text" });
    let line = profile_backup::restore_notice_line(outcome);
    Some(
        row()
            .key("restore-notice")
            .role("status")
            .w_full()
            .center_y()
            .gap(6.0)
            .pl(10.0)
            .child(el().key("restore-notice-rule").pin(Some(0.0),Some(0.0),None,Some(0.0))
                .w(2.0).fill(l.c("border-card")).a11y_hidden())
            .child(crate::look::controls::glyph(&l,
                if outcome.ok { &crate::look::icons::CHECK } else { &crate::look::icons::SHIELD },
                12.0, Some(tone)).key("restore-notice-glyph"))
            .child(
                text(line)
                    .font(type_::BODY)
                    .color(tone)
                    .grow(1.0)
                    .shrink()
                    .wrap(),
            )
            .child(
                crate::look::controls::button(&l, "OK", crate::look::controls::Tone::Neutral, false)
                    // shell.css:686–696: 12px padding *inside* the one-pixel border.
                    .border_layout().key("restore-notice-ok")
                    .on_press(|s: &mut State| {
                        s.last_restore = None;
                    }),
            ),
    )
}

struct StorageReading {
    root: PathBuf,
    record_path: Option<String>,
    storage: Result<StorageReport, String>,
    trash: Result<Vec<locust_core::trash::TrashedMission>, String>,
    trash_before: Option<Result<Vec<locust_core::trash::TrashedMission>,String>>,
}

fn read_storage(store: Store,trash_before:Option<Result<Vec<locust_core::trash::TrashedMission>,String>>) -> StorageReading {
    let dir = store.ledger_dir();
    let record_path = dir.as_ref().ok().map(|path| path.display().to_string());
    let trash = dir.as_ref().map_err(|_| locust_core::trash::ERR_READ.to_string())
        .and_then(|path| locust_core::trash::list_trashed_missions(path));
    let storage = dir.map_err(|e| e.to_string())
        .and_then(|dir| retention::read_storage_report_kept(&dir));
    StorageReading { root: store.root().to_path_buf(), record_path, storage, trash, trash_before }
}

/// Screens.tsx:3693–3713: the host measures in the background. Keep the last
/// same-profile measurement while refreshing; a different profile has no measurement.
pub(super) fn reload(s: &mut State) {
    let privacy = &mut s.settings_panel.privacy;
    let root = s.data.as_ref().map(|store| store.root().to_path_buf());
    if privacy.storage_root != root {
        privacy.storage = None;
        privacy.record_path = None;
        privacy.trash.held = None;
        privacy.storage_root = root;
    }
    let Some(store) = s.data.clone() else {
        privacy.storage_job.cancel();
        return;
    };
    #[cfg(test)]
    let reader = privacy.storage_reader.clone();
    let trash_before=privacy.trash.held.clone();
    privacy.storage_job.request((store,trash_before), move |(store,trash_before)| {
        #[cfg(test)]
        if let Some(reader) = reader { reader(&store); }
        read_storage(store,trash_before)
    });
}

fn poll_storage(s: &mut State) -> bool {
    let privacy = &mut s.settings_panel.privacy;
    let Some(answer) = privacy.storage_job.take() else { return false };
    if s.data.as_ref().map(|store| store.root()) != Some(answer.root.as_path()) {
        return false;
    }
    privacy.record_path = answer.record_path;
    privacy.storage = Some(answer.storage);
    if privacy.trash.held==answer.trash_before {
        if answer.trash.as_ref().is_ok_and(|list| list.is_empty()) {
            privacy.trash.armed = false;
        }
        privacy.trash.held = Some(answer.trash);
    }
    true
}

fn request_retention(
    store: Option<&Store>,
    days: Option<f64>,
    dry_run: Option<bool>,
    only: Option<&[String]>,
    now: chrono::DateTime<Utc>,
    running: impl FnOnce() -> Vec<String>,
) -> Result<PruneResult, String> {
    let store = store.ok_or("Native data folder could not be determined.")?;
    // Electron retention.ts:64–76: the host consults transport state; only explicit
    // confirmation can move files. On Native, typed calls have no IPC coercion.
    let dry_run = dry_run != Some(false);
    let dir = store.ledger_dir().map_err(|_| {
        if dry_run { "The local mission history could not be measured." } else { "The missions could not be pruned." }
    })?;
    retention::prune_missions(&dir, days, dry_run, only, &running(), now)
}

fn start(s: &mut State, kind: PrivacyWork, work: impl FnOnce() -> PrivacyAnswer + Send + 'static) {
    let privacy = &mut s.settings_panel.privacy;
    if privacy.pending.is_none() && !matches!(privacy.backup, BackupUiState::Restarting) {
        privacy.pending = Some(kind);
        privacy.job.request((), move |()| work());
    }
}

/// The worker wakes the window when it has its answer.
pub(super) fn set_waker(s: &State, waker: crate::Waker) {
    s.settings_panel.privacy.storage_job.set_waker(waker.clone());
    s.settings_panel.privacy.job.set_waker(waker);
}

pub(super) fn poll(s: &mut State) -> bool {
    let storage_changed = poll_storage(s);
    let privacy = &mut s.settings_panel.privacy;
    let Some(kind) = privacy.pending else { return storage_changed };
    if privacy.job.is_pending() { return storage_changed; }
    let answer = match privacy.job.take() {
        Some(answer) => answer,
        None if kind == PrivacyWork::Retention => PrivacyAnswer::Retention(
            RetentionUiState::Error("The missions could not be pruned.".into())),
        None => PrivacyAnswer::Backup(BackupUiState::Error("The backup operation could not finish.".into())),
    };
    privacy.pending = None;
    match answer {
        PrivacyAnswer::Retention(state) => {
            let done = matches!(&state, RetentionUiState::Done(_));
            if !matches!(&state, RetentionUiState::Preview { days, .. } if *days != privacy.retention_days) {
                privacy.retention = state;
            }
            if done { reload(s); }
        }
        PrivacyAnswer::Backup(state) => {
            let restart = matches!(&state, BackupUiState::Restarting);
            privacy.backup = state;
            if restart { relaunch_for_restore(s); }
        }
    }
    true
}

#[cfg(test)]
pub(crate) fn finish_privacy_test_work(s: &mut State) {
    let (send, receive) = std::sync::mpsc::channel();
    let job = &s.settings_panel.privacy.job;
    job.set_waker(std::sync::Arc::new(move || { let _ = send.send(()); }));
    if job.is_pending() {
        receive.recv_timeout(std::time::Duration::from_secs(30)).expect("Privacy work completes");
    }
    poll(s);
    let (send, receive) = std::sync::mpsc::channel();
    let job = &s.settings_panel.privacy.storage_job;
    job.set_waker(std::sync::Arc::new(move || { let _ = send.send(()); }));
    if job.is_pending() {
        receive.recv_timeout(std::time::Duration::from_secs(30)).expect("Storage measurement completes");
    }
    poll_storage(s);
}

fn preview_retention(s: &mut State) {
    let days = s.settings_panel.privacy.retention_days;
    let store = s.data.clone();
    #[cfg(test)]
    let live=crate::own_copies::running_now(s);
    start(s, PrivacyWork::Retention, move || {
        #[cfg(not(test))]
        let live=engine_api::api().quit_running_now();
        let result = live
            .map_err(|_| "The local mission history could not be measured.".to_owned())
            .and_then(|runs| request_retention(store.as_ref(), Some(days as f64), None, None, Utc::now(), || runs));
        PrivacyAnswer::Retention(match result {
            Ok(result) => RetentionUiState::Preview { days, summary: retention::prune_preview_summary(&result), ids: result.deleted },
            Err(msg) => RetentionUiState::Error(msg),
        })
    });
}

fn confirm_retention(s: &mut State) {
    if s.settings_panel.privacy.pending.is_some() || matches!(s.settings_panel.privacy.backup, BackupUiState::Restarting) { return; }
    let RetentionUiState::Preview { days, ids, .. } = &s.settings_panel.privacy.retention else { return };
    let (days, ids) = (*days, ids.clone());
    let store = s.data.clone();
    #[cfg(test)]
    let live = crate::own_copies::running_now(s);
    start(s, PrivacyWork::Retention, move || {
        #[cfg(not(test))]
        let live = engine_api::api().quit_running_now();
        let result = live.map_err(|_| "The missions could not be pruned.".to_owned())
            .and_then(|live| request_retention(store.as_ref(), Some(days as f64), Some(false), Some(&ids), Utc::now(), || live));
        PrivacyAnswer::Retention(match result {
            Ok(PruneResult { deleted, .. }) => {
                let gone = deleted.len();
                RetentionUiState::Done(format!("Deleted {gone} turn{}.", if gone == 1 { "" } else { "s" }))
            }
            Err(msg) => RetentionUiState::Error(msg),
        })
    });
}

fn pick_backup_destination(tx: &mut Tx) {
    let options = rune::FileDialogOptions {
        title: "Choose a folder to back up to".into(),
        ..Default::default()
    };
    tx.open_folder(options, |s: &mut State, answer, _tx| {
        let Ok(Some(parent)) = answer else { return };
        perform_backup(s, &parent);
    });
}

pub(crate) fn perform_backup(s: &mut State, parent: &std::path::Path) {
    if s.settings_panel.privacy.pending.is_some() || matches!(s.settings_panel.privacy.backup, BackupUiState::Restarting) { return; }
    let Some(store) = s.data.clone() else {
        s.settings_panel.privacy.backup =
            BackupUiState::Error("Native data folder could not be determined.".into());
        return;
    };
    let parent = parent.to_path_buf();
    start(s, PrivacyWork::Backup, move || {
        PrivacyAnswer::Backup(match profile_backup::write_backup(store.root(), &parent, env!("CARGO_PKG_VERSION"), Local::now()) {
            Ok(written) => BackupUiState::BackedUp(backup_written_line(&written)),
            Err(reason) => BackupUiState::Error(reason),
        })
    });
}

fn pick_restore_source(tx: &mut Tx) {
    let options = rune::FileDialogOptions {
        title: "Choose a backup folder to restore from".into(),
        ..Default::default()
    };
    tx.open_folder(options, |s: &mut State, answer, _tx| {
        let Ok(Some(folder)) = answer else { return };
        preview_restore(s, &folder);
    });
}

pub(crate) fn preview_restore(s: &mut State, folder: &std::path::Path) {
    if s.settings_panel.privacy.pending.is_some() || matches!(s.settings_panel.privacy.backup, BackupUiState::Restarting) { return; }
    let Some(store) = s.data.clone() else {
        s.settings_panel.privacy.backup =
            BackupUiState::Error("Native data folder could not be determined.".into());
        return;
    };
    let folder = folder.to_path_buf();
    start(s, PrivacyWork::Read, move || {
        PrivacyAnswer::Backup(match profile_backup::read_backup(&folder, env!("CARGO_PKG_VERSION")) {
            Ok(reading) => BackupUiState::Preview { reading, current: profile_backup::count_profile(store.root()) },
            Err(reason) => BackupUiState::Error(reason),
        })
    });
}

/// The same restart after a successful backup/relay restore receipt. The
/// account's 600 ms presentation delay is owned by its window clock.
pub(crate) fn relaunch_for_restore(_s: &State) {
    #[cfg(test)]
    if let Some(restart) = _s.settings_panel.account.test_deps.as_ref().and_then(|deps| deps.restart.as_ref()) {
        restart();
    }
    #[cfg(not(test))]
    if !crate::HEADLESS.load(std::sync::atomic::Ordering::Relaxed) {
        // The engine has the stores in memory: it writes every turn's ending and goes, so the restore is applied by the
        // next start with nothing holding the old state.
        let engine = locust_core::engine_api::api();
        engine.shut_down();
        engine.wait_for_shutdown();
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).spawn();
        }
        std::process::exit(0);
    }
}

/// One restore request road for the backup picker and the account's pull.
/// The caller supplies the fresh engine answer from its worker; unknown is
/// never a zero live-run count (Electron index.ts:10884–10890).
pub(crate) fn request_restore_for_relaunch(folder: &std::path::Path, profile: &std::path::Path,
    live: Result<Vec<String>, String>, now: chrono::DateTime<Utc>) -> Result<(), String> {
    live.map_err(|_| "Locust could not check for running turns, so nothing was restored. Try again.".to_owned())
        .and_then(|runs| profile_backup::request_restore(folder, profile, env!("CARGO_PKG_VERSION"), runs.len(), now))
        .map(|_| ())
}

pub(crate) fn confirm_restore(s: &mut State) {
    if s.settings_panel.privacy.pending.is_some() || matches!(s.settings_panel.privacy.backup, BackupUiState::Restarting) { return; }
    let folder: PathBuf = match &s.settings_panel.privacy.backup {
        BackupUiState::Preview { reading, .. } => reading.folder.clone(),
        _ => return,
    };
    let Some(store) = s.data.clone() else {
        s.settings_panel.privacy.backup =
            BackupUiState::Error("Native data folder could not be determined.".into());
        return;
    };
    #[cfg(test)]
    let live = crate::own_copies::running_now(s);
    start(s, PrivacyWork::Restore, move || {
        #[cfg(not(test))]
        let live = engine_api::api().quit_running_now();
        let result = request_restore_for_relaunch(&folder, store.root(), live, Utc::now());
        PrivacyAnswer::Backup(match result {
            Ok(_) => BackupUiState::Restarting,
            Err(reason) => BackupUiState::Error(reason),
        })
    });
}

/// When the backup was made, in this computer's own time (Screens.tsx:1244 `new Date(createdAt).toLocaleString()`).
fn made_at(iso: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(iso).map_or_else(
        |_| iso.to_owned(),
        |at| at.with_timezone(&chrono::Local).format("%-m/%-d/%Y, %-I:%M:%S %p").to_string(),
    )
}

const NETWORK_FOLD: &str = "privacy-network";
const NETWORK_LEDE: &str = "The window makes no requests of its own; Locust’s own connections are each listed.";
const LOCAL_RECORD_LEDE: &str = "Every conversation is kept on this machine, in a record that is only ever added to. Nothing is uploaded.";

/// Electron status.ts:676–688 uses one decimal below 10 units and an integer beyond it.
fn storage_bytes(bytes: u64) -> String {
    display_bytes(bytes as f64)
}

fn display_bytes(bytes: f64) -> String {
    if !bytes.is_finite() || bytes < 0.0 {
        return "unknown".into();
    }
    if bytes < 1024.0 {
        return format!("{} B", (bytes + 0.0).round());
    }
    let mut value = bytes / 1024.0;
    let mut unit = 0;
    let units = ["KB", "MB", "GB"];
    while value >= 1024.0 && unit < units.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value < 10.0 {
        // JS toFixed rounds this exact binary fraction's halfway cases up.
        let tenths = (value * 10.0).round() as u64;
        format!("{}.{} {}", tenths / 10, tenths % 10, units[unit])
    } else {
        format!("{} {}", value.round() as u64, units[unit])
    }
}

// Screens.tsx:1211 uses the same size wording on the backup receipt and restore preview.
fn backup_written_line(written: &profile_backup::BackupWritten) -> String {
    profile_backup::backed_up_line(
        &written.folder.to_string_lossy(),
        &written.counts,
        &storage_bytes(written.bytes),
    )
}

fn on_disk(storage: Option<&Result<StorageReport, String>>) -> String {
    match storage {
        None => "measuring…".into(),
        Some(Err(msg)) => msg.clone(),
        Some(Ok(report)) => {
            // Screens.tsx:3704–3708: the date uses the local calendar, not the ledger's UTC date.
            let oldest = report.oldest_updated_at.as_deref()
                .and_then(|time| chrono::DateTime::parse_from_rfc3339(time).ok())
                .map(|date| format!(" · oldest {}", date.with_timezone(&Local).format("%-m/%-d/%Y")))
                .unwrap_or_default();
            format!("{} turn{} · {}{oldest}", report.mission_count,
                if report.mission_count == 1 { "" } else { "s" },
                storage_bytes(report.byte_total))
        }
    }
}

/// Both of this page's chevrons turn over 120ms (shell.css:12454–12460 `More`, :13197–13204 the network fold).
fn marker_turn() -> rune::Curve {
    rune::Curve::tween(crate::look::motion::SETTINGS_MORE_DISCLOSURE_SECONDS, rune::Easing::EASE)
}

fn network_receipt(s: &State, l: &crate::look::controls::Look) -> El {
    let open = s.settings_panel.folds.is_open(NETWORK_FOLD);
    let mut network = col().w_full().gap(6.0)
        .child(text(NETWORK_LEDE).font(type_::BODY).color(l.c("text-secondary")).wrap())
        // shell.css:13177–13218: own summary (not a How it works row), 6px between the words
        // and the right-side chevron, with a separate 2px focus outline.
        .child(row().key("privacy-network-fold").gap(6.0).center_y().radius(crate::look::shape::BACKUP_SECTION_NETWORK_RECEIPT_PRIVACY_NETWORK_FOLD).hover_group()
            .role("button").label("What reaches the network").expanded(open).focusable(true)
            .focus_ring(2.0, 2.0, l.c("focus-ring"))
            .child(text("What reaches the network").font(type_::BODY).color(l.c("text-secondary"))
                .group_color(l.c("text-primary")))
            .child(text("›").key("privacy-network-marker").font(type_::BODY).color(l.c("text-secondary"))
                .group_color(l.c("text-primary"))
                .rotate_motion(marker_turn()).rotate(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 }))
            .on_press(|s: &mut State| {
                if crate::pages::is(s, crate::pages::Page::Settings) && crate::settings_panel::shown_page(s) == Some(crate::settings_pages::SettingsPageId::Privacy) {
                    s.settings_panel.folds.toggle(NETWORK_FOLD);
                }
            }));
    if open {
        // Screens.tsx:3730–3737. Keep Native’s existing audio disclosure rather than promising
        // Electron’s platform-dependent download, sign-in or connector path in the Native window.
        const COPY: &str = "Locust checks for and downloads its own updates, installs the AI agents you ask it to and keeps Codex CLI and Copilot CLI current, reads the pet gallery when you open it, and asks the address of a model of your own about it when you press Test. If you choose Your OpenAI account and allow it, voice typing sends recordings to api.openai.com using your API key. A voice call you start with Talk, beside the microphone, connects this window to OpenAI's voice service. Codex places the call. Your microphone sends audio while the call is on. Each AI agent talks to its own service. Every connection, listed";
        const LINK: &str = "Every connection, listed";
        let colour = l.c("text-primary");
        let paint = rune::LinkPaint::new().color(colour).underline(colour);
        // Screens.tsx:1409–1424 and shell.css:25814–25826: the link is inline, no underline until hover.
        network = network.child(text(COPY).key("settings-voice-call-disclosure")
            .font(type_::BODY).color(l.c("text-secondary")).wrap()
            .link(rune::Link::new(COPY.len() - LINK.len()..COPY.len(), LINK).role("button").hover(paint))
            .on_link(|s: &mut State, id, tx| {
                if id == LINK && crate::pages::is(s, crate::pages::Page::Settings)
                    && crate::settings_panel::shown_page(s) == Some(crate::settings_pages::SettingsPageId::Privacy)
                    && s.settings_panel.folds.is_open(NETWORK_FOLD)
                {
                    let _ = tx.open_url(locust_core::published_links::NETWORK_DOC_LINK);
                }
            }));
    }
    network
}

fn storage_here(s:&State)->Option<&Result<StorageReport,String>>{
    (s.settings_panel.privacy.storage_root.as_deref()==s.data.as_ref().map(|store|store.root()))
        .then_some(s.settings_panel.privacy.storage.as_ref()).flatten()
}

fn privacy_receipt(s: &State, l: &crate::look::controls::Look) -> El {
    // shell.css:2826–2850,9514–9516,13160–13167: a flush two-column facts grid.
    // The shared label width is measured from the widest label, just like max-content;
    // 60ch uses the proportional description face, even in a mono-valued cell.
    let labels = ["Record", "On disk", "Network"];
    let label_w = labels.iter().map(|words| rune::text::advance(words, type_::BODY)).fold(0.0, f32::max);
    let max = 60.0 * rune::text::advance("0", type_::BODY);
    let fact = |label: &'static str, value: El| {
        row().w_full().gap(16.0).items_start()
            .child(text(label).font(type_::BODY).color(l.c("text-secondary")).w(label_w))
            .child(col().min_w(0.0).grow(1.0).shrink().max_w(max).child(value))
    };
    let record = if s.settings_panel.privacy.storage_root.as_deref()==s.data.as_ref().map(|store|store.root()){s.settings_panel.privacy.record_path.clone()}else{None}.unwrap_or_else(|| "in this profile".into());
    let mono = |key: &'static str, value: String| {
        text(value).key(key).font(type_::BODY.mono()).color(l.c("text-secondary")).wrap_anywhere()
    };
    col().key("privacy-receipt").w_full().gap(6.0)
        .child(fact(labels[0], mono("privacy-record-value", record)))
        .child(fact(labels[1], mono("privacy-disk-value", on_disk(storage_here(s)))))
        .child(fact(labels[2], network_receipt(s, l)))
}

fn retention_more(s: &State, l: &crate::look::controls::Look) -> El {
    const KEY: &str = "privacy";
    let open = s.settings_panel.folds.is_open(KEY);
    // shell.css:12435–12466,13126–13132,25770–25778. A 12px summary on an inherited
    // 13px line (the inline-flex strut), with a 10px marker followed by a 6px gap.
    let mut fold = col().gap(6.0).child(row().key("how-it-works-privacy")
        .gap(6.0).h(type_::BODY.line_height).center_y().hover_group()
        .role("button").label("How it works").expanded(open).focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .child(text("›").key("privacy-retention-more-marker").font(type_::LABEL).color(l.c("text-muted")).w(10.0)
            .rotate_motion(marker_turn()).rotate(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 }))
        .child(text("How it works").font(type_::LABEL).color(l.c("text-muted"))
            .group_color(l.c("text-secondary")))
        .on_press(|s: &mut State| {
            if crate::pages::is(s, crate::pages::Page::Settings) && crate::settings_panel::shown_page(s) == Some(crate::settings_pages::SettingsPageId::Privacy) {
                s.settings_panel.folds.toggle(KEY);
            }
        }));
    if open {
        fold = fold.child(col().key("how-it-works-privacy-text").w_full().children(
            crate::how_it_works::words(KEY).iter().map(|words|
                text((*words).to_owned()).font(type_::BODY).color(l.c("text-muted")).wrap())
        ));
    }
    fold
}

pub(super) fn storage_and_retention_section(s: &State, p: &Palette) -> El {
    let priv_state = &s.settings_panel.privacy;
    let l = crate::look::controls::Look::of(p);
    let section = col().key("privacy-storage-section").w_full().pb(14.0)
        .child(crate::settings_panel::first_section_heading("Privacy & local data", p))
        .child(crate::settings_panel::components::setting_lede(&l, "privacy-record-lede", LOCAL_RECORD_LEDE))
        // The DL's 1em (13px) margins beat the adjacent 10px and 6px margins in CSS block layout.
        .child(privacy_receipt(s, &l).my(type_::BODY.size))
        .child(retention_more(s, &l));

    // Screens.tsx:1135–1160; shell.css:15984–16005,16033–16053: retain the
    // host-confirmation flow, and put the choices and Review button on its own wrapping row.
    let mut row_el = row().key("privacy-retention").flex_wrap().gap(6.0).center_y()
        .child(crate::settings_panel::components::note(&l, "Delete finished turns older than"));
    for choice in RETENTION_CHOICES {
        let label = if choice == 365 {
            "1 year".to_owned()
        } else {
            format!("{choice} days")
        };
        let selected = priv_state.retention_days == choice;
        row_el = row_el.child(
            crate::look::controls::chip(&l, &label, selected)
                .key(format!("retention-days-{choice}")).checked(selected)
                .on_press(move |s: &mut State| {
                    s.settings_panel.privacy.retention_days = choice;
                    s.settings_panel.privacy.retention = RetentionUiState::Idle;
                }),
        );
    }
    let working = priv_state.pending == Some(PrivacyWork::Retention);
    let review_disabled = priv_state.pending.is_some() || storage_here(s)
        .is_some_and(|report| report.as_ref().is_ok_and(|report| report.mission_count == 0));
    let mut review = crate::look::controls::button(&l, if working { "Working…" } else { "Review" }, crate::look::controls::Tone::Neutral, review_disabled)
        .key("retention-review");
    if !review_disabled {
        review = review.on_press(|s: &mut State| preview_retention(s));
    }
    row_el = row_el.child(review);
    let mut controls = col().w_full().mt(l.t.px("space-4")).gap(l.t.px("space-4")).child(row_el);

    if !working {
        match &priv_state.retention {
            RetentionUiState::Idle => {}
            RetentionUiState::Preview { summary, ids, .. } => {
                let mut plan = row()
                    .key("retention-plan")
                    .w_full().center_y().flex_wrap().gap(l.t.px("space-3"))
                    .padding(l.t.px("space-4")).radius(l.t.px("radius-control"))
                    .fill(l.c("bg-raised")).border(1.0, l.c("border-card")).border_layout()
                    .child(crate::settings_panel::components::setting_lede(&l, "retention-preview-summary", summary.clone())
                        .min_w(0.0).shrink());
                if !ids.is_empty() {
                    plan = plan.child(
                        crate::look::controls::button(&l, "Delete them for good", crate::look::controls::Tone::Danger, false)
                            .key("retention-confirm")
                            .on_press(|s: &mut State| confirm_retention(s)),
                    );
                }
                controls = controls.child(plan);
            }
            RetentionUiState::Done(msg) => {
                controls = controls.child(
                    crate::settings_panel::components::setting_lede(&l, "retention-done", msg.clone()),
                );
            }
            RetentionUiState::Error(msg) => {
                controls = controls.child(
                    crate::settings_panel::components::setting_lede(&l, "retention-error", msg.clone()).color(l.c("red-text")),
                );
            }
        }

    }
    section.child(controls)
}

pub(super) fn backup_section(s: &State, p: &Palette) -> El {
    use crate::look::controls::{Look, Tone, button};
    use crate::settings_panel::components::{setting_lede, settings_box};
    let l = Look::of(p);
    let priv_state = &s.settings_panel.privacy;
    let mut section = col().w_full().gap(l.t.px("space-4"))
        .child(col().w_full()
            .child(text("Back up and restore").key("settings-backup-title").role("heading").level(2)
                .font(type_::TITLE.lh(type_::BODY.line_height)).color(p.text).mb(4.0))
            .child(setting_lede(&l, "settings-backup-lede",
                "A backup is a folder you choose, holding your teammates, routines, memories, saved approvals and conversations. Your own model keys are never in it.")));

    // Screens.tsx:1227–1235 and shell.css:686–713,16009–16021.
    let busy = priv_state.pending.is_some() || matches!(priv_state.backup, BackupUiState::Restarting);
    let mut buttons = row().key("settings-backup-controls").w_full().center_y().gap(l.t.px("space-3")).flex_wrap();
    let back_up_btn = button(&l, if priv_state.pending == Some(PrivacyWork::Backup) { "Backing up…" } else { "Back up…" }, Tone::Neutral, busy).key("backup-choose");
    let restore_btn = button(&l, if priv_state.pending == Some(PrivacyWork::Read) { "Reading the backup…" } else { "Restore from a backup…" }, Tone::Neutral, busy).key("backup-restore-choose");
    if !busy {
        buttons = buttons
            .child(back_up_btn.on_press_tx(|s: &mut State, tx| { if s.settings_panel.privacy.pending.is_none() { pick_backup_destination(tx); } }))
            .child(restore_btn.on_press_tx(|s: &mut State, tx| { if s.settings_panel.privacy.pending.is_none() { pick_restore_source(tx); } }));
    } else {
        buttons = buttons.child(back_up_btn).child(restore_btn);
    }
    section = section.child(buttons);

    if priv_state.pending == Some(PrivacyWork::Restore) {
        section = section.child(setting_lede(&l, "backup-requesting", "Asking for the restore…"));
    } else if priv_state.pending.is_none() {
        match &priv_state.backup {
            BackupUiState::Idle => {}
            BackupUiState::BackedUp(line) => {
                section = section.child(
                    setting_lede(&l, "backup-done", line.clone()),
                );
            }
            BackupUiState::Preview { reading, current } => {
                let folder_label =
                    profile_backup::folder_name(&reading.folder.to_string_lossy());
                let holds_line = format!(
                    "{} · {}",
                    profile_backup::counts_line(&reading.manifest.counts),
                    storage_bytes(reading.bytes)
                );
                let replaces_line = format!("{}, here now", profile_backup::counts_line(current));
                let made_line = format!(
                    "{} by Locust {}",
                    made_at(&reading.manifest.created_at), reading.manifest.app_version
                );
                // Screens.tsx:1238–1265: the same flush receipt as Help, in a raised plan.
                let facts = [("Backup", folder_label), ("Made", made_line), ("Holds", holds_line), ("Replaces", replaces_line)];
                let term_face = rune::TextStyle { weight: 600.0, ..type_::BODY };
                let label_width = facts.iter().map(|(term, _)| rune::text::advance(term, term_face)).fold(0.0, f32::max);
                let value_width = 60.0 * rune::text::advance("0", type_::BODY);
                let secondary = l.c("text-secondary");
                let receipt = col().key("backup-preview-receipt").w_full().gap(l.t.px("space-3"))
                    .mt(type_::BODY.size).mb(type_::BODY.size)
                    .children(facts.into_iter().map(|(term, value)| {
                        let face = if term == "Backup" { type_::BODY.mono() } else { type_::BODY };
                        row().w_full().gap(l.t.px("space-6")).items_start()
                            .child(text(term).font(term_face).color(secondary).w(label_width))
                            .child(text(value).key(format!("backup-preview-{term}")).font(face).color(secondary)
                                .grow(1.0).shrink().min_w(0.0).max_w(value_width).wrap_anywhere())
                    }));
                section = section.child(
                    col().key("backup-preview").w_full().gap(l.t.px("space-3"))
                        .padding(l.t.px("space-4")).fill(l.c("bg-raised")).radius(l.t.px("radius-control"))
                        .border(1.0, l.c("border-card")).border_layout()
                        .child(receipt)
                        .child(setting_lede(&l, "backup-preview-note",
                            "Locust restarts to restore it. What is here now is moved aside in its profile folder, not deleted, so this can be undone. Your own model keys are never in a backup, and stay as they are."))
                        .child(row().key("backup-preview-actions").w_full().center_y().flex_wrap().gap(l.t.px("space-3"))
                            .child(button(&l, "Restore and restart", Tone::Danger, false).key("backup-restore-confirm")
                                .on_press(|s: &mut State| confirm_restore(s)))
                            .child(button(&l, "Cancel", Tone::Neutral, false).key("backup-restore-cancel")
                                .on_press(|s: &mut State| s.settings_panel.privacy.backup = BackupUiState::Idle))),
                );
            }
            BackupUiState::Restarting => {
                section = section.child(
                    setting_lede(&l, "backup-restarting", "Restarting to restore…"),
                );
            }
            BackupUiState::Error(msg) => {
                section = section.child(
                    setting_lede(&l, "backup-error", msg.clone()).color(l.c("red-text")),
                );
            }
        }

    }
    settings_box(&l, "privacy-backup-section", section)
}

#[cfg(test)]
mod storage_cache_wire_tests {
    use super::*;
    use crate::store::Store;
    use std::time::{Duration as StdDuration, UNIX_EPOCH};

    #[test]
    fn reload_uses_kept_storage_reader_so_unchanged_ledgers_are_not_reread() {
        let root = std::env::temp_dir().join(format!(
            "locust-backup-reload-{}-{}",
            std::process::id(),
            locust_core::native::uuid_v4().unwrap_or_else(|_| "0".into())
        ));
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        let ledger_dir = store.ledger_dir().unwrap();
        std::fs::create_dir_all(&ledger_dir).unwrap();
        let old = "2026-08-01T10:00:00.000Z";
        let stamp = UNIX_EPOCH + StdDuration::from_secs(1_789_948_800);
        let path = ledger_dir.join("mission_old.jsonl");
        let line = serde_json::json!({
            "schemaVersion": 27,
            "recordType": "mission.created",
            "ledgerSequence": 1,
            "occurredAt": old,
            "metadata": {"missionId": "mission_old", "runId": "run_old", "prompt": "Check.", "runtime": "codex", "model": "account-default", "createdAt": old}
        });
        std::fs::write(&path, format!("{line}\n")).unwrap();
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(stamp).unwrap();

        let mut s = State::default();
        s.data = Some(store);
        reload(&mut s);
        finish_privacy_test_work(&mut s);
        let first = s.settings_panel.privacy.storage.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(first.oldest_updated_at.as_deref(), Some(old));

        let len = std::fs::metadata(&path).unwrap().len() as usize;
        std::fs::write(&path, "x".repeat(len)).unwrap();
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(stamp).unwrap();

        reload(&mut s);
        finish_privacy_test_work(&mut s);
        let second = s.settings_panel.privacy.storage.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(second.oldest_updated_at.as_deref(), Some(old));
        assert_eq!(second.unreadable_count, 0);
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// Cutover 1, row 2: the window reads a backup Electron 0.882.0 made, and refuses one from a newer Locust in
/// Electron's words. Made-up profile and backups under the test's temp dir.
#[cfg(test)]
mod electron_backup_tests {
    use super::*;
    use crate::store::Store;

    // case: scales to the largest unit that keeps the number short
    // Electron status.test.ts:480–488; Screens.tsx:1211,1249.
    #[test]
    fn scales_to_the_largest_unit_that_keeps_the_number_short() {
        let cases = [
            (0, "0 B"),
            (900, "900 B"),
            (2048, "2.0 KB"),
            (15 * 1024, "15 KB"),
            (5 * 1024 * 1024, "5.0 MB"),
            (3 * 1024 * 1024 * 1024, "3.0 GB"),
            (2 * 1024 * 1024 * 1024 * 1024, "2048 GB"),
        ];
        for (bytes, expected) in cases {
            assert_eq!(storage_bytes(bytes), expected);
        }
    }

    // Electron status.test.ts:489–492, status.ts:677–679.
    // case: says unknown rather than printing nonsense
    #[test]
    fn says_unknown_rather_than_printing_nonsense() {
        assert_eq!(display_bytes(f64::NAN), "unknown", "an unreadable number is unknown");
        assert_eq!(display_bytes(-1.0), "unknown", "negative bytes are unknown");
        assert_eq!(display_bytes(f64::INFINITY), "unknown", "infinite bytes are unknown");
        assert_eq!(display_bytes(-0.0), "0 B", "zero is a real measurement");
    }

    // case: Screens.tsx:1249 uses the same formatter as the completed backup.
    #[test]
    fn preview_and_backup_receipt_use_the_short_size_words() {
        let mut s = State::default();
        let counts = profile_backup::BackupCounts { teammates: 1, ..Default::default() };
        let folder = PathBuf::from("backup");
        let bytes = 15 * 1024;
        s.settings_panel.privacy.backup = BackupUiState::Preview {
            reading: profile_backup::BackupReading {
                folder: folder.clone(),
                manifest: profile_backup::BackupManifest {
                    schema: 1,
                    app: "Locust".into(),
                    app_version: "0.882.0".into(),
                    created_at: "2026-11-03T10:00:00Z".into(),
                    counts: counts.clone(),
                    files: vec![],
                    left_out: vec![],
                },
                bytes,
            },
            current: Default::default(),
        };
        let mut rt = rune::Runtime::new(
            s, |s, _| backup_section(s, &Palette::new(true)),
            (1000.0, 800.0), rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let preview: Vec<_> = rt.elements().into_iter().filter_map(|item| item.text).collect();
        // Screens.tsx:1246-1249: a term and its value, `<dt>Holds</dt><dd>…</dd>`.
        assert!(preview.windows(2).any(|pair| pair[0] == "Holds" && pair[1] == "1 teammate · 15 KB"), "{preview:?}");
        // Screens.tsx:1244: when it was made reads as a person's clock here, never the record's UTC line.
        let here = chrono::DateTime::parse_from_rfc3339("2026-11-03T10:00:00Z").unwrap().with_timezone(&chrono::Local);
        let made = format!("{} by Locust 0.882.0", here.format("%-m/%-d/%Y, %-I:%M:%S %p"));
        assert!(preview.iter().any(|line| line.ends_with(&made)), "{preview:?}");
        assert_eq!(
            backup_written_line(&profile_backup::BackupWritten { folder, counts, bytes, files: 1 }),
            "Backed up 1 teammate (15 KB) to \"backup\".",
        );
    }

    // case: Screens.tsx:1211, the completed backup's receipt says its size with the same short words as the preview.
    #[test]
    fn a_finished_backup_says_its_size_in_short_words() {
        let root = temp("receipt");
        std::fs::create_dir_all(root.join("electron")).unwrap();
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        let padding = "x".repeat(24 * 1024);
        let teammates = serde_json::json!({"schemaVersion": 15, "teammates": [{"name": "Wren", "role": padding}], "missionOwners": {}, "settings": {}});
        std::fs::create_dir_all(store.root()).unwrap();
        std::fs::write(store.root().join("teammates.json"), format!("{teammates}\n")).unwrap();
        let mut s = State::default();
        s.data = Some(store);
        perform_backup(&mut s, &temp("receipt-to"));
        finish_privacy_test_work(&mut s);
        let BackupUiState::BackedUp(line) = &s.settings_panel.privacy.backup else {
            panic!("{:?}", s.settings_panel.privacy.backup);
        };
        let size = line.split('(').nth(1).and_then(|rest| rest.split(')').next()).unwrap_or_default();
        assert!(size.ends_with(" KB") && !size.contains('.'), "{line}");
    }

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "locust-backup-{tag}-{}-{}",
            std::process::id(),
            locust_core::native::uuid_v4().unwrap_or_else(|_| "0".into())
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The window says its version (the title bar, What's new, the backup check) from this crate's: it follows Electron's.
    #[test]
    fn the_window_is_numbered_after_electrons_0_882_0() {
        let parts: Vec<u64> = env!("CARGO_PKG_VERSION").split('.').map(|p| p.parse().unwrap()).collect();
        assert_eq!(parts.len(), 3);
        assert!(parts >= vec![0, 883, 0], "{}", env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn the_window_previews_a_backup_from_electron_0_882_0_and_refuses_one_from_0_884_0() {
        let root = temp("electron-made");
        let teammates = serde_json::json!({"schemaVersion": 15, "teammates": [{"name": "Wren"}], "missionOwners": {}, "settings": {}});
        std::fs::write(root.join("teammates.json"), format!("{teammates}\n")).unwrap();
        let made_by = |version: &str| {
            profile_backup::write_backup(&root, &temp(&format!("to-{version}")), version, Local::now()).unwrap().folder
        };
        let mut s = State::default();
        s.data = Some(Store::new(root.join("native"), root.join("electron")).unwrap());

        preview_restore(&mut s, &made_by("0.882.0"));
        finish_privacy_test_work(&mut s);
        match &s.settings_panel.privacy.backup {
            BackupUiState::Preview { reading, .. } => assert_eq!(reading.manifest.counts.teammates, 1),
            other => panic!("an Electron 0.882.0 backup is read, not {other:?}"),
        }

        preview_restore(&mut s, &made_by("0.884.0"));
        finish_privacy_test_work(&mut s);
        match &s.settings_panel.privacy.backup {
            BackupUiState::Error(words) => assert_eq!(
                words,
                &format!(
                    "This backup was made by Locust 0.884.0, newer than this one ({}). Update Locust, then restore it.",
                    env!("CARGO_PKG_VERSION")
                )
            ),
            other => panic!("a newer backup is refused, not {other:?}"),
        }
    }
}

#[cfg(test)]
#[path = "retention_host_case_tests.rs"]
mod retention_host_case_tests;

#[cfg(test)]
#[test]
fn a_held_backup_worker_disables_both_actions_and_refuses_a_second_job() {
    use std::{sync::mpsc, time::Duration};
    let (release, hold) = mpsc::channel();
    let (started, entered) = mpsc::channel();
    let mut s = State::default();
    start(&mut s, PrivacyWork::Backup, move || {
        started.send(()).unwrap();
        hold.recv().unwrap();
        PrivacyAnswer::Backup(BackupUiState::BackedUp("Backed up the profile.".into()))
    });
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let (second, ran) = mpsc::channel();
    start(&mut s, PrivacyWork::Read, move || {
        second.send(()).unwrap();
        PrivacyAnswer::Backup(BackupUiState::Idle)
    });
    assert!(matches!(ran.try_recv(), Err(mpsc::TryRecvError::Disconnected)));
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = rune::Runtime::with_text(s, |s, _| backup_section(s, &Palette::new(true)),
        (680.0, 800.0), rune::Env::new(true, 1.0), fonts);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    let nodes = rt.elements();
    for (key, caption) in [("backup-choose", "Backing up…"), ("backup-restore-choose", "Restore from a backup…")] {
        let (i, button) = nodes.iter().enumerate().find(|(_, n)| n.key.as_deref() == Some(key)).unwrap();
        assert!(!button.focusable);
        assert!((button.opacity - 0.5).abs() < 0.01);
        assert!(nodes.iter().any(|n| n.parent == Some(i) && n.text.as_deref() == Some(caption)));
    }
    release.send(()).unwrap();
    finish_privacy_test_work(&mut rt.state);
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.elements().iter().any(|n| n.key.as_deref() == Some("backup-done")
        && n.text.as_deref() == Some("Backed up the profile.")));
}

// The window sleeps while a Privacy job runs: without this wake-up its answer waits for the next key or press.
#[cfg(test)]
#[test]
fn the_window_is_woken_when_a_privacy_job_ends() {
    use std::{cell::Cell, sync::{Arc, mpsc}, time::{Duration, Instant}};
    const TEST: &str = "backup_section::the_window_is_woken_when_a_privacy_job_ends";
    const CHILD: &str = "LOCUST_PRIVACY_WAKE_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let root = std::env::temp_dir().join(format!("locust-privacy-wake-{}", std::process::id()));
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST, "--nocapture"]).env(CHILD, "1").env("LOCUST_NATIVE_ENGINE", "1")
            .env("LOCUST_NATIVE_DATA", root.join("native")).env("LOCUST_ELECTRON_DATA", root.join("electron"))
            .status().unwrap();
        let _ = std::fs::remove_dir_all(root);
        assert!(status.success());
        return;
    }
    // Every other job wakes the window through the same waker, so only this job's own thread counts.
    thread_local!(static OURS: Cell<bool> = const { Cell::new(false) });
    let (wake, woken) = mpsc::channel();
    let mut s = State::default();
    crate::setup_presentation(&mut s, Arc::new(move || { let _ = wake.send(OURS.get()); }), false);
    start(&mut s, PrivacyWork::Backup, || {
        OURS.set(true);
        PrivacyAnswer::Backup(BackupUiState::BackedUp("Backed up the profile.".into()))
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    while !woken.recv_timeout(deadline.saturating_duration_since(Instant::now())).expect("the finished job wakes the window") {}
    assert!(poll(&mut s));
    assert!(matches!(&s.settings_panel.privacy.backup, BackupUiState::BackedUp(_)));
}

#[cfg(test)]
#[test]
fn a_finished_prune_measures_the_storage_again_and_a_preview_for_other_days_is_dropped() {
    let root = std::env::temp_dir().join(format!("locust-prune-done-{}", locust_core::invariants::unique_nanos()));
    let mut s = State::default();
    s.data = Some(Store::new(root.join("native"), root.join("electron")).unwrap());
    let preview = |days| move || PrivacyAnswer::Retention(RetentionUiState::Preview {
        days, summary: "Two turns.".into(), ids: vec![],
    });
    s.settings_panel.privacy.retention_days = 90;
    // The person picked 90 days while the count for 30 was still being made.
    start(&mut s, PrivacyWork::Retention, preview(30));
    finish_privacy_test_work(&mut s);
    assert!(matches!(s.settings_panel.privacy.retention, RetentionUiState::Idle), "an answer about other days is not shown");
    start(&mut s, PrivacyWork::Retention, preview(90));
    finish_privacy_test_work(&mut s);
    assert!(matches!(s.settings_panel.privacy.retention, RetentionUiState::Preview { days: 90, .. }));
    assert!(s.settings_panel.privacy.storage.is_none(), "a preview deletes nothing, so nothing is measured");

    start(&mut s, PrivacyWork::Retention, || PrivacyAnswer::Retention(RetentionUiState::Done("Deleted 2 turns.".into())));
    finish_privacy_test_work(&mut s);
    assert!(matches!(s.settings_panel.privacy.storage, Some(Ok(_))), "the storage lines are read again");
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(test)]
#[test]
fn a_failed_backup_is_said_in_red() {
    for dark in [true, false] {
        let mut s = State::default();
        s.settings_panel.privacy.backup = BackupUiState::Error("The folder is full.".into());
        let view: fn(&State, &mut Cx<State>) -> El = if dark {
            |s, _| backup_section(s, &Palette::new(true))
        } else {
            |s, _| backup_section(s, &Palette::new(false))
        };
        let mut rt = rune::Runtime::new(s, view, (680.0, 800.0), rune::Env::new(dark, 1.0));
        rt.frame(0.0);
        let said = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("backup-error")).unwrap();
        assert_eq!(said.text_color, Some(crate::look::tokens(dark).color("red-text")));
    }
}

#[cfg(test)]
mod job225_storage_tests {
    use super::*;
    use std::{sync::{Arc, mpsc}, time::Duration};

    fn held() -> (mpsc::Receiver<()>, mpsc::Sender<()>, Arc<dyn Fn(&Store) + Send + Sync>) {
        let (entered, active) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let held = std::sync::Mutex::new(Some(held));
        let gate = Arc::new(move |_: &Store| {
            if let Some(held) = held.lock().unwrap().take() {
                entered.send(()).unwrap();
                held.recv_timeout(Duration::from_secs(30)).unwrap();
            }
        });
        (active, release, gate)
    }

    #[test]
    fn job225_privacy_measurement_keeps_its_drawn_receipt_while_the_reader_is_held() {
        let root = std::env::temp_dir().join(format!("locust-privacy-{}", locust_core::native::uuid_v4().unwrap()));
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        let dir = store.ledger_dir().unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        let (active, release, gate) = held();
        let mut s = State { data: Some(store.clone()), ..Default::default() };
        crate::pages::show(&mut s, crate::pages::Page::Settings);
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Privacy);
        s.settings_panel.privacy.storage_root = Some(store.root().to_path_buf());
        s.settings_panel.privacy.record_path = Some(dir.display().to_string());
        s.settings_panel.privacy.storage = Some(Ok(StorageReport { mission_count: 3, ..Default::default() }));
        s.settings_panel.privacy.storage_reader = Some(gate);
        let mut rt = rune::Runtime::new(s, |s, _| storage_and_retention_section(s, &Palette::new(true)),
            (1100.0, 900.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt.update(|s,_| reload(s));
        active.recv_timeout(Duration::from_secs(30)).unwrap();
        rt.frame(0.0);
        let words = |rt: &rune::Runtime<State>| rt.elements().into_iter()
            .find(|e| e.key.as_deref() == Some("privacy-disk-value")).unwrap().text.unwrap();
        assert!(words(&rt).starts_with("3 turns"), "last same-profile measurement stays visible");
        let p = rt.find("privacy-network-fold").unwrap();
        rt.pointer_down(p.0,p.1); rt.pointer_up(p.0,p.1); rt.frame(0.0);
        assert!(rt.find("settings-voice-call-disclosure").is_some(), "the real control still presses while the disk reader is held");
        release.send(()).unwrap();
        finish_privacy_test_work(&mut rt.state);
        rt.invalidate(); rt.frame(0.0);
        assert!(words(&rt).starts_with("0 turns"), "only the completed measurement can say zero");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn job225_a_new_profile_is_not_the_previous_profiles_measurement_or_an_empty_history() {
        let root = std::env::temp_dir().join(format!("locust-privacy-move-{}", locust_core::native::uuid_v4().unwrap()));
        let first = Store::new(root.join("one"), root.join("electron")).unwrap();
        let other = Store::new(root.join("two"), root.join("electron")).unwrap();
        std::fs::create_dir_all(first.ledger_dir().unwrap()).unwrap();
        std::fs::create_dir_all(other.root()).unwrap();
        std::fs::write(other.ledger_dir().unwrap(), "not a directory").unwrap();
        let (active, release, gate) = held();
        let mut s = State { data: Some(first.clone()), ..Default::default() };
        s.settings_panel.privacy.storage_root = Some(first.root().to_path_buf());
        s.settings_panel.privacy.storage = Some(Ok(StorageReport { mission_count: 3, ..Default::default() }));
        s.settings_panel.privacy.record_path = Some(first.ledger_dir().unwrap().display().to_string());
        s.settings_panel.privacy.storage_reader = Some(gate);
        reload(&mut s); active.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(on_disk(s.settings_panel.privacy.storage.as_ref()).starts_with("3 turns"));
        s.data = Some(other.clone());
        reload(&mut s);
        assert_eq!(on_disk(s.settings_panel.privacy.storage.as_ref()), "measuring…");
        assert!(s.settings_panel.privacy.record_path.is_none());
        release.send(()).unwrap();
        finish_privacy_test_work(&mut s);
        assert_eq!(s.settings_panel.privacy.storage_root.as_deref(), Some(other.root()));
        assert_eq!(s.settings_panel.privacy.storage, Some(Err("The local mission history could not be measured.".into())));
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod job247_backup_walk_tests {
    use super::*;

    struct Profile(PathBuf);
    impl Drop for Profile { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    #[inline(never)]
    fn window(store: &Store) -> Box<rune::Runtime<State>> {
        let mut s = State::default();
        s.demo = true;
        s.browser.initialized = true;
        s.data = Some(store.clone());
        s.settings_panel.settings = locust_core::workspace_settings::load(store).unwrap();
        s.settings_panel.own_copies = Some(crate::own_copies::with_fresh_answer(Ok(vec![])));
        crate::pages::show(&mut s, crate::pages::Page::Settings);
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Privacy);
        let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        let mut rt = Box::new(rune::Runtime::with_text(s, crate::view, (1400.0, 3300.0), rune::Env::new(true, 1.0), fonts));
        rt.frame(0.0);
        rt
    }

    fn press(rt: &mut rune::Runtime<State>, key: &str) {
        rt.update(|_, tx| tx.scroll_into_view(key));
        for _ in 0..12 { rt.frame(0.05); }
        let (x, y) = rt.find(key).expect(key);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
    }

    fn land(rt: &mut rune::Runtime<State>) {
        rt.frame(0.0);
        finish_privacy_test_work(&mut rt.state);
        rt.invalidate();
        for _ in 0..12 { rt.frame(0.05); }
    }

    fn pick(rt: &mut rune::Runtime<State>, button: &str, folder: Option<PathBuf>, title: &str) {
        press(rt, button);
        let (kind, options) = rt.file_dialog().expect("the real button asks the OS for a folder");
        assert!(matches!(kind, rune::FileDialogKind::Folder));
        assert_eq!(options.title, title);
        rt.resolve_file_dialog(folder).unwrap();
        land(rt);
    }

    // Screens.tsx:1186–1280. Real buttons and actual picker callback,
    // actual backup receipt and startup restore consumer. Test builds never
    // restart the process. Ask for a fresh engine answer at confirmation.
    #[test]
    fn job247_backup_restore_picker_cancel_unknown_and_confirm_use_the_startup_receipt() {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = Profile(std::env::temp_dir().join(format!("locust-job247-backup-{}-{}", std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))));
        let store = Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
        let output = root.0.join("backups");
        std::fs::create_dir_all(&output).unwrap();
        locust_core::workspace_settings::write_settings(&store, &serde_json::json!({"keepATodoList":false})).unwrap();
        let mut rt = window(&store);
        pick(&mut rt, "backup-choose", None, "Choose a folder to back up to");
        assert_eq!(std::fs::read_dir(&output).unwrap().count(), 0);
        pick(&mut rt, "backup-choose", Some(output.clone()), "Choose a folder to back up to");
        assert!(rt.find("backup-done").is_some());
        let files = std::fs::read_dir(&output).unwrap().collect::<Result<Vec<_>, _>>().unwrap();
        assert_eq!(files.len(), 1);
        let backup = files[0].path();
        assert!(profile_backup::read_backup(&backup, env!("CARGO_PKG_VERSION")).is_ok());
        locust_core::workspace_settings::write_settings(&store, &serde_json::json!({"keepATodoList":true})).unwrap();
        let pending = store.root().join(profile_backup::PENDING_RESTORE_FILE);
        pick(&mut rt, "backup-restore-choose", None, "Choose a backup folder to restore from");
        assert!(!pending.exists());
        pick(&mut rt, "backup-restore-choose", Some(backup.clone()), "Choose a backup folder to restore from");
        assert!(rt.find("backup-preview-receipt").is_some());
        press(&mut rt, "backup-restore-cancel");
        assert!(!pending.exists());
        assert!(rt.find("backup-preview-receipt").is_none());
        assert!(locust_core::workspace_settings::load(&store).unwrap().keep_a_todo_list);

        pick(&mut rt, "backup-restore-choose", Some(backup.clone()), "Choose a backup folder to restore from");
        rt.state.settings_panel.own_copies = Some(crate::own_copies::with_fresh_answer(Err("fixture read refused".into())));
        press(&mut rt, "backup-restore-confirm");
        land(&mut rt);
        assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("backup-error")
            && e.text.as_deref() == Some("Locust could not check for running turns, so nothing was restored. Try again.")));
        assert!(!pending.exists());

        pick(&mut rt, "backup-restore-choose", Some(backup), "Choose a backup folder to restore from");
        rt.state.settings_panel.own_copies = Some(crate::own_copies::with_fresh_answer(Ok(vec![])));
        press(&mut rt, "backup-restore-confirm");
        land(&mut rt);
        assert!(rt.find("backup-restarting").is_some());
        assert!(pending.is_file());
        assert!(locust_core::workspace_settings::load(&store).unwrap().keep_a_todo_list, "the request does not yet restore");
        drop(rt);
        let done = profile_backup::apply_pending_restore_alone(store.root(), env!("CARGO_PKG_VERSION"),
            Local::now(), std::time::Duration::ZERO).expect("startup applies the saved receipt");
        assert!(done.ok);
        assert!(!pending.exists());
        assert!(!locust_core::workspace_settings::load(&store).unwrap().keep_a_todo_list);
        let mut fresh = window(&store);
        fresh.update(|s, _| {
            s.last_restore = profile_backup::take_last_restore(store.root());
            s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Teammates);
        });
        fresh.frame(0.0);
        assert!(fresh.find("restore-notice").is_some());
        assert!(fresh.elements().iter().any(|e| e.text.as_deref() == Some(crate::settings_panel::PLANS_OFF)));
        press(&mut fresh, "restore-notice-ok");
        assert!(fresh.find("restore-notice").is_none());
        assert!(profile_backup::take_last_restore(store.root()).is_none());
    }
}
