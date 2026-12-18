use super::*;
use crate::look::controls::Look;

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TEMPLATE: &str = include_str!("../../../desktop/src/renderer/src/components/TeamTemplates.tsx");

fn rule(selector: &str) -> &'static str {
    CSS.split_once(selector).expect(selector).1.split_once('}').unwrap().0
}

fn value(selector: &str, property: &str) -> &'static str {
    rule(selector).lines().map(str::trim_start).find_map(|line| {
        line.strip_prefix(property)?.strip_prefix(':')?.split_once(';').map(|(value, _)| value.trim())
    }).unwrap_or_else(|| panic!("{selector}: {property}"))
}

fn px(value: &str, l: &Look) -> f32 {
    if let Some(token) = value.strip_prefix("var(--lc-").and_then(|s| s.strip_suffix(')')) {
        l.t.px(token)
    } else {
        value.strip_suffix("px").expect(value).parse().expect(value)
    }
}

fn color(l: &Look, value: &str) -> Color {
    l.c(value.strip_prefix("var(--lc-").and_then(|s| s.strip_suffix(')')).expect(value))
}

fn test_home() -> State {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Home);
    crate::scenes::seed_picture_agents(&mut s);
    s.home.splash_open = false;
    s
}

fn narrow_home() -> State {
    let mut s = test_home();
    // A regular 1215pt window with a pane beside Home, not an under-minimum window.
    // Like the sidebar, the Browser pane is mounted by the real main-window view.
    s.layout_pref = "wide".into();
    crate::invariants::lock(&s.browser.host).open = true;
    s
}

fn tight_home() -> State {
    use locust_core::agents::{Auth, Found, Probe};
    let mut s = test_home();
    // An expanded AI agents list uses enough of a real short Home to put the team in compact spacing.
    s.settings_panel.agents = Some(["codex", "claude", "opencode", "cursor", "copilot", "antigravity", "muse", "openrouter"]
        .into_iter().map(|id| Found {
            id: id.to_owned(),
            display_name: id.to_owned(),
            installed: true,
            ready: true,
            status: Probe::Ready,
            version: Some("1.0".into()),
            auth: Auth::Authenticated,
            unsupported_note: None,
            through_cli: false,
            checking: false,
        }).collect());
    s.home.agents_open = true;
    s
}

fn runtime(dark: bool, width: f32, height: f32) -> rune::Runtime<State> {
    runtime_for(test_home(), dark, width, height)
}

fn runtime_for(s: State, dark: bool, width: f32, height: f32) -> rune::Runtime<State> {
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = rune::Runtime::with_text(s, crate::view, (width, height), rune::Env::new(dark, 1.0), fonts);
    rt.set_tab_visits_controls(true);
    settle(&mut rt);
    rt
}

fn settle(rt: &mut rune::Runtime<State>) {
    for _ in 0..40 { rt.frame(1.0 / 60.0); }
}

fn find(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} absent"))
}

fn bottom(e: &rune::ElementInfo) -> f32 { e.rect[1] + e.rect[3] }
fn right(e: &rune::ElementInfo) -> f32 { e.rect[0] + e.rect[2] }

fn close(actual: f32, expected: f32, msg: &str) {
    assert!((actual - expected).abs() < 0.65, "{msg}: {actual} vs {expected}");
}

fn paint(actual: Color, expected: Color, msg: &str) {
    assert!([actual.r - expected.r, actual.g - expected.g, actual.b - expected.b, actual.a - expected.a].iter().all(|d| d.abs() < 0.002),
        "{msg}: {actual:?} vs {expected:?}");
}

fn over(under: Color, over: Color) -> Color {
    let a = over.a + under.a * (1.0 - over.a);
    let f = |b, t| (over.a * t + under.a * (1.0 - over.a) * b) / a;
    Color { r: f(under.r, over.r), g: f(under.g, over.g), b: f(under.b, over.b), a }
}

// case: TeamTemplates.tsx:40–54 and shell.css:7276–7303,21846–21876,22369–22375,26073–26077 — the frosted chips and secondary heading.
#[test]
fn templates_home_header_has_electrons_frosted_chips_in_order() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for dark in [true, false] {
        let mut rt = runtime(dark, 1400.0, 1400.0);
        let l = Look::new(dark);
        let chip = ".lc-chipbutton {\n  height:";
        let opening = rule(chip);
        let height = px(opening.trim_start().split_once(';').unwrap().0, &l);
        let f = |p| value(".lc-chipbutton {\n  height: 36px;", p);
        let heading = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Start with a team")).unwrap();
        let new = find(&rt, "home-templates-new-teammate");
        let image = find(&rt, "home-team-from-image");
        let plus = find(&rt, "home-templates-new-plus");
        let header = find(&rt, "home-templates-top");
        let icon_size = TEMPLATE.split_once("name=\"plus\" size={").unwrap().1.split_once('}').unwrap().0.parse().unwrap();
        close(plus.rect[2], icon_size, "New teammate's plus size");
        assert!(TEMPLATE.contains("Team from an image") && TEMPLATE.contains("New teammate"));
        assert_eq!(image.label.as_deref(), Some("Team from an image"));
        assert_eq!(new.label.as_deref(), Some("New teammate"));
        assert_eq!(heading.text.as_deref(), Some("Start with a team"));
        let head = rule(".lc-agenthead__label,\n.lc-hometeam__head {");
        close(heading.rect[3], px(head.split_once("font-size: ").unwrap().1.split_once(';').unwrap().0, &l) * type_::LEADING,
            "the last Home section heading declaration wins");
        paint(heading.text_color.unwrap(), l.c("text-secondary"), "heading ink");
        let shadow = rule(".lc-chipbutton {\n  height: 36px;").split_once("box-shadow:").unwrap().1.split_once(';').unwrap().0;
        let mut shadows = shadow.trim().split(',').map(|entry| entry.split_whitespace().collect::<Vec<_>>());
        let ring = shadows.next().unwrap();
        let highlight = shadows.next().unwrap();
        let shadow_ring = (px(ring[4], &l), color(&l, ring[5]));
        let shadow_highlight = (px(highlight[2], &l), color(&l, highlight[5]));
        for control in [&image, &new] {
            close(control.rect[3], height, "chip height");
            close(control.radius, px(f("border-radius"), &l), "chip radius");
            close(control.border_width, 0.0, "the chip has an inset ring, not an outer border");
            paint(control.fill, color(&l, f("background")), "chip resting fill");
            let key = control.key.as_deref().unwrap();
            let shadows = rt.presented_pose(key).unwrap();
            assert!(shadows.shadows().iter().any(|s| s.inset && s.spread == shadow_ring.0 && s.color == shadow_ring.1), "chip ring");
            assert!(shadows.shadows().iter().any(|s| s.inset && s.y == shadow_highlight.0 && s.color == shadow_highlight.1), "chip highlight");
            let at = rt.find(key).expect(key);
            rt.pointer_move(at.0, at.1);
            settle(&mut rt);
            let hover = color(&l, value(".lc-chipbutton:hover:not(:disabled) {", "background"));
            paint(rt.painted_fill(key).unwrap(), hover, "chip hover replaces its fill");
            rt.pointer_down(at.0, at.1);
            settle(&mut rt);
            paint(rt.painted_fill(key).unwrap(), hover, "chip adds no held fill");
            rt.pointer_up(2.0, 2.0);
            rt.pointer_move(2.0, 2.0);
            settle(&mut rt);
        }
        close(new.rect[0] - right(&image), px(value(".lc-hometeam__top {", "gap"), &l) + px(value(".lc-teamtemplates__image + .lc-chipbutton {", "margin-left"), &l), "between the chips");
        close(right(&new), right(&header), "New teammate to the far right");
        let icon_inset = rule("   tighter side is the icon's. */\n.lc-chipbutton {");
        let left = icon_inset.split_once("padding:").unwrap().1.split_once(';').unwrap().0.split_whitespace().last().unwrap();
        close(plus.rect[0] - new.rect[0], px(left, &l), "leading icon inset (shell.css:21869)");
    }
}

// case: TeamTemplates.tsx:53–90 and shell.css:7291–7295,7333–7337 — the section's own width selects the grid.
#[test]
fn templates_stack_at_their_section_breakpoint_not_the_window_width() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let threshold = px(CSS.split_once("@container (max-width: ").unwrap().1.split_once(')').unwrap().0, &Look::new(true));
    let wide = runtime(true, 1400.0, 1400.0);
    let narrow = runtime_for(narrow_home(), true, 1215.0, 1400.0);
    for (rt, stack) in [(&wide, false), (&narrow, true)] {
        let section = find(rt, "home-templates");
        assert_eq!(section.rect[2] <= threshold, stack, "test fixture crosses the section breakpoint");
        let l = Look::new(true);
        let gap = px(value(".lc-hometeam__grid {\n  display: grid;", "gap"), &l);
        let software = find(rt, "home-template-software");
        let money = find(rt, "home-template-money");
        let writing = find(rt, "home-template-writing");
        if stack {
            close(software.rect[2], section.rect[2], "first card fills the narrow section");
            close(money.rect[1] - bottom(&software), gap, "space between stacked cards");
            close(writing.rect[1] - bottom(&money), gap, "space before the last card");
        } else {
            close(software.rect[2], (section.rect[2] - gap * 2.0) / 3.0, "grid's equal third");
            close(money.rect[0] - right(&software), gap, "space between columns");
            close(writing.rect[1], software.rect[1], "all share a row");
            close(bottom(&writing), bottom(&software), "equal height across a grid row");
        }
    }
}

// case: TeamTemplates.tsx:74–100, shell.css:7339–7349,7409–7446,7448–7462,23856–23860,24007–24011 — actual card and text layout.
#[test]
fn templates_use_card_insets_face_gap_and_text_lines_in_both_window_heights() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for dark in [true, false] {
        for (height, tight) in [(1400.0, false), (860.0, false), (730.0, true)] {
            let rt = runtime_for(if tight { tight_home() } else { test_home() }, dark, 1400.0, height);
            assert_eq!(rt.state.home.fit.tight, tight, "expanded agents at a short Home actually enter tight spacing");
            let l = Look::new(dark);
            let card = find(&rt, "home-template-software");
            let face = find(&rt, "home-template-faces-software");
            let title = find(&rt, "home-template-title-software");
            let line = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(TEAM_TEMPLATES[0].line)).unwrap();
            let roster = find(&rt, "home-template-names-software");
            let note = find(&rt, "home-templates-note");
            let faces = &[find(&rt, "bot-home-template-software-Wren"), find(&rt, "bot-home-template-software-Juno")];
            let short = height <= 860.0;
            let sides: Vec<_> = value(".lc-empty .lc-hometeam__card {\n    min-height: 0;", "padding").split_whitespace().collect();
            let regular = px(value(".lc-teamtemplate {", "padding"), &l);
            let edge = px(value(".lc-hometeam__card {", "border").split_whitespace().next().unwrap(), &l);
            let pad_y = if rt.state.home.fit.tight {
                px(value(".lc-empty.is-tight .lc-hometeam__card {", "padding-top"), &l)
            } else if short { px(sides[0], &l) } else { regular };
            let pad_x = if short { px(sides[3], &l) } else { regular };
            close(face.rect[0]-card.rect[0], pad_x+edge, "card left inset including border");
            close(face.rect[1]-card.rect[1], pad_y+edge, "card top inset including border");
            close(card.radius, px(value(".lc-hometeam__card {", "border-radius"), &l), "card radius");
            paint(card.fill, color(&l, value(".lc-hometeam__card {", "background")), "card fill");
            close(title.rect[1]-bottom(&face), px(value(".lc-teamtemplate {", "gap"), &l), "faces to name");
            close(face.rect[3], TEMPLATE.split_once("<TeammateBot").unwrap().1.split_once("size={").unwrap().1.split_once('}').unwrap().0.parse().unwrap(), "face height");
            close(faces[1].rect[0]-right(&faces[0]), px(value(".lc-teamtemplate__faces {", "gap"), &l), "seeded faces gap");
            paint(line.text_color.unwrap(), color(&l, value(".lc-teamtemplate__line {", "color")), "description ink");
            paint(note.text_color.unwrap(), color(&l, value(".lc-teamtemplates__note {", "color")), "note ink");
            paint(roster.text_color.unwrap(), l.c(rule(".lc-hometeam__route {\n  color: var(--lc-").split_once(')').unwrap().0), "roster ink");
            close(line.rect[1]-bottom(&title), px(value(".lc-hometeam__text {", "gap"), &l), "name to line");
            close(roster.rect[1]-bottom(&line), px(value(".lc-hometeam__text {", "gap"), &l), "line to roster");
            let leading: f32 = value(".lc-teamtemplate__line {", "line-height").parse().unwrap();
            let size = px(value(".lc-teamtemplate__line {", "font-size"), &l);
            assert!((line.rect[3] / (size * leading) - (line.rect[3] / (size * leading)).round()).abs() < 0.05, "description line-height");
            let roster_size = px(CSS.rsplit_once(".lc-hometeam__route {\n  font-size: ").unwrap().1.split_once(';').unwrap().0, &l);
            close(roster.rect[3], roster_size * if short { 1.2 } else { type_::LEADING }, "roster is one line in UI face");
        }
    }
}

// case: TeamTemplates.tsx:55–82 and shell.css:7394–7402,7429–7436 — hovering and holding keep the same wash; keyboard focus is independent.
#[test]
fn templates_card_hover_held_focus_and_disabled_have_electrons_state_paints() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for dark in [true, false] {
        let mut rt = runtime(dark, 1400.0, 1400.0);
        let l = Look::new(dark);
        let key = "home-template-software";
        let base = color(&l, value(".lc-hometeam__card {", "background"));
        let hover_rule = rule(".lc-hometeam__card:hover {");
        let wash = l.c(hover_rule.split_once("linear-gradient(var(--lc-").unwrap().1.split_once(')').unwrap().0);
        paint(rt.painted_fill(key).unwrap(), base, "card at rest");
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_move(x, y);
        assert!(value(".lc-hometeam__card {", "transition").contains("var(--lc-motion-hover) var(--lc-ease)"));
        let hover_ms: f64 = l.t.raw("motion-hover").trim_end_matches("ms").parse().unwrap();
        // The first frame may only deliver the pointer to the measured row.
        // Sample within the CSS duration (shell.css:7353); an instant wash has
        // no intermediate sample even if delivery is one frame later.
        let saw_tween = (0..8).any(|_| {
            rt.frame(hover_ms / 8000.0);
            let phase = find(&rt, key).hover;
            phase > 0.0 && phase < 1.0
        });
        assert!(saw_tween, "same Home-card transition token, not an instant pointer wash");
        settle(&mut rt);
        paint(rt.painted_fill(key).unwrap(), over(base, wash), "card hover wash");
        paint(find(&rt, key).border, color(&l, value(".lc-hometeam__card:hover {", "border-color")), "card hover edge");
        assert_eq!(rt.cursor(), rune::Cursor::Pointer);
        rt.pointer_down(x, y);
        settle(&mut rt);
        paint(rt.painted_fill(key).unwrap(), over(base, wash), "held adds no extra wash");
        rt.pointer_up(2.0, 2.0);
        rt.pointer_move(2.0, 2.0);
        settle(&mut rt);
        for _ in 0..100 {
            if find(&rt, key).focus_visible { break; }
            rt.key(rune::Key::Tab.into());
            rt.frame(1.0/60.0);
        }
        assert!(find(&rt, key).focus_visible, "keyboard reaches the card");
        paint(rt.painted_fill(key).unwrap(), base, "focus does not paint a pointer wash");
        let outline = |rt: &rune::Runtime<State>, key: &str, selector: &str| {
            let rule = value(selector, "outline");
            let dims: Vec<_> = rule.split_whitespace().collect();
            let width = px(dims[0], &l);
            let offset = px(value(selector, "outline-offset"), &l);
            let want = color(&l, dims[2]).premul(1.0);
            let rect = find(rt, key).rect;
            assert!(rt.instances.iter().any(|i| {
                (i.params[0] - width).abs() < 0.01
                    && (rect[0] - i.rect[0] - width - offset).abs() < 0.5
                    && (rect[1] - i.rect[1] - width - offset).abs() < 0.5
                    && (0..4).all(|k| (want[k] - i.border[k]).abs() < 0.003)
            }), "{key} paints the themed focus ring at Electron's width and offset");
        };
        outline(&rt, key, ".lc-hometeam__card:focus-visible {");
        for (chip, selector) in [("home-team-from-image", ".lc-chipbutton:focus-visible {"), ("home-templates-new-teammate", ".lc-chipbutton:focus-visible {")] {
            for _ in 0..100 {
                if find(&rt, chip).focus_visible { break; }
                rt.key(rune::Key::Tab.into());
                rt.frame(1.0 / 60.0);
            }
            assert!(find(&rt, chip).focus_visible, "Tab reaches {chip}");
            outline(&rt, chip, selector);
        }
        rt.update(|s, _| s.home.template_job = Some(("software", std::path::PathBuf::new(), s.team.sibling())));
        settle(&mut rt);
        let other = "home-template-money";
        let opacity: f32 = value(".lc-teamtemplate:disabled:not([aria-busy='true']) {", "opacity").parse().unwrap();
        assert_eq!(find(&rt, key).opacity, 1.0, "the pending choice stays full opacity");
        assert_eq!(find(&rt, other).opacity, opacity, "the other cards dim");
        assert!(!find(&rt, other).focusable && !find(&rt, key).focusable);
        let (x, y) = rt.find(other).unwrap();
        rt.pointer_move(x, y);
        settle(&mut rt);
        assert_eq!(rt.cursor(), rune::Cursor::Default);
        // Probe the fill before element opacity, already asserted separately above.
        paint(rt.painted_fill(other).unwrap(), over(base, wash), "disabled cards still show Electron's :hover wash");
    }
}

// case: TeamTemplates.tsx:93–100 and shell.css:7438–7446,19019–19021 — the inline, amber refusal and the ordinary-teammate note.
#[test]
fn templates_refused_choice_keeps_the_amber_alert_above_the_note() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let width = 1400.0;
    let height = 1400.0;
    let description = rule(".lc-teamtemplates__problem {").split_once("font-size:").unwrap().1.split_once(';').unwrap().0.trim();
    for dark in [true, false] {
        let l = Look::new(dark);
        let mut s = test_home();
        s.home.template_problem = Some("The fixture refused Wren.".into());
        let rt = runtime_for(s, dark, width, height);
        let alert = find(&rt, "home-templates-problem");
        let note = find(&rt, "home-templates-note");
        assert_eq!(alert.role, "alert");
        assert_eq!(alert.text.as_deref(), Some("The fixture refused Wren."));
        paint(alert.text_color.unwrap(), color(&l, value(".lc-tone-amber.lc-tone-amber {", "color")), "inline refusal ink");
        let line = px(description, &l) * type_::LEADING;
        close(alert.rect[3], line, "refusal takes the description's size");
        close(note.rect[1] - bottom(&alert), px(value(".lc-hometeam {", "gap"), &l), "the note follows the alert");
        for id in ["software", "money", "writing"] {
            let card = find(&rt, &format!("home-template-{id}"));
            assert!(card.focusable, "all choices are available after refusal");
            assert!(alert.rect[1] > bottom(&card), "the alert is under every card");
        }
    }
}

// case: TeamTemplates.tsx:74–82,109–110; Bot.tsx:2212–2228; shared/avatar.ts:83–89 — the mounted faces use Electron's screen choice.
#[test]
fn template_previews_give_each_bot_its_electron_terminal_face_choice() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let avatar = include_str!("../../../desktop/src/shared/avatar.ts");
    let presets = include_str!("../../../desktop/src/shared/team-templates.ts");
    let listed = avatar.split_once("SCREEN_SHAPES: ").unwrap().1.split_once("([")
        .unwrap().1.split_once("])").unwrap().0;
    let mut rt = runtime(true, 1400.0, 1400.0);
    for on in [true, false] {
        rt.update(|s, _| s.settings_panel.settings.terminal_faces = on);
        settle(&mut rt);
        for template in TEAM_TEMPLATES {
            for mate in template.teammates {
                let slot = format!("home-template-{}-{}", template.template_id, mate.name);
                let expected_shape = presets.split_once(&format!("name: '{}'", mate.name)).unwrap().1
                    .split_once("bot: { shape: '").unwrap().1.split_once('\'').unwrap().0;
                let drawn = crate::look::faces::drawn_look(&slot).unwrap();
                assert_eq!(drawn.0, expected_shape);
                let wants_screen = on && listed.contains(&format!("'{expected_shape}'"));
                assert_eq!(rt.state.bot_stage.desired_screen(&slot), Some(wants_screen),
                    "{slot} uses Electron's screen choice; the shared non-screen renderer's paint is a separate question");
            }
        }
    }
}

// case: TeamTemplates.tsx:74–84 and TeammateBot.tsx:147–155,375 — the template gives no name/id, so the rig uses the shape's seed.
#[test]
fn template_preview_motion_uses_the_same_shape_seed_as_electron() {
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let ts = include_str!("../../../desktop/src/renderer/src/components/TeammateBot.tsx");
    assert!(ts.contains("seedOf(teammateId ?? name ?? bot.shape)"));
    let initial: u32 = ts.split_once("let hash = ").unwrap().1.lines().next().unwrap().parse().unwrap();
    let multiplier: u32 = ts.split_once("Math.imul(hash, ").unwrap().1.split_once(')').unwrap().0.parse().unwrap();
    let divisor: f64 = ts.split_once("(hash >>> 0) / ").unwrap().1.lines().next().unwrap().parse().unwrap();
    let rt = runtime(true, 1400.0, 1400.0);
    for template in TEAM_TEMPLATES {
        for mate in template.teammates {
            let key = format!("home-template-{}-{}", template.template_id, mate.name);
            let hash = mate.bot.0.encode_utf16().fold(initial, |h, ch| (h ^ u32::from(ch)).wrapping_mul(multiplier));
            assert_eq!(rt.state.bot_stage.seed(&key), Some(f64::from(hash) / divisor),
                "the shown preview seed for {} comes from its shape, not the internal slot key", mate.name);
        }
    }
}

// Capture only the real Home window. The tooling crop is derived from the mounted section.
#[test]
fn render_job157_team_templates() {
    let Some(out) = std::env::var_os("LOCUST_JOB157_TEMPLATES").map(std::path::PathBuf::from) else { return };
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    std::fs::create_dir_all(&out).unwrap();
    fn working() -> State {
        let mut s = test_home();
        s.home.template_job = Some(("software", std::path::PathBuf::new(), s.team.sibling()));
        s
    }
    fn refused() -> State {
        let mut s = test_home();
        s.home.template_problem = Some("The fixture refused Wren.".into());
        s
    }
    use rune::tooling::{AppSpec, Args, headless};
    let modes: [(&str, fn() -> State, &str, &str); 16] = [
        ("rest", test_home, "", ""),
        ("card-hover", test_home, "home-template-software", "move"),
        ("card-held", test_home, "home-template-software", "down"),
        ("card-focus", test_home, "home-template-software", "tab"),
        ("chip-hover", test_home, "home-templates-new-teammate", "move"),
        ("chip-held", test_home, "home-templates-new-teammate", "down"),
        ("chip-focus", test_home, "home-templates-new-teammate", "tab"),
        ("image-hover", test_home, "home-team-from-image", "move"),
        ("image-held", test_home, "home-team-from-image", "down"),
        ("image-focus", test_home, "home-team-from-image", "tab"),
        ("working", working, "", ""),
        ("disabled-hover", working, "home-template-money", "move"),
        ("refused", refused, "", ""),
        ("narrow", narrow_home, "", ""),
        ("tight", tight_home, "", ""),
        ("short", test_home, "", ""),
    ];
    let filter = std::env::var("LOCUST_JOB157_TEMPLATES_MODE").ok();
    for theme in ["dark", "light"] {
        for (name, init, target, event) in modes {
            if filter.as_ref().is_some_and(|only| only != name) { continue; }
            let (w, h) = match name {
                "narrow" => (1215.0, 1400.0),
                "tight" => (1400.0, 730.0),
                "short" => (1400.0, 860.0),
                _ => (1400.0, 1400.0),
            };
            let mut rt = runtime(theme == "dark", w, h);
            let file = out.join(format!("templates-{name}-{theme}"));
            let png = file.with_extension("png");
            let tree = file.with_extension("tree");
            let script = file.with_extension("json");
            let data = match event {
                "move" => serde_json::json!([{"t":0.4,"type":"move","key":target}]),
                "down" => serde_json::json!([{"t":0.4,"type":"move","key":target},{"t":0.6,"type":"down","key":target}]),
                "tab" => {
                    let mut tabs = Vec::new();
                    for n in 0..100 {
                        if find(&rt, target).focus_visible { break; }
                        tabs.push(serde_json::json!({"t":0.26 + n as f64 * 0.012,"type":"key","name":"Tab"}));
                        rt.key(rune::Key::Tab.into());
                        rt.frame(1.0/60.0);
                    }
                    assert!(find(&rt, target).focus_visible, "visit {target}");
                    serde_json::Value::Array(tabs)
                }
                _ => serde_json::json!([]),
            };
            std::fs::write(&script, data.to_string()).unwrap();
            let spec = AppSpec { fonts: crate::look::FONTS, families: crate::look::FAMILIES,
                ..AppSpec::new("Home team templates", (w,h), init, crate::view)
            };
            let cli = ["--snap", png.to_str().unwrap(), "--tree", tree.to_str().unwrap(), "--script", script.to_str().unwrap(),
                "--theme", theme, "--at", "1.0", "--scale", "1", "--fps", "12"];
            headless(rune::App::new(spec).srgb_blend(true).font_smoothing(type_::SMOOTHING).tab_visits_controls(true),
                Args::parse_from(cli.into_iter().map(str::to_owned).collect()));
        }
    }
}
