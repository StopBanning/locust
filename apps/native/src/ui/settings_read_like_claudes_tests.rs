//! settings-read-like-claudes.test.ts (0.393), drawn: pages under group labels with an icon each; no card around a
//! setting, rows on hairlines; a setting that is one control drawn as one line; "How it works" in sentence case.
use super::*;
use crate::settings_pages::{SETTINGS_PAGES, SettingsPageId};
use rune::{ElementInfo, Env, Runtime};

fn view(s: &State, _: &mut Cx<State>) -> El {
    super::view(s, &Palette::new(true))
}

fn window(id: SettingsPageId) -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(id);
    let mut rt = Runtime::new(s, view, (1200.0, 4000.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn shown(rt: &Runtime<State>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn keyed<'a>(all: &'a [ElementInfo], key: &str) -> &'a ElementInfo {
    all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

/// The words drawn in the Settings list (the column left of the pane), top to bottom.
fn nav_words(all: &[ElementInfo]) -> Vec<&ElementInfo> {
    let pane = keyed(all, "settings-nav-app").rect;
    let mut words: Vec<_> = all
        .iter()
        .filter(|e| e.role == "text" && e.text.is_some() && e.rect[0] < pane[0] + pane[2] && e.rect[1] >= pane[1] - 40.0)
        .collect();
    words.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    words
}

#[test]
fn files_every_page_under_a_group_with_an_icon_the_set_can_draw() {
    let ids: Vec<_> = SETTINGS_PAGES.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        ids,
        ["app", "chat", "appearance", "privacy", "teammates", "memory", "relay", "runtimes", "models", "connectors", "cloud", "workspace", "whatsnew"]
    );
    // settingsPages.ts's icon for each page, by its name in Icon.tsx.
    let icons: Vec<_> = SETTINGS_PAGES.iter().map(|p| p.icon.name).collect();
    assert_eq!(
        icons,
        ["settings", "message", "palette", "shield", "users", "brain", "message", "terminal", "chip", "plug", "cloud", "folder", "spark"]
    );
    for page in SETTINGS_PAGES {
        assert!(
            crate::look::icons::ALL.iter().any(|i| std::ptr::eq(*i, page.icon)),
            "{}: {} is not in the set",
            page.id.as_str(),
            page.icon.name
        );
    }
}

#[test]
fn keeps_each_group_together_in_order_so_every_label_is_said_once() {
    let groups: Vec<_> = SETTINGS_PAGES.iter().map(|p| p.group.label()).collect();
    let runs: Vec<_> = groups.iter().enumerate().filter(|(i, g)| *i == 0 || groups[i - 1] != **g).map(|(_, g)| *g).collect();
    assert_eq!(runs, ["Locust", "Team", "Agents", "This folder", "About"]);
    // Drawn: each group label once in the list.
    let all = shown(&window(SettingsPageId::App));
    let said: Vec<_> = nav_words(&all).into_iter().filter_map(|e| e.text.clone()).collect();
    for group in runs {
        assert_eq!(said.iter().filter(|w| *w == group).count(), 1, "{group} in {said:?}");
    }
}

#[test]
fn draws_the_group_label_above_its_first_page_and_the_icon_beside_each_name() {
    let all = shown(&window(SettingsPageId::App));
    let words = nav_words(&all);
    let top_of = |said: &str| words.iter().find(|e| e.text.as_deref() == Some(said)).map(|e| e.rect[1]);
    for (index, page) in SETTINGS_PAGES.iter().enumerate() {
        let entry = keyed(&all, &format!("settings-nav-{}", page.id.as_str()));
        let icon = keyed(&all, &format!("settings-navicon-{}", page.id.as_str()));
        let name = all
            .iter()
            .find(|e| e.text.as_deref() == Some(page.label) && e.parent.is_some_and(|p| all.get(p).is_some_and(|p| p.key == entry.key)))
            .or_else(|| all.iter().find(|e| e.text.as_deref() == Some(page.label) && e.rect[1] >= entry.rect[1] && e.rect[1] < entry.rect[1] + entry.rect[3]))
            .unwrap_or_else(|| panic!("no name for {}", page.label));
        assert_eq!((icon.rect[2], icon.rect[3]), (16.0, 16.0), "{}: the icon is 16 pt", page.label);
        assert!(icon.rect[0] + icon.rect[2] <= name.rect[0], "{}: the icon is before the name", page.label);
        let (icon_mid, name_mid) = (icon.rect[1] + icon.rect[3] / 2.0, name.rect[1] + name.rect[3] / 2.0);
        assert!((icon_mid - name_mid).abs() < 4.0, "{}: beside it, on its line", page.label);
        assert!(icon.rect[1] >= entry.rect[1] && icon.rect[1] + icon.rect[3] <= entry.rect[1] + entry.rect[3]);
        if index == 0 || SETTINGS_PAGES[index - 1].group != page.group {
            let label = top_of(page.group.label()).unwrap_or_else(|| panic!("no {} label", page.group.label()));
            assert!(label < entry.rect[1], "{} is above {}", page.group.label(), page.label);
            if index > 0 {
                let before = keyed(&all, &format!("settings-nav-{}", SETTINGS_PAGES[index - 1].id.as_str()));
                assert!(label > before.rect[1], "{} comes after {}", page.group.label(), SETTINGS_PAGES[index - 1].label);
            }
        }
    }
}

/// The one-line settings Rust draws, on the page each lives on: the line's key, and the key or words of its control.
const LINES: &[(SettingsPageId, &str, &str, &str)] = &[
    (SettingsPageId::Teammates, "Auto mode", "settings-line-auto-mode", "settings-auto-mode"),
    (SettingsPageId::Teammates, "Plans", "settings-line-plans", "settings-plans"),
    (SettingsPageId::Teammates, "Your skills", "settings-line-own-skills", "settings-own-skills"),
    (SettingsPageId::Appearance, "Reply text size", "settings-line-reply-size", "settings-reply-size-largest"),
    (SettingsPageId::Appearance, "Code font", "settings-line-code-font", "settings-code-font-paper"),
    (SettingsPageId::Appearance, "Terminal faces", "settings-line-terminal-faces", "settings-terminal-faces"),
    (SettingsPageId::Appearance, "What a face says", "settings-face-legend-row", "settings-face-legend"),
    (SettingsPageId::Appearance, "Sidebar", "settings-line-sidebar", "Rail"),
    (SettingsPageId::Appearance, "Boot screen", "settings-line-boot-screen", "settings-boot-screen-off"),
    (SettingsPageId::App, "Voice typing", "settings-line-voice-typing", "settings-voice-typing"),
];

#[test]
fn puts_no_card_around_a_setting_rows_sit_on_the_pane_with_a_hairline_between() {
    let hairline = crate::look::controls::Look::new(true).c("border-hairline");
    for (page, name, key, _) in LINES {
        let all = shown(&window(*page));
        let line = keyed(&all, key);
        let row = keyed(&all, &format!("{key}-row"));
        // Electron shell.css:25614–25624 supersedes the 0.393 flat first pass. Only the inner row is bare.
        if matches!(*name, "Voice typing" | "Boot screen") {
            // Screens.tsx:3427–3475: Boot screen is a line section after the standalone Send button.
            // shell.css:25628–25636 applies to it, and the adjacent-line dividers at 25642–25659 do not.
            assert!(!all.iter().any(|e| e.key.as_deref() == Some(&format!("{key}-hairline"))));
            assert_eq!(line.fill, crate::look::tokens(true).color("text-primary").alpha(0.035));
            assert_eq!(line.radius, 12.0);
            assert_eq!(line.rect[2], 680.0);
            assert_eq!(row.rect[0] - line.rect[0], 16.0);
            assert_eq!(row.rect[1] - line.rect[1], 14.0);
            assert_eq!(row.fill.a, 0.0);
            assert_eq!(row.radius, 0.0);
            continue;
        }
        let first = *name == "Auto mode";
        for (what, e) in [("line", line), ("row", row)] {
            assert_eq!(e.fill.a, 0.0, "{name}: no card, the {what} sits on the pane");
            assert_eq!(e.radius, 0.0, "{name}: no rounded box around the {what}");
        }
        let rule = all.iter().find(|e| e.key.as_deref() == Some(&format!("{key}-hairline")));
        if first {
            assert!(rule.is_none(), "{name}: no divider before the first joined section");
            // shell.css:25632,25705–25707 keeps the 14px top inset on the first line.
            assert_eq!(row.rect[1] - line.rect[1], 14.0);
        } else {
            let rule = rule.unwrap_or_else(|| panic!("no {key}-hairline"));
            // shell.css:25606–25610,25635–25640: both joined Settings
            // groups use the inset primary-ink rule, not the ordinary hairline.
            let ink = if matches!(*page, SettingsPageId::Teammates | SettingsPageId::Appearance) {
                crate::look::tokens(true).color("text-primary").alpha(0.08)
            } else { hairline };
            assert_eq!(rule.fill, ink, "{name}: the hairline");
            assert_eq!(rule.rect[3], 1.0, "{name}: one point");
            assert_eq!(rule.rect[2], line.rect[2], "{name}: across the line");
            assert!(rule.rect[1] <= row.rect[1], "{name}: the hairline is above its row");
        }
    }
    // A search hides no section (Screens.tsx:1964–1991 land on it; every section renders on `shownPage` alone), so a
    // line under a search is drawn as it is with nothing typed, its hairline (or the box that stands for one) with it.
    for (page, query, key) in [
        (SettingsPageId::Appearance, "Boot screen", "settings-line-boot-screen"),
        (SettingsPageId::App, "Voice typing", "settings-line-voice-typing"),
    ] {
        let mut s = State::default();
        crate::pages::show(&mut s, crate::pages::Page::Settings);
        s.settings_panel.page = Some(page);
        s.settings_panel.search.replace_text(query.to_owned());
        let mut rt = Runtime::new(s, view, (1200.0, 4000.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let all = shown(&rt);
        assert!(all.iter().any(|e| e.key.as_deref() == Some(key)), "{query}: line shown");
        let rule = format!("{key}-hairline");
        let unsearched = shown(&window(page)).iter().any(|e| e.key.as_deref() == Some(&rule));
        assert_eq!(
            all.iter().any(|e| e.key.as_deref() == Some(&rule)),
            unsearched,
            "{query}: the line keeps the hairline it has with nothing typed"
        );
    }
    // And no page boxes a setting in: nothing in the pane wider than a field is a filled, rounded card (Startup,
    // Report a problem and each chat app were). Fields, 32 pt tall, are controls, not cards.
    for page in SETTINGS_PAGES {
        let all = shown(&window(page.id));
        let pane = keyed(&all, "settings-nav-app").rect;
        let cards: Vec<_> = all
            .iter()
            .filter(|e| e.rect[0] >= pane[0] + pane[2] && e.rect[2] > 400.0 && e.rect[3] > 40.0 && e.radius > 0.0 && e.fill.a > 0.0)
            .map(|e| (e.key.clone(), e.rect))
            .collect();
        // Round 3 (Electron shell.css:25614–25624) draws these real boxes. Nothing else may add one.
        let expected: &[&str] = match page.id {
            // Screens.tsx:3301–3424: Send button is a section box, not a card around an individual row.
            SettingsPageId::Appearance => &["settings-theme", "settings-send-button", "settings-line-boot-screen"],
            // Screens.tsx:3480–3489,3521–3542,3562–3632,3782–3788 with shell.css:25620–25637 enclose these
            // entire groups, never their individual settings. Screens.tsx:3635–3689 gives Updates its own box.
            SettingsPageId::App => &["door-local-box", "your-account-settings-box", "phone-settings-box", "chat-apps-box", "settings-line-voice-typing", "scout-setting", "settings-startup-box", "settings-updates-box", "settings-problem-report-box", "settings-help"],
            // Screens.tsx:2859–3016 joins the first three lines and draws two standalone boxes afterwards.
            SettingsPageId::Teammates => &["settings-teammates-switches", "settings-section-skills-from-github", "saved-approvals"],
            // Screens.tsx:2088–2108,2135–2210,3018–3065 and shell.css:25628–25636,25890–25906:
            // only these complete sections are grouped; the setting rows inside still sit on the section.
            SettingsPageId::Chat => &["settings-section-your-commands", "settings-section-how-to-write-one"],
            SettingsPageId::Workspace => &["settings-project-card"],
            SettingsPageId::Memory => &["settings-memory-card"],
            // Screens.tsx:3754–3762 and shell.css:25628–25636 enclose the whole Trash section,
            // not the individual rows in it (shell.css:6116–6153).
            // Screens.tsx:3765–3779 uses the same standalone section for Backup.
            SettingsPageId::Privacy => &["trash-section", "privacy-backup-section"],
            // Screens.tsx:2246–2332 and shell.css:25892–25906: one shared box, never boxes on the inner rows.
            SettingsPageId::Relay => &["settings-relay-box"],
            // OwnModels.tsx:122 and shell.css:12665–12680: this exact form is a card.
            SettingsPageId::Models => &["own-model-form"],
            // Screens.tsx:2831–2855 and AcpAgentsSettings.tsx:70–94 draw only this section and its form.
            // shell.css:12665–12672,25628–25637: the kept-agent rows themselves stay unboxed.
            // Screens.tsx:2730–2824 and shell.css:25628–25637: the carry policy is a whole section box.
            // Screens.tsx:2721–2727 mounts WhatLocustCanStop in one lc-settings__section,
            // not a card around each individual agent.
            SettingsPageId::Runtimes => &["what-locust-can-stop", "carry-on-settings", "acp-agents", "acp-agent-form"],
            // Screens.tsx:2627–2644 and shell.css:25614–25623 put GitHub in one box.
            // Screens.tsx:2647–2690 groups permission and health once; :2697–2714 gives
            // Add a connector one section. None of the individual rows are boxed.
            SettingsPageId::Connectors => &["settings-section-github", "settings-connectors-box", "settings-section-add-a-connector"],
            // Screens.tsx:3810–3815 also puts the Changelog in one Settings section.
            SettingsPageId::WhatsNew => &["settings-section-changelog"],
            _ => &[],
        };
        let actual: Vec<_> = cards.iter().map(|(key, _)| key.as_deref().unwrap_or("unkeyed")).collect();
        assert_eq!(actual, expected, "{}: the expected Settings boxes", page.id.as_str());
    }
}

// Electron's ten: Swarm was cut (0.880, see swarm.test.ts's row); the other nine are held here (Voice typing's control is
// its model picker with the key under it, voice_settings.rs), with Code font, which Rust draws as a line too.
#[test]
fn draws_a_setting_that_is_one_control_as_one_line_name_and_description_left_the_control_right() {
    for (page, name, key, control) in LINES {
        let all = shown(&window(*page));
        let row = keyed(&all, &format!("{key}-row"));
        let heading = all
            .iter()
            .find(|e| e.text.as_deref() == Some(*name) && e.role == "heading")
            .unwrap_or_else(|| panic!("no heading {name}"));
        let control = all
            .iter()
            .find(|e| e.key.as_deref() == Some(*control) || (e.key.is_none() && e.text.as_deref() == Some(*control)))
            .unwrap_or_else(|| panic!("no control for {name}"));
        let inside = |e: &ElementInfo| e.rect[1] >= row.rect[1] && e.rect[1] + e.rect[3] <= row.rect[1] + row.rect[3] + 0.5;
        assert!(inside(heading) && inside(control), "{name}: name and control on the one line");
        assert!(heading.rect[0] < row.rect[0] + row.rect[2] / 2.0, "{name}: the name is on the left");
        assert!(control.rect[0] > heading.rect[0] + heading.rect[2], "{name}: the control is right of the words");
        assert!(control.rect[0] > row.rect[0] + row.rect[2] / 2.0, "{name}: the control is on the right");
        let control_mid = control.rect[1] + control.rect[3] / 2.0;
        let row_mid = row.rect[1] + row.rect[3] / 2.0;
        assert!((control_mid - row_mid).abs() < 6.0, "{name}: the control is centred on the line ({control_mid} vs {row_mid})");
    }
}

#[test]
fn says_how_it_works_in_sentence_case() {
    let mut rt = window(SettingsPageId::Teammates);
    let all = shown(&rt);
    let summary = keyed(&all, "how-it-works-auto-mode");
    assert_eq!(summary.label.as_deref(), Some("How it works"));
    assert_eq!(summary.expanded, Some(false), "closed until pressed");
    assert!(all.iter().any(|e| e.text.as_deref() == Some("How it works")), "said as a sentence says it");
    assert!(!all.iter().any(|e| e.text.as_deref().is_some_and(|t| t.eq_ignore_ascii_case("how it works") && t != "How it works")));
    assert!(!all.iter().any(|e| e.key.as_deref() == Some("how-it-works-auto-mode-text")));
    assert!(keyed(&all, "how-it-works-auto-mode").rect[1] > keyed(&all, "settings-line-auto-mode").rect[1], "under Auto mode");

    let press = |rt: &mut Runtime<State>| {
        let (x, y) = rt.find("how-it-works-auto-mode").expect("the summary");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        rt.frame(1.0);
    };
    press(&mut rt);
    let all = shown(&rt);
    assert_eq!(keyed(&all, "how-it-works-auto-mode").expanded, Some(true));
    let said: String = all.iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>().join("\n");
    assert!(said.contains("Every other mode confines a run to the folder you chose for it"), "{said}");
    assert!(said.contains("switching it off here stops the next run, including one a teammate or a routine was about to start"));
    press(&mut rt);
    assert!(!shown(&rt).iter().any(|e| e.key.as_deref() == Some("how-it-works-auto-mode-text")), "a second press folds it");
}

/// Where Electron says "How it works" (`<More>`) under a section Rust draws, in Electron's order, and the page it is on.
const FOLDED: &[(&str, SettingsPageId)] = &[
    ("report-a-problem", SettingsPageId::App),
    ("project-folder", SettingsPageId::Workspace),
    ("between-teammates", SettingsPageId::Relay),
    ("agents", SettingsPageId::Runtimes),
    ("own-models", SettingsPageId::Models),
    ("github", SettingsPageId::Connectors),
    ("connectors", SettingsPageId::Connectors),
    ("add-connector", SettingsPageId::Connectors),
    ("plan-runs-out", SettingsPageId::Runtimes),
    ("acp-agents", SettingsPageId::Runtimes),
    ("auto-mode", SettingsPageId::Teammates),
    ("plans", SettingsPageId::Teammates),
    ("own-skills", SettingsPageId::Teammates),
    ("skills-from-github", SettingsPageId::Teammates),
    ("memory", SettingsPageId::Memory),
    ("reply-size", SettingsPageId::Appearance),
    ("boot-screen", SettingsPageId::Appearance),
    ("phone", SettingsPageId::App),
    ("chat-apps", SettingsPageId::App),
    ("updates", SettingsPageId::App),
    ("privacy", SettingsPageId::Privacy),
];

// Not an Electron case of its own: the fold the sentence-case case holds on Auto mode, held wherever it is used.
#[test]
fn each_section_electron_folds_says_how_it_works_under_it_and_opens_on_its_own_words() {
    let keys: Vec<_> = crate::how_it_works::FOLDS.iter().map(|(k, _, _)| *k).collect();
    assert_eq!(keys, FOLDED.iter().map(|(k, _)| *k).collect::<Vec<_>>());
    for (key, page) in FOLDED {
        let (_, heading, words) = crate::how_it_works::FOLDS.iter().find(|(k, _, _)| k == key).unwrap();
        assert!(crate::settings_pages::page_by_id(*page).headings.contains(heading), "{key}: under {heading}");
        assert!(!words.is_empty());
        let mut s = State::default();
        crate::pages::show(&mut s, crate::pages::Page::Settings);
        s.settings_panel.page = Some(*page);
        let mut rt = Runtime::new(s, view, (1200.0, 9000.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let summary = format!("how-it-works-{key}");
        let all = shown(&rt);
        assert_eq!(keyed(&all, &summary).expanded, Some(false), "{key}: closed until pressed");
        let (x, y) = rt.find(&summary).unwrap_or_else(|| panic!("{key}: no fold on screen"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        rt.frame(1.0);
        let all = shown(&rt);
        let said: Vec<_> = all.iter().filter_map(|e| e.text.clone()).collect();
        if *key == "chat-apps" {
            assert!(said.iter().any(|p| p.contains("app — Discord’s gateway") && p.contains("long requests — so")));
        }
        for paragraph in *words {
            // Screens.tsx:2802–2827 is a tag and a separate note, not one string; shell.css:26156–26181 sets
            // the first-letter spelling. Require both pieces without treating the old separator as renderer copy.
            if *key == "plan-runs-out" && let Some((tag, note)) = paragraph.split_once(" — ") {
                let title = match tag {
                    "HAND OFF" => "Hand off",
                    "CONTINUE ELSEWHERE" => "Continue elsewhere",
                    "CARRY ON" => "Carry on",
                    _ => panic!("unexpected carry policy tag: {tag}"),
                };
                assert!(said.iter().any(|t| t == title), "{key}: {title}");
                assert!(said.iter().any(|t| t == note), "{key}: {note}");
                continue;
            }
            // Screens.tsx:2660–2665 replaces the old no-switch notice with the explanation of the live switch.
            let expected = if *key == "connectors"
                && *paragraph == "The switch to stop a run and ask before every connector call is not here yet."
            {
                "Switch this on and every connector call stops the run and asks you first, with the exact input it would send. Approve once, allow that connector for the rest of the run, or deny with a reason the teammate reads. It is checked when a run starts, so the next run follows the switch without a restart. Auto never asks either way."
            } else {
                *paragraph
            };
            assert!(said.iter().any(|t| t == expected), "{key}: {expected}");
        }
        // Only this one opened.
        let open = all.iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("how-it-works-")) && e.expanded == Some(true)).count();
        assert_eq!(open, 1, "{key}");
    }
}


fn window_with_store(id: SettingsPageId, root: &std::path::Path) -> Runtime<State> {
    let mut s = State::default();
    s.data = Some(crate::store::Store::new(root.join("native"), root.join("electron")).unwrap());
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(id);
    let mut rt = Runtime::new(s, view, (1200.0, 4000.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn press_key(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    crate::settings_panel::finish_io_test(&mut rt.state);
    rt.invalidate(); rt.frame(0.0);
}

fn said(rt: &Runtime<State>) -> Vec<String> {
    shown(rt).iter().filter_map(|e| e.text.clone()).collect()
}

fn saved(root: &std::path::Path) -> locust_core::workspace_settings::WorkspaceSettings {
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    locust_core::workspace_settings::load(&store).unwrap()
}

// Not an Electron case of its own: the three lines the one-line case now holds, each saved when pressed and saying
// what its choice does in Electron's words (Screens.tsx).
#[test]
fn plans_your_skills_and_boot_screen_are_lines_that_save_what_is_picked() {
    let dir = std::env::temp_dir().join(format!("settings-lines-{}", locust_core::invariants::unique_nanos()));
    let dir = dir.as_path();
    let mut rt = window_with_store(SettingsPageId::Teammates, dir);
    let said_now = said(&rt);
    assert!(said_now.iter().any(|t| t == "Asking for a plan. Teammates that can keep a todo list are asked to, and the board fills in as they work."));
    assert!(said_now.iter().any(|t| t == "Not lent. Claude Code teammates use the folder's skills, not yours."));
    assert!(!said_now.iter().any(|t| t == "runs in Locust for now"), "{said_now:?}");
    let all = shown(&rt);
    assert_eq!(keyed(&all, "settings-plans").label.as_deref(), Some("Stop asking teammates to keep a todo list"));
    assert_eq!(keyed(&all, "settings-own-skills").label.as_deref(), Some("Lend your skills to Claude Code teammates"));

    press_key(&mut rt, "settings-plans");
    press_key(&mut rt, "settings-own-skills");
    let said_now = said(&rt);
    assert!(said_now.iter().any(|t| t == "Not asking. A teammate keeps a list only if it decides to on its own."));
    assert!(said_now.iter().any(|t| t == "Lent. Claude Code teammates can use your own skills as well as the folder's."));
    let file = saved(dir);
    assert!(!file.keep_a_todo_list);
    assert!(file.claude_own_skills);

    let mut rt = window_with_store(SettingsPageId::Appearance, dir);
    assert!(said(&rt).iter().any(|t| t == "Full. The whole monitor while your AI agents are found."));
    press_key(&mut rt, "settings-boot-screen-subtle");
    assert!(said(&rt).iter().any(|t| t == "Subtle. The screen without the flicker or the glare."));
    assert_eq!(saved(dir).tube, "subtle");
    press_key(&mut rt, "settings-boot-screen-off");
    assert!(said(&rt).iter().any(|t| t == "Off. Locust goes straight to the workspace while it finds your AI agents."));
    assert_eq!(saved(dir).tube, "off");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn teammates_how_it_works_turns_the_electron_marker_at_both_widths() {
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let marker_rule = css.split_once(".lc-settings__more > summary::before {").unwrap().1;
    let ms: f64 = marker_rule.split_once("transition: transform ").unwrap().1
        .split_once("ms ease;").unwrap().0.parse().unwrap();
    let glyph = marker_rule.split_once("width: ").unwrap().1
        .split_once("px;").unwrap().0.parse::<f32>().unwrap();
    for width in [1200.0, 640.0] {
        let mut s = State::default();
        crate::pages::show(&mut s, crate::pages::Page::Settings);
        s.settings_panel.page = Some(SettingsPageId::Teammates);
        let mut rt = Runtime::new(s, view, (width, 5000.0), Env::new(true, 1.0));
        rt.frame(0.0);
        for key in ["auto-mode", "plans", "own-skills", "skills-from-github"] {
            let summary = format!("how-it-works-{key}");
            let marker = format!("settings-{key}-more-marker");
            let elements = shown(&rt);
            assert!((keyed(&elements, &marker).rect[2] - glyph).abs() < 0.25);
            let angle = |rt: &Runtime<State>| rt.presented_pose(&marker).unwrap().rotation();
            assert_eq!(angle(&rt), 0.0);
            let (x, y) = rt.find(&summary).unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.0);
            rt.frame(ms / 2000.0);
            let quarter = std::f32::consts::FRAC_PI_2;
            assert!(angle(&rt) > 0.0 && angle(&rt) < quarter);
            for _ in 0..3 { rt.frame(ms / 2000.0); }
            assert!((angle(&rt) - quarter).abs() < 0.001);
        }
    }
}

#[test]
fn teammates_joins_three_sections_with_inset_dividers_and_the_line_summary_margin() {
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let specific = ".lc-settings__pane .lc-settings__section--line .lc-settings__more {";
    let rule = css.split_once(specific).unwrap().1.split_once('}').unwrap().0;
    let summary_margin: f32 = rule.split_once("margin-top: ").unwrap().1
        .split_once("px;").unwrap().0.parse().unwrap();
    let inset: f32 = css.split_once("--lc-settings-box-pad: ").unwrap().1
        .split_once("px;").unwrap().0.parse().unwrap();
    assert!(css.contains("margin-bottom: 0;\n  border-bottom-left-radius: 0;"));
    for width in [1200.0, 620.0] {
        let mut rt = window(SettingsPageId::Teammates);
        // At 620px the 208px navigation, 72px shell spacing, 16px pane padding,
        // and 32px box inset leave 292px before any scrollbar lane. The switch
        // and 24px row gap leave room for the lede to wrap.
        rt.set_viewport((width, 4000.0), 1.0);
        for _ in 0..12 { rt.frame(0.05); }
        let all = shown(&rt);
        let card = keyed(&all, "settings-teammates-switches");
        let near = |a: f32, b: f32| assert!((a-b).abs() < 0.25, "{a} vs {b}");
        near(card.radius, 12.0);
        let mut bottom = card.rect[1];
        for (i, (key, fold)) in [("auto-mode", "auto-mode"), ("plans", "plans"), ("own-skills", "own-skills")].into_iter().enumerate() {
            let line = keyed(&all, &format!("settings-line-{key}"));
            let row = keyed(&all, &format!("settings-line-{key}-row"));
            let more = keyed(&all, &format!("how-it-works-{fold}"));
            let slot = rt.elements()[more.parent.expect("summary line")].rect;
            near(line.rect[1], bottom);
            near(row.rect[0] - card.rect[0], inset);
            near(card.rect[0] + card.rect[2] - row.rect[0] - row.rect[2], inset);
            near(slot[1] - row.rect[1] - row.rect[3], summary_margin);
            if i > 0 {
                let divider = keyed(&all, &format!("settings-line-{key}-hairline"));
                near(divider.rect[0], row.rect[0]);
                near(divider.rect[1], bottom);
                near(divider.rect[2], row.rect[2]);
            }
            bottom = line.rect[1] + line.rect[3];
        }
        near(bottom, card.rect[1] + card.rect[3]);
    }
}

#[test]
fn skills_and_saved_approvals_have_standalone_settings_chrome() {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Teammates);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(s, view, (1120.0, 4000.0), Env::new(true, 1.0), fonts);
    rt.frame(0.0);
    let nodes = shown(&rt);
    let skills = keyed(&nodes, "settings-section-skills-from-github");
    let saved = keyed(&nodes, "saved-approvals");
    let body = keyed(&nodes, "skills-from-github");
    let more = keyed(&nodes, "skills-github-more");
    for (section, title_key) in [(skills, "skills-github-heading"), (saved, "saved-approvals-heading")] {
        let heading = keyed(&nodes, title_key);
        assert_eq!(section.radius, 12.0);
        assert_eq!(section.fill, crate::look::controls::Look::new(true).c("text-primary").alpha(0.035));
        assert!((heading.rect[0] - section.rect[0] - 16.0).abs() < 0.25);
        assert!((heading.rect[1] - section.rect[1] - 14.0).abs() < 0.25);
        assert!((heading.rect[3] - 13.0 * 1.55).abs() < 0.5);
    }
    assert!((more.rect[1] - body.rect[1] - body.rect[3] - 6.0).abs() < 0.5);
    assert!((saved.rect[1] - skills.rect[1] - skills.rect[3] - 20.0).abs() < 0.25);
}

#[test]
fn the_own_skills_switch_draws_electrons_knob_travel_and_ink_timing() {
    let dir = std::env::temp_dir().join(format!("settings-motion-{}", locust_core::invariants::unique_nanos()));
    let mut rt = window_with_store(SettingsPageId::Teammates, &dir);
    let read = |rt: &Runtime<State>| {
        let nodes = shown(rt);
        let track = keyed(&nodes, "settings-own-skills");
        let knob = nodes.iter().find(|e| e.path.contains("settings-own-skills")
            && e.key.as_deref() == Some("switch-knob")).unwrap();
        let ink = nodes.iter().find(|e| e.path.contains("settings-own-skills")
            && e.key.as_deref() == Some("switch-knob-on-ink")).unwrap();
        (knob.rect[0] - track.rect[0], ink.opacity)
    };
    let near = |a: f32, b: f32| assert!((a - b).abs() < 0.25, "{a} vs {b}");
    let (x, y) = rt.find("settings-own-skills").unwrap();
    near(read(&rt).0, 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.frame(0.05);
    let (shift, ink) = read(&rt);
    assert!((2.0..16.0).contains(&shift) && shift > 2.0, "{shift}");
    assert!((0.0..1.0).contains(&ink) && ink > 0.0, "{ink}");
    for _ in 0..3 { rt.frame(0.05); }
    near(read(&rt).0, 16.0);
    near(read(&rt).1, 1.0);
    assert!(!keyed(&shown(&rt), "settings-own-skills").focus_visible);
    crate::settings_panel::finish_io_test(&mut rt.state);
    assert!(saved(&dir).claude_own_skills);
    std::fs::remove_dir_all(dir).unwrap();
}
