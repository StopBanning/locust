//! COLIN-ASKS row 74: a brief pasted into a new conversation picks the folder its first line names.
use super::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

/// A data folder with a `before` folder open and an `after` folder a brief can name; removed on drop.
struct Profile(PathBuf);

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Profile {
    fn create(own_folder: bool) -> (Self, State) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir()
            .join(format!("locust-folder-line-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        for dir in ["electron", "native", "before", "after"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        let store = store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let before = root.join("before");
        native::set_open_folder(&store, &before).unwrap();
        let teammate = Teammate {
            id: "tm_brief".into(), name: "Wren".into(), role: "Code".into(),
            runtime: Some("antigravity".into()), model: None, account: None, busy: false,
            runs_in: "ask".into(), folder: own_folder.then(|| before.to_string_lossy().into_owned()),
        };
        let mut s = State { demo: true, data: Some(store), teammates: vec![teammate], ..State::default() };
        s.home.folder_path = Some(before.to_string_lossy().into_owned());
        (Self(root), s)
    }

    fn dir(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

fn brief(folder: &Path) -> String {
    format!("Folder: {}\n\nFile icons lane: Catppuccin icons in file rows.", folder.display())
}

fn open_folder(s: &State) -> Option<String> {
    s.home.folder_path.clone()
}

#[test]
fn a_pasted_brief_opens_the_folder_its_first_line_names_and_keeps_the_message() {
    let (profile, mut s) = Profile::create(false);
    let words = brief(&profile.dir("after"));
    s.draft.replace_text(&words);
    assert!(poll(&mut s, &mut Tx::default()));
    let after = profile.dir("after").canonicalize().unwrap();
    assert_eq!(open_folder(&s).map(|p| PathBuf::from(p).canonicalize().unwrap()), Some(after.clone()));
    // Where the next turn starts: native::folder_for reads this open folder (the native workspace.json), the one the
    // chip shows.
    let saved = std::fs::read_to_string(s.data.as_ref().unwrap().root().join("workspace.json")).unwrap();
    assert!(saved.contains(&*after.to_string_lossy()) || saved.contains(&*profile.dir("after").to_string_lossy()), "{saved}");
    assert_eq!(s.draft.text, words, "the brief stays in the box, unsent");
    assert!(s.draft.focused);
    assert!(s.status.contains("after"), "{}", s.status);
}

#[test]
fn it_opens_the_folder_once_and_a_folder_chosen_by_hand_afterwards_stands() {
    let (profile, mut s) = Profile::create(false);
    s.draft.replace_text(&brief(&profile.dir("after")));
    assert!(poll(&mut s, &mut Tx::default()));
    assert!(!poll(&mut s, &mut Tx::default()), "nothing more to do for the same line");
    let words = s.draft.text.clone();
    crate::pages::open_project_folder(&mut s, &profile.dir("before"), "2026-12-11T12:00:00.000Z", &mut Tx::default()).unwrap();
    s.draft.replace_text(&words);
    assert!(!poll(&mut s, &mut Tx::default()));
    assert!(open_folder(&s).unwrap().ends_with("before"));
}

#[test]
fn a_teammate_with_its_own_folder_keeps_it_and_the_window_says_why() {
    let (profile, mut s) = Profile::create(true);
    s.draft.replace_text(&brief(&profile.dir("after")));
    assert!(poll(&mut s, &mut Tx::default()));
    assert!(open_folder(&s).unwrap().ends_with("before"));
    assert!(s.status.contains("Wren always works in"), "{}", s.status);
    assert!(s.status_tone == StatusTone::Amber);
}

#[test]
fn a_folder_that_is_not_there_moves_nothing_and_says_so() {
    let (profile, mut s) = Profile::create(false);
    s.draft.replace_text(&brief(&profile.dir("missing")));
    assert!(poll(&mut s, &mut Tx::default()));
    assert!(open_folder(&s).unwrap().ends_with("before"));
    assert!(s.status.contains("not a folder here"), "{}", s.status);
}

#[test]
fn a_conversation_that_already_ran_keeps_its_folder() {
    let (profile, mut s) = Profile::create(false);
    s.conversations.insert(
        "tm_brief".into(),
        Conversation { conversation_id: Some("m_ran".into()), turns: vec![("You".into(), "hello".into())] },
    );
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s.draft.replace_text(&brief(&profile.dir("after")));
    assert!(!poll(&mut s, &mut Tx::default()));
    assert!(open_folder(&s).unwrap().ends_with("before"));
}

#[test]
fn a_message_without_the_line_or_with_it_further_down_moves_nothing() {
    let (profile, mut s) = Profile::create(false);
    for words in ["Just a question".to_owned(), format!("Lane notes\nFolder: {}", profile.dir("after").display())] {
        s.draft.replace_text(&words);
        assert!(!poll(&mut s, &mut Tx::default()), "{words:?}");
        assert!(open_folder(&s).unwrap().ends_with("before"));
    }
}

// The window's own poll runs the pick: a test that called only `folder_line_pick::poll` would pass with the call in
// main.rs's `poll` removed (my break run of 11 Dec showed exactly that).
#[test]
fn the_windows_poll_opens_the_folder_a_pasted_brief_names() {
    let (profile, mut s) = Profile::create(false);
    s.browser.initialized = true; // as desk_code_font_tests: no browser tools installed for the test process
    s.demo = false; // the window's poll returns before its pollers in demo mode
    s.draft.replace_text(&brief(&profile.dir("after")));
    crate::poll(&mut s, 0.0, &mut Tx::default());
    let after = profile.dir("after").canonicalize().unwrap();
    assert_eq!(open_folder(&s).map(|p| PathBuf::from(p).canonicalize().unwrap()), Some(after));
}

// Seen live on 11 Dec: Choose folder's path sends a conversation page Home, so a brief pasted into Codec's new
// conversation left that page and would have been sent from Home.
#[test]
fn a_brief_pasted_into_a_teammates_new_conversation_stays_on_that_page() {
    let (profile, mut s) = Profile::create(false);
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s.draft.replace_text(&brief(&profile.dir("after")));
    assert!(poll(&mut s, &mut Tx::default()));
    assert!(crate::page_shown(&s) == crate::pages::Page::Conversation, "the page the brief was pasted into stays");
    let after = profile.dir("after").canonicalize().unwrap();
    assert_eq!(open_folder(&s).map(|p| PathBuf::from(p).canonicalize().unwrap()), Some(after));
}

#[test]
fn a_line_still_being_typed_opens_no_folder_on_its_way() {
    let (profile, mut s) = Profile::create(false);
    let before = open_folder(&s);
    let line = format!("Folder: {}", profile.dir("after").display());
    for end in ["Folder: /".len(), line.len()] {
        s.draft.replace_text(&line[..end]);
        assert!(!poll(&mut s, &mut Tx::default()), "{}", &line[..end]);
        assert_eq!(open_folder(&s), before);
    }
    s.draft.replace_text(format!("{line}\n"));
    assert!(poll(&mut s, &mut Tx::default()));
    assert_ne!(open_folder(&s), before);
}
