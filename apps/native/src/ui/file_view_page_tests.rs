use super::*;

const HTML: &str = "<!doctype html>\n<html lang=\"en\">\n<title>File viewer fixture</title>\n<h1>File viewer fixture</h1>\n<p>A page beside the conversation.</p>\n</html>\n";
const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const COMPONENT: &str = include_str!("../../../desktop/src/renderer/src/components/FileViewer.tsx");

struct Folder(PathBuf);
impl Drop for Folder {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn fixture(dark: bool) -> (Folder, rune::Runtime<State>) {
    fixture_with_html(dark, "preview.html", HTML)
}

fn fixture_with_html(dark: bool, name: &str, html: &str) -> (Folder, rune::Runtime<State>) {
    let folder = Folder(std::env::temp_dir().join(format!("file-view-page-{}-{}", std::process::id(), locust_core::invariants::unique_nanos())));
    std::fs::create_dir_all(&folder.0).unwrap();
    std::fs::write(folder.0.join(name), html).unwrap();
    let mut s = State::default();
    if dark { crate::scenes::thread_rich_scene(&mut s); } else { crate::scenes::thread_rich_light_scene(&mut s); }
    s.demo = false;
    s.ledger.as_mut().unwrap().header.folder = Some(folder.0.to_string_lossy().into_owned());
    crate::reply_actions::open_file(&mut s, crate::reply_actions::FileTarget { path: name.into(), start: 0, end: 0 });
    crate::reply_actions::wait_for_file_open_test(&mut s);
    let mut rt = rune::Runtime::with_text(s, crate::view, (1219.0, 800.0), rune::Env::new(dark, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono")));
    rt.frame(0.25);
    (folder, rt)
}

fn info(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}
fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.25);
}
fn take_commands(s: &State) -> Vec<Command> {
    let mut host = crate::invariants::lock(s.file_view_page.host.as_ref().expect("isolated host"));
    host.tabs.first_mut().expect("local preview tab").commands.drain(..).collect()
}

// FileViewer.tsx:104–109,326–334; App.tsx:2336–2341. This witness uses only the existing mount and
// ledger routes so the same test compiles unchanged on the old product and witnesses its missing frame.
#[test]
fn a_real_html_file_opens_running_inside_file_viewer_on_first_frame() {
    let (_folder, rt) = fixture(true);
    assert!(rt.find("file-reader").is_some(), "the file reached its real viewer");
    assert!(rt.find("file-reader/frame").is_some(), "missing file-reader/frame");
    assert!(rt.find("file-reader/point").is_some(), "Point is in the FileViewer heading");
    assert!(rt.find("file-reader/reload").is_some(), "Reload is in the FileViewer heading");
    assert!(rt.find("browser-viewport").is_none(), "no parallel Browser was opened");
}

// FileViewer.tsx:157–184,319–335, shell.css:21152–21183,21241–21247 and App.tsx:2336–2341.
#[test]
fn opening_html_mounts_its_own_surface_and_only_page_has_point_or_reload() {
    assert!(COMPONENT.contains("key={reloads}") && CSS.contains(".lc-viewer__pagetabs .lc-button"));
    let rule = CSS.split_once(".lc-viewer__action,").unwrap().1.split_once('}').unwrap().0;
    let padding: f32 = rule.split_once("padding: ").unwrap().1.split_once("px").unwrap().0.parse().unwrap();
    let point_icon: f32 = COMPONENT.split_once("<Icon name=\"target\" size={").unwrap().1.split_once('}').unwrap().0.parse().unwrap();
    let expected_action = point_icon + 2.0 * padding;
    for dark in [true, false] {
        let (_folder, mut rt) = fixture(dark);
        let frame = info(&rt, "file-reader/frame");
        let pane = info(&rt, "file-reader");
        assert!(frame.rect[0] >= pane.rect[0] && frame.rect[0] + frame.rect[2] <= pane.rect[0] + pane.rect[2]);
        let order = ["file-reader/name", "file-reader/page", "file-reader/source", "file-reader/point", "file-reader/reload", "file-reader/close"]
            .map(|key| info(&rt, key).rect[0]);
        assert!(order.windows(2).all(|p| p[0] < p[1]), "{order:?}");
        assert!((info(&rt, "file-reader/point").rect[2] - expected_action).abs() < 0.01);
        assert!((info(&rt, "file-reader/reload").rect[2] - expected_action).abs() < 0.01);
        assert!(rt.find("file-reader/code").is_none());
        assert!(crate::invariants::lock(&rt.state.browser.host).tabs.is_empty());
        let [Command::Load(address)]: [Command; 1] = take_commands(&rt.state).try_into().expect("one isolated load") else { panic!("not a local preview load") };
        assert!(address.starts_with("locust-page://") && address.ends_with("/preview.html"), "{address}");
        assert_eq!(crate::invariants::lock(rt.state.file_view_page.host.as_ref().unwrap()).read_preview(rt.state.file_view_page.tab.unwrap(), &address, &address).body, HTML.as_bytes());
        let old = rt.state.file_view_page.tab;
        {
            let mut host = crate::invariants::lock(rt.state.file_view_page.host.as_ref().unwrap());
            host.tabs.first_mut().unwrap().url = address.replace("preview.html", "visited.html");
        }
        press(&mut rt, "file-reader/reload");
        assert_ne!(rt.state.file_view_page.tab, old, "Electron remounts the frame");
        // FileViewer.tsx:180,319–335 increments the frame key and restarts its
        // original source. A Native remount also revokes the prior grant.
        let [Command::Load(reloaded)]: [Command; 1] = take_commands(&rt.state).try_into().expect("one remounted load") else { panic!("not a reloaded preview") };
        assert!(reloaded.starts_with("locust-page://") && reloaded.ends_with("/preview.html"), "{reloaded}");
        assert_ne!(reloaded, address, "a remounted frame must have a fresh origin");
        {
            let host = crate::invariants::lock(rt.state.file_view_page.host.as_ref().unwrap());
            let new = rt.state.file_view_page.tab.unwrap();
            assert_eq!(host.read_preview(old.unwrap(), &address, &address).status, 404);
            assert_eq!(host.read_preview(new, &reloaded, &address).status, 404);
            assert_eq!(host.read_preview(new, &address, &reloaded).status, 404);
            let received = host.read_preview(new, &reloaded, &reloaded);
            assert_eq!(received.status, 200);
            assert_eq!(received.body, HTML.as_bytes(), "Reload uses the original source, not the visited page");
        }
        press(&mut rt, "file-reader/source");
        assert!(rt.find("file-reader/code").is_some());
        for control in ["file-reader/frame", "file-reader/point", "file-reader/reload"] { assert!(rt.find(control).is_none(), "{control}"); }
        assert!(crate::invariants::lock(rt.state.file_view_page.host.as_ref().unwrap()).tabs.is_empty());
        press(&mut rt, "file-reader/page");
        assert!(matches!(take_commands(&rt.state)[..], [Command::Load(_)]));
    }
}

fn css_value(rule: &str, property: &str) -> &'static str {
    let body = CSS.split_once(rule).unwrap().1.split_once('}').unwrap().0;
    body.split(';').map(str::trim).find_map(|decl| {
        let (name, value) = decl.split_once(':')?;
        (name == property).then(|| value.trim())
    }).unwrap_or_else(|| panic!("missing {property} in {rule}"))
}

fn css_token(value: &str) -> &str {
    value.strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap()
}

// FileViewer.tsx:363–370; ColouredCode.tsx:30–46; shell.css:1544–1561,21192–21197,21484–21491.
// The full window opens a disk fixture and presses its Source tab. The wide line must move inside
// the pre, never resize the pane; the source includes its whitespace, with no prepended numbers.
#[test]
fn html_source_is_unnumbered_coloured_mono_and_scrolls_inside_its_own_pre() {
    let body = format!("<!doctype html>\n<html lang=\"en\">\n  <!-- A comment. -->\n  <p class=\"hero\">café &amp; {}</p>\n</html>\n", "wide ".repeat(100));
    let rule = "\n.lc-viewer__code {";
    assert_eq!(css_value(rule, "white-space"), "pre");
    assert_eq!(css_value(rule, "overflow-x"), "auto");
    assert_eq!(css_token(css_value(rule, "font-family")), "font-mono");
    for (dark, name) in [(true, "preview.html"), (false, "preview.htm")] {
        let (_folder, mut rt) = fixture_with_html(dark, name, &body);
        let _ = take_commands(&rt.state);
        press(&mut rt, "file-reader/source");
        rt.frame(0.50); // Read the paint after the mounted pane's transition settles.
        let code = info(&rt, "file-reader/html-source");
        let scroll = info(&rt, "file-reader/html-source-scroll");
        let pane = info(&rt, "file-reader");
        let ground = crate::look::tokens(dark);
        let font_px = ground.px(css_token(css_value(rule, "font-size")));
        let leading: f32 = css_value(rule, "line-height").parse().unwrap();
        assert_eq!(code.text.as_deref(), Some(body.as_str()), "authored bytes, not numbered rows");
        assert_eq!(code.text_color, Some(ground.color(css_token(css_value(rule, "color")))));
        let a11y: Vec<serde_json::Value> = serde_json::from_str(&rt.a11y_json()).unwrap();
        assert_eq!(a11y.iter().find(|e| e["p"] == code.path).unwrap()["s"].as_f64(), Some(f64::from(font_px)));
        assert!((code.rect[3] - body.lines().count() as f32 * font_px * leading).abs() < 0.2,
            "a source line never wraps: {:?}", code.rect);
        assert!(code.rect[2] > scroll.rect[2] + 120.0, "the code is wider than its pre, not the viewer");
        assert!(scroll.rect[0] >= pane.rect[0] && scroll.rect[0] + scroll.rect[2] <= pane.rect[0] + pane.rect[2]);
        // Shiki's pinned HTML grammar gives tags/quoted values string-expression,
        // attributes function, assignment keyword and comments comment (codeColors.ts:37,140–143,171–173).
        let painted: Vec<_> = rt.instances.iter().filter_map(|instance| {
            let cx = instance.rect[0] + instance.rect[2] * 0.5;
            let cy = instance.rect[1] + instance.rect[3] * 0.5;
            (instance.params[1] == rune::render::KIND_GLYPH
                && cx >= scroll.rect[0] && cx < scroll.rect[0] + scroll.rect[2]
                && cy >= scroll.rect[1] && cy < scroll.rect[1] + scroll.rect[3]).then_some(instance.fill)
        }).collect();
        for property in ["--shiki-token-string-expression", "--shiki-token-function", "--shiki-token-keyword", "--shiki-token-comment"] {
            let ink = ground.color(css_token(css_value(".lc-code,\n.lc-viewer__code,\n.lc-diff {", property)));
            let forms = [ink.premul(1.0), ink.premul_srgb(1.0)];
            assert!(painted.iter().any(|got| forms.iter().any(|want|
                got.iter().zip(want).all(|(x, y)| (x - y).abs() < 2e-3))),
                "source ink {property}, dark={dark}; expected {forms:?}, first glyphs {:?}", &painted[..painted.len().min(20)]);
        }
        rt.wheel_xy(scroll.rect[0] + 100.0, scroll.rect[1] + 28.0, -180.0, 0.0);
        rt.frame(0.55);
        rt.frame(0.65);
        assert!(info(&rt, "file-reader/html-source").rect[0] < code.rect[0] - 20.0);
        assert_eq!(info(&rt, "file-reader").rect, pane.rect, "only the pre scrolls sideways");
    }
}

// FileViewer.tsx:118–138,167–177,320–324; App.tsx:11191–11201; Composer.tsx:1367–1370.
#[test]
fn point_in_the_viewer_inserts_the_quote_without_sending_or_losing_typed_words() {
    let (_folder, mut rt) = fixture(true);
    let _ = take_commands(&rt.state);
    rt.state.draft.replace_text("My own question");
    press(&mut rt, "file-reader/point");
    let [Command::Point { reply }]: [Command; 1] = take_commands(&rt.state).try_into().expect("one Point") else { panic!("not Point") };
    assert_eq!(info(&rt, "file-reader/pagehint").text.as_deref(), Some(HINT));
    assert_eq!(info(&rt, "file-reader/point").label.as_deref(), Some(STOP));
    let raw = serde_json::json!({"selector":"h1","html":"<h1>File viewer fixture</h1>","rect":{"x":4,"y":4,"width":70,"height":15}, "viewport":{"width":520,"height":590}});
    let part = locust_core::browser_point::read_browser_point(&raw, "locust-page://fixture/preview.html").unwrap();
    reply.send(PointAnswer::Picked { point: part.point, png: None }).unwrap();
    assert!(poll(&mut rt.state, &mut Tx::default()));
    assert_eq!(rt.state.draft.text, "> About this part of preview.html: `h1`\n> ```html\n> <h1>File viewer fixture</h1>\n> ```\n\nMy own question");
    rt.frame(0.25);
    assert!(rt.find("file-reader/pagehint").is_none());
}

// FileViewer.tsx:126–129: Point hands the keyboard to the page. Escape
// must reach that precise pending pick, not the composer's draft.
#[test]
fn job226_point_gives_the_preview_focus_and_escape_reaches_that_page() {
    let (_folder, mut rt) = fixture(true);
    rt.on_key = Some(crate::on_key);
    let _ = take_commands(&rt.state);
    rt.state.draft.replace_text("Keep my draft");
    rt.update(|_, tx| tx.focus_key("composer"));
    rt.frame(0.25);
    assert!(info(&rt, "composer").focused, "the composer had the keyboard before Point");
    press(&mut rt, "file-reader/point");
    let [Command::Point { reply }]: [Command; 1] = take_commands(&rt.state).try_into().expect("one Point") else { panic!("not Point") };
    assert!(info(&rt, "file-reader/frame").focused, "Point took the keyboard to the actual preview");
    assert!(!info(&rt, "composer").focused);
    rt.key(Key::Escape.into());
    rt.frame(0.25);
    assert!(matches!(take_commands(&rt.state)[..], [Command::CancelPoint]), "Escape reached this pick once");
    reply.send(PointAnswer::Nothing).unwrap();
    rt.update(|s, tx| { poll(s, tx); });
    rt.frame(0.25);
    assert_eq!(info(&rt, "file-reader/point").label.as_deref(), Some(POINT));
    assert!(rt.find("file-reader/pagehint").is_none());
    assert_eq!(rt.state.draft.text, "Keep my draft");
}

// FileViewer.tsx:111–125: cancellation and teardown never apply to a different view.
#[test]
fn pointing_stops_on_a_second_press_and_cannot_answer_after_the_viewer_closes() {
    let (_folder, mut rt) = fixture(false);
    let _ = take_commands(&rt.state);
    press(&mut rt, "file-reader/point");
    let [Command::Point { reply }]: [Command; 1] = take_commands(&rt.state).try_into().expect("one Point") else { panic!("not Point") };
    press(&mut rt, "file-reader/point");
    assert!(matches!(take_commands(&rt.state)[..], [Command::CancelPoint]));
    crate::on_key(&mut rt.state, &KeyEvent { key: Key::Escape, mods: Default::default() }, &mut Tx::default());
    assert!(matches!(take_commands(&rt.state)[..], [Command::CancelPoint]), "Escape also reaches only this waiting view");
    press(&mut rt, "file-reader/close");
    assert!(rt.find("file-reader/frame").is_none());
    assert!(reply.send(PointAnswer::Nothing).is_err());
    assert!(crate::invariants::lock(rt.state.file_view_page.host.as_ref().unwrap()).tabs.is_empty());
}

// FileViewer.tsx:319–335; shell.css:21202–21234. A fresh build of the real
// window, then a press of Point, then a host refusal, in both themes.
#[test]
fn the_file_view_point_hint_floats_over_both_frames_without_moving_the_page() {
    let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
    let top = tokens.split_once("--lc-space-4: ").unwrap().1.split_once("px").unwrap().0.parse::<f32>().unwrap();
    assert!(CSS.contains("max-width: calc(100% - 32px);"));
    assert!(CSS.contains(".lc-viewer__pointhint.is-said"));
    for dark in [true, false] {
        let (_folder, mut rt) = fixture(dark);
        let original = info(&rt, "file-reader/frame").rect;
        let _ = take_commands(&rt.state);
        press(&mut rt, "file-reader/point");
        let pin = |rt: &rune::Runtime<State>, key| info(rt, key).rect;
        let nearly = |a: f32, b: f32| assert!((a - b).abs() < 0.35, "{a} vs {b}");
        assert_eq!(pin(&rt, "file-reader/frame"), original);
        let [x, y, w, _h] = pin(&rt, "file-reader/pagehint");
        nearly(y, original[1] + top);
        nearly(x + w / 2.0, original[0] + original[2] / 2.0);
        assert!(w <= original[2] - 32.);
        let [Command::Point { reply }]: [Command; 1] = take_commands(&rt.state).try_into().unwrap() else { panic!("Point did not reach the frame") };
        reply.send(PointAnswer::Refused { message: "That part was not picked.".into(), blocked: false }).unwrap();
        assert!(rt.update_if(poll), "the real window poll schedules a fresh presentation");
        rt.frame(0.0);
        assert_eq!(pin(&rt, "file-reader/frame"), original);
        let status = info(&rt, "file-reader/pagehint");
        assert_eq!(status.text.as_deref(), Some("That part was not picked."));
        assert_eq!(status.text_color, Some(Look::new(dark).c("amber-text")));
    }
}

// FileViewer.tsx:319–325 and shell.css:21214–21234,25494–25501.
#[test]
fn the_mounted_file_point_hint_is_frosted_only_in_liquid() {
    let css = |selector: &str, token: &str| {
        CSS.split_once(selector).unwrap().1.split_once('}').unwrap().0
            .lines().find_map(|line| line.trim().strip_prefix(token))
            .unwrap().trim().trim_end_matches(';')
    };
    for dark in [true, false] {
        for liquid in [true, false] {
            let (_folder, mut rt) = fixture(dark);
            rt.update(|s, _| {
                s.mac_glass = liquid;
                s.settings_panel.liquid_offered = liquid;
                s.settings_panel.look = if liquid { locust_core::workspace_settings::LookChoice::Liquid } else { locust_core::workspace_settings::LookChoice::Standard };
            });
            rt.frame(0.25);
            press(&mut rt, "file-reader/point");
            // The page's measured width sets the hint's own on the frame after, so it is read once it has settled.
            rt.frame(0.0);
            let hint = info(&rt, "file-reader/pagehint");
            let paint = rt.state.file_view_page.positioned_hint.as_ref()
                .unwrap_or_else(|| panic!("the native hint receives its paint: dark={dark} liquid={liquid} picking={}", rt.state.file_view_page.picking.is_some()));
            let selector = if dark { ":root[data-look='liquid'] {" } else { ":root[data-look='liquid'][data-theme='light'] {" };
            let expected = if liquid {
                crate::look::parse_color(css(selector, "--lc-liquid-float:")).unwrap()
            } else {
                Look::new(dark).c("bg-control")
            };
            // One 8-bit step of alpha apart at most: the sheet's own number and the token it became.
            let same = |a: rune::Color, b: rune::Color| [(a.r, b.r), (a.g, b.g), (a.b, b.b), (a.a, b.a)].iter().all(|(a, b)| (a - b).abs() < 1.0 / 255.0);
            assert!(same(hint.fill, expected), "dark={dark} liquid={liquid}: {:?}, the sheet's {expected:?}", hint.fill);
            assert!(same(paint.fill, expected) && paint.frosted == liquid, "dark={dark} liquid={liquid}: {:?}", paint.fill);
            let blur = rt.instances.iter().any(|i| i.params[1] == rune::render::KIND_BACKDROP_BLUR
                && i.rect.iter().zip(hint.rect).all(|(px, pt)| (px / i.params[3] - pt).abs() <= 1.0));
            assert_eq!(blur, liquid, "dark={dark}: {:?}, blurs {:?}", hint.rect, rt.instances.iter()
                .filter(|i| i.params[1] == rune::render::KIND_BACKDROP_BLUR).map(|i| i.rect).collect::<Vec<_>>());
        }
    }
}

// App.tsx:2341–2343 stays on the source when the page is refused; the reason it swallows is shown as DocPreview.tsx:57,64
// shows it, in `.lc-viewer__refusal`'s ink (shell.css:21690–21695).
#[test]
fn a_page_that_cannot_be_shown_gives_way_to_its_source_and_says_why() {
    const APP: &str = include_str!("../../../desktop/src/renderer/src/App.tsx");
    assert!(APP.contains("if (page.ok) setViewingFile("));
    assert_eq!(css_value("\n.lc-viewer__refusal {", "color"), "var(--lc-amber-text)");
    let said = |rt: &rune::Runtime<State>, words: &str| rt.elements().into_iter()
        .find(|e| !e.exiting && e.role == "status" && e.text.as_deref() == Some(words));
    let why = locust_core::page_preview::rules::NOT_ISOLATED;
    for dark in [true, false] {
        let (_folder, mut rt) = fixture(dark);
        let _ = take_commands(&rt.state);
        let host = rt.state.file_view_page.host.clone().unwrap();
        // A link it may not follow, or a file that was not saved, is said over the page, which goes on running.
        for trouble in [locust_core::page_preview::rules::STAYED, "That file was not saved: no room"] {
            crate::invariants::lock(&host).say(trouble.into());
            assert!(rt.update_if(poll));
            rt.frame(0.25);
            assert!(said(&rt, trouble).is_some(), "{trouble}");
            assert!(rt.find("file-reader/frame").is_some(), "the page still runs");
        }
        // What browser_mac says when the isolation cannot be installed.
        let tab = rt.state.file_view_page.tab.unwrap();
        crate::invariants::lock(&host).cannot_show(tab, why);
        assert!(rt.update_if(poll), "the window draws the reason");
        rt.frame(0.25);
        let line = said(&rt, why).expect("the reason is on screen");
        assert_eq!(line.text_color, Some(Look::new(dark).c("amber-text")));
        assert!(rt.find("file-reader/frame").is_none(), "no blank page is left standing");
        assert!(rt.find("file-reader/code").is_some(), "its source is shown instead");
        assert!(!rt.update_if(poll), "said once: the window rests");
        // Page tries again, and an empty page that does run has nothing said over it.
        press(&mut rt, "file-reader/page");
        assert!(rt.find("file-reader/frame").is_some() && said(&rt, why).is_none());
        assert!(matches!(take_commands(&rt.state)[..], [Command::Load(_)]));
    }
}

#[test]
fn the_point_hint_is_as_much_larger_as_the_window_shows_everything() {
    let hint = PointHint {
        rect: [100.0, 40.0, 200.0, 24.0], words: "Point at a part".into(), horizontal: 8.0, vertical: 4.0, radius: 6.0, size: 13.0,
        ink: rune::Color::WHITE, fill: rune::Color::WHITE, edge: rune::Color::WHITE, frosted: true,
        shadow: Some(rune::Shadow { x: 0.0, y: 2.0, blur: 8.0, spread: 0.0, color: rune::Color::WHITE, inset: false }),
    };
    assert_eq!(hint.in_window(1.0), hint);
    let large = hint.in_window(1.5);
    assert_eq!(large.rect, [150.0, 60.0, 300.0, 36.0]);
    assert_eq!((large.horizontal, large.vertical, large.radius, large.size), (12.0, 6.0, 9.0, 19.5));
    let shadow = large.shadow.unwrap();
    assert_eq!((shadow.y, shadow.blur), (3.0, 12.0));
    assert_eq!((large.words, large.frosted), (hint.words, true));
}
