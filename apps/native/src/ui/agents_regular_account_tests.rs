//! The regular Settings row owns its sign-in, and keeps the account form underneath the same row.
use super::*;
use std::{path::PathBuf, sync::Arc};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
const SIGN_IN: &str = include_str!("../../../desktop/src/renderer/src/components/SignInButton.tsx");
const ACCOUNTS: &str = include_str!("../../../desktop/src/renderer/src/components/AgentAccountsSettings.tsx");
const NOW: &str = "2026-12-17T14:20:00.000Z";
const READING: &str = "5-hour window 35% used · weekly window 86% used · monthly window 100% used · previous window 75% used · resets 2026-12-17T12:00:00.000Z · as of 2026-12-17T14:05:00.000Z";

struct FixtureFolder(PathBuf);

impl FixtureFolder {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("locust-regular-account-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
        std::fs::create_dir_all(&root).unwrap();
        let login: Arc<locust_core::agent_accounts::Login> =
            Arc::new(|_, _, _, _| panic!("opening the form must not start a sign-in"));
        crate::agent_accounts_card::use_accounts(locust_core::agent_accounts::Accounts::new(
            &root, login, Box::new(|| None), Box::new(|_, _| false),
        ));
        Self(root)
    }
}

impl Drop for FixtureFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fixture() -> State {
    let mut s = State::default();
    scene(&mut s);
    s.settings_panel.agents.as_mut().unwrap().retain(|f| f.id == "codex");
    s.settings_panel.agents.as_mut().unwrap()[0].version = Some("1.2.3".into());
    s.scene_live_now_ms = Some(chrono::DateTime::parse_from_rfc3339(NOW).unwrap().timestamp_millis());
    s.usage_readings.insert("codex".into(), READING.into());
    s
}

fn settings(s: &State, cx: &mut Cx<State>) -> El {
    crate::settings_panel::view(s, &Palette::new(cx.system_dark()))
}

fn window() -> rune::Runtime<State> {
    let mut rt = rune::Runtime::with_text(
        fixture(), settings, (976.0, 900.0), rune::Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES),
    );
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

fn settle(rt: &mut rune::Runtime<State>) {
    for _ in 0..30 { rt.frame(0.016); }
}

fn element<'a>(all: &'a [rune::ElementInfo], key: &str) -> &'a rune::ElementInfo {
    all.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("not mounted: {key}"))
}

fn says<'a>(all: &'a [rune::ElementInfo], under: &rune::ElementInfo, words: &str) -> &'a rune::ElementInfo {
    all.iter().find(|e| !e.exiting && e.path.starts_with(&under.path) && e.text.as_deref() == Some(words))
        .unwrap_or_else(|| panic!("did not draw {words:?} in {}", under.path))
}

fn css_rule(selector: &str) -> &str {
    CSS.split_once(&format!("{selector} {{")).unwrap().1.split_once('}').unwrap().0
}

fn prop<'a>(rule: &'a str, property: &str) -> &'a str {
    rule.split_once(&format!("{property}: ")).unwrap().1.split_once(';').unwrap().0
}

fn tokens(rule: &str, property: &str) -> &'static str {
    let token = prop(rule, property).strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap();
    match TOKENS.split_once(&format!("--lc-{token}: ")) {
        Some((_, right)) => right.split_once(';').unwrap().0,
        None => panic!("missing Electron token {token}"),
    }
}

fn px(value: &str) -> f32 { value.strip_suffix("px").unwrap().parse::<f32>().unwrap() }
fn end(r: [f32; 4], axis: usize) -> f32 { r[axis] + r[axis + 2] }
fn near(a: f32, b: f32, what: &str) { assert!((a-b).abs() < 1.1, "{what}: drew {a}, expected {b}"); }

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing press target {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

// case: Screens.tsx:2393–2411,2444–2445,2456–2483; SignInButton.tsx:102–112;
// shell.css:7693–7717,5858–5877,24717–24739,24797–24800.
#[test]
fn the_regular_sign_in_action_and_machine_account_follow_electrons_row() {
    let _guard = crate::agent_accounts_card::test_guard();
    let _folder = FixtureFolder::new();
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut rt = window();
    let all = rt.elements();
    let r = element(&all, "agents-row-codex");
    let main = element(&all, "agents-text-codex");
    let status = element(&all, "agents-status-codex");
    let sign = element(&all, "agents-sign-in-again-codex");
    let meter = element(&all, "agents-inline-usage-codex");
    let accounts = element(&all, "accounts-codex");
    let own = element(&all, "account-this-computer-codex");
    let add = element(&all, "account-add-another-codex");

    let row_gap = px(tokens(css_rule(".lc-runtimerow"), "gap"));
    assert_eq!(main.parent, sign.parent, "Sign in again is a top-right sibling, not a button under the meters");
    assert_eq!(status.parent, sign.parent);
    // Job232 corrects Electron's top-aligned short siblings, while
    // preserving their top-right seat above the tall account details.
    near(status.rect[1] + status.rect[3] / 2.0, sign.rect[1] + sign.rect[3] / 2.0, "the status and action share a centre");
    let bounds = main.rect;
    near(status.rect[0] - end(bounds, 0), row_gap, "gap before the row status");
    near(sign.rect[0] - end(status.rect, 0), row_gap, "status before the action");
    near(end(sign.rect, 0), end(r.rect, 0), "outer right edge");
    assert!(end(meter.rect, 1) < own.rect[1] && end(own.rect, 1) < add.rect[1]);
    assert!(own.path.starts_with(&accounts.path) && add.path.starts_with(&accounts.path));
    let machine = locust_core::machine_words::this_machine().computer;
    let name = ACCOUNTS.lines().find(|line| line.contains("lc-agentaccounts__name")).unwrap()
        .split_once('`').unwrap().1.split_once('`').unwrap().0;
    says(&all, own, &name.replace("${windowWords().computer}", machine));
    let lede = ACCOUNTS.split_once("onMac ? '").unwrap().1.split_once('\'').unwrap().0;
    says(&all, own, lede);
    let add_words = ACCOUNTS.split_once("<Icon name=\"plus\" size={13} />").unwrap().1
        .split_once("</button>").unwrap().0.trim();
    assert_eq!(add.label.as_deref(), Some(add_words));
    assert!(end(element(&all, "account-add-another-codex-plus").rect, 0) < says(&all, add, add_words).rect[0]);

    let words = SIGN_IN.lines().map(str::trim)
        .find_map(|line| line.strip_prefix("{again ? '"))
        .unwrap().split_once('\'').unwrap().0;
    assert_eq!((sign.role, sign.label.as_deref(), sign.focusable), ("button", Some(words), true));
    assert_eq!(sign.border_width, 0.0, "the quiet action has no border");
    assert_eq!(sign.fill, Color::TRANSPARENT, "the quiet action has no fill");
    let label = says(&all, sign, words);
    let rule = css_rule(".lc-runtimecell__again");
    let pad: Vec<f32> = prop(rule, "padding").split_whitespace().map(px).collect();
    let ty = type_::BODY;
    near(label.rect[0] - sign.rect[0], pad[1], "sign-in horizontal padding");
    near(label.rect[1] - sign.rect[1], pad[0], "sign-in vertical padding");
    let font_size = px(tokens(rule, "font-size"));
    near(ty.size, font_size, "font-size token");
    let leading: f32 = prop(TOKENS, "--lc-leading-prose").parse().unwrap();
    near(sign.rect[3], font_size * leading + pad[0] * 2.0, "quiet action's natural height");
    let l = crate::look::controls::Look::new(true);
    let color_token = |rule: &str| -> String {
        prop(rule, "color").strip_prefix("var(--lc-").unwrap().trim_end_matches(')').to_owned()
    };
    assert_eq!(label.text_color, Some(l.c(&color_token(rule))), "quiet action's rest ink");
    let (x, y) = rt.find("agents-sign-in-again-codex").unwrap();
    rt.pointer_move(x, y);
    settle(&mut rt);
    let all = rt.elements();
    let label = says(&all, element(&all, "agents-sign-in-again-codex"), words);
    assert_eq!(label.text_color, Some(l.c(&color_token(css_rule(".lc-runtimecell__again:hover:not(:disabled)")))), "quiet action's hover ink");
}

// case: Screens.tsx:2445; AgentAccountsSettings.tsx:97–108 — a press opens the existing in-row regular account form.
#[test]
fn add_another_from_the_regular_agent_row_opens_the_same_inline_flow() {
    let _guard = crate::agent_accounts_card::test_guard();
    let _folder = FixtureFolder::new();
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut rt = window();
    press(&mut rt, "account-add-another-codex");
    let all = rt.elements();
    let form = element(&all, "account-add-form-codex");
    assert!(form.path.starts_with(&element(&all, "agents-row-codex").path));
    assert!(rt.find("account-add-another-codex").is_none());
    assert_eq!(element(&all, "account-name").label.as_deref(), Some("Account name"));
    assert_eq!(element(&all, "account-add").label.as_deref(), Some("Add account"));
    press(&mut rt, "account-add-cancel");
    assert!(rt.find("account-add-form-codex").is_none());
    assert!(rt.find("account-add-another-codex").is_some());
}

#[test]
fn render_agents_regular_account_reference() {
    let Some(path) = std::env::var_os("LOCUST_JOB151_REGULAR_ACCOUNT_PNG") else { return };
    let _guard = crate::agent_accounts_card::test_guard();
    let _folder = FixtureFolder::new();
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("AI agents regular account evidence", (976.0, 900.0), fixture, settings)
    };
    let app = rune::App::new(spec).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    let path = path.to_str().unwrap();
    let args = ["--snap", path, "--crop", "agents-row-codex", "--theme", "dark", "--at", "0", "--scale", "1"];
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}
