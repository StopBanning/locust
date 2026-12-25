use super::*;
use locust_core::store::Store;
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

struct Data(PathBuf);
impl Drop for Data {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn data() -> (Data, Store) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!("locust-codefont-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    store.save_json("teammates.json", &json!({"schemaVersion": 1, "teammates": [], "settings": {}})).unwrap();
    (Data(root), store)
}

fn window(store: &Store) -> rune::Runtime<State> {
    let mut state = State::default();
    state.data = Some(store.clone());
    state.settings_panel.settings = workspace_settings::load(store).unwrap();
    crate::pages::show(&mut state, crate::pages::Page::Settings);
    state.settings_panel.page = SettingsPageId::from_str("appearance");
    let code = workspace_settings::startup_code_font(Some(store));
    let (sans, mono) = crate::look::families_for(&code);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, (sans, mono));
    let mut rt = rune::Runtime::with_text(state, |s, _| view(s, &Palette::new(true)), (1100.0, 1800.0), rune::Env::new(true, 4.0), fonts);
    rt.frame(0.0);
    rt
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).expect("the code font control is visible");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

#[test]
// case: apps/desktop/src/main/the-code-font-can-be-paper-mono.test.ts:37
// case: is Geist Mono until Paper Mono is picked, and is kept once it is
fn geist_is_the_default_and_paper_is_saved() {
    let (root, store) = data();
    assert_eq!(workspace_settings::load(&store).unwrap().code_font, "geist");
    workspace_settings::write_settings(&store, &json!({"codeFont": "paper"})).unwrap();
    let reopened = Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
    assert_eq!(workspace_settings::load(&reopened).unwrap().code_font, "paper");
    workspace_settings::write_settings(&reopened, &json!({"codeFont": "geist"})).unwrap();
    assert_eq!(workspace_settings::load(&store).unwrap().code_font, "geist");
}

#[test]
// case: apps/desktop/src/main/the-code-font-can-be-paper-mono.test.ts:46
// case: reads anything but paper as Geist Mono
fn malformed_font_choices_read_as_geist() {
    let (_root, store) = data();
    for value in [json!("Paper"), json!("comic"), json!(""), json!(1), json!(true), json!(null), json!({})] {
        workspace_settings::write_settings(&store, &json!({"codeFont": "paper"})).unwrap();
        workspace_settings::write_settings(&store, &json!({"codeFont": value})).unwrap();
        assert_eq!(workspace_settings::load(&store).unwrap().code_font, "geist", "{value}");
    }
}

#[test]
// case: apps/desktop/src/main/the-code-font-can-be-paper-mono.test.ts:54
// case: survives a write that leaves it out
fn changing_reply_size_keeps_my_code_face() {
    let (_root, store) = data();
    workspace_settings::write_settings(&store, &json!({"codeFont": "paper"})).unwrap();
    workspace_settings::write_settings(&store, &json!({"replySize": "large"})).unwrap();
    let saved = workspace_settings::load(&store).unwrap();
    assert_eq!(saved.code_font, "paper");
    assert_eq!(saved.reply_size, "large");
}

#[test]
// case: apps/desktop/src/main/the-code-font-can-be-paper-mono.test.ts:68
// case: is bundled: a real TrueType file and its licence on disk, every weight in one file
fn paper_mono_is_a_bundled_variable_face_with_its_license() {
    let paper = crate::look::FONTS[3];
    assert!(paper.len() > 100_000);
    assert_eq!(&paper[..4], &[0, 1, 0, 0]);
    let count = u16::from_be_bytes([paper[4], paper[5]]) as usize;
    let variable = paper[12..12 + count * 16].chunks_exact(16).find(|table| &table[..4] == b"fvar").unwrap();
    let offset = u32::from_be_bytes(variable[8..12].try_into().unwrap()) as usize;
    let axes = offset + u16::from_be_bytes(paper[offset + 4..offset + 6].try_into().unwrap()) as usize;
    assert_eq!(&paper[axes..axes + 4], b"wght");
    let fixed = |at| u32::from_be_bytes(paper[at..at + 4].try_into().unwrap());
    assert_eq!((fixed(axes + 4), fixed(axes + 12)), (100 << 16, 800 << 16));
    assert!(include_str!("../../assets/fonts/PAPER-MONO-OFL.txt").contains("SIL OPEN FONT LICENSE"));
}

#[test]
// case: apps/desktop/src/main/the-code-font-can-be-paper-mono.test.ts:78
// case: changes only the code token, with Geist Mono behind it
fn pressing_paper_changes_only_the_live_code_face() {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let (_root, store) = data();
    let mut rt = window(&store);
    assert_eq!(rt.font_families(), ("Figtree, Geist", "Geist Mono"));
    press(&mut rt, "settings-code-font-paper");
    assert_eq!(rt.font_families(), ("Figtree, Geist", "Paper Mono, Geist Mono"));
    rt.update(|s,tx| { crate::settings_panel::finish_io_test(s); sync_code_font(s,tx); });
    rt.frame(0.016);
    assert_eq!(workspace_settings::load(&store).unwrap().code_font, "paper");
    press(&mut rt, "settings-code-font-geist");
    assert_eq!(rt.font_families(), ("Figtree, Geist", "Geist Mono"));
    rt.update(|s,tx| { crate::settings_panel::finish_io_test(s); sync_code_font(s,tx); });
}

#[test]
// case: apps/desktop/src/main/the-code-font-can-be-paper-mono.test.ts:90
// case: writes the choice on the root, read at start and whenever it is looked at again
fn the_window_reads_the_code_face_again_when_settings_reopens() {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let (_root, store) = data();
    workspace_settings::write_settings(&store, &json!({"codeFont": "paper"})).unwrap();
    let mut rt = window(&store);
    assert_eq!(rt.font_families(), ("Figtree, Geist", "Paper Mono, Geist Mono"));
    workspace_settings::write_settings(&store, &json!({"codeFont": "geist"})).unwrap();
    rt.update(|s, tx| {
        open(s);
        crate::settings_panel::finish_io_test(s);
        sync_code_font(s, tx);
    });
    rt.frame(0.016);
    assert_eq!(rt.font_families(), ("Figtree, Geist", "Geist Mono"));
}

#[test]
// case: apps/desktop/src/main/the-code-font-can-be-paper-mono.test.ts:95
// case: sends only the key it changes, and puts the old choice back if the write fails
fn font_click_keeps_newer_settings_and_a_failed_write_keeps_the_old_face() {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let (_root, store) = data();
    let mut rt = window(&store);
    // A writer changed another setting since the window read it.
    workspace_settings::write_settings(&store, &json!({"replySize": "large"})).unwrap();
    press(&mut rt, "settings-code-font-paper");
    rt.update(|s,tx| { crate::settings_panel::finish_io_test(s); sync_code_font(s,tx); });
    rt.frame(0.016);
    assert_eq!(workspace_settings::load(&store).unwrap().reply_size, "large");
    // A directory in place of the settings file makes a real save fail, even under a privileged user.
    let settings = store.root().join("teammates.json");
    std::fs::remove_file(&settings).unwrap();
    std::fs::create_dir(&settings).unwrap();
    press(&mut rt, "settings-code-font-geist");
    rt.update(|s,tx| { crate::settings_panel::finish_io_test(s); sync_code_font(s,tx); });
    rt.frame(0.016);
    assert!(!rt.state.settings_panel.error.is_empty());
    assert_eq!(rt.state.settings_panel.settings.code_font, "paper");
    assert_eq!(rt.font_families(), ("Figtree, Geist", "Paper Mono, Geist Mono"));
}

#[test]
// case: apps/desktop/src/main/the-code-font-can-be-paper-mono.test.ts:100
// case: offers the two in Settings, Appearance, each set in its own face
fn settings_offers_both_code_fonts_as_named_radios() {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let (_root, store) = data();
    let mut rt = window(&store);
    let look = crate::look::controls::Look::new(true);
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    let width = |fonts: &mut rune::text::TextSystem, label, family| {
        let style = rune::TextStyle { weight: 500.0, ..look.ty.body }.family(rune::Family::Named(family));
        fonts.measure(label, style, 4.0).0 + 2.0 * look.t.px("space-5")
    };
    assert_eq!(crate::look_picker::tests::checked_in(&rt, "settings-code-font"), ["Geist Mono"]);
    for (key, short, label) in [("geist", "Geist", "Geist Mono"), ("paper", "Paper", "Paper Mono")] {
        let key = format!("settings-code-font-{key}");
        let node = rt.elements().into_iter().find(|n| n.key.as_deref() == Some(key.as_str())).unwrap();
        assert_eq!(node.role, "radio");
        // Four faces share the line, so each shows a short name and is called by its whole one.
        assert_eq!(node.label.as_deref(), Some(label));
        assert_eq!(node.text.as_deref(), Some(short));
        let expected = width(&mut fonts, short, label);
        let other = width(&mut fonts, short, if label == "Paper Mono" { "Geist Mono" } else { "Paper Mono" });
        assert!((expected - other).abs() > 0.25, "fixture distinguishes the two faces");
        assert!((node.target[2] - expected).abs() < 0.25, "{label}: laid out at {} instead of {expected}", node.target[2]);
    }
    press(&mut rt, "settings-code-font-paper");
    assert_eq!(crate::look_picker::tests::checked_in(&rt, "settings-code-font"), ["Paper Mono"]);
}
