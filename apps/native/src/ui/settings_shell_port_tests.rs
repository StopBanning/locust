//! SettingsScreen's shared frame, measured at its real mount. Rules named here are unchanged
//! from the 3dd0bca2 referee; the bundled shell.css and tokens.css supply their values.
use super::*;
use rune::{ElementInfo, Env, FontSmoothing, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const SCREENS: &str = include_str!("../../../desktop/src/renderer/src/components/Screens.tsx");
pub(super) const PAGE_HEAD: &str =
    ".lc-settings__pane .lc-settings__pagehead,\n.lc-settings__pane > :first-child > .lc-settings__heading:first-child:not(.lc-settings__heading--section)";
const SIZE: (f32, f32) = (976.0, 840.0);

fn rule(selector: &str, property: &str) -> &'static str {
    let marker = format!("\n{selector} {{");
    CSS.split(marker.as_str()).skip(1).filter_map(|after| {
        after.split_once('}')?.0.lines().map(str::trim)
            .find_map(|line| line.strip_prefix(property).and_then(|s| s.strip_prefix(':')))
    }).last().expect(property).trim().trim_end_matches(';')
}

fn px(selector: &str, property: &str) -> f32 {
    rule(selector, property).strip_suffix("px").unwrap().parse().unwrap()
}

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.2, "{actual} vs {expected}");
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn draw(s: &State, _: &mut Cx<State>) -> El {
    super::view(s, &Palette::new(s.appearance.unwrap_or(true)))
}

fn window(page: SettingsPageId, dark: bool, smoothing: FontSmoothing) -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.needs_unmount = true;
    s.settings_panel.page = Some(page);
    s.settings_panel.landed = (Some(page), None);
    s.appearance = Some(dark);
    s.home.current_version = "0.882.0".to_owned();
    s.demo = true;
    let text = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(s, draw, SIZE, Env::new(dark, 1.0), text);
    rt.set_font_smoothing(smoothing);
    rt.frame(0.0);
    rt
}

const SMOOTHING: [FontSmoothing; 2] = [FontSmoothing::On, FontSmoothing::Off];

pub(super) fn text_metrics(words: &str, selector: &str, smoothing: FontSmoothing) -> (f32, f32) {
    let size = px(selector, "font-size");
    let (weight, tracking) = if selector == ".lc-screen__meta" {
        assert_eq!(rule(selector, "letter-spacing"), "0");
        (400.0, 0.0) // body’s inherited weight
    } else {
        (rule(selector, "font-weight").parse().unwrap(),
        rule(selector, "letter-spacing").strip_suffix("em").unwrap().parse::<f32>().unwrap() * size)
    };
    let mut text = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    text.set_font_smoothing(smoothing);
    let font = rune::TextStyle { size, weight, tracking, line_height: size * type_::LEADING, ..type_::BODY };
    (text.measure(words, font, 1.0).0, size * type_::LEADING)
}


fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("cannot press {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

fn words(s: &str) -> Vec<&str> {
    s.split_ascii_whitespace().collect()
}

#[test]
fn every_settings_page_has_one_screen_header_without_close() {
    // CSS and component coverage: there is no Electron test of SettingsScreen's shared header.
    // Screens.tsx:155–161,1993–2003 and shell.css:11529–11538,25981–25986,26144–26149.
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    for dark in [true, false] {
        let l = crate::look::controls::Look::new(dark);
        for smoothing in SMOOTHING {
            let mut rt = window(SettingsPageId::App, dark, smoothing);
            for page in SETTINGS_PAGES {
                rt.update(|s, tx| {
                    s.settings_panel.page = Some(page.id);
                    tx.instant();
                });
                rt.frame(0.016);
                let head = element(&rt, "settings-header");
                let title = element(&rt, "settings-title");
                let meta = element(&rt, "settings-meta");
                let all = rt.elements();
                assert_eq!(all.iter().filter(|e| e.key.as_deref() == Some("settings-header")).count(), 1);
                assert!(!all.iter().any(|e| e.path.starts_with(&format!("{}/", head.path))
                    && (e.role == "button" || e.text.as_deref() == Some("Close"))), "{} header has no actions", page.label);
                assert_eq!(title.text.as_deref(), Some("Settings"));
                // A debug build says so, except in a made-up scene, which draws an installed build as Electron's
                // reference capture does (settings_panel::development_build).
                let suffix = if cfg!(debug_assertions) && !rt.state.demo { " · development build" } else { "" };
                assert_eq!(meta.text, Some(format!("Locust 0.882.0{suffix} · local only")));
                near(head.rect[3], px(".lc-screen__header", "height"));
                near(title.rect[0] - head.rect[0], l.t.px("space-7"));
                near(meta.rect[0] - title.rect[0] - title.rect[2], l.t.px("space-5"));
                let (width, height) = text_metrics("Settings", ".lc-screen__title", smoothing);
                near(title.rect[2], width);
                near(title.rect[3], height);
                let border = words(rule(".lc-screen__header", "border-bottom"))[0]
                    .trim_end_matches("px").parse::<f32>().unwrap();
                near(title.rect[1] - head.rect[1] + height / 2.0, (head.rect[3] - border) / 2.0);
                assert_eq!(head.border_width, border);
                assert_eq!(head.border, l.c("border-hairline"));
                let (width, height) = text_metrics(meta.text.as_deref().unwrap(), ".lc-screen__meta", smoothing);
                near(meta.rect[2], width);
                near(meta.rect[3], height);
                assert_eq!(head.fill, l.c("bg-chrome"));
                assert_eq!(meta.text_color, Some(l.c("text-muted")));
            }
        }
    }
}

// case: keeps its controls off its scrollbar
#[test]
fn keeps_its_controls_off_its_scrollbar() {
    // main/settings-controls-keep-off-the-scrollbar.test.ts:19–22, shell.css:5908–5924,6029–6036,18082–18085.
    // The actual nav and pane share only the flex row. Neither a section nor the search eats the lane.
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    for dark in [true, false] {
        let l = crate::look::controls::Look::new(dark);
        for smoothing in SMOOTHING {
            for (page, first) in [(SettingsPageId::App, "General"), (SettingsPageId::Connectors, "Connectors")] {
                let mut rt = window(page, dark, smoothing);
                rt.set_viewport((SIZE.0, 260.0), 1.0);
                rt.frame(0.016);
                let nav = element(&rt, "settings-nav");
                let search = element(&rt, "settings-search");
                let pane = element(&rt, "settings-pane");
                let head = element(&rt, "settings-header");
                let heading = element(&rt, "settings-page-heading-box");
                let lane = px("::-webkit-scrollbar", "width");
                let right = l.t.px("space-6");
                assert_eq!(rule(".lc-settings__pane", "padding-right"), "var(--lc-space-6)");
                near(nav.rect[2], px(".lc-settings__nav", "width"));
                near(nav.rect[0] - head.rect[0], l.t.px("space-7"));
                let pad = words(rule(".lc-settings", "padding"))[0].trim_end_matches("px").parse::<f32>().unwrap();
                near(nav.rect[1] - head.rect[1] - head.rect[3], pad);
                assert_eq!(search.role, "searchbox");
                assert_eq!(search.label.as_deref(), Some("Search settings"));
                near(search.rect[0], nav.rect[0]);
                near(search.rect[1], nav.rect[1]);
                near(search.rect[2], nav.rect[2] - lane);
                let padding = words(rule(".lc-settings__search", "padding"))[0]
                    .trim_end_matches("px").parse::<f32>().unwrap();
                let border = words(rule(".lc-settings__search", "border"))[0]
                    .trim_end_matches("px").parse::<f32>().unwrap();
                near(search.rect[3], type_::BODY.size * type_::LEADING + 2.0 * (padding + border));
                near(pane.rect[0] - nav.rect[0] - nav.rect[2], l.t.px("space-7"));
                near(heading.rect[2], pane.rect[2] - lane - right);
                assert!(heading.path.starts_with(&format!("{}/", pane.path)));
                assert_eq!(element(&rt, "settings-page-heading").text.as_deref(), Some(first));
                rt.set_viewport((SIZE.0, 4000.0), 1.0);
                rt.frame(0.016);
                near(element(&rt, "settings-search").rect[2], nav.rect[2]);
                near(element(&rt, "settings-page-heading-box").rect[2], pane.rect[2] - right);
            }
        }
    }
}

#[test]
fn only_electrons_seven_page_leads_use_the_shared_page_heading() {
    // Screens.tsx:2063–2065 and shell.css:25709–25716; no Electron test measures this heading.
    let condition = SCREENS.lines().find(|l| l.contains("shownPage === 'app' || shownPage === 'teammates'")).unwrap();
    let leads: Vec<_> = condition.split('\'').skip(1).step_by(2).collect();
    assert_eq!(leads, ["app", "teammates", "appearance", "chat", "memory", "connectors", "whatsnew"]);
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    for dark in [true, false] {
        for smoothing in SMOOTHING {
            let mut rt = window(SettingsPageId::App, dark, smoothing);
            for page in SETTINGS_PAGES {
                rt.update(|s, tx| {
                    s.settings_panel.page = Some(page.id);
                    tx.instant();
                });
                rt.frame(0.016);
                let all = rt.elements();
                let title = all.iter().find(|e| !e.exiting && matches!(e.key.as_deref(),
                    Some("settings-page-heading" | "settings-appearance-title")));
                assert_eq!(title.is_some(), leads.contains(&page.id.as_str()), "{}", page.label);
                if let Some(title) = title {
                    let pane = element(&rt, "settings-pane");
                    assert_eq!(title.text.as_deref(), Some(page.label));
                    assert_eq!(title.role, "paragraph");
                    near(title.rect[1] - pane.rect[1], 2.0);
                    let (width, height) = text_metrics(page.label, PAGE_HEAD, smoothing);
                    near(title.rect[2], width);
                    near(title.rect[3], height);
                }
            }
        }
    }
}

#[test]
fn choosing_a_page_through_its_actual_nav_button_changes_the_pane_and_selection() {
    // Screens.tsx:2025–2029, shell.css:5984–5988. No separate geometry test on Electron.
    for dark in [true, false] {
        let l = crate::look::controls::Look::new(dark);
        for smoothing in SMOOTHING {
            let mut rt = window(SettingsPageId::App, dark, smoothing);
            assert_eq!(element(&rt, "settings-nav-app").fill, l.c("bg-selected"));
            press(&mut rt, "settings-nav-connectors");
            for _ in 0..120 { rt.frame(0.016); }
            assert_eq!(element(&rt, "settings-nav-connectors").fill, l.c("bg-selected"));
            assert_ne!(element(&rt, "settings-nav-app").fill, l.c("bg-selected"));
            assert_eq!(element(&rt, "settings-page-heading").text.as_deref(), Some("Connectors"));
        }
    }
}

#[test]
fn nav_hover_keeps_the_current_tint_and_only_raises_another_page() {
    // Electron's selected rule follows the same-specificity hover rule: shell.css:5957–5959,5984–5988.
    for dark in [true, false] {
        let l = crate::look::controls::Look::new(dark);
        for smoothing in SMOOTHING {
            let mut rt = window(SettingsPageId::App, dark, smoothing);
            for (key, token) in [("settings-nav-app", "bg-selected"), ("settings-nav-chat", "bg-raised-2")] {
                let (x, y) = rt.find(key).unwrap();
                rt.pointer_move(x, y);
                for _ in 0..120 { rt.frame(0.016); }
                assert_eq!(rt.painted_fill(key), Some(l.c(token)));
            }
        }
    }
}

#[test]
fn no_search_results_preserve_the_frame_and_draw_one_nav_note() {
    // Screens.tsx:2003–2015,2050–2051 and shell.css:12872–12876.
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    for dark in [true, false] {
        let l = crate::look::controls::Look::new(dark);
        for smoothing in SMOOTHING {
            let mut rt = window(SettingsPageId::App, dark, smoothing);
            press(&mut rt, "settings-search");
            rt.paste("not anywhere in settings zzqx");
            rt.frame(0.016);
            let search = element(&rt, "settings-search");
            let note = element(&rt, "settings-search-empty");
            assert_eq!(note.text.as_deref(), Some("Nothing matches. The pages are still here; clear the search to see them."));
            assert_eq!(note.text_color, Some(l.c("text-secondary")));
            // Search's 8px margin, navigation's gap and the UA paragraph block margin precede the note.
            near(note.rect[1] - search.rect[1] - search.rect[3],
                 l.t.px("space-4") + l.t.px("space-2") + 13.0);
            assert!(rt.find("settings-header").is_some());
            assert!(rt.find("settings-pane").is_some());
            assert!(!rt.elements().iter().any(|e| matches!(e.key.as_deref(),
                Some("settings-page-heading" | "settings-nav-app"))));
        }
    }
}

#[test]
fn escape_unmounts_local_account_chat_and_acp_forms_without_waiting_for_a_reopen() {
    // App.tsx:9761 mounts SettingsScreen only while Settings is the chosen screen. Native keeps Escape (main.rs:2043).
    // The ACP field is filled through its real input; the other fixtures contain no actual credential or account.
    let mut rt = window(SettingsPageId::Runtimes, true, FontSmoothing::Off);
    rt.update(|_, tx| tx.scroll_into_view("acp-agent-name"));
    for _ in 0..30 { rt.frame(0.016); }
    press(&mut rt, "acp-agent-name");
    rt.paste("Draft ACP");
    rt.frame(0.016);
    assert_eq!(element(&rt, "acp-agent-name").text.as_deref(), Some("Draft ACP"));
    rt.update(|s, _| {
        s.settings_panel.folds.toggle("acp-agents");
        s.agent_accounts.form_mut(locust_core::agent_accounts::Agent::Claude).adding = true;
        s.chat_apps.discord_open = true;
    });
    rt.update(|s, tx| {
        assert!(crate::on_key(s, &KeyEvent::from(Key::Escape), tx));
        assert!(!crate::pages::is(s, crate::pages::Page::Settings));
        assert!(super::sync_code_font(s, tx), "the next window tick unmounts Settings");
    });
    rt.frame(0.016);
    assert!(!rt.state.agent_accounts.form(locust_core::agent_accounts::Agent::Claude).adding);
    assert!(!rt.state.chat_apps.discord_open);
    assert!(!rt.state.settings_panel.folds.is_open("acp-agents"));
    assert_ne!(element(&rt, "acp-agent-name").text.as_deref(), Some("Draft ACP"));
}



#[test]
fn escape_cleans_a_hidden_draft_even_when_the_search_has_no_page() {
    let mut rt = window(SettingsPageId::Appearance, true, FontSmoothing::Off);
    // A local chat edit can outlive a page switch; this placeholder fixture is not a key.
    rt.update(|s, _| {
        s.chat_apps.discord_open = true;
        s.chat_apps.discord_token.replace_text("unfinished local draft");
    });
    press(&mut rt, "settings-search");
    rt.paste("not anywhere in settings zzqx");
    rt.frame(0.016);
    assert_eq!(rt.state.settings_panel.landed, (None, None));
    assert!(!rt.state.chat_apps.discord_token.text.is_empty(), "the now-hidden edit remains until unmount");
    rt.update(|s, tx| {
        assert!(crate::on_key(s, &KeyEvent::from(Key::Escape), tx));
        assert!(super::sync_code_font(s, tx), "the next window tick must still unmount Settings");
        assert!(!super::sync_code_font(s, tx), "unmount happens once");
    });
    assert!(!rt.state.chat_apps.discord_open);
    assert!(rt.state.chat_apps.discord_token.text.is_empty());
}

fn mounted_words(rt: &Runtime<State>, words: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(words))
        .unwrap_or_else(|| panic!("missing text {words:?}"))
}

fn first_section_margin(index: usize) -> f32 {
    rule(PAGE_HEAD, "margin").split_whitespace().nth(index).unwrap()
        .trim_end_matches("px").parse().unwrap()
}

fn first_section_more(rt: &Runtime<State>, key: &str, heading: &ElementInfo) -> ElementInfo {
    let summary = element(rt, key);
    assert_eq!(summary.label.as_deref(), Some("How it works"));
    near(summary.target[0], heading.target[0]);
    near(summary.target[3], px(".lc-settings__pane .lc-settings__more > summary", "font-size") * type_::LEADING);
    summary
}

fn first_section_title(rt: &Runtime<State>, words: &str, dark: bool) -> ElementInfo {
    let l = crate::look::controls::Look::new(dark);
    let pane = element(rt, "settings-pane");
    // Screens.tsx:2563–2566: the heading inside the Models pane, not its
    // identical label inside the separate Settings navigation.
    let heading = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(words)
        && e.path.starts_with(&format!("{}/", pane.path))).expect("the pane's first section heading");
    let (width, height) = text_metrics(words, PAGE_HEAD, FontSmoothing::On);
    assert_eq!(heading.role, "heading");
    near(heading.target[0], pane.target[0]);
    near(heading.target[1] - pane.target[1], first_section_margin(0));
    near(heading.target[2], width);
    near(heading.target[3], height);
    assert_eq!(heading.text_color, Some(l.c("text-primary")));
    heading
}

#[test]
fn job180_ai_agents_title_and_more_lead_the_installed_rows() {
    // Screens.tsx:2336–2372,1395–1400; shell.css:25696–25711,25730–25740.
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    for dark in [false, true] {
        let mut rt = window(SettingsPageId::Runtimes, dark, FontSmoothing::On);
        rt.update(|s, tx| {
            crate::agents_section::scene(s);
            s.appearance = Some(dark);
            s.settings_panel.landed = (Some(SettingsPageId::Runtimes), None);
            tx.instant();
        });
        rt.frame(0.016);
        let heading = first_section_title(&rt, "AI agents & accounts", dark);
        let remote = element(&rt, "remote-control");
        assert!(heading.target[1] + heading.target[3] < remote.target[1]);
        let lede = element(&rt, "agents-lede");
        assert!(lede.text.as_deref().unwrap().ends_with("Claude Code and Codex can also use accounts you add here."));
        let more = first_section_more(&rt, "how-it-works-agents", &heading);
        assert!(lede.target[1] + lede.target[3] <= more.target[1]);
        let list=element(&rt, "agents-settings-list");
        let gap=list.target[1]-more.target[1]-more.target[3];
        assert!(gap>=6.0, "the disclosure is clear of the following card: {gap}");
        let check=element(&rt,"agents-check-again");
        assert!(check.target[1]-(list.target[1]+list.target[3])>=6.0, "Check again is clear of the card");
        press(&mut rt, "how-it-works-agents");
        let detail = element(&rt, "how-it-works-agents-text");
        assert!(detail.target[1] + detail.target[3] <= element(&rt, "agents-settings-list").target[1]);
    }
}

#[test]
fn job180_own_models_title_lede_and_more_lead_the_empty_form() {
    // Screens.tsx:2563–2585,1395–1400; shell.css:25696–25711,25730–25740.
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    for dark in [false, true] {
        let mut rt = window(SettingsPageId::Models, dark, FontSmoothing::On);
        let heading = first_section_title(&rt, "Your own models", dark);
        let lede = mounted_words(&rt,
            "A model your company runs, or one on this machine, in every teammate’s model list under its own name.");
        let l = crate::look::controls::Look::new(dark);
        assert_eq!(lede.text_color, Some(l.c("text-secondary")));
        near(lede.target[1] - heading.target[1] - heading.target[3], first_section_margin(2));
        let more = first_section_more(&rt, "how-it-works-own-models", &heading);
        assert!(lede.target[1] + lede.target[3] <= more.target[1]);
        assert!(more.target[1] + more.target[3] <= element(&rt, "own-model-form").target[1]);
        let marker = "settings-own-models-more-marker";
        let angle = |rt: &Runtime<State>| rt.presented_pose(marker).unwrap().rotation();
        assert_eq!(angle(&rt), 0.0);
        let transition = rule(".lc-settings__more > summary::before", "transition");
        let milliseconds: f64 = transition.strip_prefix("transform ").unwrap()
            .strip_suffix("ms ease").unwrap().parse().unwrap();
        press(&mut rt, "how-it-works-own-models");
        rt.frame(milliseconds / 2000.0);
        let quarter = std::f32::consts::FRAC_PI_2;
        assert!(angle(&rt) > 0.0 && angle(&rt) < quarter);
        for _ in 0..2 { rt.frame(milliseconds / 2000.0); }
        near(angle(&rt), quarter);
        let detail = element(&rt, "how-it-works-own-models-text");
        assert!(detail.target[1] + detail.target[3] <= element(&rt, "own-model-form").target[1]);
    }
}

#[test]
fn connector_boxes_keep_the_late_css_section_margin_at_both_widths() {
    let selector = ".lc-settings__pane .lc-settings__section,\n.lc-settings__pane .lc-settings__section--line";
    let margin: f32 = rule(selector, "margin").strip_prefix("0 0 ").unwrap()
        .strip_suffix("px").unwrap().parse().unwrap();
    for width in [976.0, 640.0] {
        let mut rt = window(SettingsPageId::Connectors, true, FontSmoothing::Off);
        rt.set_viewport((width, 1500.0), 1.0);
        for _ in 0..12 { rt.frame(0.05); }
        let boxes = ["settings-section-github", "settings-connectors-box", "settings-section-add-a-connector"]
            .map(|key| element(&rt, key).rect);
        for pair in boxes.windows(2) {
            near(pair[1][1] - pair[0][1] - pair[0][3], margin);
        }
    }
}

#[test]
fn general_and_appearance_fit_with_the_full_sidebar_at_minimum_window_width() {
    let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
    let token = |name: &str| -> f32 {
        tokens.split_once(name).unwrap().1.split_once("px;").unwrap().0.trim().parse().unwrap()
    };
    let outer_sidebar = token("--lc-sidebar-width:");
    let width = locust_core::window_bounds::MIN_WINDOW_WIDTH as f32 - outer_sidebar;
    for (page, pairs) in [
        (SettingsPageId::App, [
            ("settings-updates-box", "settings-update-check"),
            ("settings-updates-box", "settings-update-install"),
        ]),
        (SettingsPageId::Appearance, [
            ("settings-theme", "settings-reply-size"),
            ("settings-line-boot-screen", "settings-boot-screen"),
        ]),
    ] {
        let mut rt = window(page, true, FontSmoothing::Off);
        rt.update(|s, _| {
            s.settings_panel.update.phase = locust_core::updates::AppUpdatePhase::Ready;
            s.settings_panel.update.available_version = Some("1.2.3".into());
        });
        rt.set_viewport((width, 3500.0), 1.0);
        for _ in 0..12 { rt.frame(0.05); }
        let nav = element(&rt, "settings-nav");
        let pane = element(&rt, "settings-pane");
        near(nav.rect[2], px(".lc-settings__nav", "width"));
        near(pane.rect[0] - nav.rect[0] - nav.rect[2], token("--lc-space-7:"));
        for (card, control) in pairs {
            let card = element(&rt, card).rect;
            let control = element(&rt, control).rect;
            assert!(control[0] >= card[0] + 15.75);
            assert!(control[0] + control[2] <= card[0] + card[2] - 15.75);
        }
        if page == SettingsPageId::App {
            let row = element(&rt, "settings-update-control-row").rect;
            let status = element(&rt, "settings-update-line").rect;
            let check = element(&rt, "settings-update-check").rect;
            let install = element(&rt, "settings-update-install").rect;
            // The wrapped status and the buttons may share a line only when
            // their combined widths and both CSS gaps fit that line.
            let gap = token("--lc-space-3:");
            let mut lines: Vec<(f32, f32, f32)> = vec![];
            for part in [status, check, install] {
                let (top, bottom) = (part[1], part[1] + part[3]);
                match lines.last_mut().filter(|line| top < line.1 && bottom > line.0) {
                    Some(line) => *line = (line.0.min(top), line.1.max(bottom), line.2 + gap + part[2]),
                    None => lines.push((top, bottom, part[2])),
                }
            }
            assert!(lines.iter().all(|line| line.2 <= row[2] + 0.25), "{lines:?} in {row:?}");
        }
    }
}

#[test]
fn the_default_general_sections_keep_their_controls_inside_the_pane_at_minimum_width() {
    let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
    let sidebar = tokens.split_once("--lc-sidebar-width:").unwrap().1
        .split_once("px;").unwrap().0.trim().parse::<f32>().unwrap();
    let sections = [
        "settings-section-let-your-other-ai-apps-use-locust", "settings-section-your-account",
        "settings-section-your-phone", "settings-section-chat-apps", "settings-section-voice-typing",
        "settings-section-scout-keeps-watch", "settings-section-startup", "settings-section-updates",
        "settings-section-report-a-problem", "settings-section-help",
    ];
    let width = locust_core::window_bounds::MIN_WINDOW_WIDTH as f32 - sidebar;
    let mut rt = window(SettingsPageId::App, true, FontSmoothing::On);
    rt.set_viewport((width, 3500.0), 1.0);
    for _ in 0..12 { rt.frame(0.05); }
    let pane = element(&rt, "settings-pane");
    let nodes = rt.elements();
    let mut previous_end = pane.rect[1];
    for key in sections {
        let section = element(&rt, key);
        assert!(section.rect[1] >= previous_end - 0.25, "{key} overlaps the preceding section");
        previous_end = section.rect[1] + section.rect[3];
        let prefix = format!("{}/", section.path);
        for control in nodes.iter().filter(|e| !e.exiting && e.path.starts_with(&prefix)
            && e.focusable && e.rect[2] > 0.0) {
            assert!(control.rect[0] >= section.rect[0] - 0.25, "{key} clips {:?}", control.key);
            assert!(control.rect[0] + control.rect[2] <= section.rect[0] + section.rect[2] + 0.25,
                "{key} clips {:?}", control.key);
        }
    }
}

#[test]
fn job232_short_workspace_uses_the_same_card_measure_as_the_other_pane(){
    let mut rt=Box::new(window(SettingsPageId::Workspace,true,FontSmoothing::Off));
    rt.update(|s,tx|{crate::settings_reference_scenes::workspace(s);s.settings_panel.landed=(Some(SettingsPageId::Workspace),None);tx.instant();});
    rt.frame(0.016);
    let work=element(&rt,"settings-project-card").rect;
    rt.update(|s,tx|{crate::settings_reference_scenes::agents(s);s.settings_panel.landed=(Some(SettingsPageId::Runtimes),None);tx.instant();});
    rt.frame(0.016);
    let agents=element(&rt,"agents-settings-list").rect;
    near(work[0],agents[0]);
    near(work[2],agents[2]);
}

// Screens.tsx:2005 `type="search"`: Chromium draws a × at the end of a search that has text, whether or not anything
// matches; a press or Escape empties it and leaves the cursor in it.
#[test]
fn the_settings_search_is_emptied_by_its_own_cross_and_by_escape() {
    for (dark, words) in [(true, "zzqx"), (false, "theme")] {
        let mut rt = window(SettingsPageId::App, dark, FontSmoothing::On);
        let empty = element(&rt, "settings-search").rect;
        press(&mut rt, "settings-search");
        assert!(rt.find("settings-search-clear").is_none(), "nothing to clear yet");
        for by_escape in [false, true] {
            rt.paste(words);
            rt.frame(0.05);
            let (field, cross) = (element(&rt, "settings-search"), element(&rt, "settings-search-clear"));
            assert_eq!(field.rect, empty, "the × moves nothing");
            assert_eq!((cross.role, cross.label.as_deref()), ("button", Some("Clear search")));
            assert!(cross.rect[0] > empty[0] + empty[2] - 34.0 && cross.rect[0] + cross.rect[2] < empty[0] + empty[2]);
            let shown = SETTINGS_PAGES.iter().filter(|e| rt.find(&format!("settings-nav-{}", e.id.as_str())).is_some()).count();
            assert!(shown < SETTINGS_PAGES.len(), "the search narrowed the pages");
            if by_escape { rt.key(KeyEvent::from(Key::Escape)); } else { press(&mut rt, "settings-search-clear"); }
            rt.frame(0.05);
            let field = element(&rt, "settings-search");
            assert!(field.focused && rt.state.settings_panel.search.text.is_empty(), "empty, with the cursor in it");
            assert!(rt.find("settings-search-clear").is_none());
            for entry in SETTINGS_PAGES {
                assert!(rt.find(&format!("settings-nav-{}", entry.id.as_str())).is_some(), "{:?} is back", entry.id);
            }
            assert_eq!(shown_page(&rt.state), Some(SettingsPageId::App));
        }
        rt.key(KeyEvent::from(Key::Escape));
        rt.frame(0.05);
        assert!(!element(&rt, "settings-search").focused, "with nothing in it, Escape takes the cursor out");
        assert!(crate::pages::is(&rt.state, crate::pages::Page::Settings), "and stays in Settings");
    }
}
