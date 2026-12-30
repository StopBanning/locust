//! Measured Settings layout; Electron's tests don't measure the rows' boxes.
use super::*;

#[test]
fn the_account_rows_inherit_the_css_leading_and_keep_buttons_inside_their_borders() {
    // AgentAccountsSettings.tsx:60–86; shell.css:24–29,686–696,24732–24770.
    // Electron measured 60.828125 for a one-line-account row including its lower hairline.
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::Off, rune::FontSmoothing::On] {
            let (mut fixture, host, _, _) = super::account_runtime_mount_tests::fixture();
            let mut s = std::mem::take(&mut fixture.state);
            s.appearance = Some(dark);
            let account = host.add("claude", "Studio").unwrap();
            reload(&mut s);
            let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
            let mut text = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
            text.set_font_smoothing(smoothing);
            let mut window = rune::Runtime::with_text(s, |s, cx| crate::settings_panel::view(s, &Palette::new(cx.system_dark())),
                (976.0, 1800.0), rune::Env::new(dark, 1.0), text);
            window.frame(0.0);
            let nodes = window.elements();
            let get = |key: &str| nodes.iter().find(|n| n.key.as_deref() == Some(key)).unwrap();
            let short = &account.id[8..16];
            let row = get(&format!("account-{short}"));
            let line = get(&format!("account-rule-{short}"));
            let btn = get(&format!("account-rename-{short}"));
            let index = nodes.iter().position(|n| n.key == btn.key).unwrap();
            let label = nodes.iter().find(|n| n.parent == Some(index) && n.text.as_deref() == Some("Rename")).unwrap();
            let outer = &nodes[row.parent.unwrap()]; // The native padding is on the account's outer column.
            assert!((outer.rect[3] + line.rect[3] - 60.828125).abs() < 0.08, "{outer:?}");
            assert_eq!(line.rect[3], 1.0);
            assert_eq!(btn.rect[3], 28.0);
            assert!((label.rect[0] - btn.rect[0] - 9.0).abs() < 0.05, "{btn:?} {label:?}");
            assert!((btn.rect[2] - label.rect[2] - 18.0).abs() < 0.05, "{btn:?} {label:?}");
        }
    }
}

// case: AgentAccountsSettings.tsx:68–72,97–104; shell.css:10846–10862,24740–24744,24770–24780.
#[test]
fn the_activated_account_field_paints_the_focus_edge_glow_and_muted_add_note() {
    use super::account_runtime_mount_tests::{fixture, held_press};

    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let focused = css.split_once(".lc-input:focus-visible {").unwrap().1.split_once('}').unwrap().0;
    assert!(focused.contains("border-color: var(--lc-focus-edge)"));
    assert!(focused.contains("box-shadow: 0 0 0 3px var(--lc-focus-glow)"));
    assert!(css.contains("width: 200px;\n  height: 28px;"));
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::Off, rune::FontSmoothing::On] {
            let (mut fixture, _, _, _) = fixture();
            let mut s = std::mem::take(&mut fixture.state);
            s.appearance = Some(dark);
            let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
            let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
            fonts.set_font_smoothing(smoothing);
            let mut rt = rune::Runtime::with_text(s, |s, cx| crate::settings_panel::view(s, &Palette::new(cx.system_dark())),
                (1215.0, 1800.0), rune::Env::new(dark, 1.0), fonts);
            rt.frame(0.0);
            held_press(&mut rt, "account-add-another-claude", |_| {});
            rt.update(|_, tx| tx.scroll_into_view("account-name"));
            for _ in 0..12 { rt.frame(0.02); }
            let l = crate::look::controls::Look::new(dark);
            let nodes = rt.elements();
            let field = nodes.iter().find(|n| n.key.as_deref() == Some("account-name")).expect("in-place name field");
            assert!(field.focused);
            assert!(field.visible[2] > 0.0 && field.visible[3] > 0.0, "field must be painted: {field:?}");
            assert_eq!([field.rect[2], field.rect[3]], [200.0, 28.0]);
            for (width, token) in [(1.0, "focus-edge"), (3.0, "focus-glow")] {
                // The form's entering opacity multiplies both outlines in the paint instance.
                let color = l.c(token).premul(field.opacity);
                assert!(rt.instances.iter().any(|i| {
                    i.fill == [0.0; 4] && i.params[0] == width
                        && i.border.iter().zip(color).all(|(a, b)| (*a - b).abs() < 0.002)
                        && (i.rect[0] - field.rect[0]).abs() <= 3.0
                        && (i.rect[1] - field.rect[1]).abs() <= 4.0
                }), "{token} is painted around the focused account field in dark={dark}");
            }
            let note = nodes.iter().find(|n| n.key.as_deref() == Some("account-add-note")).expect("add note is drawn");
            assert_eq!(note.text_color, Some(l.c("text-muted")), "add note takes the account-state ink");
        }
    }
}

// case: AgentAccountsSettings.tsx:85–92 and shell.css:24788–24798,25731–25736.
#[test]
fn the_account_home_under_the_removal_question_fits_the_mono_note_measure() {
    use super::account_runtime_mount_tests::{fixture, held_press};

    // The app draws with its own families: measure the 58ch cap with the same ones the window used.
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let (mut rt, service, _, _) = fixture();
    let account = service.add("claude", "Studio").unwrap();
    rt.update(|s, _| reload(s));
    rt.frame(0.02);
    held_press(&mut rt, &format!("account-remove-{}", &account.id[8..16]), |_| {});
    assert_eq!(rt.state.agent_accounts.form(Agent::Claude).removing.as_ref(), Some(&account),
        "the on-screen Remove button opens the confirmation");
    let nodes = rt.elements();
    let get = |key| nodes.iter().find(|n| n.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"));
    let home = get("account-remove-home");
    let confirm = get("account-remove-confirm");
    assert_eq!(home.text.as_deref(), service.home_for(&account.id).to_str());
    assert_eq!(nodes[home.parent.unwrap()].key, confirm.key);
    let style = rune::TextStyle {
        size: 12.0, line_height: 12.0 * 1.42, ..type_::BODY.mono()
    };
    let lines = (home.rect[3] / style.line_height).round();
    assert!(lines >= 1.0 && (home.rect[3] - lines * style.line_height).abs() < 0.02,
        "Settings note line height through every line of the home path: {home:?}");
    assert!(home.rect[2] <= 58.0 * rune::text::advance("0", style) + 0.01, "58ch cap: {home:?}");
}

// case: AgentAccountsSettings.tsx:94 and shell.css:24758–24760 — the existing UsageMeters take a full row.
#[test]
fn only_the_matching_accounts_usage_is_given_a_full_line_before_the_rule() {
    use super::account_runtime_mount_tests::fixture;

    let (mut rt, service, _, _) = fixture();
    let reported = service.add("codex", "Studio").unwrap();
    let other = service.add("codex", "Personal").unwrap();
    rt.update(|s, _| {
        reload(s);
        s.usage_readings.insert(
            locust_core::agent_accounts::usage_key("codex", Some(&reported.id)),
            "weekly window 64% used · 5-hour window 15% left".into(),
        );
    });
    rt.frame(0.0);
    let nodes = rt.elements();
    let get = |key: &str| nodes.iter().find(|n| !n.exiting && n.key.as_deref() == Some(key));
    let short = &reported.id[8..16];
    let row = get(&format!("account-{short}")).expect("account still present");
    let band = get(&format!("account-usage-{short}")).expect("the existing usage meters are mounted");
    let rule = get(&format!("account-rule-{short}")).expect("row rule");
    assert_eq!(band.rect[2], row.rect[2], "usage must take a full account line");
    assert!(band.rect[1] >= row.rect[1] + row.rect[3]);
    assert!(band.rect[1] + band.rect[3] <= rule.rect[1]);
    let index = nodes.iter().position(|e| e.path == band.path).unwrap();
    assert!(nodes.iter().any(|e| e.parent == Some(index) && e.key.as_deref() == Some("usage-meters")));
    assert!(get(&format!("account-usage-{}", &other.id[8..16])).is_none(), "no reading, no usage row");
}

const METER_ACCOUNT_ID: &str = "account_1234567890abcdef1234567890abcdef";
const METER_READING: &str = "5-hour window 35% used · weekly window 86% used · monthly window 100% used · previous window 75% used · resets 2021-12-17T12:00:00.000Z · as of 2021-12-17T14:05:00.000Z";
const METER_NOW: &str = "2021-12-17T14:20:00.000Z";

fn meter_fixture() -> State {
    let mut s = State::default();
    crate::agents_section::scene(&mut s);
    s.settings_panel.agents.as_mut().unwrap().retain(|f| f.id == "codex");
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Runtimes);
    s.scene_live_now_ms = Some(chrono::DateTime::parse_from_rfc3339(METER_NOW).unwrap().timestamp_millis());
    let root = std::env::temp_dir().join(format!("locust-named-meter-{}", std::process::id()));
    s.agent_accounts.fixture_accounts = Some(Arc::new(Accounts::new(
        &root, Arc::new(|_, _, _, _| panic!("a meter never launches sign-in")),
        Box::new(|| None), Box::new(|_, _| false),
    )));
    s.agent_accounts.accounts = vec![Account {
        id: METER_ACCOUNT_ID.into(), agent: Agent::Codex, name: "Studio".into(), state: AccountState::Ready,
    }];
    s.usage_readings.insert(format!("codex:{METER_ACCOUNT_ID}"), METER_READING.into());
    s
}

fn mounted_settings(s: &State, cx: &mut Cx<State>) -> El {
    crate::settings_panel::view(s, &Palette::new(cx.system_dark()))
}

// case: AgentAccountsSettings.tsx:94 and Screens.tsx:2407–2411 mount UsageMeters.tsx:16–44;
// shell.css:24563–24634 and tokens.css:565 give the grid, track, typography, and inks.
#[test]
fn named_account_uses_the_regular_meter_grid_and_all_four_window_states() {
    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
    const COMPONENT: &str = include_str!("../../../desktop/src/renderer/src/components/UsageMeters.tsx");

    fn css_rule<'a>(css: &'a str, selector: &str) -> &'a str {
        css.split_once(&format!("{selector} {{")).unwrap().1.split_once('}').unwrap().0
    }
    fn px(css: &str, property: &str) -> f32 {
        css.split_once(&format!("{property}: ")).unwrap().1.split_once("px").unwrap().0.parse().unwrap()
    }
    fn ink<'a>(css: &'a str, property: &str) -> &'a str {
        css.split_once(&format!("{property}: var(--lc-")).unwrap().1.split_once(')').unwrap().0
    }
    fn by_key<'a>(els: &'a [rune::ElementInfo], key: &str, within: &str) -> Option<&'a rune::ElementInfo> {
        els.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key) && e.path.starts_with(within))
    }
    fn near(actual: f32, expect: f32) {
        assert!((actual - expect).abs() < 0.1, "expected {expect}, drew {actual}");
    }

    let bar_css = css_rule(CSS, ".lc-meter__bar");
    let figure_css = css_rule(CSS, ".lc-meter__figure");
    assert!(figure_css.contains("var(--lc-font-mono)") && figure_css.contains("tabular-nums"));
    let track_w = px(bar_css, "width");
    let track_h = px(bar_css, "height");
    let track_r = px(bar_css, "border-radius");
    let figure_size = px(TOKENS, "--lc-text-mono-caption");
    let grid = css_rule(CSS, ".lc-meters");
    let (row_gap, col_gap) = grid.split_once("gap: ").unwrap().1.split_once("px ").unwrap();
    let row_gap: f32 = row_gap.parse().unwrap();
    let col_gap: f32 = col_gap.split_once("px").unwrap().0.parse().unwrap();
    let reset_words = COMPONENT.split_once("className=\"lc-meter__figure\">").unwrap().1.split_once('<').unwrap().0;
    let as_of_prefix = COMPONENT.split_once("className=\"lc-meters__read\">").unwrap().1.split_once('{').unwrap().0;
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);

    for dark in [true, false] {
        let mut s = meter_fixture();
        s.appearance = Some(dark);
        s.usage_readings.insert("codex".into(), METER_READING.into());
        let mut rt = rune::Runtime::with_text(s, mounted_settings, (976.0, 1800.0), rune::Env::new(dark, 1.0),
            rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
        rt.frame(0.0);
        let els = rt.elements();
        let band = by_key(&els, "account-usage-12345678", "").expect("the named Codex account owns its meter");
        let account = by_key(&els, "usage-meters", &band.path).expect("mounted account meter");
        let regular = by_key(&els, "agents-inline-usage-codex", "").expect("mounted regular sign-in meter");
        let old_or_grid = |suffix: &str| {
            by_key(&els, &format!("settings-meter-{suffix}"), &account.path)
                .or_else(|| by_key(&els, &format!("usage-meter-{suffix}"), &account.path))
                .unwrap_or_else(|| panic!("named account meter {suffix} not mounted"))
        };
        let l = crate::look::controls::Look::new(dark);
        // The old named-account renderer measured 48px, even with the same reading.
        let first_bar = old_or_grid("0-track");
        near(first_bar.rect[2], track_w);
        near(account.rect[1] - band.rect[1], px(grid, "margin-top"));
        let typography = rune::TextStyle { size: figure_size, ..l.ty.mono }.features("'tnum' 1");
        let grid_item = |suffix: &str| by_key(&els, &format!("settings-meter-{suffix}"), &account.path).unwrap();
        for (i, (name, figure, used, modifier)) in [
            ("5-hour", "35% used", 0.35, ""),
            ("Weekly", "86% used", 0.86, ".is-pressing"),
            ("Monthly", "100% used", 1.0, ".is-spent"),
        ].into_iter().enumerate() {
            let label = grid_item(&format!("{i}-name"));
            let track = grid_item(&format!("{i}-track"));
            let fill = grid_item(&format!("{i}-fill"));
            let number = grid_item(&format!("{i}-figure"));
            assert_eq!(label.text.as_deref(), Some(name));
            assert_eq!(number.text.as_deref(), Some(figure));
            near(number.rect[2], rune::text::measure(figure, &[], typography, None).0);
            near(track.rect[2], track_w);
            near(track.rect[3], track_h);
            near(track.radius, track_r);
            near(fill.rect[2], track_w * used);
            near(track.rect[0], first_bar.rect[0]);
            near(track.rect[0] - label.rect[0] - label.rect[2], col_gap);
            near(number.rect[0] - track.rect[0] - track.rect[2], col_gap);
            near(track.rect[1] + track.rect[3] / 2.0, label.rect[1] + label.rect[3] / 2.0);
            assert_eq!(track.fill, l.c(ink(bar_css, "background")));
            let fig_rule = if modifier.is_empty() { figure_css } else { css_rule(CSS, &format!(".lc-meter{modifier} .lc-meter__figure")) };
            let fill_rule = if modifier.is_empty() { css_rule(CSS, ".lc-meter__fill") } else { css_rule(CSS, &format!(".lc-meter{modifier} .lc-meter__fill")) };
            assert_eq!(number.text_color, Some(l.c(ink(fig_rule, "color"))));
            assert_eq!(fill.fill, l.c(ink(fill_rule, "background")));
        }

        let reset = grid_item("3-figure");
        assert_eq!(reset.text.as_deref(), Some(reset_words));
        assert_eq!(reset.text_color, Some(l.c(ink(css_rule(CSS, ".lc-meter.is-reset .lc-meter__figure"), "color"))));
        near(reset.rect[0], first_bar.rect[0]);
        assert!(by_key(&els, "settings-meter-3-track", &account.path).is_none());

        for i in 1..=3 {
            let previous = grid_item(&(i - 1).to_string());
            let current = grid_item(&i.to_string());
            near(current.rect[1] - previous.rect[1] - previous.rect[3], row_gap);
        }
        let read = by_key(&els, "settings-meters-read", &account.path).expect("its own as-of row");
        assert!(read.text.as_deref().unwrap().starts_with(as_of_prefix));
        assert_eq!(read.text_color, Some(l.c(ink(css_rule(CSS, ".lc-meters__read"), "color"))));
        near(read.rect[0], grid_item("0-name").rect[0]);
        let reset_row = grid_item("3");
        near(read.rect[1] - reset_row.rect[1] - reset_row.rect[3], row_gap);
        assert_eq!(regular.help, account.help, "the whole reading is the tooltip on both settings meters");
        let by_relative_key = |container: &rune::ElementInfo| {
            let mut children: Vec<_> = els.iter().filter(|e| e.path.starts_with(&container.path))
                .filter_map(|e| e.key.as_ref().filter(|key| key.starts_with("settings-meter"))
                    .map(|key| (key, e.text.as_ref(), e.fill, e.text_color, e.rect))).collect();
            children.sort_by_key(|(key, ..)| *key);
            children
        };
        let named_items = by_relative_key(account);
        let regular_items = by_relative_key(regular);
        assert_eq!(named_items.len(), regular_items.len());
        for ((a_key, a_text, a_fill, a_ink, a), (b_key, b_text, b_fill, b_ink, b)) in named_items.iter().zip(&regular_items) {
            assert_eq!((a_key, a_text, a_fill, a_ink), (b_key, b_text, b_fill, b_ink));
            near(a[0] - account.rect[0], b[0] - regular.rect[0]);
            near(a[1] - account.rect[1], b[1] - regular.rect[1]);
            // The outer flex column has a different available width for the account row.
            if (a_text.is_some() && a_key.as_str() != "settings-meters-read") || a_key.ends_with("-track") || a_key.ends_with("-fill") {
                near(a[2], b[2]);
            }
            near(a[3], b[3]);
        }
    }
}

#[test]
fn render_named_account_meter_reference() {
    let Some(path) = std::env::var_os("LOCUST_JOB151_ACCOUNTS_PNG") else { return };
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Named account usage evidence", (976.0, 900.0), meter_fixture, mounted_settings)
    };
    let app = rune::App::new(spec).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    let args = ["--snap", path.to_str().unwrap(), "--crop", "account-card-12345678", "--theme", "dark", "--at", "0", "--scale", "1"];
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}
