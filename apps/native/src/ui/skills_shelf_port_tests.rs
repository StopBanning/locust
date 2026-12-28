//! Electron SkillsFromGitHub.tsx and shell.css: Settings-scoped shelf layout and live presses.
use super::tests::{Pack, click, page, settle, with_store, words};
use super::*;

const SOURCE: &str = "mattpocock/skills";
const KEEP: &str = "skills-keep";
const REPOSITORY: &str = "skills-repo-mattpocock/skills";
const REMOVE: &str = "skills-remove-mattpocock/skills";

fn skill(name: &str, held: Option<&str>) -> PreviewSkill {
    PreviewSkill {
        name: name.into(), folder: "skills".into(), bytes: 1024, files: Vec::new(),
        description: Some("Review the changes.".into()), held: held.map(str::to_owned), kept_at: None,
    }
}

fn preview() -> Preview {
    Preview {
        source: SOURCE.into(), reference: "main".into(), sha: "cccccccccccccccccccccccccccccccccccccccc".into(),
        skills: vec![skill("review", None), skill("words", None), skill("held", Some("That name is held."))],
        path: None, partial: false,
    }
}

// shell.css:10821–10830, 25814–25874; Screens.tsx:2986–2994.
#[test]
fn skills_shelves_put_the_repository_to_the_right_of_each_pack_and_draw_the_repository_field() {
    let rt = page(State::default());
    let rect = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap().rect;
    let left = rect("skills-pack-mattpocock/skills");
    let right = rect(REPOSITORY);
    assert!((right[0] - (left[0] + left[2]) - 20.0).abs() < 0.1, "{left:?} {right:?}");
    assert!((left[1] + left[3] / 2.0 - right[1] - right[3] / 2.0).abs() < 1.0);
    assert_eq!(rect("skills-link")[3], 34.0);
    assert!(words(&rt).contains(
        "Keep skills from a public repository. Claude Code, Codex, OpenCode, Copilot, Antigravity and Cursor teammates get them on every run, in every mode."
    ));
}

// SkillsFromGitHub.tsx:185–194. HTML maxlength uses UTF-16 units.
#[test]
fn the_skills_repository_field_limits_paste_to_five_hundred_utf16_units() {
    let mut rt = page(State::default());
    click(&mut rt, "skills-link");
    rt.paste(format!("{}a", "🦀".repeat(250)));
    rt.frame(0.0);
    assert_eq!(rt.state.skills_from_github.link.text, "🦀".repeat(250));
}

// SkillsFromGitHub.tsx:113 / index.ts:6454–6460. The fixture never opens a browser.
#[test]
fn the_skills_repository_link_reports_when_the_browser_cannot_open() {
    let mut state = State::default();
    state.skills_from_github.browser_refuses = true;
    let mut rt = page(state);
    click(&mut rt, REPOSITORY);
    assert_eq!(rt.state.skills_from_github.opened, ["https://github.com/mattpocock/skills"]);
    assert!(words(&rt).contains("Your browser could not be opened."));
}

// SkillsFromGitHub.tsx:214–222, 248–276, 286–305.
#[test]
fn skills_pick_all_never_picks_a_held_skill_and_pick_none_clears_the_selection() {
    let mut state = State::default();
    state.skills_from_github.preview = Some(preview());
    let mut rt = page(state);
    assert!(words(&rt).contains("Keep 0 skills"));
    click(&mut rt, "skills-pick-all");
    assert_eq!(rt.state.skills_from_github.picked, ["review", "words"]);
    assert!(words(&rt).contains("Keep 2 skills"));
    click(&mut rt, "skills-pick-all");
    assert!(rt.state.skills_from_github.picked.is_empty());
    assert!(words(&rt).contains("Keep 0 skills"));
}

fn keep_ready() -> (super::tests::Temp, Box<rune::Runtime<State>>) {
    let (temp, mut state) = with_store();
    state.skills_from_github.client = Some(Arc::new(Pack));
    state.skills_from_github.preview = Some(preview());
    state.skills_from_github.picked = vec!["review".into()];
    (temp, Box::new(page(state)))
}

fn queued_press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

// SkillsFromGitHub.tsx:248–273: Keep only the explicitly shown commit, folder and selection.
#[test]
fn a_keep_press_waiting_for_its_frame_never_keeps_a_new_preview() {
    let (_temp, mut rt) = keep_ready();
    rt.update(|s, _| s.skills_from_github.preview.as_mut().unwrap().sha = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into());
    queued_press(&mut rt, KEEP);
    rt.frame(0.0);
    assert!(rt.state.skills_from_github.busy.is_none(), "the rendered older Keep never starts installation");
}

// SkillsFromGitHub.tsx:252–255: the disabled busy check must work on the already drawn button, too.
#[test]
fn a_keep_press_waiting_for_its_frame_never_starts_a_second_install() {
    let (_temp, mut rt) = keep_ready();
    rt.update(|s, _| s.skills_from_github.busy = Some(LOOKING));
    queued_press(&mut rt, KEEP);
    rt.frame(0.0);
    assert_eq!(rt.state.skills_from_github.busy, Some(LOOKING), "the already-busy request is not replaced");
}

#[test]
fn skills_keep_press_installs_only_the_selected_pack() {
    let (_temp, mut rt) = keep_ready();
    click(&mut rt, KEEP);
    assert_eq!(rt.state.skills_from_github.busy, Some("keeping"));
    settle(&mut rt);
    let store = rt.state.data.as_ref().unwrap();
    assert!(store.root().join("skill-library/skills/review/scripts/check.py").is_file());
    assert!(!store.root().join("skill-library/skills/words").exists());
    assert!(words(&rt).contains(
        "Kept 1 skill from mattpocock/skills. Claude Code, Codex, OpenCode, Copilot, Antigravity and Cursor teammates get it from their next run."
    ));
}

fn remove_ready() -> (super::tests::Temp, Box<rune::Runtime<State>>, std::path::PathBuf) {
    let (temp, mut rt) = keep_ready();
    click(&mut rt, KEEP);
    settle(&mut rt);
    let path = rt.state.data.as_ref().unwrap().root().join("skill-library/skills/review/SKILL.md");
    rt.update(|s, _| s.skills_from_github.remove_clock = Some(std::time::Instant::now()));
    for _ in 0..12 { rt.frame(0.05); }
    click(&mut rt, REMOVE);
    rt.update(|s, _| *s.skills_from_github.remove_clock.as_mut().unwrap() += std::time::Duration::from_millis(400));
    assert!(words(&rt).contains("Remove 1 skill?"), "the confirmation was shown");
    (temp, rt, path)
}

#[test]
fn a_skills_remove_press_waiting_for_its_frame_never_removes_the_replacement_pack() {
    let (_temp, mut rt, path) = remove_ready();
    rt.update(|s, _| s.skills_from_github.kept[0].sha = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into());
    queued_press(&mut rt, REMOVE);
    rt.frame(0.0);
    assert!(path.is_file(), "a confirmation for the old pack must not remove the replacement");
}

#[test]
fn an_armed_skills_remove_press_does_not_race_an_install_started_since_the_last_frame() {
    let (_temp, mut rt, path) = remove_ready();
    rt.update(|s, _| s.skills_from_github.busy = Some("keeping"));
    queued_press(&mut rt, REMOVE);
    rt.frame(0.0);
    assert!(path.is_file(), "the already drawn Remove must not remove a pack during a keep");
    assert_eq!(rt.state.skills_from_github.busy, Some("keeping"));
}

#[test]
fn look_for_changes_carries_the_branch_in_one_url_segment() {
    // Electron SkillsFromGitHub.tsx:151–154: encodeURIComponent keeps the slashes in the ref, not the URL path.
    assert_eq!(ref_link("example/skills", "topic/changes+#", "ccc"),
        "https://github.com/example/skills/tree/topic%2Fchanges%2B%23");
    assert_eq!(ref_link("example/skills", "ccc", "ccc"), "example/skills");
}

#[test]
fn each_pack_button_says_its_name_description_and_rendered_metadata() {
    // case: SkillsFromGitHub.tsx:105–114
    let rt = page(State::default());
    let elements = rt.elements();
    let (index, pack) = elements.iter().enumerate()
        .find(|(_, node)| node.key.as_deref() == Some("skills-pack-mattpocock/skills")).unwrap();
    let words: Vec<_> = elements.iter().filter(|node| node.parent == Some(index))
        .filter_map(|node| node.text.as_deref()).collect();
    assert_eq!(words.len(), 3, "name, description and metadata each still draw");
    assert_eq!(pack.label.as_deref(), Some(words.join(" ").as_str()));
}

#[test]
fn kept_badges_say_kept_at_the_original_short_sha() {
    // case: SkillsFromGitHub.tsx:294–297
    let mut state = State::default();
    let mut taken = preview();
    taken.skills[0].kept_at = Some(taken.sha.clone());
    taken.skills[1].kept_at = Some("ba987fa05ad".into());
    state.skills_from_github.preview = Some(taken);
    let words: Vec<_> = page(state).elements().into_iter().filter_map(|item| item.text).collect();
    // Written "kept"; .lc-tag raises the first letter (shell.css:26142–26169).
    assert!(words.iter().any(|text| text == "Kept"), "the current commit's badge says kept");
    assert!(words.iter().any(|text| text == "Kept at ba987fa"), "the older commit's badge preserves the short SHA");
}

#[test]
fn repository_field_focuses_in_the_middle_and_look_uses_the_button_states() {
    let mut rt = page(State::default());
    let get = |rt: &rune::Runtime<State>, key: &str| rt.elements().into_iter()
        .find(|e| e.key.as_deref() == Some(key)).unwrap();
    let look = get(&rt, "skills-look");
    assert!(!look.focusable && (look.opacity - 0.5).abs() < 0.01);
    click(&mut rt, "skills-link");
    rt.paste("example/skills");
    rt.frame(0.0);
    let input = get(&rt, "skills-link");
    let [_, y, _, height] = input.rect;
    let [_, caret_y, _, caret_height] = input.caret.expect("repository field takes focus");
    assert!((caret_y + caret_height * 0.5 - (y + height * 0.5)).abs() < 2.0, "{input:?}");
    assert!(get(&rt, "skills-look").focusable);
    rt.update(|s, _| s.skills_from_github.busy = Some(LOOKING));
    rt.frame(0.0);
    rt.settle_all(); // the button fades to its waiting look
    rt.frame(0.0);
    let waiting = get(&rt, "skills-look");
    assert_eq!(waiting.label.as_deref(), Some(LOOKING));
    assert!(!waiting.focusable && (waiting.opacity - 0.5).abs() < 0.01);
}

#[test]
fn preview_keeps_held_rows_visible_and_off_inside_the_css_frame() {
    let mut state = State::default();
    state.skills_from_github.preview = Some(preview());
    let mut rt = page(state);
    rt.settle_all();
    rt.frame(0.0);
    let nodes = rt.elements();
    let get = |key: &str| nodes.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
    let shell = get("skills-preview");
    let head = get("skills-preview-head");
    // shell.css:12783–12798 includes the border outside the 8px/12px padding.
    assert!((head.rect[0] - shell.rect[0] - 13.0).abs() < 0.25);
    assert!((head.rect[1] - shell.rect[1] - 9.0).abs() < 0.25);
    assert!(get("skills-skill-review").focusable);
    assert!(!get("skills-skill-held").focusable);
    assert!(!get("skills-keep").focusable);
    assert!(words(&rt).contains("That name is held."));
}
