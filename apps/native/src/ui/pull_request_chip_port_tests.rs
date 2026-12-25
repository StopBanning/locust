//! Electron shell.css (.lc-button, .lc-prchip, .lc-prwatch) and real header button presses.
use super::*;
use rune::{ElementInfo, Env, Runtime};

const URL: &str = "https://github.com/acme/notes/pull/42";
const OTHER_URL: &str = "https://github.com/acme/notes/pull/43";
const WATCH_HELP: &str = "Watch it: Locust looks every few minutes and says when a check fails, a review lands or it conflicts.";
const WATCHING_HELP: &str = "Watching: Locust looks every few minutes and says when a check fails, a review lands or it conflicts. Press to stop.";

pub(super) fn chip_state() -> State {
    let mut state = State::default();
    state.teammates = vec![Teammate {
        id: "tm_pr".into(), name: "Wren".into(), role: "Code".into(), runtime: None, model: None,
        account: None, busy: false, runs_in: "ask".into(), folder: Some("/fixture/notes".into()),
    }];
    state.selected = 0;
    state.conversations.insert("tm_pr".into(), Conversation { conversation_id: Some("m-pr".into()), ..Default::default() });
    crate::pages::show(&mut state, crate::pages::Page::Conversation);
    state.pr.current = Some((PathBuf::from("/fixture/notes"), Some(FolderPullRequest {
        number: 42, title: "Update the notes".into(), url: URL.into(), state: PullRequestState::Open,
        checks: PullRequestChecks::Pending, check_count: 2, not_passed: 1, review: None,
        conflicts: false, updated_at: None,
    })));
    state.pr.record_opened_urls = true;
    state.pr.watch = Arc::new(PullRequestWatch::new(|| None, |_| {}));
    state
}

fn draw(state: State) -> Box<Runtime<State>> {
    let mut rt = Box::new(Runtime::new(state, |s, _| col().child(control(s, &Palette::new(true))),
        (500.0, 80.0), Env::new(true, 1.0)));
    rt.frame(0.0);
    rt
}

/// Whether the chip and its Watch are drawn. A frame of its own: a test that looks at several windows would hold every
/// one of them on its stack at once.
#[inline(never)]
fn drawn_after(change: impl FnOnce(&mut State)) -> (bool, bool) {
    let mut state = Box::new(chip_state());
    change(&mut state);
    let rt = draw(*state);
    (rt.find("pr-chip").is_some(), rt.find("pr-watch-toggle").is_some())
}

fn el(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|n| !n.exiting && n.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} not drawn"))
}

fn edge_gap(left: &ElementInfo, right: &ElementInfo) -> f32 {
    right.rect[0] - (left.rect[0] + left.rect[2])
}

fn press(rt: &mut Runtime<State>, key: &str, change_after_draw: impl FnOnce(&mut State)) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} not pressable"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    assert!(rt.pressing(), "{key} did not capture the press");
    change_after_draw(&mut rt.state);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

fn a11y<'a>(tree: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    if tree["key"] == key {
        return Some(tree);
    }
    tree["children"].as_array()?.iter().find_map(|n| a11y(n, key))
}

#[test]
fn the_header_draws_the_measured_electron_controls() {
    let rt = draw(chip_state());
    let look = crate::look::controls::Look::new(true);
    let chip = el(&rt, "pr-chip");
    let mark = el(&rt, "pr-chip-mark");
    let number = el(&rt, "pr-chip-number");
    let dot = el(&rt, "pr-chip-dot");
    let state = el(&rt, "pr-chip-state");
    let watch = el(&rt, "pr-watch-toggle");
    // No isolated Electron test pins the drawn width or spacing: shell.css:686–699,7849–7870,15847–15851.
    // The 1px border occupies layout: with 12px CSS padding, the first child starts 13px in.
    assert_eq!(chip.rect[3], 30.0);
    assert_eq!(watch.rect[3], 30.0);
    assert_eq!(mark.rect[0] - chip.rect[0], 13.0);
    assert_eq!(mark.rect[2], 13.0);
    assert_eq!(dot.rect[2..], [6.0, 6.0]);
    for (left, right) in [(&mark, &number), (&number, &dot), (&dot, &state), (&chip, &watch)] {
        assert!((edge_gap(left, right) - 6.0).abs() < 0.15, "{:?} to {:?}", left.key, right.key);
    }
    let recorded_mono = type_::BODY.mono().features("'tnum' 1");
    assert!((number.rect[2] - rune::text::measure("#42", &[], recorded_mono, None).0).abs() <= 1.0);
    assert_eq!(state.text.as_deref(), Some("Open"));
    assert_eq!(state.text_color, Some(look.c("text-secondary")));
    assert_eq!(dot.fill, look.c("amber-text")); // shell.css:7864,19019–19021.
    assert_eq!(chip.radius, 7.0);
}

#[test]
fn a_chip_press_only_opens_its_exact_github_address() {
    let mut rt = draw(chip_state());
    // PullRequestChip.tsx:96–98. Record requests rather than launching a browser.
    press(&mut rt, "pr-chip", |_| {});
    assert_eq!(rt.state.pr.opened_urls, [URL]);
    assert!(rt.state.pr.watched_urls.is_empty());
    assert_eq!(current_pr(&rt.state).unwrap().state, PullRequestState::Open);
}

#[test]
fn the_old_chip_cannot_open_after_the_folder_or_address_changes() {
    let mut other_folder = draw(chip_state());
    press(&mut other_folder, "pr-chip", |s| {
        s.teammates[0].folder = Some("/fixture/elsewhere".into());
        s.pr.current.as_mut().unwrap().0 = PathBuf::from("/fixture/elsewhere");
    });
    assert!(other_folder.state.pr.opened_urls.is_empty(), "the same address in another folder is not the drawn control");
    let mut other_url = draw(chip_state());
    press(&mut other_url, "pr-chip", |s| {
        let pr = s.pr.current.as_mut().unwrap().1.as_mut().unwrap();
        pr.number = 43;
        pr.url = OTHER_URL.into();
    });
    assert!(other_url.state.pr.opened_urls.is_empty(), "neither the old address nor its replacement was requested");
}

#[test]
fn the_watch_control_has_both_tooltips_and_pressed_states_and_really_toggles() {
    let look = crate::look::controls::Look::new(true);
    let mut rt = draw(chip_state());
    let watch = el(&rt, "pr-watch-toggle");
    assert_eq!(watch.help.as_deref(), Some(WATCH_HELP));
    assert!(a11y(&rt.accessibility_json(), "pr-watch-toggle").unwrap()["states"].as_array().unwrap()
        .iter().any(|v| v == "unchecked"));
    press(&mut rt, "pr-watch-toggle", |_| {});
    let watching = el(&rt, "pr-watch-toggle");
    assert_eq!(watching.help.as_deref(), Some(WATCHING_HELP));
    let mut watched_state = chip_state();
    watched_state.pr.watched_urls.push(URL.into());
    let watched = el(&draw(watched_state), "pr-watch-toggle");
    assert_eq!(watched.fill, look.c("bg-control"));
    assert_eq!(watched.border, look.c("green-border"));
    assert!(a11y(&rt.accessibility_json(), "pr-watch-toggle").unwrap()["states"].as_array().unwrap()
        .iter().any(|v| v == "checked"));
    assert_eq!(rt.state.pr.watched_urls, [URL]);
    press(&mut rt, "pr-watch-toggle", |_| {});
    assert!(rt.state.pr.watched_urls.is_empty());
}

#[test]
fn an_old_watch_press_cannot_undo_a_watch_that_is_already_on() {
    let mut rt = draw(chip_state());
    assert_eq!(el(&rt, "pr-watch-toggle").label.as_deref(), Some("Watch"));
    press(&mut rt, "pr-watch-toggle", |s| s.pr.watched_urls = vec![OTHER_URL.into(), URL.into()]);
    assert_eq!(rt.state.pr.watched_urls, [OTHER_URL, URL], "the old Watch neither unwatches nor adds this URL again");
}

#[test]
fn a_closed_or_replaced_pull_request_never_receives_the_old_watch_press() {
    for closed in [true, false] {
        let mut rt = draw(chip_state());
        press(&mut rt, "pr-watch-toggle", |s| {
            let pr = s.pr.current.as_mut().unwrap().1.as_mut().unwrap();
            if closed {
                pr.state = PullRequestState::Merged;
            } else {
                pr.url = OTHER_URL.into();
                pr.number = 43;
            }
        });
        assert!(rt.state.pr.watched_urls.is_empty());
        assert_eq!(rt.find("pr-watch-toggle").is_none(), closed);
    }
}

// case: App.tsx:10330 — only a current turn with a workspace and no own worktree gets the header chip or Watch.
#[test]
fn the_cached_header_pr_requires_the_current_turn_its_workspace_and_no_own_worktree() {
    let no_turn = drawn_after(|state| state.conversations.get_mut("tm_pr").unwrap().conversation_id = None);
    assert_eq!(no_turn, (false, false), "a cached PR alone does not make a turn");

    let no_folder = drawn_after(|state| state.teammates[0].folder = None);
    assert_eq!(no_folder, (false, false), "a cached PR from the prior workspace cannot carry over");

    // Most teammates have no folder of their own: they work in the one Locust has open, whose PR this is.
    let open_folder = drawn_after(|state| state.home.folder_path = state.teammates[0].folder.take());
    assert_eq!(open_folder, (true, true), "the open folder's PR is shown for them");

    let elsewhere = drawn_after(|state| state.pr.current.as_mut().unwrap().0 = PathBuf::from("/fixture/other"));
    assert_eq!(elsewhere, (false, false), "a PR from another workspace is never shown");

    struct Clean(PathBuf);
    impl Drop for Clean { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    let root = Clean(std::env::temp_dir().join(format!("locust-pr-{}", native::uuid_v4().unwrap())));
    let store = store::Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
    let set_roster = |own: bool| store.save_json("teammates.json", &serde_json::json!({
        "schemaVersion": 1,
        "teammates": [{"teammateId":"tm_pr","worktree":own}]
    })).unwrap();
    let mut state = chip_state();
    state.data = Some(store.clone());
    set_roster(false);
    let mut rt = draw(state);
    assert_eq!(el(&rt, "pr-chip-number").text.as_deref(), Some("#42"));
    assert_eq!(el(&rt, "pr-watch-toggle").label.as_deref(), Some("Watch"));
    press(&mut rt, "pr-chip", |_| set_roster(true));
    assert!(rt.state.pr.opened_urls.is_empty(), "a held press does not open after own copy is enabled");
    assert!(rt.find("pr-chip").is_none() && rt.find("pr-watch-toggle").is_none(), "an own-worktree turn suppresses both controls");
}

// case: App.tsx:10330 — the header can draw on a live turn before the record arrives.
#[test]
fn the_header_pr_can_draw_while_the_first_turn_is_still_being_opened() {
    let mut state = chip_state();
    state.conversations.get_mut("tm_pr").unwrap().conversation_id = None;
    state.opening_teammate = Some("tm_pr".into());
    let rt = draw(state);
    assert_eq!(el(&rt, "pr-chip-number").text.as_deref(), Some("#42"));
    assert!(rt.find("pr-watch-toggle").is_some());
}
