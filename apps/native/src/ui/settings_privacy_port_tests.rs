//! Settings' own receipt and Trash through the window's page body, not a test-only drawing.
use super::*;
use locust_core::{retention::StorageReport, trash::TrashedMission};
use rune::{ElementInfo, Env, FontSmoothing, Key, KeyEvent, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
const DELETE: &str = "trash-empty-action";

fn fixture(dark: bool, smoothing: FontSmoothing, st: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut state = State::default();
    crate::pages::show(&mut state, crate::pages::Page::Settings);
    state.settings_panel.page = Some(SettingsPageId::Privacy);
    st(&mut state);
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    fonts.set_font_smoothing(smoothing);
    let mut rt = Runtime::with_text(state,
        |s, cx| page_body(s, &Palette::new(cx.system_dark()), SettingsPageId::Privacy),
        (1215.0, 1350.0), Env::new(dark, 1.0), fonts);
    rt.frame(0.0);
    rt
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("Missing {key}"))
}

fn press_at(rt: &mut Runtime<State>, (x, y): (f32, f32)) {
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let point = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
    press_at(rt, point);
}

fn fake_mission() -> TrashedMission {
    TrashedMission { mission_id: "mission_privacy".into(), deleted_at: "2026-11-08T16:24:00.000Z".into(),
        bytes: 10, prompt: Some("Keep the first words\nnot the second line".into()), created_at: None, receipt: None }
}

fn near(n: f32, expected: f32) {
    assert!((n - expected).abs() <= 0.25, "expected {expected}, got {n}");
}

#[test]
fn privacy_places_the_flush_receipt_and_its_network_fold_above_retention() {
    // Source-derived: Screens.tsx:3691–3751; shell.css receipt margins, not an Electron test case.
    assert!(CSS.contains("grid-template-columns: max-content minmax(0, 60ch)"));
    assert!(CSS.contains("gap: var(--lc-space-3) var(--lc-space-6)"));
    assert!(TOKENS.contains("--lc-space-3: 6px") && TOKENS.contains("--lc-space-6: 16px"));
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for dark in [false, true] {
        for smoothing in [FontSmoothing::Off, FontSmoothing::On] {
            let rt = fixture(dark, smoothing, |s| {
                s.settings_panel.privacy.storage = Some(Ok(StorageReport {
                    mission_count: 1, byte_total: 15 * 1024 + 512, ..Default::default()
                }));
            });
            let record = element(&rt, "privacy-record-value");
            let usage = element(&rt, "privacy-disk-value");
            assert_eq!(record.text.as_deref(), Some("in this profile"));
            assert_eq!(usage.text.as_deref(), Some("1 turn · 16 KB"));
            near(record.rect[0], usage.rect[0]);
            near(usage.rect[1] - record.rect[1] - record.rect[3], 6.0);
            let summary = element(&rt, "privacy-network-fold");
            near(summary.rect[0], record.rect[0]);
            assert!(element(&rt, "retention-review").rect[1] > summary.rect[1] + summary.rect[3]);
            assert_eq!(summary.expanded, Some(false));
            assert!(rt.find("settings-voice-call-disclosure").is_none());
        }
    }
}

// case: Settings says the same, and links the list in the public copy
#[test]
fn privacy_network_discloses_the_apps_own_connections_and_opens_the_public_list() {
    // main/the-network-is-written-down.test.ts:152–162, Screens.tsx:3725–3739.
    let mut rt = fixture(true, FontSmoothing::Off, |_| {});
    press(&mut rt, "privacy-network-fold");
    let summary = element(&rt, "privacy-network-fold");
    assert_eq!(summary.expanded, Some(true));
    let details = rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join(" ");
    for words in ["checks for and downloads its own updates", "installs the AI agents you ask it to",
        "keeps Codex CLI and Copilot CLI current", "reads the pet gallery",
        "a model of your own about it when you press Test", "Every connection, listed"]
    {
        assert!(details.contains(words), "missing {words}");
    }
    rt.key(KeyEvent { key: Key::Tab, mods: Default::default() });
    rt.frame(0.0);
    rt.key(KeyEvent { key: Key::Enter, mods: Default::default() });
    rt.frame(0.0);
    assert_eq!(rt.take_url_requests(), ["https://github.com/StopBanning/locust/blob/main/docs/NETWORK.md"]);
    press(&mut rt, "privacy-network-fold");
    assert_eq!(element(&rt, "privacy-network-fold").expanded, Some(false));
    assert!(rt.find("settings-voice-call-disclosure").is_none());
}

#[test]
fn retention_how_it_works_only_opens_the_explanation() {
    // Source-derived: Screens.tsx:3742–3749. It is separate from the network disclosure.
    let mut rt = fixture(false, FontSmoothing::On, |_| {});
    press(&mut rt, "how-it-works-privacy");
    assert_eq!(element(&rt, "how-it-works-privacy").expanded, Some(true));
    let text = rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join(" ");
    assert!(text.contains("Nothing here is ever deleted on a timer."));
    assert_eq!(element(&rt, "privacy-network-fold").expanded, Some(false));
    press(&mut rt, "how-it-works-privacy");
    assert_eq!(element(&rt, "how-it-works-privacy").expanded, Some(false));
    assert!(rt.find("retention-confirm").is_none());
}

#[test]
fn trash_draws_the_receipt_its_mono_date_and_a_real_danger_button() {
    // Source-derived: Screens.tsx:1040–1075,3754–3761; shell.css:6116–6153,686–708,16055–16059.
    assert!(CSS.contains(".lc-trash__when {") && CSS.contains("text-overflow: ellipsis"));
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for dark in [false, true] {
        for smoothing in [FontSmoothing::Off, FontSmoothing::On] {
            let rt = fixture(dark, smoothing, |s| {
                s.settings_panel.privacy.trash.held = Some(Ok(vec![fake_mission()]));
            });
            // shell.css:25628–25636: one surrounding section, not a filled conversation row.
            assert!(CSS.contains("padding: 14px var(--lc-settings-box-pad)"));
            let outer = element(&rt, "trash-section");
            let row = element(&rt, "trash-row-mission_privacy");
            near(outer.radius, 12.0);
            near(row.rect[0] - outer.rect[0], 16.0);
            assert!(outer.fill.a > 0.0);
            assert_eq!(row.fill.a, 0.0);
            assert_eq!(row.radius, 0.0);
            let date = element(&rt, "trash-date-mission_privacy");
            assert_eq!(date.text.as_deref(), Some("2026-11-08 16:24"));
            near(date.rect[2], rune::text::advance("2026-11-08 16:24", type_::BODY.mono()).ceil());
            let restore = element(&rt, "trash-restore-mission_privacy");
            near(restore.rect[0] - (date.rect[0] + date.rect[2]), 12.0);
            near(restore.rect[3], 30.0);
            let empty = element(&rt, DELETE);
            assert_eq!(empty.label.as_deref(), Some("Empty the trash"));
            near(empty.border_width, 1.0);
            let texts: Vec<_> = rt.elements().into_iter().filter_map(|e| e.text).collect();
            assert!(texts.contains(&"Keep the first words".to_owned()));
            assert!(!texts.iter().any(|w| w.contains("not the second line")));
            assert!(element(&rt, "trash-lede").text.unwrap().contains("a deletion you did not mean can be undone"));
        }
    }
}

struct TestDir(std::path::PathBuf);

impl TestDir {
    fn new() -> Self {
        let unique = locust_core::native::uuid_v4().expect("temp fixture id");
        let path = std::env::temp_dir().join(format!("locust-settings-trash-{unique}"));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &std::path::Path { &self.0 }
}

impl Drop for TestDir {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn with_disk() -> (TestDir, std::path::PathBuf, Runtime<State>) {
    let dir = TestDir::new();
    let store = crate::store::Store::new(dir.path().join("native"), dir.path().join("electron")).unwrap();
    let ledger = store.ledger_dir().unwrap();
    let held = ledger.join(".trash/mission_privacy.jsonl");
    std::fs::create_dir_all(held.parent().unwrap()).unwrap();
    std::fs::write(&held, "{\"metadata\":{\"prompt\":\"Keep the first words\"}}\n").unwrap();
    let reviewed = locust_core::trash::list_trashed_missions(&ledger).unwrap();
    let rt = fixture(true, FontSmoothing::Off, move |s| {
        s.data = Some(store);
        s.settings_panel.privacy.trash.held = Some(Ok(reviewed));
    });
    (dir, held, rt)
}

#[test]
fn trash_declines_the_second_click_of_one_pair_but_accepts_a_new_click() {
    // Source-derived: Screens.tsx:1028–1032,1069–1070 (M34, no Electron renderer case pins it).
    let (_dir, held, mut rt) = with_disk();
    let point = rt.find("trash-empty").unwrap();
    press_at(&mut rt, point);
    assert_eq!(element(&rt, DELETE).label.as_deref(), Some("Delete 1 for good?"));
    assert!(held.exists(), "the first decision only arms");
    press_at(&mut rt, point);
    assert_eq!(element(&rt, DELETE).label.as_deref(), Some("Delete 1 for good?"));
    assert!(held.exists(), "the old click of this pair does not delete");
    rt.frame(1.5);
    press_at(&mut rt, point);
    assert!(!held.exists(), "a separate decision really empties trash");
    assert_eq!(element(&rt, "trash-message").text.as_deref(), Some("Deleted 1 for good."));
}

#[test]
fn a_trash_that_cannot_be_read_is_not_called_empty() {
    let words = |held: Result<Vec<_>, String>| {
        let mut rt = fixture(true, FontSmoothing::Off, move |s| s.settings_panel.privacy.trash.held = Some(held));
        rt.frame(0.0);
        rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
    };
    let refused = words(Err("The trash could not be read.".into()));
    assert!(refused.contains("The trash could not be read.") && !refused.contains("Nothing deleted"), "{refused}");
    assert!(words(Ok(vec![])).contains("Nothing deleted"));
}

#[test]
fn trash_requires_a_new_keyboard_press_after_arming() {
    // Screens.tsx:1069 renders a button; keyboard activation has detail zero
    // and is a different decision. Holding Return is not a second press.
    let (_dir, held, mut rt) = with_disk();
    press(&mut rt, "trash-empty");
    let enter = KeyEvent { key: Key::Enter, mods: Default::default() };
    rt.repeat_key(enter.clone());
    rt.frame(0.0);
    assert!(held.exists());
    rt.key(enter);
    rt.frame(0.0);
    assert!(!held.exists());
}

#[test]
fn trash_puts_back_only_the_marked_conversation_and_a_stale_press_does_nothing() {
    // Source-derived: Screens.tsx:1013–1020,1054–1064.
    let (_dir, held, mut rt) = with_disk();
    let point = rt.find("trash-restore-mission_privacy").unwrap();
    rt.state.settings_panel.page = Some(SettingsPageId::App);
    press_at(&mut rt, point);
    assert!(held.exists(), "old-frame Restore on another page must not touch disk");
    rt.state.settings_panel.page = Some(SettingsPageId::Privacy);
    press_at(&mut rt, point);
    assert!(!held.exists());
    assert!(held.parent().unwrap().parent().unwrap().join("mission_privacy.jsonl").exists());
    assert_eq!(element(&rt, "trash-message").text.as_deref(), Some("Put back."));
}

#[test]
fn trash_confirmation_refuses_a_replaced_entry_at_the_same_count_before_the_next_frame() {
    for same_id in [false, true] {
        let (_dir, held, mut rt) = with_disk();
        press(&mut rt, "trash-empty");
        rt.frame(1.5);
        let old_confirmation = rt.find("trash-empty-confirm").unwrap();
        let mut replacement = fake_mission();
        replacement.deleted_at = "2026-11-09T16:24:00.000Z".into();
        let replacement_file = if same_id {
            held.clone()
        } else {
            replacement.mission_id = "mission_other".into();
            let file = held.with_file_name("mission_other.jsonl");
            std::fs::rename(&held, &file).unwrap();
            file
        };
        std::fs::write(&replacement_file, "{\"metadata\":{\"prompt\":\"Replacement\"}}\n").unwrap();
        rt.state.settings_panel.privacy.trash.held = Some(Ok(vec![replacement]));
        press_at(&mut rt, old_confirmation);
        assert!(replacement_file.exists(), "the stale confirmation cannot empty a different reading");
        assert!(rt.state.settings_panel.privacy.trash.message.is_none());
    }
}

#[test]
fn job256_trash_confirmation_keeps_a_newly_trashed_conversation() {
    let (_dir, reviewed, mut rt) = with_disk();
    press(&mut rt, "trash-empty");
    rt.frame(1.5);
    assert_eq!(element(&rt, DELETE).label.as_deref(), Some("Delete 1 for good?"));
    // Another ordinary window trashes a second made-up ledger after
    // the first window's confirmation was drawn.
    let live = reviewed.parent().unwrap().parent().unwrap().join("mission_newer.jsonl");
    let bytes = b"{\"metadata\":{\"prompt\":\"newer sample\"}}\n";
    std::fs::write(&live, bytes).unwrap();
    assert!(locust_core::trash::delete_mission(live.parent().unwrap(), "mission_newer", &[]).unwrap());
    let newer = reviewed.with_file_name("mission_newer.jsonl");
    assert_eq!(std::fs::read(&newer).unwrap(), bytes);
    press(&mut rt, "trash-empty-confirm");
    assert!(!reviewed.exists(), "the one reviewed conversation was deleted");
    assert_eq!(std::fs::read(&newer).unwrap(), bytes, "an unseen conversation stays recoverable");
    assert_eq!(element(&rt, "trash-message").text.as_deref(), Some("Deleted 1 for good."));
}

#[test]
fn job256_trash_confirmation_keeps_a_replaced_record_of_the_same_conversation() {
    let (_dir, reviewed, mut rt) = with_disk();
    press(&mut rt, "trash-empty");
    rt.frame(1.5);
    let ledger = reviewed.parent().unwrap().parent().unwrap();
    assert!(locust_core::trash::restore_mission(ledger, "mission_privacy").unwrap());
    let live = ledger.join("mission_privacy.jsonl");
    let bytes = b"{\"metadata\":{\"prompt\":\"newer version of the sample\"}}\n";
    std::fs::write(&live, bytes).unwrap();
    assert!(locust_core::trash::delete_mission(ledger, "mission_privacy", &[]).unwrap());
    press(&mut rt, "trash-empty-confirm");
    assert_eq!(std::fs::read(&reviewed).unwrap(), bytes, "the replacement was not reviewed");
    assert_eq!(element(&rt, "trash-message").text.as_deref(), Some("Nothing was deleted. The list changed: look at it again."));
}

#[test]
fn trash_buttons_from_an_old_store_refuse_an_identical_row_in_the_replacement_store() {
    for empty in [false, true] {
        let (dir, original, mut rt) = with_disk();
        let next = crate::store::Store::new(dir.path().join("other-native"), dir.path().join("other-electron")).unwrap();
        let replacement = next.ledger_dir().unwrap().join(".trash/mission_privacy.jsonl");
        std::fs::create_dir_all(replacement.parent().unwrap()).unwrap();
        std::fs::copy(&original, &replacement).unwrap();
        if empty {
            press(&mut rt, "trash-empty");
            rt.frame(1.5);
        }
        let key = if empty { "trash-empty-confirm" } else { "trash-restore-mission_privacy" };
        let stale = rt.find(key).unwrap();
        rt.state.data = Some(next);
        press_at(&mut rt, stale);
        assert!(replacement.exists(), "a press from the old profile cannot change the new profile");
        assert!(original.exists());
        assert!(rt.state.settings_panel.privacy.trash.message.is_none());
    }
}

#[test]
fn privacy_keeps_the_section_margin_when_the_window_narrows() {
    let selector = ".lc-settings__pane .lc-settings__section,\n.lc-settings__pane .lc-settings__section--line {";
    let rule = CSS.rsplit_once(selector).unwrap().1.split_once('}').unwrap().0;
    let margin: f32 = rule.split_once("margin: 0 0 ").unwrap().1
        .split_once("px;").unwrap().0.parse().unwrap();
    for width in [1100.0, 650.0] {
        let mut state = State::default();
        crate::pages::show(&mut state, crate::pages::Page::Settings);
        state.settings_panel.page = Some(SettingsPageId::Privacy);
        let mut rt = Runtime::new(state, |s, _| view(s, &Palette::new(true)),
            (width, 1600.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let sections = ["Privacy & local data", "Trash", "Back up and restore"]
            .map(|name| element(&rt, &section_key(name)).rect);
        for pair in sections.windows(2) {
            near(pair[1][1] - pair[0][1] - pair[0][3], margin);
        }
    }
}

#[test]
fn backup_has_the_box_and_wrapping_buttons_drawn_by_electron() {
    let selector = ".lc-settings__pane .lc-settings__section,\n.lc-settings__pane .lc-settings__section--line {";
    let style = CSS.rsplit_once(selector).unwrap().1.split_once('}').unwrap().0;
    assert!(style.contains("border-radius: 12px;"));
    assert!(CSS.contains(".lc-backup__row {\n  display: flex;\n  align-items: center;\n  flex-wrap: wrap;\n  gap: var(--lc-space-3);"));
    for (width, busy) in [(1100.0, false), (535.0, true)] {
        let mut state = State::default();
        crate::pages::show(&mut state, crate::pages::Page::Settings);
        state.settings_panel.page = Some(SettingsPageId::Privacy);
        if busy { state.settings_panel.privacy.backup = crate::backup_section::BackupUiState::Restarting; }
        let mut rt = Runtime::new(state, |s, _| view(s, &Palette::new(true)),
            (width, 1600.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let card = element(&rt, "privacy-backup-section");
        let heading = element(&rt, "settings-backup-title");
        let lede = element(&rt, "settings-backup-lede");
        let row = element(&rt, "settings-backup-controls");
        let backup = element(&rt, "backup-choose");
        let restore = element(&rt, "backup-restore-choose");
        near(card.radius, 12.0);
        near(heading.rect[0] - card.rect[0], 16.0);
        near(heading.rect[1] - card.rect[1], 14.0);
        near(row.rect[1] - lede.rect[1] - lede.rect[3], 8.0);
        for button in [&backup, &restore] {
            near(button.rect[3], 30.0);
            near(button.opacity, if busy { 0.5 } else { 1.0 });
            assert_eq!(button.focusable, !busy);
        }
        if busy {
            near(restore.rect[1] - backup.rect[1] - backup.rect[3], 6.0);
        } else {
            near(restore.rect[0] - backup.rect[0] - backup.rect[2], 6.0);
        }
    }
}

#[test]
fn retention_preview_draws_the_raised_plan_without_moving_the_review_row() {
    let mut rt = fixture(true, FontSmoothing::Off, |s| {
        s.settings_panel.privacy.retention = crate::backup_section::RetentionUiState::Preview {
            days: 30, summary: "1 finished turn would be deleted.".into(), ids: vec!["fixture".into()],
        };
    });
    let rule = CSS.split_once(".lc-retention__plan {\n  padding:").unwrap().1.split_once('}').unwrap().0;
    assert!(rule.contains("border: 1px solid var(--lc-border-card);"));
    assert!(rule.contains("background: var(--lc-bg-raised);"));
    for width in [1215.0, 360.0] {
        rt.set_viewport((width, 1350.0), 1.0);
        for _ in 0..12 { rt.frame(0.05); }
        let l = crate::look::controls::Look::new(true);
        let preview = element(&rt, "retention-plan");
        let row = element(&rt, "privacy-retention");
        let summary = element(&rt, "retention-preview-summary");
        let confirm = element(&rt, "retention-confirm");
        assert_eq!(preview.fill, l.c("bg-raised"));
        assert_eq!(preview.border, l.c("border-card"));
        near(preview.radius, l.t.px("radius-control"));
        near(preview.rect[1] - row.rect[1] - row.rect[3], l.t.px("space-4"));
        near(summary.rect[0] - preview.rect[0], l.t.px("space-4") + 1.0);
        assert_eq!(confirm.fill, l.c("red-tint"));
        near(confirm.rect[3], 30.0);
        assert!(confirm.focusable);
    }
}

#[test]
fn the_trash_danger_button_uses_its_own_width_and_electrons_pressed_scale() {
    assert!(CSS.contains(".lc-trash {\n  display: flex;\n  flex-direction: column;\n  align-items: flex-start;"));
    let pressed = CSS.split_once(".lc-button:active:not(:disabled) {").unwrap().1
        .split_once("transform: scale(").unwrap().1.split_once(')').unwrap().0.parse::<f32>().unwrap();
    let mut rt = fixture(true, FontSmoothing::Off, |s| {
        s.settings_panel.privacy.trash.held = Some(Ok(vec![fake_mission()]));
    });
    let card = element(&rt, "trash-section");
    let button = element(&rt, DELETE);
    let label = element(&rt, "trash-empty");
    near(button.rect[0] - card.rect[0], 16.0);
    near(button.rect[2] - label.rect[2], 26.0);
    assert!(button.rect[2] < card.rect[2] - 32.0 && button.focusable);
    let (x, y) = rt.find(DELETE).unwrap();
    rt.pointer_down(x, y);
    rt.frame(0.0);
    assert!((element(&rt, DELETE).scale - pressed).abs() < 0.001);
    assert!(!rt.state.settings_panel.privacy.trash.armed);
}

#[test]
fn the_backup_preview_has_electrons_receipt_and_raised_plan() {
    use locust_core::profile_backup::{BackupCounts, BackupManifest, BackupReading};
    let rule = CSS.split_once(".lc-backup__plan {").unwrap().1.split_once('}').unwrap().0;
    assert!(rule.contains("border: 1px solid var(--lc-border-card);"));
    assert!(rule.contains("border-radius: var(--lc-radius-control);"));
    let mut rt = fixture(true, FontSmoothing::Off, |s| {
        s.settings_panel.privacy.backup = crate::backup_section::BackupUiState::Preview {
            reading: BackupReading {
                folder: "fixture-backup".into(),
                manifest: BackupManifest {
                    schema: 1, app: "Locust".into(), app_version: "1.2.3".into(),
                    created_at: "2026-12-23T09:00:00Z".into(),
                    counts: BackupCounts::default(), files: vec![], left_out: vec![],
                },
                bytes: 1024,
            },
            current: BackupCounts::default(),
        };
    });
    rt.set_viewport((750.0, 1350.0), 1.0);
    for _ in 0..12 { rt.frame(0.05); }
    let plan = element(&rt, "backup-preview");
    let receipt = element(&rt, "backup-preview-receipt");
    let l = crate::look::controls::Look::new(true);
    assert_eq!(plan.fill, l.c("bg-raised"));
    assert_eq!(plan.border, l.c("border-card"));
    near(plan.radius, l.t.px("radius-control"));
    near(receipt.rect[0] - plan.rect[0], 9.0);
    let x = element(&rt, "backup-preview-Backup").rect[0];
    for label in ["Backup", "Made", "Holds", "Replaces"] {
        near(element(&rt, &format!("backup-preview-{label}")).rect[0], x);
    }
    let restore = element(&rt, "backup-restore-confirm");
    let cancel = element(&rt, "backup-restore-cancel");
    assert_eq!(restore.fill, l.c("red-tint"));
    assert!(restore.focusable && cancel.focusable);
    let row = element(&rt, "backup-preview-actions");
    assert!(restore.rect[2] + cancel.rect[2] + 6.0 <= row.rect[2]);
    near(cancel.rect[0] - restore.rect[0] - restore.rect[2], 6.0);
}

#[test]
fn the_retention_chips_draw_the_border_inside_their_box_and_keep_selected_ink_on_hover() {
    let chip = CSS.split_once("\n.lc-chip {").unwrap().1.split_once('}').unwrap().0;
    assert!(chip.contains("padding: 3px 10px;") && chip.contains("border: 1px solid var(--lc-border-card);"));
    let on = CSS.rsplit_once(".lc-chip.is-on {").unwrap().1.split_once('}').unwrap().0;
    assert!(on.contains("background: var(--lc-lime-tint);"));
    let mut rt = fixture(true, FontSmoothing::Off, |s| s.settings_panel.privacy.retention_days = 90);
    let look = crate::look::controls::Look::new(true);
    for (days, checked) in [(30, false), (90, true)] {
        let key = format!("retention-days-{days}");
        let button = element(&rt, &key);
        let label = rt.elements().into_iter().find(|e| e.path.starts_with(&format!("{}/", button.path))
            && e.text.as_deref() == Some(format!("{days} days").as_str())).unwrap();
        near(button.rect[2] - label.rect[2], 22.0);
        near(button.rect[3] - label.rect[3], 8.0);
        assert_eq!(button.border, look.c(if checked { "lime-border" } else { "border-card" }));
        assert!(button.focusable);
        let (x, y) = rt.find(&key).unwrap();
        rt.pointer_move(x, y);
        for _ in 0..12 { rt.frame(0.05); }
        let actual = rt.painted_fill(&key).unwrap().premul(1.0);
        let expected = look.c(if checked { "lime-tint" } else { "bg-selected" }).premul(1.0);
        for (a, b) in actual.into_iter().zip(expected) { assert!((a-b).abs() < 0.002); }
    }
}

#[test]
fn narrow_trash_rows_give_way_at_the_title_and_keep_the_date_and_restore_button() {
    let title_css = CSS.split_once(".lc-trash__what {").unwrap().1.split_once('}').unwrap().0;
    assert!(title_css.contains("min-width: 0;") && title_css.contains("text-overflow: ellipsis;"));
    let date_css = CSS.split_once(".lc-trash__when {").unwrap().1.split_once('}').unwrap().0;
    assert!(date_css.contains("flex: none;"));
    let mut rt = fixture(true, FontSmoothing::Off, |s| {
        let mut entry = fake_mission();
        entry.prompt = Some("A long conversation title which must yield before the date and Put back button in a narrower Settings pane".into());
        s.settings_panel.privacy.trash.held = Some(Ok(vec![entry]));
    });
    let title = "trash-title-mission_privacy";
    let date = "trash-date-mission_privacy";
    let restore = "trash-restore-mission_privacy";
    let wide_title = element(&rt, title).rect[2];
    let date_width = element(&rt, date).rect[2];
    let restore_width = element(&rt, restore).rect[2];
    // A 320px content surface has 288px inside the Trash box. Reserve
    // both measured controls and the two 12px gaps before testing the title.
    rt.set_viewport((320.0, 1350.0), 1.0);
    for _ in 0..12 { rt.frame(0.05); }
    let row = element(&rt, "trash-row-mission_privacy").rect;
    let remaining = row[2] - date_width - restore_width - 24.0;
    assert!(remaining > 0.0 && remaining < wide_title);
    near(element(&rt, title).rect[2], remaining);
    near(element(&rt, date).rect[2], date_width);
    let button = element(&rt, restore);
    near(button.rect[2], restore_width);
    near(button.rect[0] + button.rect[2], row[0] + row[2]);
    assert!(button.focusable);
}

#[test]
fn privacy_keeps_unavailable_review_and_backup_controls_in_place_at_minimum_width() {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Privacy);
    s.settings_panel.privacy.storage = Some(Ok(StorageReport::default()));
    s.settings_panel.privacy.backup = crate::backup_section::BackupUiState::Restarting;
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let width = locust_core::window_bounds::MIN_WINDOW_WIDTH as f32 - 268.0;
    let mut rt = Runtime::with_text(s, |s, _| view(s, &Palette::new(true)),
        (width, 1550.0), Env::new(true, 1.0), fonts);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    let restart = element(&rt, "backup-restarting");
    assert_eq!(restart.text.as_deref(), Some("Restarting to restore…"));
    for (section, key) in [
        ("privacy-storage-section", "retention-review"),
        ("privacy-backup-section", "backup-choose"),
        ("privacy-backup-section", "backup-restore-choose"),
    ] {
        let card = element(&rt, section).rect;
        let button = element(&rt, key);
        assert!(!button.focusable, "{key}");
        near(button.opacity, 0.5);
        assert!(button.rect[0] >= card[0] - 0.25);
        assert!(button.rect[0] + button.rect[2] <= card[0] + card[2] + 0.25);
    }
}

#[test]
fn both_privacy_chevrons_turn_over_the_css_transition() {
    for (row, marker, other) in [
        ("how-it-works-privacy", "privacy-retention-more-marker", "privacy-network-marker"),
        ("privacy-network-fold", "privacy-network-marker", "privacy-retention-more-marker"),
    ] {
        let mut rt = fixture(true, FontSmoothing::Off, |_| {});
        let angle = |rt: &Runtime<State>, key: &str| rt.presented_pose(key).unwrap().rotation();
        assert_eq!(angle(&rt, marker), 0.0);
        press(&mut rt, row);
        rt.frame(0.06);
        assert!(angle(&rt, marker) > 0.0 && angle(&rt, marker) < std::f32::consts::FRAC_PI_2, "{marker}: {}", angle(&rt, marker));
        rt.settle_all();
        rt.frame(0.0);
        near(angle(&rt, marker), std::f32::consts::FRAC_PI_2);
        assert_eq!(angle(&rt, other), 0.0, "only the opened one turns");
    }
}

#[test]
fn job256_a2_a_real_unreadable_trash_never_says_nothing_deleted() {
    let root = std::env::temp_dir().join(format!("locust-trash-unknown-{}", locust_core::invariants::unique_nanos()));
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let dir = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let unreadable = dir.join(locust_core::trash::TRASH_DIR);
    std::fs::write(&unreadable, b"not a directory").unwrap();
    let rt = Box::new(fixture(true, FontSmoothing::Off, |s| {
        s.data = Some(store.clone());
        crate::trash_section::reload(s);
    }));
    assert_eq!(element(&rt, "trash-message").text.as_deref(), Some(locust_core::trash::ERR_READ));
    let text = rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join(" ");
    assert!(!text.contains("Nothing deleted."), "an unreadable store is not empty");
    assert!(rt.find("trash-empty-action").is_none());
    assert_eq!(std::fs::read(&unreadable).unwrap(), b"not a directory");
    drop(rt);
    let _ = std::fs::remove_dir_all(root);
}
