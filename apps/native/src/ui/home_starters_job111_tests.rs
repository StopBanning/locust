use super::*;

fn scene(width: f32) -> rune::Runtime<State> {
    let mut s = State::default();
    home_reference_scene(&mut s);
    s.home.splash_open = false;
    s.scene_live_now_ms = Some(1_800_000_000_000);
    let mut rt = rune::Runtime::new(s, crate::view, (width, 2000.0), rune::Env::new(true, 1.0));
    rt.set_tab_visits_controls(true);
    for _ in 0..8 { rt.frame(0.05); }
    rt
}

fn shape(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.frame(0.15);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

// case: App.tsx:10104–10107 and StarterList.tsx:127–133 — empty own-words comparison opens the picker in Home, never sends.
#[test]
fn home_compare_models_opens_the_picker_without_sending_or_leaving_home() {
    let mut rt = scene(1215.0);
    assert_eq!(shape(&rt, "home-compare-models").help.as_deref(),
        Some("Ask two or three models anything and see the answers side by side"));
    assert!(rt.state.draft.text.is_empty());
    press(&mut rt, "home-compare-models");
    assert_eq!(crate::page_shown(&rt.state), crate::pages::Page::Home);
    assert_eq!(rt.state.compare.composer_mode, crate::compare_view::CompareComposerMode::Compare);
    assert_eq!(rt.state.compare.model_menu, Some(0));
    assert!(rt.state.draft.text.is_empty() && rt.state.flight.is_none() && rt.state.compare.compares.is_empty());
}

// case: FirstLaunch.tsx:646–652,871–873 — both Show all and unfinished discovery remove the StarterList, ready folded shows it again.
#[test]
fn home_starters_are_only_in_the_folded_ready_accounts_state() {
    let mut rt = scene(1215.0);
    let agents = rt.state.settings_panel.agents.clone().unwrap();
    assert!(rt.find("home-starters").is_some());
    press(&mut rt, "home-agents-show-all");
    assert!(rt.state.home.agents_open && rt.find("home-starters").is_none());
    rt.update(|s, _| { s.home.agents_open = false; s.settings_panel.agents = None; });
    rt.frame(0.016);
    assert!(rt.find("home-starters").is_none());
    rt.update(|s, _| s.settings_panel.agents = Some(agents));
    rt.frame(0.016);
    assert!(rt.find("home-starters").is_some());
}

// case: StarterList.tsx:137–142 and shell.css:6549–6561 — a brief in one column and the full tooltip in both layouts.
#[test]
fn home_starters_put_the_brief_in_a_narrow_row_and_the_exact_help_in_each_layout() {
    let brief = "Agree on the approach before anything changes";
    for width in [740.0, 1215.0] {
        let rt = scene(width);
        let start = shape(&rt, "home-start-button-plan");
        assert_eq!(start.help.as_deref(), Some("Agree on the approach before anything changes. Puts the words in the box for your teammate, in Plan mode. Nothing is sent until you press Send."));
        let visible_brief = rt.elements().iter().any(|e| e.path.starts_with(&format!("{}/", start.path)) && e.text.as_deref() == Some(brief));
        assert_eq!(visible_brief, width == 740.0);
    }
}

// case: StarterList.tsx:143–152 and shell.css:25667–25677 — Compare's exact accessible target, both kinds of help, hover and an accessible Tab stop.
#[test]
fn starter_compare_reveals_on_hover_and_keyboard_focus_and_says_what_comparison_will_do() {
    // The Home cover and account readers can request unrelated frames. Isolate the actual
    // StarterList draw so an extra frame here can only come from the controls under test.
    let mut rt = rune::Runtime::new(scene(1215.0).state, |s, _| {
        let l = crate::look::controls::Look::new(true);
        let (head, list) = home_starters(s, &l);
        col().w_full().child(head).child(list)
    }, (1215.0, 340.0), rune::Env::new(true, 1.0));
    rt.set_tab_visits_controls(true);
    rt.frame(0.016);
    let compare = shape(&rt, "starter-compare-debug");
    assert_eq!(compare.label.as_deref(), Some("Compare models on: Debug an issue"));
    assert_eq!(compare.help.as_deref(), Some("Two models do this side by side, each in its own copy; you keep the one you like"));
    assert_eq!(shape(&rt, "starter-compare-review").help.as_deref(), Some("Two models answer this side by side"));
    assert!(compare.focusable);
    assert_eq!(compare.opacity, 0.0, "at pointer rest the Compare control is not painted");
    let (x, y) = rt.find("home-start-button-debug").unwrap();
    rt.pointer_move(x, y);
    for _ in 0..5 { rt.frame(0.04); }
    assert_eq!(shape(&rt, "starter-compare-debug").opacity, 1.0, "pointing at the starter reveals its separate Compare");
    assert!(!rt.frame(0.04), "hovering a settled starter asks for no extra frame");
    rt.pointer_move(0.0, 0.0);
    for _ in 0..5 { rt.frame(0.04); }
    assert_eq!(shape(&rt, "starter-compare-debug").opacity, 0.0);
    for _ in 0..80 {
        if shape(&rt, "starter-compare-debug").focused { break; }
        rt.key(rune::Key::Tab.into());
        rt.frame(0.05);
    }
    assert!(shape(&rt, "starter-compare-debug").focused, "Tab can still reach a visually quiet Compare");
    for _ in 0..5 { rt.frame(0.04); }
    assert_eq!(shape(&rt, "starter-compare-debug").opacity, 1.0);
}

// case: App.tsx:10118–10129 — the work comparison fills this Home composer, not a new conversation.
#[test]
fn the_work_starter_stages_a_comparison_on_home() {
    let mut rt = scene(1215.0);
    press(&mut rt, "starter-compare-debug");
    assert_eq!(crate::page_shown(&rt.state), crate::pages::Page::Home);
    assert_eq!(rt.state.draft.text, "Find the root cause of this bug, fix it, and show what you changed: ");
    assert!(rt.state.compare.changes && rt.state.flight.is_none());
}

// case: App.tsx:10108–10116,8119–8128 — choose the suited teammate through the usual route before setting the mode and draft.
#[test]
fn a_suited_starter_switches_through_the_teammate_route_before_filling() {
    let mut rt = scene(1215.0);
    let coder = rt.state.teammates.iter().find(|m| m.role == "Code & Migrations").unwrap().id.clone();
    rt.update(|s, _| {
        s.selected = s.teammates.iter().position(|t| t.id != coder).unwrap();
        s.mode_menu = true;
    });
    rt.frame(0.016);
    press(&mut rt, "home-start-button-plan");
    assert_eq!(crate::page_shown(&rt.state), crate::pages::Page::Conversation);
    assert_eq!(rt.state.teammates[rt.state.selected].id, coder);
    assert!(!rt.state.mode_menu, "the ordinary teammate switch closes the prior mode picker");
    assert_eq!(rt.state.composer_mode.as_deref(), Some("plan"));
    assert_eq!(rt.state.draft.text, "Read the code first, change nothing, and plan how to: ");
    assert!(rt.state.flight.is_none());
}

// case: an-account-shows-how-full-it-is.test.tsx:81–102 and FirstLaunch.tsx:674–691 — two marks, one real meter card, no usage rings.
// case: is the marks alone, each carrying its card; no rings
#[test]
fn home_account_marks_name_only_their_own_usage_and_open_the_real_card() {
    use locust_core::agents::{Auth, Found, Probe};
    let mut rt = scene(1215.0);
    rt.update(|s, _| {
        let found = |id: &str, name: &str| Found {
            id: id.into(), display_name: name.into(), version: Some("2.1.283".into()), installed: true, ready: true,
            status: Probe::Ready, auth: Auth::Authenticated, unsupported_note: None, through_cli: false, checking: false,
        };
        s.settings_panel.agents = Some(vec![found("codex", "Codex CLI"), found("claude", "Claude Code")]);
        let key = locust_core::agent_accounts::usage_key("claude", None);
        s.usage_readings.insert(key, "5-hour window 35% used".into());
    });
    rt.frame(0.016);
    let claude = shape(&rt, "home-agents-mark-claude");
    let codex = shape(&rt, "home-agents-mark-codex");
    assert_eq!(claude.label.as_deref(), Some("Claude Code. Ready · 2.1.283. 35% of the 5-hour window used"));
    assert_eq!(codex.label.as_deref(), Some("Codex CLI. Ready · 2.1.283"));
    for mark in [&claude, &codex] { assert_eq!(mark.border_width, 0.0, "a mark is not a usage ring"); }
    assert!(rt.find("home-agents-mark-claude-details").is_none());
    let (x, y) = rt.find("home-agents-mark-claude").unwrap();
    rt.pointer_move(x, y);
    for _ in 0..5 { rt.frame(0.04); }
    assert!(rt.find("home-agents-mark-claude-details").is_some());
    assert_eq!(shape(&rt, "usage-meter-0-figure").text.as_deref(), Some("35% used"));
    let (x, y) = rt.find("home-agents-mark-codex").unwrap();
    rt.pointer_move(x, y);
    for _ in 0..5 { rt.frame(0.04); }
    assert!(rt.find("home-agents-mark-codex-details").is_some());
    assert!(rt.find("home-agents-mark-claude-details").is_none());
    assert!(rt.find("usage-meter-0-figure").is_none(), "an account with no reading draws no meter");
}

// case: StarterList.tsx:70–86 and App.tsx:10108–10116 — an unmatched starter fills Home without selecting a teammate.
#[test]
fn an_unmatched_starter_keeps_the_message_in_the_home_box() {
    let mut rt = scene(1215.0);
    rt.update(|s, _| {
        for mate in &mut s.teammates { mate.role = "Another role".into(); }
    });
    rt.frame(0.016);
    let selected = rt.state.selected;
    press(&mut rt, "home-start-button-plan");
    assert_eq!(crate::page_shown(&rt.state), crate::pages::Page::Home);
    assert_eq!(rt.state.selected, selected);
    assert_eq!(crate::composer_mode_for(&rt.state, crate::pages::Page::Home), Some("plan"));
    assert_eq!(rt.state.draft.text, "Read the code first, change nothing, and plan how to: ");
    assert!(rt.state.flight.is_none());
}

// case: StarterList.tsx:112–152; shell.css:6503–6668,23862–23865,25588–25597; tokens.css:579,583.
// Compare the actual app's mounted row and button, not an independently assembled control.
#[test]
fn mounted_starters_keep_electrons_grid_and_control_paint() {
    for width in [740.0, 1215.0] {
        let mut state = State::default();
        home_reference_scene(&mut state);
        state.home.splash_open = false;
        state.scene_live_now_ms = Some(1_800_000_000_000);
        let mut rt = rune::Runtime::with_text(state, crate::view, (width, 2000.0), rune::Env::new(true, 1.0),
            rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
        rt.set_tab_visits_controls(true);
        for _ in 0..8 { rt.frame(0.05); }
        let sheet = include_str!("../../../desktop/src/renderer/src/shell.css");
        let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
        let rule = |selector: &str| sheet.split_once(selector).unwrap().1.split_once('}').unwrap().0;
        let px = |pair: &str| pair.trim().trim_end_matches("px").parse::<f32>().unwrap();
        let value = |rule: &str, property: &str| {
            rule.split_once(property).unwrap().1.split_once(';').unwrap().0.trim().to_owned()
        };
        let plan = shape(&rt, "starter-plan");
        let debug = shape(&rt, "starter-debug");
        let review = shape(&rt, "starter-review");
        let start = shape(&rt, "home-start-button-plan");
        let compare = shape(&rt, "starter-compare-plan");
        let l = crate::look::controls::Look::new(true);
        assert_eq!(start.radius, px(tokens.split_once("--lc-radius-control:").unwrap().1.split_once(';').unwrap().0));
        let padding = value(rule(".lc-homestart__start {"), "padding:");
        let uniform = padding.split_whitespace().next().map(px).unwrap();
        let seat = px(&value(rule(".lc-homestart__icon {"), "height:"));
        let body_px = px(tokens.split_once("--lc-text-body:").unwrap().1.split_once(';').unwrap().0);
        let leading: f32 = tokens.split_once("--lc-leading-prose:").unwrap().1.split_once(';').unwrap().0.trim().parse().unwrap();
        assert!((start.rect[3] - seat.max(body_px * leading) - uniform * 2.0).abs() < 0.6,
            "normal button must have the body's actual line box plus Electron's padding, got {:?}", start.rect);
        if width <= 760.0 {
            assert_eq!(plan.rect[0], debug.rect[0]);
            assert!(debug.rect[1] > plan.rect[1]);
        } else {
            let gap = px(tokens.split_once("--lc-space-7:").unwrap().1.split_once(';').unwrap().0);
            assert!((debug.rect[0] - plan.rect[0] - plan.rect[2] - gap).abs() < 0.6, "column-gap belongs between rows only");
            assert_eq!(review.rect[0], plan.rect[0]);
        }
        assert_eq!(compare.opacity, 0.0, "fine pointer at rest");
        let (x, y) = rt.find("home-start-button-plan").unwrap();
        rt.pointer_move(x, y);
        for _ in 0..6 { rt.frame(0.04); }
        assert_eq!(shape(&rt, "starter-compare-plan").opacity, 1.0);
        let main = shape(&rt, "home-start-button-plan");
        let wash = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("starter-main-wash") && e.path.starts_with(&format!("{}/", main.path))).unwrap();
        assert_eq!(wash.fill, l.c("hover-surface-strong"));
        assert_eq!(wash.opacity, 1.0);
        let (x, y) = rt.find("starter-compare-plan").unwrap();
        rt.pointer_move(x, y);
        for _ in 0..16 { rt.frame(0.04); }
        let compare = shape(&rt, "starter-compare-plan");
        let same_paint = |a: Color, b: Color| a.premul(1.0).into_iter()
            .zip(b.premul(1.0)).all(|(x, y)| (x - y).abs() < 0.0005);
        assert!(same_paint(compare.fill, l.c("hover-surface-strong")), "Compare hover wash: {:?}", compare.fill);
        // The hovered row's more specific rule wins over the button-only hover rule.
        assert!(same_paint(compare.border, l.c("border-card")), "Compare hover edge: {:?}", compare.border);
    }
}

#[test]
#[ignore = "Job 157 visual fixture: LOCUST_JOB157_STARTER_PNG and optional LOCUST_JOB157_STARTER_SCRIPT"]
fn render_job157_starter_list() {
    let Ok(path) = std::env::var("LOCUST_JOB157_STARTER_PNG") else { return };
    let theme = std::env::var("LOCUST_JOB157_THEME").unwrap_or_else(|_| "dark".into());
    let view = std::env::var("LOCUST_JOB157_STARTER_STATE").unwrap_or_default();
    let narrow = view == "narrow";
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS,
        families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("StarterList", (if narrow { 740.0 } else { 1215.0 }, 390.0),
            || {
                let view = std::env::var("LOCUST_JOB157_STARTER_STATE").unwrap_or_default();
                let narrow = view == "narrow";
                let issue = view.starts_with("header") || view == "held-header";
                let tight = view == "tight";
                let roles = view == "roles";
                let mut s = State::default();
                home_reference_scene(&mut s);
                s.home.fit.tight = tight;
                s.home.starter_single_column.set(narrow);
                if roles {
                    for (mate, role) in s.teammates.iter_mut().zip(["Writer", "Designer", "Editor"]) {
                        mate.role = role.to_owned();
                    }
                }
                if issue {
                    let folder = std::path::PathBuf::from("/Users/person/work");
                    s.home.folder_path = Some(folder.display().to_string());
                    s.issues.ready = Some((folder, true));
                }
                s
            },
            |state, cx| {
                let width = if state.home.starter_single_column.get() { 668.0 } else { 726.0 };
                let p = Palette::new(cx.system_dark());
                let l = crate::look::controls::Look::new(p.dark);
                let (head, list) = home_starters(state, &l);
                col().w_full().h_full().pl(20.0).pt(30.0).fill(p.bg)
                    .child(col().w(width).gap(l.t.px("space-2")).child(head).child(list))
            })
    };
    let app = rune::App::new(spec).srgb_blend(true).tab_visits_controls(true).font_smoothing(type_::SMOOTHING);
    let script = std::env::var("LOCUST_JOB157_STARTER_SCRIPT").ok();
    let mut args = vec!["--snap", &path, "--at", "0.6", "--scale", "1", "--theme", &theme];
    if let Some(script) = &script { args.extend(["--script", script]); }
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.into_iter().map(str::to_owned).collect()));
}

fn modern_starters_fixture(dark: bool, tight: bool) -> rune::Runtime<State> {
    let mut s = State::default();
    home_reference_scene(&mut s);
    s.home.fit.tight = tight;
    let folder = std::path::PathBuf::from("/Users/person/work");
    s.home.folder_path = Some(folder.display().to_string());
    s.issues.ready = Some((folder, true));
    let mut rt = rune::Runtime::with_text(s, |s, cx| {
        let l = crate::look::controls::Look::new(cx.system_dark());
        let (head, list) = home_starters(s, &l);
        col().w_full().gap(l.t.px("space-2")).child(head).child(list)
    }, (726.0, 390.0), rune::Env::new(dark, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
    rt.set_tab_visits_controls(true);
    rt.frame(0.05);
    rt
}

fn starter_wash(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    let owner = shape(rt, key);
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some("starter-main-wash")
        && e.path.starts_with(&format!("{}/", owner.path))).unwrap()
}

// case: StarterList.tsx:138–152 and shell.css:6580–6583,6610–6636,25588–25597 — actual pointer,
// keyboard and held paint. Compare is visible throughout focus-within but its ring is not.
#[test]
fn starter_main_and_compare_paint_their_own_pointer_focus_and_held_states() {
    for dark in [true, false] {
        let mut rt = modern_starters_fixture(dark, false);
        let l = crate::look::controls::Look::new(dark);
        let main = "home-start-button-plan";
        let compare = "starter-compare-plan";
        let main_wash = || l.c("hover-surface-strong");
        assert_eq!(starter_wash(&rt, main).opacity, 0.0, "clear rest");
        assert_eq!(shape(&rt, compare).opacity, 0.0, "mouse-rest Compare is invisible");
        let to = rt.find(main).unwrap();
        rt.pointer_move(to.0, to.1);
        for _ in 0..10 { rt.frame(0.03); }
        assert!(!shape(&rt, main).focused);
        assert_eq!(starter_wash(&rt, main).opacity, 1.0);
        assert_eq!(starter_wash(&rt, main).fill, main_wash());
        assert_eq!(shape(&rt, compare).border, l.c("border-card"), "sibling only gets card edge");
        rt.pointer_down(to.0, to.1);
        for _ in 0..10 { rt.frame(0.03); }
        assert_eq!(rt.painted_fill(main).unwrap().a, 0.0, "held has no extra fill");
        assert_eq!(starter_wash(&rt, main).opacity, 1.0, "held preserves hover wash");
        assert!(rt.state.draft.text.is_empty(), "press on release only");
        rt.pointer_up(725.0, 380.0);
        rt.pointer_move(725.0, 380.0);
        for _ in 0..10 { rt.frame(0.03); }
        for _ in 0..12 {
            if shape(&rt, main).focus_visible { break; }
            rt.key(rune::Key::Tab.into());
            rt.frame(0.05);
        }
        for _ in 0..10 { rt.frame(0.03); }
        assert!(shape(&rt, main).focus_visible, "main button is reachable without a pointer");
        assert_eq!(starter_wash(&rt, main).opacity, 1.0, "keyboard focus paints main wash");
        assert_eq!(shape(&rt, compare).opacity, 1.0, "focus-within reveals Compare");
        assert_eq!(shape(&rt, compare).border.a, 0.0, "focused main does not stroke Compare");
        rt.key(rune::Key::Tab.into());
        for _ in 0..10 { rt.frame(0.03); }
        assert!(shape(&rt, compare).focus_visible, "Compare itself remains a Tab stop");
        let outline = shape(&rt, "starter-compare-keyboard-edge");
        assert_eq!(outline.border, l.c("border-card"), "focus on Compare paints its card stroke");
        assert_eq!(outline.target, shape(&rt, compare).target, "the keyboard stroke traces the same outer border");
        assert_eq!(shape(&rt, compare).fill.a, 0.0, "focus-only Compare does not paint hover fill");
        let at = rt.find(compare).unwrap();
        rt.pointer_move(at.0, at.1);
        for _ in 0..10 { rt.frame(0.03); }
        rt.pointer_down(at.0, at.1);
        for _ in 0..10 { rt.frame(0.03); }
        assert_eq!(shape(&rt, compare).fill, main_wash(), "held Compare keeps its hover fill");
        assert!(rt.state.draft.text.is_empty(), "Compare also acts on release only");
    }
}

// case: StarterList.tsx:114–132 and shell.css:6503–6516,6643–6668,23862–23865 — header links are
// unfilled in all states, and tight only trims 2px from each edge of the main starter.
#[test]
fn starter_header_links_and_tight_rows_keep_electrons_padding() {
    let source = include_str!("../../../desktop/src/renderer/src/shell.css");
    let section = |name: &str| source.split_once(name).unwrap().1.split_once('}').unwrap().0;
    let parse_px = |part: &str| part.trim().trim_end_matches("px").parse::<f32>().unwrap();
    let round = |f: f32| f.round();
    let normal = parse_px(section(".lc-homestart__start {").split_once("padding:").unwrap().1.split_whitespace().next().unwrap());
    let tight = parse_px(section(".lc-empty.is-tight .lc-homestart__start {").split_once("padding-top:").unwrap().1.split(';').next().unwrap());
    let mut rt = modern_starters_fixture(true, false);
    let compact = modern_starters_fixture(true, true);
    let issue = "home-start-from-issue";
    let compare = "home-compare-models";
    let regular = shape(&rt, "home-start-button-plan");
    let small = shape(&compact, "home-start-button-plan");
    assert_eq!(round(regular.rect[3] - small.rect[3]), 2.0 * (normal - tight));
    let a = shape(&rt, issue);
    let b = shape(&rt, compare);
    assert_eq!(a.radius, 0.0);
    assert_eq!(b.radius, 0.0);
    let l = crate::look::controls::Look::new(true);
    let head_gap = parse_px(section(".lc-homestarts__head {").split_once("gap:").unwrap().1.split(';').next().unwrap());
    assert_eq!(round(b.rect[0] - (a.rect[0] + a.rect[2])), head_gap + l.t.px("space-5"));
    assert!(a.help.as_ref().unwrap().ends_with("nothing is sent until you press Send."));
    assert_eq!(rt.painted_fill(issue).unwrap().a, 0.0);
    rt.key(rune::Key::Tab.into());
    rt.frame(0.05);
    assert!(shape(&rt, issue).focus_visible);
    assert_eq!(rt.painted_fill(issue).unwrap().a, 0.0);
    let at = rt.find(issue).unwrap();
    rt.pointer_move(at.0, at.1);
    for _ in 0..10 { rt.frame(0.03); }
    assert_eq!(rt.painted_fill(issue).unwrap().a, 0.0);
    rt.pointer_down(at.0, at.1);
    for _ in 0..10 { rt.frame(0.03); }
    assert_eq!(rt.painted_fill(issue).unwrap().a, 0.0);
    assert!(!rt.state.issues.open, "hold is not activation");
}

// case: StarterList.tsx:143–152, shell.css:6610–6630,25574–25582 at 3f8b2e0b2 — focus-within
// reveals Compare, but only hovering the row or focusing Compare itself changes its ink.
#[test]
fn compare_ink_stays_muted_on_a_keyboard_revealed_row_and_changes_on_hover() {
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let token = |selector| {
        css.split_once(selector).unwrap().1.split('}').next().unwrap()
            .split_once("color: var(--lc-").unwrap().1.split(')').next().unwrap()
    };
    let muted = token(".lc-homestart__compare {");
    let highlighted = token(".lc-homestart__compare:focus-visible {");
    for dark in [true, false] {
        let mut rt = modern_starters_fixture(dark, false);
        let l = crate::look::controls::Look::new(dark);
        let main = "home-start-button-plan";
        let compare = "starter-compare-plan";
        let check_ink = |rt: &rune::Runtime<State>, wanted: &str| {
            let button = shape(rt, compare);
            let prefix = format!("{}/", button.path);
            let words = rt.elements().into_iter().find(|e| e.path.starts_with(&prefix)
                && e.text.as_deref() == Some("Compare")).unwrap();
            let [x, y, w, h] = words.rect;
            let color = l.c(wanted).premul(1.0);
            assert!(rt.instances.iter().any(|i| {
                let [ix, iy, iw, ih] = i.rect;
                ix >= x - 1.0 && iy >= y - 1.0 && ix + iw <= x + w + 1.0 && iy + ih <= y + h + 1.0
                    && iw < w - 1.0 && iw > 0.0 && ih > 0.0
                    && i.fill.iter().zip(color).all(|(actual, expected)| (*actual - expected).abs() < 0.001)
            }), "Compare words must actually paint with {wanted}");
        };
        assert_eq!(shape(&rt, compare).opacity, 0.0, "fine-pointer rest");
        for _ in 0..8 {
            if shape(&rt, main).focus_visible { break; }
            rt.key(rune::Key::Tab.into());
            rt.frame(0.05);
        }
        for _ in 0..10 { rt.frame(0.03); }
        assert!(shape(&rt, main).focus_visible);
        assert!(!shape(&rt, compare).focused);
        assert_eq!(shape(&rt, compare).opacity, 1.0, "keyboard focus reveals the sibling");
        check_ink(&rt, muted);

        let (x, y) = rt.find(main).unwrap();
        rt.pointer_move(x, y);
        for _ in 0..10 { rt.frame(0.03); }
        check_ink(&rt, highlighted);

        rt.pointer_move(725.0, 380.0);
        for _ in 0..10 { rt.frame(0.03); }
        check_ink(&rt, muted);
    }
}

// AgentMark.tsx:74–79 and shell.css:6882–6887,6930–6938: an expired
// window has the label, then a full-row reset caption, NOT a percent
// column or a fake bar. Measure the shared card after hovering Home.
#[test]
fn job235_home_expired_usage_window_keeps_the_reset_caption_in_its_full_row() {
    let mut rt=reset_card_home_window();
    let (x,y)=rt.find("home-agents-mark-claude").expect("Home's own Claude mark");
    rt.pointer_move(x,y);
    for _ in 0..8 {rt.frame(0.05);}
    assert!(rt.find("home-agents-mark-claude-details").is_some());
    let label=shape(&rt,"usage-meter-0-name");
    let meter=shape(&rt,"usage-meter-0");
    let reset=rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref().is_some_and(|t|t.starts_with("reset since"))).unwrap();
    assert!(rt.find("usage-meter-0-figure").is_none());
    assert!(rt.find("usage-meter-0-track").is_none());
    assert!((reset.rect[1]-label.rect[1]-label.rect[3]-4.0).abs()<0.6);
    assert!((reset.rect[0]-meter.rect[0]).abs()<0.6);
    assert!((reset.rect[2]-meter.rect[2]).abs()<0.6);
    assert_eq!(reset.text_color,Some(crate::look::controls::Look::new(true).c("text-secondary")));
    eprintln!("expired Home usage: label {:?}, reset {:?}, window {:?}",label.rect,reset.rect,meter.rect);
}

#[inline(never)]
fn reset_card_home_window()->Box<rune::Runtime<State>> {
    use locust_core::agents::{Auth,Found,Probe};
    let mut s=State::default();
    home_reference_scene(&mut s);
    s.demo=true;
    s.home.splash_open=false;
    s.browser.initialized=true;
    let found=|id:&str,name:&str|Found {
        id:id.into(),display_name:name.into(),version:Some("1.2.3".into()),installed:true,ready:true,
        status:Probe::Ready,auth:Auth::Authenticated,unsupported_note:None,through_cli:false,checking:false,
    };
    s.settings_panel.agents=Some(vec![found("codex","Codex CLI"),found("claude","Claude Code")]);
    s.usage_readings.insert(locust_core::agent_accounts::usage_key("claude",None),
        "weekly window 64% used · resets 2020-11-04T06:36:18.000Z · as of 2020-11-03T10:00:00.000Z".into());
    let mut rt=Box::new(rune::Runtime::with_text(s,crate::view,(1215.0,2000.0),rune::Env::new(true,1.0),
        rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    for _ in 0..20 {rt.frame(0.1);}
    rt
}
