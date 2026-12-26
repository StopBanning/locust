//! The size Electron gives Home's column, and so its cover, bots and team cards.
use super::*;
use rune::{Env, Runtime};

const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn clamp() -> [f32; 3] {
    let value = TOKENS.split("--lc-thread-max-width:").nth(1).unwrap().split(';').next().unwrap().trim();
    let parts: Vec<&str> = value.trim_start_matches("clamp(").trim_end_matches(')').split(',').map(str::trim).collect();
    let number = |text: &str| text.trim_end_matches("px").trim_end_matches("vw").parse::<f32>().unwrap();
    [number(parts[0]), number(parts[1]), number(parts[2])]
}

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn window(width: f32) -> Box<Runtime<State>> {
    window_at(width, 800.0)
}

fn window_at(width: f32, height: f32) -> Box<Runtime<State>> {
    let mut rt = unsettled(width, height);
    for _ in 0..30 {
        rt.frame(0.05);
    }
    rt
}

/// Built in a call of its own, so its state is not on the stack while the window is drawn.
#[inline(never)]
fn unsettled(width: f32, height: f32) -> Box<Runtime<State>> {
    let mut s = State::default();
    crate::apply_team(&mut s, vec![crate::Teammate {
        id: "tm_wren".into(), name: "Wren".into(), role: "Custom".into(), runtime: None, model: None, account: None,
        busy: false, runs_in: String::new(), folder: None,
    }]);
    s.demo = true;
    s.window_focused = true;
    s.settings_panel.agents = Some(Vec::new());
    crate::pages::show(&mut s, crate::pages::Page::Home);
    Box::new(Runtime::new(s, crate::view, (width, height), Env::new(true, 1.0)))
}

// case: .lc-empty__inner takes the thread's width curve, 68% of the window between 760 and 840
#[test]
fn homes_column_follows_electrons_width_curve() {
    let [floor, vw, ceiling] = clamp();
    for width in [1000.0, 1215.0, 1400.0, 1700.0] {
        let rt = window(width);
        let column = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("home-column")).expect("Home's column").rect;
        let want = (width * vw / 100.0).clamp(floor, ceiling);
        assert!((column[2] - want).abs() <= 1.0, "{width}: the column is {}, Electron's is {want}", column[2]);
    }
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect
}

/// The text between the first `open` after `from` and the next closing brace.
fn block<'a>(source: &'a str, from: &str, open: &str) -> &'a str {
    source.split_once(from).unwrap().1.split_once(open).unwrap().1.split_once('}').unwrap().0
}

fn px(block: &str, property: &str) -> Vec<f32> {
    block
        .split_once(&format!("{property}:"))
        .unwrap()
        .1
        .split(';')
        .next()
        .unwrap()
        .split_whitespace()
        .map(|word| word.trim_end_matches("px").parse().unwrap())
        .collect()
}

// case: @media (max-height: 860px) draws the cover at --lc-cover-fit of its size and hands the height back
#[test]
fn a_short_window_draws_the_cover_at_electrons_fit() {
    let fit = SHELL.split_once("--lc-cover-fit: ").unwrap().1.split(';').next().unwrap().parse::<f64>().unwrap();
    let limit = SHELL
        .split_once("@media (max-height: ")
        .map(|_| {
            let from = SHELL.find("--lc-cover-fit: ").unwrap();
            let media = &SHELL[..from];
            let at = media.rfind("@media (max-height: ").unwrap() + "@media (max-height: ".len();
            media[at..].split("px").next().unwrap().parse::<f32>().unwrap()
        })
        .unwrap();
    for (height, fitted) in [(limit, true), (limit + 1.0, false)] {
        let rt = window_at(1215.0, height);
        let fit_state = &rt.state.home.fit;
        let plain = locust_core::home_cover::cover_place(fit_state.card_width.unwrap(), fit_state.grow.unwrap_or(1.0));
        let want = plain.height * if fitted { fit } else { 1.0 };
        let got = f64::from(rect(&rt, "home-cover")[3]);
        assert!((got - want).abs() < 0.5, "{height} tall: the cover is {got} high, Electron's is {want}");
    }
}

// case: the team card's own box, the tight rule's and the short window's
#[test]
fn a_team_cards_box_follows_the_stylesheets_three_rules() {
    let card = block(SHELL, "\n.lc-hometeam__card {", "\n");
    let normal_min = px(&format!("{card}\n}}"), "min-height")[0];
    let normal_pad = px(&format!("{card}\n}}"), "padding");
    assert_eq!((normal_min, normal_pad.clone()), (76.0, vec![12.0, 10.0, 12.0, 14.0]));
    assert_eq!(card_box(false, false), (normal_min, normal_pad[0], normal_pad[3]));
    let tight = block(SHELL, ".lc-empty.is-tight .lc-hometeam__card {", "\n");
    let tight = format!("{tight}\n}}");
    let short = block(SHELL, "  .lc-empty .lc-hometeam__card {", "\n");
    let short = format!("{short}\n}}");
    let (short_min, short_pad) = (px(&short, "min-height")[0], px(&short, "padding"));
    assert_eq!(card_box(true, false), (short_min, short_pad[0], short_pad[3]));
    // Tight is the more specific rule: its height and its vertical padding win, the short rule's left padding stays.
    assert_eq!(card_box(true, true), (px(&tight, "min-height")[0], px(&tight, "padding-top")[0], short_pad[3]));
    assert_eq!(card_box(false, true), (px(&tight, "min-height")[0], px(&tight, "padding-top")[0], normal_pad[3]));
}

// case: a drawn card in a short window takes the short rule's left padding, a tall window's card the card's own
#[test]
fn a_short_windows_drawn_card_insets_its_face_by_the_short_rule() {
    let pad_left = |rule: &str| px(&format!("{}\n}}", block(SHELL, rule, "\n")), "padding")[3];
    let (normal_left, short_left) = (pad_left("\n.lc-hometeam__card {"), pad_left("  .lc-empty .lc-hometeam__card {"));
    assert!(normal_left != short_left, "the two rules differ, so the drawn inset can show which one the card took");
    let inset = |rt: &Runtime<State>| rect(rt, "home-card-name-tm_wren")[0] - rect(rt, "home-card-tm_wren")[0];
    let (short, tall) = (window_at(1215.0, 800.0), window_at(1215.0, 1200.0));
    assert!((inset(&tall) - inset(&short) - (normal_left - short_left)).abs() < 0.5, "tall {} short {}", inset(&tall), inset(&short));
}

// case: .lc-empty__inner's auto margins centre Home when there is room and let it scroll when there is none
#[test]
fn home_is_centred_when_it_fits_and_scrolls_from_its_top_when_it_does_not() {
    assert!(SHELL.contains("margin-top: auto;\n  margin-bottom: auto;"));
    let roomy = window_at(1215.0, 1600.0);
    let (above, below) = (rect(&roomy, "home-room-above")[3], rect(&roomy, "home-room-below")[3]);
    assert!(above > 1.0 && (above - below).abs() <= 1.0, "room above {above}, below {below}");
    let cramped = window_at(1215.0, 420.0);
    assert_eq!((rect(&cramped, "home-room-above")[3], rect(&cramped, "home-room-below")[3]), (0.0, 0.0));
}

// case: the short window's team card sits its lines on line-height 1.2
#[test]
fn a_short_windows_team_card_lines_sit_on_electrons_line_height() {
    let line = SHELL.split_once("  .lc-empty .lc-hometeam__card {").unwrap().1.split_once("line-height: ").unwrap().1.split(';').next().unwrap().parse::<f32>().unwrap();
    let size = TOKENS.split("--lc-text-teammate-name: ").nth(1).unwrap().split("px").next().unwrap().parse::<f32>().unwrap();
    let short = window_at(1215.0, 800.0);
    assert!((rect(&short, "home-card-name-tm_wren")[3] - size * line).abs() < 0.5);
    let tall = window_at(1215.0, 1200.0);
    assert!(rect(&tall, "home-card-name-tm_wren")[3] > size * line + 1.0, "a window past 860 keeps the looser lines");
}

// case: HomeCover.tsx:435–453,487–495,511–528 and shell.css:23978–23985
#[test]
fn a_short_stock_cover_transforms_the_rounded_css_boxes() {
    use locust_core::home_cover::{COVER_CAST, COVER_FACE, COVER_MACHINE};
    let rt = window(1219.0);
    let [x, y, width, _] = rect(&rt, "home-cover");
    let fit = SHELL.split_once("--lc-cover-fit: ").unwrap().1.split(';').next().unwrap().parse::<f32>().unwrap();
    // HomeCover measures the integer clientWidth, rounds the local boxes, then CSS scales about the card's top centre.
    let fit_state = &rt.state.home.fit;
    let at = locust_core::home_cover::cover_place(f64::from(width.round()), fit_state.grow.unwrap_or(1.0));
    let r = |v: f64| (v * at.drawn + 0.5).floor() as f32;
    let expected = |left, top, wide, high| [
        x + width * (1.0 - fit) / 2.0 + (at.origin_x as f32 + r(left)) * fit,
        y + r(top) * fit,
        r(wide) * fit,
        r(high) * fit,
    ];
    let close = |key: &str, want: [f32; 4]| {
        let got = rect(&rt, key);
        for (g, w) in got.into_iter().zip(want) {
            assert!((g - w).abs() < 0.03, "{key}: {got:?} should be {want:?}");
        }
    };
    let m = COVER_MACHINE;
    close("home-cover-machine", expected(m.x, m.y, m.width, m.height));
    for mate in COVER_CAST {
        close(&format!("home-cover-face-{}", mate.key), expected(mate.x, mate.y, COVER_FACE, COVER_FACE));
    }
}

// case: HomeCover.tsx:487–497 and shell.css:5102–5127,5131–5141,23978–23985
#[test]
fn the_stock_glass_and_its_scanlines_start_inside_the_scaled_bezel() {
    let bezel = block(SHELL, "\n.lc-cover__machine {", "\n");
    let glass_css = block(SHELL, "\n.lc-cover__glass {", "\n");
    let fit = SHELL.split_once("--lc-cover-fit: ").unwrap().1.split(';').next().unwrap().parse::<f32>().unwrap();
    let px_before = |b: &str, marker: &str| b.split_once(marker).unwrap().1.split("px").next().unwrap().parse::<f32>().unwrap();
    for (height, fit) in [(800.0, fit), (1200.0, 1.0)] {
        let rt = window_at(1219.0, height);
        let m = rect(&rt, "home-cover-machine");
        let glass = rect(&rt, "home-cover-glass");
        let scan = rect(&rt, "home-cover-scan");
        let at = locust_core::home_cover::cover_place(f64::from(rect(&rt, "home-cover")[2].round()), rt.state.home.fit.grow.unwrap_or(1.0));
        let padding = (px_before(bezel, "padding: calc(") * at.drawn as f32 + px_before(bezel, "border: ")) * fit;
        let rim = px_before(glass_css, "border: ") * fit;
        for (inner, outer, inset) in [(glass, m, padding), (scan, glass, rim)] {
            let offsets = [inner[0] - outer[0], inner[1] - outer[1], outer[0] + outer[2] - inner[0] - inner[2], outer[1] + outer[3] - inner[1] - inner[3]];
            for side in offsets {
                assert!((side - inset).abs() < 0.03, "{height}: inset {offsets:?} should be {inset}");
            }
        }
    }
}

// FirstLaunch.tsx:329–348: Home opens at its cover even when it overflows.
// A reader who scrolled down to the end follows a subsequent change in
// content height there, until they scroll away. Use real wheel gestures.
#[test]
fn home_follows_later_content_growth_only_after_the_reader_scrolls_to_its_end() {
    let mut rt = window_at(1215., 420.);
    fn settle_page(rt: &mut Runtime<State>) {
        for _ in 0..40 { rt.frame(0.05); }
    }
    fn add_mate(rt: &mut Runtime<State>) {
        rt.update(|s, _| {
            // Fill another whole three-column team row, not only a cell
            // of the one already measured.
            for _ in 0..3 {
                let n = s.teammates.len();
                let mut next = s.teammates[0].clone();
                next.id = format!("fixture-{n}");
                next.name = format!("Fixture {n}");
                s.teammates.push(next);
            }
        });
        settle_page(rt);
    }
    fn wheel(rt: &mut Runtime<State>, dy: f32) {
        let [x,y,w,h] = rect(rt, "home-pane");
        rt.wheel(x + w/2., y + h/2., dy);
        settle_page(rt);
    }
    assert_eq!(rt.scroll_at_bottom("home-pane"), Some(false), "the short Home opens at the cover");
    let top = rect(&rt, "home-column")[1];
    add_mate(&mut rt);
    assert_eq!(rt.scroll_at_bottom("home-pane"), Some(false), "more content cannot jump an untouched Home to its end");
    assert!((rect(&rt, "home-column")[1] - top).abs() <= 1.0);

    wheel(&mut rt, -10_000.);
    assert_eq!(rt.scroll_at_bottom("home-pane"), Some(true), "a real wheel reached the end");
    let before_growth = rect(&rt, "home-column")[1];
    add_mate(&mut rt);
    assert_eq!(rt.scroll_at_bottom("home-pane"), Some(true), "new content follows the reader's chosen end");
    assert!(rect(&rt, "home-column")[1] < before_growth, "the actual displayed column followed its now-lower end");

    wheel(&mut rt, 10_000.);
    assert_eq!(rt.scroll_at_bottom("home-pane"), Some(false));
    let top = rect(&rt, "home-column")[1];
    add_mate(&mut rt);
    assert_eq!(rt.scroll_at_bottom("home-pane"), Some(false), "scrolling away releases end-following");
    assert!((rect(&rt, "home-column")[1] - top).abs() <= 1.0);

    wheel(&mut rt, -10_000.);
    assert_eq!(rt.scroll_at_bottom("home-pane"), Some(true));
    rt.update(|s,_| crate::pages::show(s, crate::pages::Page::Team));
    settle_page(&mut rt);
    rt.update(|s,_| crate::pages::show(s, crate::pages::Page::Home));
    settle_page(&mut rt);
    assert_eq!(rt.scroll_at_bottom("home-pane"), Some(false), "a new visit opens at its cover again");
}

// HomeCover.tsx:49–50,119,127,227–256,435–453,487–528; shell.css:
// 5033–5059,23978–23985. The transparent cover must reserve the reach over
// its own top, neither draw a second border nor clip a mascot above it.
#[test]
fn job235_home_machine_cover_keeps_the_real_cast_above_its_borderless_box() {
    for (width,height) in [(1120.0,720.0),(1240.0,960.0)] {
        let rt=reference_home_window(width,height);
        let elements=rt.elements();
        let get=|key:&str| elements.iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key)).unwrap();
        let cover=get("home-cover");
        let sections=get("home-sections");
        assert_eq!(cover.border_width,0.0);
        assert_eq!(cover.fill,rune::Color::TRANSPARENT);
        let fit=if height<=860.0 {0.86}else{1.0};
        let draw=f64::from(cover.rect[3])/254.0/fit;
        let reach=(48.0*draw*fit) as f32;
        assert!((cover.rect[1]-sections.rect[1]-reach).abs()<0.75,"cover {:?}, sections {:?}, reach {reach}",cover.rect,sections.rect);

        // Independent component canvas units. Short-window CSS transforms
        // already rounded boxes around the centre, not re-rounding them.
        let w=f64::from(cover.rect[2]);
        let scale=(w.round()/960.0*1000.0).round()/1000.0;
        let origin=((scale-draw)*960.0/2.0).round();
        let x=|v:f64| (w*(1.0-fit)/2.0+(origin+(v*draw).round())*fit) as f32;
        let y=|v:f64| ((v*draw).round()*fit) as f32;
        let side=y(96.0);
        for (key,gx,gy) in [("wren",245.0,-10.0),("atlas",432.0,-4.0),("sable",619.0,-2.0)] {
            let face=get(&format!("home-cover-face-{key}"));
            let [cx,cy,_,_]=cover.rect;
            let expected=[cx+x(gx),cy+y(gy),side,side];
            assert!(face.rect.iter().zip(expected).all(|(a,b)|(a-b).abs()<1.0),"{key}: actual {:?}, expected {expected:?}",face.rect);
            assert!(face.rect[1]<cover.rect[1],"the mascot reaches over the transparent wrapper");
            assert!(face.visible.iter().zip(face.rect).all(|(a,b)|(a-b).abs()<1.0),"{key}: clipped {:?} of {:?}",face.visible,face.rect);
            eprintln!("home at {width}x{height}: {key} {:?}; cover {:?}; above {reach}",face.rect,cover.rect);
        }
        let m=get("home-cover-machine");
        let expected=[cover.rect[0]+x(200.0),cover.rect[1]+y(86.0),y(560.0),y(162.0)];
        assert!(m.rect.iter().zip(expected).all(|(a,b)|(a-b).abs()<1.0),"machine {:?} expected {expected:?}",m.rect);
        assert!(m.rect[0]>=cover.rect[0]&&m.rect[0]+m.rect[2]<=cover.rect[0]+cover.rect[2]);
        let beam_or_card=rt.instances.iter().any(|i|i.params[1]!=rune::render::KIND_GLYPH
            && i.rect.iter().zip(cover.rect).all(|(a,b)|(a-b).abs()<0.75) && i.border[3]>0.0);
        assert!(!beam_or_card,"the transparent outer cover painted a border");
    }
}

#[inline(never)]
fn reference_home_window(width:f32,height:f32)->Box<Runtime<State>> {
    let mut s=State::default();
    super::home_reference_scene(&mut s);
    s.demo=true;
    s.browser.initialized=true;
    s.window_focused=true;
    let fonts=rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES);
    let mut rt=Box::new(Runtime::with_text(s,crate::view,(width,height),Env::new(true,1.0),fonts));
    for _ in 0..24 {rt.frame(0.1);}
    rt
}

// FirstLaunch.tsx:874 and shell.css:3342–3379,18074–18085,4987–5012.
// A terminal is beside the same actual Home, not a fake narrow column.
// In a constrained pane, the 16px padding and 10px stable track are
// present at BOTH sides, even when growing the viewport removes overflow.
#[test]
fn job235_home_beside_terminal_keeps_its_symmetric_gutters_when_overflow_changes() {
    let mut rt=reference_home_window(1600.0,720.0);
    rt.update(|s,_| {
        s.terminal.preview=Some(crate::terminal::parser(6,40));
        s.terminal.open=true;
        // A real roster large enough that 720px cannot fit, with no runs
        // or external provider. The same data becomes roomy when resized.
        for i in 0..12 {
            s.teammates.push(crate::Teammate {
                id:format!("tm_gutter_{i}"), name:format!("Teammate {i}"),role:"Custom".into(),
                runtime:None,model:None,account:None,busy:false,runs_in:"ask".into(),folder:None,
            });
        }
    });
    for _ in 0..24 {rt.frame(0.1);}
    assert!(rt.find("terminal-panel").is_some());
    let (pane,column)=(rect(&rt,"home-pane"),rect(&rt,"home-column"));
    assert!(pane[2]<840.0+52.0,"terminal actually constrains Home: {pane:?}");
    let expected=pane[2]-2.0*(16.0+10.0);
    assert!(expected>0.0);
    assert!((column[2]-expected).abs()<0.75,"Home {:?} in {:?}; expected {expected}",column,pane);
    assert!((column[0]-pane[0]-26.0).abs()<0.75);
    assert!((pane[0]+pane[2]-column[0]-column[2]-26.0).abs()<0.75);
    assert!(column[3]>pane[3],"the short Home actually overflows: {column:?} {pane:?}");
    let before=column[1];
    rt.wheel(pane[0]+pane[2]/2.0,pane[1]+pane[3]/2.0,-160.0);
    for _ in 0..4 {rt.frame(0.1);}
    assert!(rect(&rt,"home-column")[1]<before-1.0,"the actual Home scroll moved");
    rt.set_viewport((1600.0,2000.0),1.0);
    for _ in 0..24 {rt.frame(0.1);}
    let (tall_pane,tall_col)=(rect(&rt,"home-pane"),rect(&rt,"home-column"));
    assert!(tall_col[3]<=tall_pane[3]+0.75,"the tall Home fits: {tall_col:?} {tall_pane:?}");
    assert!((tall_col[2]-column[2]).abs()<0.75,"width changed as overflow went away");
    assert!((tall_col[0]-tall_pane[0]-26.0).abs()<0.75);
    assert!((tall_pane[0]+tall_pane[2]-tall_col[0]-tall_col[2]-26.0).abs()<0.75);
    eprintln!("Home beside terminal: short {column:?} in {pane:?}; tall {tall_col:?} in {tall_pane:?}");
}
