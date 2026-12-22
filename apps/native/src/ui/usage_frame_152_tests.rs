use super::*;
use rune::{Env, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const COMPONENT: &str = include_str!("../../../desktop/src/renderer/src/components/UsageDialog.tsx");

fn value(rule: &str, property: &str) -> f32 {
    let block = CSS.split_once(&format!("\n{rule} {{")).unwrap().1.split_once('}').unwrap().0;
    let val = block.lines().find_map(|line| line.trim().strip_prefix(&format!("{property}: "))).unwrap();
    val.strip_suffix("px;").unwrap().parse().unwrap()
}

fn mounted(s: State, size: (f32, f32), dark: bool) -> Runtime<State> {
    let mut rt = Runtime::new(s, crate::view, size, Env::new(dark, 1.0));
    rt.frame(0.0);
    for _ in 0..32 { rt.frame(0.05); }
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

#[test]
fn live_usage_owns_the_electron_frame_and_ink_scrim_in_both_themes() {
    // case: UsageDialog.tsx:82–105,234–241; shell.css:10661–10670,10705–10794,24028–24043.
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for dark in [true, false] {
        for size in [(1120.0, 960.0), (560.0, 370.0)] {
            let mut s = State::default();
            scene(&mut s);
            s.appearance = Some(dark);
            let mut rt = mounted(s, size, dark);
            let l = crate::look::controls::Look::new(dark);
            let card = info(&rt, "usage-dialog");
            assert_eq!(card.rect[2], value(".lc-usage", "width").min(size.0 - l.t.px("space-8")));
            assert_eq!(card.radius, value(".lc-dialog", "border-radius"));
            assert_eq!(card.fill, l.c("bg-raised-2"));
            assert_eq!(card.border, l.c("dialog-edge"));
            let shade = info(&rt, "dialog-scrim-usage");
            assert_eq!(shade.fill, l.c("overlay-scrim"));
            assert_eq!(shade.rect[1], l.t.px("titlebar-height"));
            assert_eq!(info(&rt, "usage-title").text.as_deref(), Some("Usage"));
            let x = info(&rt, "usage-close-head").rect;
            assert_eq!(x[2], value(".lc-dialog__close", "width"));
            assert_eq!(x[3], value(".lc-dialog__close", "height"));
            assert!(x[0] > info(&rt, "usage-range").rect[0], "close follows the range track");
            let foot = info(&rt, "usage-foot").rect;
            assert!(foot[1] + foot[3] <= size.1 - l.t.px("space-8") / 2.0 + 0.1, "{foot:?}");
            if size.0 < 600.0 {
                let head = info(&rt, "usage-head").rect;
                let before = info(&rt, "usage-body").rect;
                rt.update(|_, tx| { tx.scroll_to_instant("usage-scroll", 0.0, 45.0); });
                rt.frame(0.0);
                assert!(info(&rt, "usage-body").rect[1] < before[1]);
                assert_eq!(info(&rt, "usage-head").rect, head);
                assert_eq!(info(&rt, "usage-foot").rect, foot);
            }
        }
    }
}

#[test]
fn live_usage_reads_off_the_window_and_renders_the_neutral_host_refusal() {
    // case: UsageDialog.tsx:60–75,107–110; main/index.ts:7365–7375; shell.css:24071–24075.
    let dir = std::env::temp_dir().join(format!("locust-usage-frame-{}", std::process::id()));
    let store = locust_core::store::Store::new(dir.join("native"), dir.join("electron")).unwrap();
    std::fs::create_dir_all(store.root()).unwrap();
    std::fs::write(store.root().join("mission-ledger"), "not a ledger directory").unwrap();
    let mut s = State::default();
    s.appearance = Some(true);
    s.data = Some(store);
    open(&mut s);
    let mut rt = mounted(s, (1120.0, 800.0), true);
    assert!(COMPONENT.contains("Adding it up…"));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Adding it up…")), "a real read must not return in the view action");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !rt.state.usage_panel.summary.as_ref().is_some_and(Result::is_err) {
        assert!(std::time::Instant::now() < until, "read never landed through poll");
        rt.update(|s, tx| { crate::poll(s, 0.0, tx); });
        rt.frame(0.0);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let notice = info(&rt, "usage-status");
    assert_eq!(notice.role, "alert");
    assert_eq!(notice.text.as_deref(), Some(RECORD_UNAVAILABLE));
    assert_eq!(notice.text_color, Some(crate::look::controls::Look::new(true).c("text-muted")));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn live_usage_returns_to_a_read_range_without_discarding_its_result() {
    // case: UsageDialog.tsx:57–75,87–99. A cached success wins over both loading and a bridge error.
    let mut s = State::default();
    scene(&mut s);
    let mut rt = mounted(s, (1120.0, 800.0), true);
    click(&mut rt, "usage-range-7d");
    assert_eq!(rt.state.usage_panel.range, UsageRange::Days7);
    click(&mut rt, "usage-range-30d");
    assert_eq!(rt.state.usage_panel.range, UsageRange::Days30);
    assert!(rt.find("usage-activity-facts").is_some(), "the 30-day result already read stays drawn");
    assert!(rt.find("usage-status").is_none());
    click(&mut rt, "usage-close-head");
    assert!(!rt.state.usage_panel.open);
    rt.update(|s, _| open(s));
    rt.frame(0.0);
    assert!(rt.find("usage-activity-facts").is_none(), "opening a new dialog starts a new visit");
}

#[test]
fn a_reopened_usage_dialog_keeps_no_range_read_in_the_last_visit() {
    // case: UsageDialog.tsx:55–75. The results kept per range live in the mounted dialog's own state, so closing it
    // drops every one of them: a range read in the last visit is read again, never drawn from that visit.
    let mut s = State::default();
    scene(&mut s);
    let mut rt = mounted(s, (1120.0, 800.0), true);
    click(&mut rt, "usage-range-7d");
    click(&mut rt, "usage-close-head");
    assert!(!rt.state.usage_panel.open);
    rt.update(|s, _| open(s));
    rt.frame(0.0);
    // It rises in over 220 ms (shell.css:10716 `animation: lcDialogIn 220ms`), clear at its first frame, where a press
    // misses it and lands on the dim; a person presses it once it is there.
    for _ in 0..5 { rt.frame(0.05); }
    click(&mut rt, "usage-range-7d");
    click(&mut rt, "usage-range-30d");
    assert!(rt.find("usage-activity-facts").is_none(), "the 30-day result of the last visit is not this visit's");
}

#[test]
fn live_usage_keeps_electrons_shared_segment_geometry_and_hover() {
    // case: UsageDialog.tsx:87–99; shell.css:3608–3649.
    let mut s = State::default();
    scene(&mut s);
    let mut rt = mounted(s, (1120.0, 800.0), true);
    let l = crate::look::controls::Look::new(true);
    let group = info(&rt, "usage-range");
    assert_eq!(group.role, "radiogroup");
    assert_eq!(group.radius, value(".lc-segmented", "border-radius"));
    assert_eq!(group.fill, l.c("segment-track"));
    let picked = info(&rt, "usage-range-30d");
    assert_eq!(picked.role, "radio");
    assert!(picked.focusable);
    assert_eq!(picked.radius, value(".lc-segmented > .lc-button", "border-radius"));
    assert_eq!(picked.rect[3], value(".lc-segmented > .lc-button", "height"));
    assert_eq!(picked.fill, l.c("segment-thumb"));
    let (x, y) = rt.find("usage-range-7d").unwrap();
    rt.pointer_move(x, y);
    for _ in 0..20 { rt.frame(1.0 / 60.0); }
    let picked = info(&rt, "usage-range-7d");
    assert!(picked.hover > 0.99, "the real range is hovered");
    let paint = rt.painted_fill("usage-range-7d").unwrap();
    let reference = l.c("hover-surface");
    assert!((paint.a - reference.a).abs() < 0.002
        && (paint.r - reference.r).abs() < 0.002, "{paint:?} vs {reference:?}");
    assert!(info(&rt, "usage-range-7d").focusable);
}

#[test]
fn render_job152_usage_reference() {
    use chrono::{TimeZone, Utc};
    let Some(dir) = std::env::var_os("LOCUST_JOB152_RENDER_DIR") else { return };
    fn fixture() -> State {
        let now = Utc.with_ymd_and_hms(2026, 12, 17, 18, 0, 0).unwrap().with_timezone(&chrono::Local);
        let mut s = State::default();
        scene(&mut s);
        let mode = std::env::var("LOCUST_JOB152_RENDER_MODE").unwrap();
        s.appearance = Some(mode.starts_with("dark"));
        s.usage_panel.summary = Some(Ok(usage_summary(&demo_turns(now), UsageRange::Days30, now)));
        s.usage_panel.readings.push(("antigravity".into(), "Gemini: weekly window 67% left · as of 2026-12-17T17:50:00.000Z".into()));
        if mode.ends_with("loading") {
            s.usage_panel.range = UsageRange::Days7;
            s.usage_panel.summary = None;
            s.usage_panel.loading = true;
        }
        s
    }
    let mode = std::env::var("LOCUST_JOB152_RENDER_MODE").unwrap();
    let path = std::path::PathBuf::from(dir).join(format!("{mode}.png"));
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS,
        families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Usage comparison", (1215.0, 900.0), fixture, crate::view)
    };
    let app = rune::App::new(spec).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    let args = ["--snap", path.to_str().unwrap(), "--theme", if mode.starts_with("dark") { "dark" } else { "light" }, "--at", "1.5", "--scale", "1"];
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}

// UsageDialog.tsx:100–102 mounts .lc-dialog__close. shell.css:10753–10783
// gives background and icon ink the same --lc-motion-hover / --lc-ease.
#[test]
fn the_usage_close_fades_its_wash_and_glyph_together_before_reaching_hover() {
    let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
    let t: f64 = tokens.split_once("--lc-motion-hover: ").unwrap().1
        .split_once("ms;").unwrap().0.parse::<f64>().unwrap() / 1000.0;
    for dark in [false, true] {
        let mut s = State::default();
        scene(&mut s);
        s.appearance = Some(dark);
        let l = crate::look::controls::Look::new(dark);
        let mut rt = mounted(s, (1219.0, 800.0), dark);
        let key = "usage-close-head";
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_move(x, y);
        for _ in 0..3 { rt.frame(t / 8.0); }
        let early = info(&rt, key).hover;
        assert!(early > 0.05 && early < 0.95, "while fade runs: {early}");
        for _ in 0..8 { rt.frame(t / 8.0); }
        assert_eq!(info(&rt, key).hover, 1.0);
        let painted = rt.painted_fill(key).unwrap();
        assert!(painted.premul(1.0).into_iter().zip(l.c("hover-surface-strong").premul(1.0))
            .all(|(got, want)| (got - want).abs() < 0.003));
        rt.pointer_move(x - 300.0, y + 200.0);
        for _ in 0..3 { rt.frame(t / 8.0); }
        let early = info(&rt, key).hover;
        assert!(early > 0.05 && early < 0.95, "while fade leaves: {early}");
        for _ in 0..8 { rt.frame(t / 8.0); }
        assert_eq!(info(&rt, key).hover, 0.0);
    }
}

// UsageDialog.tsx:100–102, shell.css:10766–10783. The active background
// replaces the hover background; CSS does not stack the two tints.
#[test]
fn the_usage_close_eases_to_only_the_active_tint_while_held() {
    for dark in [false, true] {
        let mut s = State::default();
        scene(&mut s);
        s.appearance = Some(dark);
        let l = crate::look::controls::Look::new(dark);
        let mut rt = mounted(s, (1219.0, 800.0), dark);
        let key = "usage-close-head";
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_move(x, y);
        for _ in 0..14 { rt.frame(0.016); }
        rt.pointer_down(x, y);
        for _ in 0..3 { rt.frame(0.016); }
        let progress = info(&rt,key).press;
        assert!(progress > 0.05 && progress < 0.95, "active begins on the background curve: {progress}");
        for _ in 0..14 { rt.frame(0.016); }
        let fill = rt.painted_fill(key).unwrap().premul(1.0);
        let active = l.c("lime-tint-strong").premul(1.0);
        assert!(fill.into_iter().zip(active).all(|(got,want)| (got-want).abs() < 0.004),
            "the active CSS background replaces hover; {fill:?} vs {active:?}");
    }
}
