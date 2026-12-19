//! COLIN-ASKS 74: Send must land a pasted Folder line even before the next window poll.
use super::*;

#[test]
fn paste_and_return_in_one_frame_starts_where_the_briefs_first_line_says() {
    // Do not share the process's native bridge, or read a real application profile.
    const CHILD: &str = "LOCUST_FOLDER_LINE_SEND_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = concat!(module_path!(), "::paste_and_return_in_one_frame_starts_where_the_briefs_first_line_says");
        let name = name.split_once("::").map_or(name, |(_, rest)| rest);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"]).env(CHILD, "1").output().unwrap();
        assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        return;
    }

    let (dirs, store, mut rt) = window_without_browser_bridge("accept-edits");
    let before = dirs.0.join("work").canonicalize().unwrap();
    let named = dirs.0.join("brief-project");
    std::fs::create_dir_all(&named).unwrap();
    let named = named.canonicalize().unwrap();
    native::set_open_folder(&store, &before).unwrap();
    rt.update(move |s, _| {
        s.teammates[0].folder = None;
        s.home.folder_path = Some(before.to_string_lossy().into_owned());
    });
    let _guard = native::hooks::install(store, fake("m1-app-server.py", "cards-attached"));
    click(&mut rt, "composer");
    let brief = format!("Folder: {}\n\nWrite down what this project does.", named.display());

    // Rune's frame polls before it drains input (frame.rs:448,476). Pasting and pressing
    // Return into that same queue must not dispatch against the previous folder.
    // Electron switches the named project before dispatch: main/index.ts:10262–10279.
    rt.paste(brief.clone());
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    assert!(rt.state.flight.is_some(), "Return must really dispatch: {}", rt.state.status);
    let visible = rt.state.home.folder_path.as_deref().map(Path::new);
    assert_eq!(visible, Some(named.as_path()), "the first frame must already show the named project");

    pump(&mut rt, "the fake runtime's reply", |s| {
        s.ledger.as_ref().is_some_and(|p| p.items.iter().any(|i| matches!(
            i, ledger::Item::Assistant { text, .. } if text == "Read them."
        )))
    });
    let received = std::fs::read_to_string(named.join("sent.txt")).unwrap();
    assert!(received.contains(&brief), "{received}");
    assert!(!dirs.0.join("work/sent.txt").exists(), "the old folder must not see a send");
}

#[test]
fn a_named_settings_folder_is_not_sent_to_before_its_normal_caution() {
    const CHILD: &str = "LOCUST_FOLDER_LINE_CAUTION_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let home = std::env::temp_dir().join(format!("locust-folder-line-home-{}", std::process::id()));
        let _drop = Dirs(home.clone());
        std::fs::create_dir_all(home.join(".config")).unwrap();
        let name = concat!(module_path!(), "::a_named_settings_folder_is_not_sent_to_before_its_normal_caution");
        let name = name.split_once("::").map_or(name, |(_, rest)| rest);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"]).env(CHILD, "1").env("HOME", home.canonicalize().unwrap()).output().unwrap();
        assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        return;
    }

    let (dirs, store, mut rt) = window_without_browser_bridge("ask");
    let before = dirs.0.join("work").canonicalize().unwrap();
    let restricted = PathBuf::from(std::env::var_os("HOME").unwrap()).join(".config").canonicalize().unwrap();
    native::set_open_folder(&store, &before).unwrap();
    rt.update(move |s, _| {
        s.teammates[0].folder = None;
        s.home.folder_path = Some(before.to_string_lossy().into_owned());
    });
    click(&mut rt, "composer");
    let brief = format!("Folder: {}\n\nKeep these words in the box.", restricted.display());
    rt.paste(brief.clone());
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    assert!(rt.state.flight.is_none(), "the named folder's caution must precede dispatch");
    assert!(!rt.state.sending.is_pending());
    assert_eq!(rt.state.draft.text, brief);
    assert_eq!(rt.state.home.folder_path.as_deref().map(Path::new), Some(restricted.as_path()));
    assert!(rt.find("folder-question-start").is_some(), "the real 'Start here' press must be offered");
}
