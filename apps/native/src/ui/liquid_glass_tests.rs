//! the-whole-window-can-be-liquid-glass.test.ts and the two panel cases of
//! the-look-is-offered-only-where-it-can-be-drawn.test.tsx, drawn: the whole window headless with the look chosen,
//! offered or not, read through Rune's `ElementInfo::material` (the local patch in RUNE.md).
use super::*;
use locust_core::workspace_settings::{
    liquid_from_arguments, load_appearance, save_appearance, AppearancePrefs, GlassGround, ThemeChoice,
};
use rune::{Env, Runtime, SystemMaterial};

const SIZE: (f32, f32) = (1400.0, 900.0);

fn state(look: LookChoice, offered: bool, dark: bool) -> State {
    let mut s = State::default();
    s.mac_glass = true;
    s.appearance = Some(dark);
    s.layout_pref = "wide".to_owned();
    s.settings_panel.look = look;
    s.settings_panel.liquid_offered = offered;
    s
}

fn drawn(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, crate::view, SIZE, Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn materials(rt: &Runtime<State>) -> Vec<(Option<String>, SystemMaterial)> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| Some((e.key.clone(), e.material?))).collect()
}

struct Dir(std::path::PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn store() -> (Dir, crate::store::Store) {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "locust-liquid-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(root.join("native")).unwrap();
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    (Dir(root), store)
}

// case: the look is kept beside the theme, Standard when it is missing or unreadable, and saving one keeps the other
#[test]
fn the_look_is_kept_beside_the_theme_standard_when_missing_or_unreadable_and_saving_one_keeps_the_other() {
    let (_dir, store) = store();
    assert_eq!(load_appearance(&store).look, LookChoice::Standard, "missing");
    std::fs::write(store.root().join("appearance.json"), "not json").unwrap();
    assert_eq!(load_appearance(&store).look, LookChoice::Standard, "unreadable");
    std::fs::write(store.root().join("appearance.json"), r#"{"look":"frosted"}"#).unwrap();
    assert_eq!(load_appearance(&store).look, LookChoice::Standard, "unknown");
    let prefs = AppearancePrefs { theme: ThemeChoice::Light, look: LookChoice::Liquid, glass_ground: GlassGround::Desktop };
    save_appearance(&store, prefs).unwrap();
    let read = load_appearance(&store);
    assert_eq!((read.theme, read.look), (ThemeChoice::Light, LookChoice::Liquid));
}

// case: what the glass shows is kept with the look: the desktop unless Rainbow was chosen, and kept by every save
#[test]
fn what_the_glass_shows_is_kept_with_the_look_the_desktop_unless_rainbow_was_chosen() {
    let (_dir, store) = store();
    assert_eq!(load_appearance(&store).glass_ground, GlassGround::Desktop);
    std::fs::write(store.root().join("appearance.json"), r#"{"glassGround":"sparkles"}"#).unwrap();
    assert_eq!(load_appearance(&store).glass_ground, GlassGround::Desktop);
    let prefs = AppearancePrefs { theme: ThemeChoice::Dark, look: LookChoice::Liquid, glass_ground: GlassGround::Rainbow };
    save_appearance(&store, prefs).unwrap();
    assert_eq!(load_appearance(&store), prefs);
}

// case: a window is drawn in it only when it is chosen and offered, and starts marked so from its own command line
#[test]
fn a_window_is_drawn_in_it_only_when_it_is_chosen_and_offered_and_starts_marked_so_from_its_command_line() {
    assert!(draws_liquid(LookChoice::Liquid, true));
    assert!(!draws_liquid(LookChoice::Liquid, false));
    assert!(!draws_liquid(LookChoice::Standard, true));
    assert!(liquid_from_arguments(&["--x", "--locust-look=liquid"]));
    assert!(!liquid_from_arguments(&["--locust-look=standard"]));
    assert!(!liquid_from_arguments::<&str>(&[]));
    // Drawn: chosen and offered, the window's ground is macOS's glass.
    let rt = drawn(state(LookChoice::Liquid, true, true));
    assert_eq!(info(&rt, "app-window").unwrap().material, Some(SystemMaterial::Glass));
    for (look, offered) in [(LookChoice::Liquid, false), (LookChoice::Standard, true)] {
        let rt = drawn(state(look, offered, true));
        assert_eq!(info(&rt, "app-window").unwrap().material, Some(SystemMaterial::Sidebar), "{look:?} offered {offered}");
    }
}

// case: is offered only on a Mac whose glass the addon can reach
#[test]
fn is_offered_only_on_a_mac_whose_glass_view_is_there() {
    assert!(!liquid_offered("windows", false, true));
    assert!(!liquid_offered("linux", false, true));
    assert!(!liquid_offered("macos", false, false), "no NSGlassEffectView before macOS 26");
    assert!(!liquid_offered("macos", true, true), "never in a headless run");
    assert!(liquid_offered("macos", false, true));
    // Nothing offers it until the real window's setup says so.
    assert!(!State::default().settings_panel.liquid_offered);
}

// case: changes the window in place: its material off before the glass goes on, and the lights into the panel
#[test]
fn changes_the_window_in_place_its_material_off_and_the_glass_on() {
    let mut rt = drawn(state(LookChoice::Standard, true, true));
    assert_eq!(materials(&rt), vec![(Some("app-window".to_owned()), SystemMaterial::Sidebar)]);
    rt.state.settings_panel.look = LookChoice::Liquid;
    rt.frame(16.0);
    let now = materials(&rt);
    // The sidebar material is gone, not left under the glass; the window and the panel are glass.
    assert!(now.iter().all(|(_, m)| *m == SystemMaterial::Glass), "{now:?}");
    assert!(now.contains(&(Some("app-window".to_owned()), SystemMaterial::Glass)));
    assert!(now.contains(&(Some("liquid-panel".to_owned()), SystemMaterial::Glass)));
    // Asked again, nothing is laid twice.
    rt.frame(32.0);
    assert_eq!(materials(&rt).len(), 2);
}

// case: goes back exactly: the glass off, the material and the lights where the window was made with them
#[test]
fn goes_back_exactly_the_glass_off_and_the_material_where_the_window_was_made_with_it() {
    let mut rt = drawn(state(LookChoice::Liquid, true, false));
    rt.state.settings_panel.look = LookChoice::Standard;
    rt.frame(16.0);
    assert_eq!(materials(&rt), vec![(Some("app-window".to_owned()), SystemMaterial::Sidebar)]);
    assert!(info(&rt, "liquid-panel").is_none());
    assert_eq!(info(&rt, "sidebar").unwrap().fill, glass_tint(false));
    assert_eq!(info(&rt, "titlebar").unwrap().fill, glass_tint(false));
    // A window that was never on glass (off a Mac) is left alone.
    let mut off = state(LookChoice::Liquid, true, true);
    off.mac_glass = false;
    assert!(materials(&drawn(off)).is_empty());
}

// case: a glass that will not go on leaves the window as it was made
#[test]
fn a_glass_that_is_not_offered_leaves_the_window_as_it_was_made() {
    let rt = drawn(state(LookChoice::Liquid, false, true));
    assert_eq!(materials(&rt), vec![(Some("app-window".to_owned()), SystemMaterial::Sidebar)]);
    assert!(info(&rt, "liquid-panel").is_none());
    assert_eq!(info(&rt, "sidebar").unwrap().fill, glass_tint(true));
}

/// The window as it was made: the sidebar material, its own wash, no panel, and the title bar and lights it came with.
fn assert_as_made(rt: &Runtime<State>) {
    assert_eq!(materials(rt), vec![(Some("app-window".to_owned()), SystemMaterial::Sidebar)]);
    assert!(info(rt, "liquid-panel").is_none());
    assert_eq!(info(rt, "sidebar").unwrap().fill, glass_tint(true));
    assert_eq!(info(rt, "titlebar").unwrap().rect[3], crate::rail::TITLEBAR_HEIGHT);
    assert!(liquid_titlebar(&rt.state).is_none(), "the lights are not moved");
}

// case: a glass that will not go on leaves the window as it was made
// Electron apps/desktop/src/main/the-whole-window-can-be-liquid-glass.test.ts:141-153: the look is chosen and offered,
// and macOS refuses the view, first as the window opens and then as the look is pressed.
#[test]
fn a_glass_macos_refuses_leaves_the_window_as_it_was_made() {
    let (_dir, store) = store();
    let prefs = AppearancePrefs { theme: ThemeChoice::Dark, look: LookChoice::Liquid, glass_ground: GlassGround::Desktop };
    save_appearance(&store, prefs).unwrap();
    let opened = |refuse: bool| {
        REFUSE_GLASS.set(refuse);
        let mut s = state(LookChoice::Standard, true, true);
        crate::composer_wiring::load_startup_appearance(&mut s, &store, "darwin");
        REFUSE_GLASS.set(false);
        assert_eq!(s.settings_panel.look, LookChoice::Liquid, "the choice is kept");
        s.layout_pref = "wide".to_owned();
        s
    };
    assert_as_made(&drawn(opened(true)));
    // The control: a glass that goes on.
    assert!(info(&drawn(opened(false)), "liquid-panel").is_some());

    let mut s = state(LookChoice::Standard, true, true);
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Appearance);
    let mut rt = Runtime::new(s, crate::view, (1200.0, 4000.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let press = |rt: &mut Runtime<State>, key: &str| {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Appearance has no {key} to press"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..60 { rt.frame(0.05); }
    };
    REFUSE_GLASS.set(true);
    press(&mut rt, "settings-look-liquid");
    REFUSE_GLASS.set(false);
    assert_eq!(rt.state.settings_panel.look, LookChoice::Liquid);
    assert_as_made(&rt);
    // Chosen again, it is asked for again.
    press(&mut rt, "settings-look-standard");
    press(&mut rt, "settings-look-liquid");
    assert!(info(&rt, "liquid-panel").is_some(), "a glass that goes on the second time is drawn");
}

// case: places the sidebar's panel only on a window drawn in it, and a drive's picture only when one is given
#[test]
fn places_the_sidebars_panel_only_on_a_window_drawn_in_it() {
    assert!(info(&drawn(state(LookChoice::Standard, true, true)), "liquid-panel").is_none());
    let rt = drawn(state(LookChoice::Liquid, true, true));
    let panel = info(&rt, "liquid-panel").expect("the panel");
    assert_eq!(panel.material, Some(SystemMaterial::Glass));
    let side = info(&rt, "sidebar").unwrap();
    let want = glass_panel_for(Some(side.rect[0] + side.rect[2]), SIZE.1).unwrap();
    assert_eq!(panel.rect, [want.x, want.y, want.width, want.height]);
    assert_eq!(panel.radius, GLASS_RADIUS);
    // The compact rail gets its own, as narrow as the rail.
    let mut s = state(LookChoice::Liquid, true, true);
    s.layout_pref = "compact".to_owned();
    let rt = drawn(s);
    // shell.css:25438 `--lc-sidebar-rail-width: 82px;`: the glass has a wider rail than Standard's 64.
    assert_eq!(info(&rt, "liquid-panel").unwrap().rect[2], 82.0 - GLASS_INSET);
}

// case: takes a panel from the page only when every number is finite, positive and sane
#[test]
fn takes_a_panel_only_when_every_number_is_finite_positive_and_sane() {
    assert_eq!(glass_panel_for(Some(276.0), 800.0), Some(GlassPanel { x: 8.0, y: 8.0, width: 268.0, height: 784.0, radius: 16.0 }));
    for (width, height) in [(None, 800.0), (Some(0.0), 800.0), (Some(f32::NAN), 800.0), (Some(276.0), f32::NAN),
        (Some(276.0), 20.0), (Some(-1.0), 800.0), (Some(f32::INFINITY), 800.0),
        (Some(20_009.0), 800.0), (Some(276.0), 1e9)] {
        assert_eq!(glass_panel_for(width, height), None, "{width:?} x {height}");
    }
    // Electron's own rows, apps/desktop/src/main/the-whole-window-can-be-liquid-glass.test.ts:171-174.
    assert!(panel_is_sane(8.0, 8.0, 268.0, Some(784.0), 16.0));
    for (x, y, width, height, radius) in [(8.0, 8.0, 0.0, 784.0, 16.0), (-1.0, 8.0, 268.0, 784.0, 16.0),
        (8.0, 8.0, f32::NAN, 784.0, 16.0), (8.0, 8.0, 268.0, 1e9, 16.0), (8.0, 8.0, 268.0, 784.0, 999.0)] {
        assert!(!panel_is_sane(x, y, width, Some(height), radius), "{x},{y} {width}x{height} r{radius}");
    }
    let s = state(LookChoice::Liquid, true, true);
    let p = Palette::new(true);
    for width in [f32::NAN, f32::INFINITY, 20_009.0] {
        assert!(liquid_panel(&s, &p, width).is_none(), "bad width must not reach Rune: {width:?}");
    }
    assert!(liquid_panel(&s, &p, 276.0).is_some(), "sane widths still draw");
}

// case: the sheet and the window agree on where the lights sit
#[test]
fn the_sidebar_and_the_title_bar_paint_nothing_and_light_has_its_own_washes() {
    for dark in [true, false] {
        let rt = drawn(state(LookChoice::Liquid, true, dark));
        assert_eq!(info(&rt, "sidebar").unwrap().fill.a, 0.0, "the sidebar paints nothing");
        assert_eq!(info(&rt, "titlebar").unwrap().fill.a, 0.0, "the title bar paints nothing");
        assert_eq!(info(&rt, "app-panes").unwrap().fill.a, 0.0, "the panes lie on the smoked ground");
        assert_eq!(info(&rt, "liquid-panel-wash").unwrap().fill, liquid_washes(dark).1);
    }
    assert_ne!(liquid_washes(true), liquid_washes(false), "light has its own washes");
}

const MAC_GLASS_TS: &str = include_str!("../../../desktop/src/main/mac-glass.ts");
const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn px(value: &str) -> f32 {
    value.trim().trim_end_matches(';').strip_suffix("px").unwrap().parse().unwrap()
}

fn token_px(name: &str) -> f32 {
    px(TOKENS_CSS.lines().find_map(|line| line.trim().strip_prefix(name)).unwrap())
}

// case: the sheet and the window agree on where the lights sit
// Electron apps/desktop/src/main/the-whole-window-can-be-liquid-glass.test.ts:179-193.
#[test]
fn the_sheet_and_the_window_agree_on_where_the_lights_sit() {
    let lights = MAC_GLASS_TS.split_once("LIQUID_LIGHTS = { x: ").unwrap().1.split_once(" }").unwrap().0;
    let (x, y) = lights.split_once(", y: ").unwrap();
    let (x, y): (f32, f32) = (x.parse().unwrap(), y.parse().unwrap());
    let bar = px(glass_css_value(true, "--lc-titlebar-height:"));
    let rail = GLASS_CSS.split_once(":root[data-look='liquid'] .lc-shell.is-compact {").unwrap().1.split_once('}').unwrap().0;
    let rail = px(rail.lines().find_map(|line| line.trim().strip_prefix("--lc-sidebar-rail-width:")).unwrap());

    let titlebar = liquid_titlebar(&state(LookChoice::Liquid, true, true)).expect("the glass has a title bar of its own");
    assert_eq!(titlebar.traffic_lights_origin(), Some((x, y)));
    assert_eq!(titlebar.height(), bar);
    // The lights are 14 tall, in the middle of the bar, inside the panel and inside the rail's panel.
    assert_eq!(y * 2.0 + 14.0, bar);
    assert!(x > GLASS_INSET && x + 52.0 < rail);

    // Drawn: the bar and the rail are the sheet's in Liquid glass and the tokens' in Standard.
    for (look, height, width) in [(LookChoice::Liquid, bar, rail),
        (LookChoice::Standard, token_px("--lc-titlebar-height:"), token_px("--lc-sidebar-rail-width:"))] {
        let mut s = state(look, true, true);
        s.layout_pref = "compact".to_owned();
        let rt = drawn(s);
        assert_eq!(info(&rt, "titlebar").unwrap().rect[3], height, "{look:?}");
        assert_eq!(info(&rt, "rail").unwrap().rect[2], width, "{look:?}");
    }
}

// The rail's contents sit inside its panel (shell.css:25484-25486 pads the sidebar by the inset, left and bottom).
#[test]
fn the_rails_contents_sit_inside_its_panel() {
    for (look, inset) in [(LookChoice::Liquid, GLASS_INSET), (LookChoice::Standard, 0.0)] {
        let mut s = state(look, true, true);
        s.layout_pref = "compact".to_owned();
        let rt = drawn(s);
        let rail = info(&rt, "rail").unwrap().rect;
        let home = info(&rt, "rail-home-button").unwrap().rect;
        assert_eq!(home[0] + home[2] / 2.0, inset + (rail[2] - inset) / 2.0, "{look:?}: the mark is centred in the panel");
        let board = info(&rt, "rail-place-board").unwrap().rect;
        assert_eq!(rail[1] + rail[3] - (board[1] + board[3]), 12.0 + inset, "{look:?}: the foot clears the panel's edge");
    }
}

// case: goes back exactly: the glass off, the material and the lights where the window was made with them
// Electron apps/desktop/src/main/the-whole-window-can-be-liquid-glass.test.ts:116-139, through the real window's look.
#[cfg(target_os = "macos")]
#[test]
fn the_lights_move_into_the_panel_and_back_as_the_look_changes() {
    let app = crate::main_window_look(rune::App::new(rune::AppSpec::new(
        "Lights", SIZE, || state(LookChoice::Standard, true, true), crate::view)));
    let mut rt = app.headless_runtime(SIZE, Env::new(true, 1.0));
    let made = WINDOW_CHROME.titlebar_inset();
    for (look, moved, height) in [(LookChoice::Standard, 0.0, 38.0), (LookChoice::Liquid, 20.0 - 14.0, 50.0),
        (LookChoice::Standard, 0.0, 38.0)] {
        rt.update(move |s, _| s.settings_panel.look = look);
        rt.frame(0.0);
        rt.frame(0.0);
        let insets = rt.chrome_insets();
        assert_eq!((insets.leading - made, insets.height), (moved, height), "{look:?}");
    }
}

// case: the panel runs from the window's top inset to its bottom inset, as wide as the sidebar, or is none
#[test]
fn the_panel_runs_from_the_windows_top_inset_to_its_bottom_inset_as_wide_as_the_sidebar_or_is_none() {
    assert_eq!(glass_panel_for(Some(276.0), 800.0), Some(GlassPanel { x: GLASS_INSET, y: GLASS_INSET, width: 276.0 - GLASS_INSET, height: 800.0 - 2.0 * GLASS_INSET, radius: GLASS_RADIUS }));
    assert_eq!(glass_panel_for(Some(82.0), 660.0).map(|p| p.width), Some(82.0 - GLASS_INSET));
    assert_eq!(glass_panel_for(None, 800.0), None);
    assert_eq!(glass_panel_for(Some(0.0), 800.0), None);
    assert_eq!(glass_panel_for(Some(276.0), 20.0), None);
}

// case: the panel the page asks for is the shape the sheet washes
#[test]
fn the_panel_the_window_asks_for_is_the_shape_its_wash_paints() {
    let rt = drawn(state(LookChoice::Liquid, true, true));
    let panel = info(&rt, "liquid-panel").unwrap();
    let wash = info(&rt, "liquid-panel-wash").unwrap();
    assert_eq!(wash.rect, panel.rect);
    assert_eq!((wash.radius, panel.radius), (GLASS_RADIUS, GLASS_RADIUS));
    assert_eq!((GLASS_INSET, GLASS_RADIUS), (8.0, 16.0));
}

// Lane check 23 Nov: in Liquid glass the sidebar's contents sit inside the floating panel, GLASS_INSET (8 points,
// `--lc-liquid-inset`) further in than in Standard.
#[test]
fn the_sidebars_contents_move_in_by_the_panels_inset_in_liquid_glass() {
    let left_of_words = |look| {
        let rt = drawn(state(look, true, true));
        let side = info(&rt, "sidebar").unwrap().rect;
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting && e.text.is_some() && e.rect[0] >= side[0] && e.rect[0] + e.rect[2] <= side[0] + side[2])
            .map(|e| e.rect[0])
            .fold(f32::INFINITY, f32::min)
    };
    let standard = left_of_words(LookChoice::Standard);
    let liquid = left_of_words(LookChoice::Liquid);
    assert!(standard.is_finite(), "the sidebar has words");
    assert_eq!(liquid - standard, 8.0);
}


#[test]
fn liquid_glass_sidebar_has_the_one_point_rim_only_on_liquid() {
    // Electron shell.css:25481,25502,25543: 1px inset, white at .20 dark or .85 light.
    for (dark, opacity) in [(true, 0.20), (false, 0.85)] {
        for layout in ["wide", "compact"] {
            let mut s = state(LookChoice::Liquid, true, dark);
            s.layout_pref = layout.to_owned();
            let rt = drawn(s);
            let panel = info(&rt, "liquid-panel").unwrap();
            let top = info(&rt, "liquid-panel-top-rim").expect("the sidebar's liquid glass top rim");
            assert_eq!(top.rect, [panel.rect[0], panel.rect[1], panel.rect[2], 1.0]);
            assert_eq!(top.fill, Color::WHITE.alpha(opacity));
        }
    }
    for (look, offered, mac) in [(LookChoice::Standard, true, true),
        (LookChoice::Liquid, false, true), (LookChoice::Liquid, true, false)] {
        let mut s = state(look, offered, true);
        s.mac_glass = mac;
        assert!(info(&drawn(s), "liquid-panel-top-rim").is_none());
    }
}


const GLASS_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn glass_css_value(dark: bool, name: &str) -> &'static str {
    let selector = if dark { ":root[data-look='liquid'] {" } else { ":root[data-look='liquid'][data-theme='light'] {" };
    GLASS_CSS.split_once(selector).unwrap().1.split_once('}').unwrap().0
        .lines().find_map(|s| s.trim().strip_prefix(name)).unwrap().trim().trim_end_matches(';')
}

fn rgba(value: &str) -> Color {
    let c: Vec<f32> = value.strip_prefix("rgba(").unwrap().trim_end_matches(')')
        .split(',').map(|v| v.trim().parse().unwrap()).collect();
    let decode = rune::color::srgb_decode;
    Color { r: decode(c[0] / 255.0), g: decode(c[1] / 255.0), b: decode(c[2] / 255.0), a: c[3] }
}

fn assert_frost(rt: &Runtime<State>, id: &str, dark: bool, liquid: bool, normal: Color) {
    let card = info(rt, id).expect(id);
    if !liquid {
        assert_eq!(card.fill, normal, "{id} keeps its Standard fill");
        assert!(!rt.instances.iter().any(|i| i.params[1] == rune::render::KIND_BACKDROP_BLUR));
        return;
    }
    assert_eq!(card.fill, rgba(glass_css_value(dark, "--lc-liquid-float:")), "{id} uses Liquid float tint");
    assert_eq!(card.border, rgba(glass_css_value(dark, "--lc-liquid-rim:")), "{id} uses Liquid rim");
    assert_blur(rt, id);
}

/// `id` blurs what is behind exactly its own rect, by Electron's `--lc-liquid-blur`.
fn assert_blur(rt: &Runtime<State>, id: &str) {
    let card = info(rt, id).expect(id);
    let filter = glass_css_value(true, "--lc-liquid-blur:");
    let (radius, sat) = filter.strip_prefix("blur(").unwrap().split_once("px) saturate(").unwrap();
    let radius: f32 = radius.parse().unwrap();
    let sat: f32 = sat.strip_suffix(')').unwrap().parse().unwrap();
    let blur = rt.instances.iter().find(|i| i.params[1] == rune::render::KIND_BACKDROP_BLUR &&
        i.rect.iter().zip(card.rect).all(|(px, pt)| (px / i.params[3] - pt).abs() <= 1.0))
        .unwrap_or_else(|| panic!("{id} blurs exactly behind the painted card"));
    assert!((blur.params[0] / blur.params[3] - radius).abs() < 0.01, "{id} carries Electron's blur radius");
    assert!((blur.fill[0] - sat).abs() < 0.01, "{id} carries Electron's backdrop saturation");
}

// case: the sheet and the window agree on where the lights sit
// Electron apps/desktop/src/main/the-whole-window-can-be-liquid-glass.test.ts:190: "the composer is a glass pill".
#[test]
fn the_composer_blurs_the_thread_behind_it_only_in_liquid() {
    let rule = GLASS_CSS.split_once(":root[data-look='liquid'] .lc-composer__box {").unwrap().1.split_once('}').unwrap().0;
    assert!(rule.contains("  backdrop-filter: var(--lc-liquid-blur);"), "{rule}");
    for dark in [true, false] {
        for look in [LookChoice::Liquid, LookChoice::Standard] {
            let mut s = state(look, true, dark);
            s.demo = true;
            s.teammates.push(Teammate {
                id: "tm_wren".into(), name: "Wren".into(), role: "Code".into(), runtime: Some("codex".into()),
                model: Some("gpt-6-astra".into()), account: None, busy: false, runs_in: "accept-edits".into(), folder: None,
            });
            s.selected = 0;
            s.conversations.insert("tm_wren".into(), Conversation::default());
            let mut rt = Runtime::new(s, |s, _| crate::thread_view::thread_view(s, &Palette::new(s.appearance.unwrap())),
                SIZE, Env::new(dark, 1.0));
            rt.frame(0.0);
            let fill = info(&rt, "composer-box").expect("the message box").fill;
            assert_eq!(fill, crate::look::controls::Look::new(dark).c("chat-bg"), "its own colour stays");
            assert!(fill.a < 1.0, "the blur shows through it");
            if look == LookChoice::Liquid {
                assert_blur(&rt, "composer-box");
            } else {
                assert!(!rt.instances.iter().any(|i| i.params[1] == rune::render::KIND_BACKDROP_BLUR));
            }
        }
    }
}

// case: Rainbow puts its picture under the glass, the desktop takes it away, and neither touches a window off the glass
// Electron af9822642 apps/desktop/src/main/the-whole-window-can-be-liquid-glass.test.ts:83–97.
#[test]
fn rainbow_uses_embedded_art_only_beneath_a_live_liquid_window() {
    let mut s = state(LookChoice::Standard, true, true);
    s.settings_panel.glass_ground = GlassGround::Rainbow;
    let mut rt = drawn(s);
    assert_eq!(info(&rt, "app-window").unwrap().material, Some(SystemMaterial::Sidebar), "Standard uses its original sidebar material");
    rt.update(|s, _| s.settings_panel.look = LookChoice::Liquid);
    rt.frame(0.0);
    let Some(SystemMaterial::GlassOverImage(image)) = info(&rt, "app-window").unwrap().material else {
        panic!("Rainbow adds an image below the real window ground");
    };
    assert_eq!(image.encoded(), include_bytes!("../../../desktop/resources/glass-rainbow.jpg"));
    assert_eq!(info(&rt, "liquid-panel").unwrap().material, Some(SystemMaterial::Glass), "one picture under both views, not on the panel");
    rt.update(|s, _| s.settings_panel.glass_ground = GlassGround::Desktop);
    rt.frame(0.0);
    assert_eq!(info(&rt, "app-window").unwrap().material, Some(SystemMaterial::Glass), "Desktop clears the image without detaching glass");
    rt.update(|s, _| {
        s.settings_panel.glass_ground = GlassGround::Rainbow;
        s.settings_panel.liquid_offered = false;
    });
    rt.frame(0.0);
    assert_eq!(info(&rt, "app-window").unwrap().material, Some(SystemMaterial::Sidebar), "an unavailable glass never uses Rainbow");
}

// case: everything that floats over the page is frosted, so nothing under it reads through
// Electron af9822642 apps/desktop/src/main/the-whole-window-can-be-liquid-glass.test.ts:195–211.
#[test]
fn the_actual_usage_float_paints_frost_behind_its_content_only_in_liquid() {
    let floats = GLASS_CSS.split_once(":root[data-look='liquid'] :is(.lc-dialog").unwrap().1;
    let (selectors, rule) = floats.split_once('{').unwrap();
    assert!(selectors.contains(".lc-agentcard"));
    assert!(rule.starts_with("\n  background: var(--lc-liquid-float);"));
    // Electron's regression scans all direct absolute/fixed raised painters.
    let comments = regex::Regex::new(r"(?s)/\*.*?\*/").unwrap();
    let shell = comments.replace_all(GLASS_CSS, "");
    let blocks = regex::Regex::new(r"([^{}]+)\{([^{}]*)\}").unwrap();
    let position = regex::Regex::new(r"position: (absolute|fixed)").unwrap();
    let bg = regex::Regex::new(r"background:\s*var\(--lc-bg-(raised|raised-2|control|chrome)\)").unwrap();
    let class = regex::Regex::new(r"^\.lc-[a-z_-]+$").unwrap();
    let direct: Vec<_> = blocks.captures_iter(&shell).filter(|m| {
        let b = m.get(2).unwrap().as_str();
        position.is_match(b) && b.contains("z-index") && b.contains("box-shadow") && bg.is_match(b)
    }).flat_map(|m| m.get(1).unwrap().as_str().split(',').map(str::trim))
        .filter(|s| class.is_match(s)).collect();
    assert!(direct.contains(&".lc-agentcard") && direct.contains(&".lc-changes__menu"));
    let selectors = format!(".lc-dialog{selectors}");
    assert!(direct.iter().all(|selector| selectors.split([',', ')']).any(|s| s.trim() == *selector)));
    let families = ("Figtree", "Geist Mono");
    let _scope = rune::text::with_families(families.0, families.1);
    for dark in [true, false] {
        for liquid in [true, false] {
            let mut s = state(if liquid { LookChoice::Liquid } else { LookChoice::Standard }, true, dark);
            s.demo = true;
            s.chip_hover = true;
            s.browser.initialized = true;
            s.teammates.push(Teammate {
                id: "tm_wren".into(), name: "Wren".into(), role: "Code".into(), runtime: Some("codex".into()),
                model: Some("gpt-6-astra".into()), account: None, busy: false, runs_in: "accept-edits".into(), folder: None,
            });
            s.selected = 0;
            s.conversations.insert("tm_wren".into(), Conversation::default());
            s.usage_readings.insert("codex".into(), "weekly window 64% used · resets 2099-11-04T06:36:18.000Z · as of 2026-11-23T10:00:00.000Z".into());
            let fonts = rune::text::TextSystem::new(crate::look::FONTS, families);
            let mut rt = Runtime::with_text(s, |s, _| crate::thread_view::thread_view(s, &Palette::new(s.appearance.unwrap())),
                SIZE, Env::new(dark, 1.0), fonts);
            rt.frame(0.0);
            let look = crate::look::controls::Look::new(dark);
            assert_frost(&rt, "model-chip-card", dark, liquid, look.c("bg-raised"));

            let mut s = state(if liquid { LookChoice::Liquid } else { LookChoice::Standard }, true, dark);
            s.changes.menu = true;
            let mut rt = Runtime::new(s, |s, _| crate::changes_panel::view(s, &Palette::new(s.appearance.unwrap())),
                SIZE, Env::new(dark, 1.0));
            rt.frame(0.0);
            assert_frost(&rt, "changes-menu", dark, liquid, look.c("bg-raised-2"));

            // The same menu beside the conversation, where shell.css:7925-7937 draws it.
            let mut s = state(if liquid { LookChoice::Liquid } else { LookChoice::Standard }, true, dark);
            s.changes.open = true;
            s.changes.menu = true;
            let mut rt = Runtime::new(s, |s, cx| crate::changes_panel::beside_view(s, &Palette::new(s.appearance.unwrap()), 520.0, cx),
                (520.0, 900.0), Env::new(dark, 1.0));
            rt.frame(0.0);
            assert_frost(&rt, "changes-menu", dark, liquid, look.c("bg-raised"));
        }
    }
}

/// One floating surface as the window draws it: `seed` before the first frame, `open` once that has settled, then a
/// press on `press`. `normal` is its fill in Standard.
struct Float {
    id: &'static str,
    normal: fn(&crate::look::controls::Look) -> Color,
    seed: fn(&mut State),
    open: fn(&mut State),
    press: Option<&'static str>,
    view: fn(&State, &mut Cx<State>) -> El,
}

/// Where a selector of Electron's frosted list is drawn here.
enum Drawn {
    Here(Vec<Float>),
    /// By a test of its own: the file's text and the test's name.
    Tested(&'static str, &'static str),
    /// Not by Rune: why the page's blur cannot reach it.
    Native(&'static str),
}

fn raised(l: &crate::look::controls::Look) -> Color {
    l.c("bg-raised")
}

fn raised_2(l: &crate::look::controls::Look) -> Color {
    l.c("bg-raised-2")
}

fn palette_raised(l: &crate::look::controls::Look) -> Color {
    Palette::new(l.dark).raised
}

fn nothing(_: &mut State) {}

/// In the whole window, over the page `seed` leaves it on.
fn float(id: &'static str, normal: fn(&crate::look::controls::Look) -> Color, seed: fn(&mut State), open: fn(&mut State)) -> Float {
    Float { id, normal, seed, open, press: None, view: crate::view }
}

/// Drawn by its own view, where the window needs a store or a measured layout to reach it.
fn alone(id: &'static str, normal: fn(&crate::look::controls::Look) -> Color, seed: fn(&mut State), view: fn(&State, &mut Cx<State>) -> El) -> Float {
    Float { id, normal, seed, open: nothing, press: None, view }
}

fn over_page(s: &State, float: impl FnOnce(&Palette) -> Option<El>) -> El {
    el().w_full().h_full().children(float(&Palette::new(s.appearance.unwrap())))
}

fn a_teammate(id: &str, name: &str) -> Teammate {
    Teammate {
        id: id.into(), name: name.into(), role: "Code".into(), runtime: Some("codex".into()), model: None, account: None,
        busy: false, runs_in: "ask".into(), folder: None,
    }
}

fn a_room(s: &mut State) {
    use locust_core::room_store::{PublicRoom, RoomTask};
    s.teammates = vec![a_teammate("tm_wren", "Wren"), a_teammate("tm_gem", "Gem")];
    crate::pages::show(s, crate::pages::Page::Rooms);
    s.rooms.active = crate::room_screen::RoomView::Room("room_style".into());
    s.rooms.rooms = vec![PublicRoom {
        room_id: "room_style".into(), name: "Style".into(), teammate_ids: vec!["tm_wren".into(), "tm_gem".into()],
        created_at: "2026-09-11T09:59:00.000Z".into(), posts: Vec::new(),
        tasks: vec![RoomTask {
            task_id: "rt_1".into(), text: "Pick one".into(), owner_id: None, state: "todo".into(), mission_id: None,
            handed_by: None, handed_without_note: false, at: "2026-09-11T10:00:00.000Z".into(),
        }],
    }];
}

fn a_judged_comparison(s: &mut State) {
    *s = crate::working_spark::working_spark_tests::benchmark(false, false);
    s.compare.compares[0].judge = None;
    for mission in ["cmp_origin_a", "cmp_origin_b"] {
        s.compare.snapshots.get_mut(mission).unwrap().items.push(ledger::Item::Assistant {
            item_id: mission.into(), text: "A finished answer.".into(), r#final: true,
        });
    }
    s.models.insert("opencode".into(), vec![engine::Models {
        teammate: None, runtime: "opencode".into(), model: None, effort: None,
        models: (0..3).map(|i| engine::Model {
            id: format!("opencode/judge-{i}"), name: format!("Judge {i}"), efforts: vec![],
        }).collect(),
    }]);
}

const STATUS_TABLE: &str = "| Task | Status |\n| --- | --- |\n| **Billing** rename | Blocked |\n";

/// Every surface that wears each class of Electron's frosted list (shell.css:25494-25497).
fn drawn_as(selector: &str) -> Option<Drawn> {
    use crate::pages::{show, Page};
    use Drawn::{Here, Native, Tested};
    Some(match selector {
        ".lc-dialog" => Here(vec![
            float("keyboard-sheet", raised_2, nothing, |s| s.keyboard_sheet.open = true),
            float("tune-modal", raised_2, nothing, |s| s.tune_card = Some(crate::tune_teammate::sample_card("claude"))),
            float("usage-dialog", raised_2, nothing, |s| s.usage_panel.open = true),
            float("setup-card", raised_2, |s| s.teammates.push(a_teammate("tm_wren", "Wren")),
                |s| { crate::setup_card::open_for_teammate(s, "tm_wren"); }),
            float("import-dialog", raised_2, nothing, |s| s.import_dialog.open = true),
            alone("team-form", raised_2, |s| { crate::people_panel::open_new(s); },
                |s, _| over_page(s, |p| Some(crate::people_panel::edit_form(s, p)))),
            float("team-card-frame", raised_2, nothing, |s| s.people_panel.share_card_open = true),
            float("scout-invite-dialog", raised, nothing, |s| s.scout.invite_open = true),
            float("whats-new-splash", raised_2, nothing, |s| s.home.splash_open = true),
            float("routine-templates-dialog", raised_2, |s| show(s, Page::Routines), |s| s.routines.templates_open = true),
            float("group-settings-dialog", raised_2, nothing, |s| s.group_settings.open = true),
            float("feedback-sheet", raised_2, nothing, |s| s.feedback_dialog.open = true),
            float("save-record-dialog", palette_raised, nothing, |s| { crate::save_record::open(s, "m1"); }),
        ]),
        ".lc-palette" => Here(vec![float("command-palette", raised_2, nothing, |s| s.palette_open = true)]),
        ".lc-menu" => Here(vec![
            Float { press: Some("glass-select"), ..alone("glass-select-menu", raised_2, nothing, |s, _| {
                use crate::settings_panel::components::{select, select_menu, Select, SelectOption};
                let l = crate::look::controls::Look::new(s.appearance.unwrap());
                let options = [SelectOption { key: "glass-option".into(), words: "Every hour".into(), disabled: false }];
                let spec = || Select {
                    key: "glass-select", label: "How often", current: Some(0), options: &options, disabled: false,
                    width: 192.0, choose: |_, _| {},
                };
                col().w_full().h_full().child(select(&l, s, spec())).children(select_menu(&l, s, spec()))
            }) },
            Float {
                press: Some("compare-judge-model"),
                ..alone("compare-judge-model-menu", raised_2, a_judged_comparison,
                    |s, _| crate::compare_view::view(s, &Palette::new(s.appearance.unwrap())))
            },
            float("folder-menu", raised_2, crate::menu_folder_scene, nothing),
            float("mode-menu", raised_2, crate::mode_menu_scene, nothing),
            float("compare-mode-menu", raised_2, |s| crate::composer_base_scene(s, false), |s| s.compare.mode_menu = true),
            float("context-ring-menu", raised_2, crate::context_menu_scene, nothing),
            float("room-menu", raised_2, a_room, |s| s.rooms.menu_open = true),
            float("room-task-menu-rt_1", raised_2, a_room, |s| s.rooms.open_task_menu = Some("rt_1".into())),
            float("sidebar-source-content", raised, crate::sidebar_sources_open_scene, nothing),
        ]),
        ".lc-slash" => Here(vec![
            float("slash-menu", palette_raised, crate::composer_slash_scene, nothing),
            float("at-menu", palette_raised, |s| { crate::composer_base_scene(s, false); s.draft.replace_text("@README"); }, nothing),
            float("room-mention-popup", palette_raised, a_room, |s| s.rooms.draft.replace_text("@")),
        ]),
        ".lc-picker" => Here(vec![float("model-picker", raised_2, crate::menu_model_scene, nothing)]),
        ".lc-context" => Here(vec![alone("row-menu", raised_2, a_row_menu, row_menu)]),
        ".lc-context__sub" => Here(vec![alone("row-menu-sub-move-to", raised_2, a_row_menu, row_menu)]),
        ".lc-railflyout" => Here(vec![alone("rail-flyout", raised_2, |s| {
            s.teammates = vec![a_teammate("tm_wren", "Wren")];
            s.rail_open = Some("tm_wren".into());
            s.rail_pinned = true;
        }, |s, _| over_page(s, |p| crate::rail::flyout(s, p, 0.0)))]),
        // Under the pointer: the rim holds where Standard's edge lights.
        ".lc-jumpdown" => Here(vec![float("jump-to-bottom", raised_2, crate::thread_next_scene, |s| {
            s.thread_away = true;
            s.jump_hover = true;
        })]),
        ".lc-commit" => Here(vec![alone("commit-form", raised_2, crate::commit_panel::scene,
            |s, _| over_page(s, |p| crate::commit_panel::view(s, p)))]),
        ".lc-statusmenu" => Here(vec![alone("status-change", |_| Color::TRANSPARENT, |s| {
            s.status_change = Some(crate::reply_actions::StatusChange {
                reply: crate::reply_actions::body_key(STATUS_TABLE), tone: "red".into(), item: "Billing rename".into(),
            });
        }, |s, _| over_page(s, |p| Some(crate::reply_actions::reply_in_thread(s, STATUS_TABLE, false, false, p))))]),
        ".lc-changes__menu" | ".lc-agentcard" => Tested(include_str!("liquid_glass_tests.rs"),
            "the_actual_usage_float_paints_frost_behind_its_content_only_in_liquid"),
        ".lc-terminal__menu" => Here(vec![alone("terminal-shell-menu", raised, |s| {
            s.terminal.open = true;
            s.terminal.menu = true;
            s.terminal.shells = ["zsh", "bash"].into_iter().map(|name| crate::terminal_panel::Shell {
                id: name.into(), name: name.into(), file: format!("/bin/{name}").into(), args: Vec::new(),
            }).collect();
        }, |s, _| over_page(s, |p| Some(crate::terminal_panel::view_in(s, p, Some(1400.0)))))]),
        // With the cursor in it: the rim holds where Standard's edge lights.
        ".lc-threadfind__bar" => Here(vec![float("find-bar", raised, crate::thread_next_scene, crate::open_find)]),
        ".lc-promptrail__tip" => Here(vec![alone("prompt-rail-tip", raised, |s| {
            s.prompt_rail.viewport_rect = [0.0, 0.0, 1400.0, 800.0];
            s.prompt_rail.column_rect = [200.0, 0.0, 800.0, 4000.0];
            s.prompt_rail.hovered = Some(1);
        }, |s, _| {
            let asked: Vec<_> = (1..=5).map(|i| ledger::Item::User(format!("Question {i}"))).collect();
            over_page(s, |p| crate::prompt_rail::view(s, &asked, p))
        })]),
        ".lc-zoomimage__tools" => Tested(include_str!("zoomable_image_liquid_tests.rs"),
            "the_tools_frost_the_picture_only_in_liquid_with_each_themes_tint_rim_and_hover"),
        ".lc-selectionask" => Here(vec![alone("selection-ask", raised_2, |s| {
            s.selection_ask = Some(crate::side_chat::SelectionAskState { scope: "m1/ledger-item-1".into(), text: "A line".into() });
        }, |s, _| over_page(s, |p| crate::side_chat::selection_ask_chip(s, p)))]),
        ".lc-viewer__pointhint" => Native("an AppKit label over the web view, which Rune's blur cannot sample"),
        _ => return None,
    })
}

fn a_row_menu(s: &mut State) {
    use crate::context_menu::{Item, MenuState};
    let move_to = Item { submenu: Some(vec![Item::new("Inbox", "inbox")]), ..Item::new("Move to", "move") };
    s.row_menu = Some(MenuState {
        x: 300.0, y: 300.0, title: "Rows".into(), target: "m_one".into(), anchor: None, items: vec![move_to],
        armed: None, open_sub: Some("Move to".into()),
    });
}

fn row_menu(s: &State, cx: &mut Cx<State>) -> El {
    let measured = cx.layout("row-menu").map(|r| (r[2], r[3]));
    over_page(s, |p| crate::context_menu::view(s, p, (1400.0, 1800.0), measured))
}

fn shown(float: &Float, dark: bool, liquid: bool) -> Runtime<State> {
    let settle = |rt: &mut Runtime<State>| {
        for _ in 0..8 { rt.frame(0.05); }
        rt.settle_all();
        rt.frame(0.05);
    };
    let look = if liquid { LookChoice::Liquid } else { LookChoice::Standard };
    let mut s = state(look, true, dark);
    (float.seed)(&mut s);
    // A scene picks a theme, and may start the state over.
    s.mac_glass = true;
    s.appearance = Some(dark);
    s.layout_pref = "wide".to_owned();
    s.settings_panel.look = look;
    s.settings_panel.liquid_offered = true;
    let mut rt = Runtime::new(s, float.view, (1400.0, 1800.0), Env::new(dark, 1.0));
    settle(&mut rt);
    rt.update(|s, _| (float.open)(s));
    settle(&mut rt);
    if let Some(key) = float.press {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} to press"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt);
    }
    rt
}

// case: everything that floats over the page is frosted, so nothing under it reads through
// Electron apps/desktop/src/main/the-whole-window-can-be-liquid-glass.test.ts:195-211 checks its list against its
// sheet; this draws every surface on that list, one at a time.
#[test]
fn every_surface_on_electrons_frosted_list_is_frosted_only_in_liquid() {
    let list = GLASS_CSS.split_once(":root[data-look='liquid'] :is(.lc-dialog").unwrap().1.split_once(')').unwrap().0;
    let list = format!(".lc-dialog{list}");
    let selectors: Vec<&str> = list.split(',').map(str::trim).collect();
    assert_eq!(selectors.len(), 19, "{selectors:?}");
    let mut native = Vec::new();
    for selector in selectors {
        match drawn_as(selector).unwrap_or_else(|| panic!("{selector} is frosted in Electron and is not placed here")) {
            Drawn::Native(why) => native.push((selector, why)),
            Drawn::Tested(file, name) => assert!(file.contains(&format!("#[test]\nfn {name}()")), "{selector}: {name}"),
            Drawn::Here(floats) => for float in &floats {
                for dark in [true, false] {
                    let rt = shown(float, dark, true);
                    assert_frost(&rt, float.id, dark, true, Color::TRANSPARENT);
                    let rt = shown(float, dark, false);
                    let card = info(&rt, float.id).unwrap_or_else(|| panic!("{} opens in Standard", float.id));
                    let look = crate::look::controls::Look::new(dark);
                    assert_eq!(card.fill, (float.normal)(&look), "{} keeps its Standard fill", float.id);
                    // A dialog's scrim blurs the page in Standard too: only the surface itself must not.
                    assert!(!rt.instances.iter().any(|i| i.params[1] == rune::render::KIND_BACKDROP_BLUR
                        && i.rect.iter().zip(card.rect).all(|(px, pt)| (px / i.params[3] - pt).abs() <= 1.0)),
                        "{} is not frosted in Standard", float.id);
                }
            },
        }
    }
    assert_eq!(native.len(), 1, "only the page's own hint is left out: {native:?}");
}

/// shell.css:25404 `--lc-bg-window: transparent` in Liquid glass: the way down's halo, a ring of the window's ground,
/// is not painted over the glass; in Standard it is.
#[test]
fn the_way_downs_halo_is_the_windows_ground_so_it_goes_in_liquid() {
    assert_eq!(glass_css_value(true, "--lc-bg-window:"), "transparent");
    let Some(Drawn::Here(floats)) = drawn_as(".lc-jumpdown") else { panic!("the way down is drawn here") };
    let halo = |liquid| {
        let rt = shown(&floats[0], true, liquid);
        let ground = crate::look::controls::Look::new(true).c("bg-window");
        rt.presented_pose("jump-to-bottom").expect("the way down").shadows().iter().any(|s| s.spread == 4.0 && s.color == ground)
    };
    assert!(halo(false), "Standard rings it with the window's ground");
    assert!(!halo(true), "Liquid does not");
}

// case: a floating panel that paints through a card inside it is frosted too
// Electron af9822642 apps/desktop/src/main/the-whole-window-can-be-liquid-glass.test.ts:213–243.
#[test]
fn the_live_peek_blurs_the_card_it_paints_not_the_wrapper() {
    let rule = GLASS_CSS.split_once(":root[data-look='liquid'] .lc-livestep__peekcard .lc-plancard {").unwrap().1;
    assert!(rule.split_once('}').unwrap().0.contains("backdrop-filter: var(--lc-liquid-blur);"));
    for dark in [true, false] {
        for liquid in [true, false] {
            let mut s = crate::messages::tests_live_state();
            s.mac_glass = true;
            s.appearance = Some(dark);
            s.settings_panel.liquid_offered = true;
            s.settings_panel.look = if liquid { LookChoice::Liquid } else { LookChoice::Standard };
            let live = s.ledger.as_mut().unwrap().snapshot.live.as_mut().unwrap();
            live.detail = Some("step 2 of 3".into());
            live.plan = Some(["done", "running", "pending"].into_iter().enumerate().map(|(i, state)|
                locust_core::thread_view::PlanStepView { text: format!("Step {}", i + 1), state }).collect());
            let mut rt = Runtime::new(s, |s, _| crate::messages::message_column(
                &[ledger::Item::User("Fix it".into())], "Codec", &Palette::new(s.appearance.unwrap()), s
            ), (800.0, 800.0), Env::new(dark, 1.0));
            for _ in 0..8 { rt.frame(0.05); }
            assert!(rt.find("live-plan-card").is_none());
            let (x, y) = rt.find("live-step-peek").expect("real live plan button");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            for _ in 0..8 { rt.frame(0.05); }
            assert_frost(&rt, "live-plan-card", dark, liquid, crate::look::controls::Look::new(dark).c("bg-raised"));
        }
    }
}

/// One of `selector`'s own rules in shell.css, the first after `:root[data-look='liquid'] ` that holds `declares`.
fn liquid_rule(selector: &str, declares: &str) -> &'static str {
    let opener = format!(":root[data-look='liquid'] {selector} {{");
    GLASS_CSS.split(opener.as_str()).skip(1).map(|rest| rest.split_once('}').unwrap().0)
        .find(|rule| rule.contains(declares)).unwrap_or_else(|| panic!("{selector} declares {declares}"))
}

// shell.css:25404-25415,25424-25433 and 25481-25482: the values the page, a dialog and the sidebar read in Liquid glass
// are the sheet's own, light keeping dark's clear window and sidebar (25404,25406), which its block does not say again.
#[test]
fn what_liquid_glass_says_differently_is_what_the_sheet_says() {
    use crate::look::glass_overrides;
    for dark in [true, false] {
        let page = glass_overrides(dark, Glass::Page);
        let all = ["bg-window", "bg-chrome", "bg-sidebar", "bg-raised", "bg-raised-2", "bg-selected", "bg-bubble-user",
            "bg-bubble-peer", "bg-field", "bg-control", "chat-bg", "border-card"];
        assert_eq!(page.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
            all.into_iter().filter(|name| !dark || !crate::look::DARK_KEEPS.contains(name)).collect::<Vec<_>>(), "dark {dark}");
        for (name, value) in page {
            assert_eq!(*value, liquid_sheet_value(dark, name), "--lc-{name}, dark {dark}");
            assert_eq!(Look::on_glass(dark, Glass::Page).c(name), crate::look::parse_color(value).unwrap());
            assert_eq!(Look::on_glass(dark, Glass::Sidebar).c(name), crate::look::parse_color(value).unwrap(), "the sidebar reads the page's");
        }
        let sidebar = glass_overrides(dark, Glass::Sidebar);
        assert_eq!(sidebar.len(), 2);
        for (name, value) in sidebar {
            liquid_rule(".lc-sidebar", &format!("--lc-{name}: {value};"));
        }
        let (stronger, plain) = (Look::on_glass(dark, Glass::Sidebar), Look::new(dark));
        assert_eq!(stronger.c("text-muted"), plain.c("text-secondary"));
        assert_eq!(stronger.c("text-faint"), plain.c("text-control-fg"));
        assert_ne!(stronger.c("text-muted"), plain.c("text-muted"));
    }
}

// shell.css:11262-11270 `.lc-dialog__foot { background: var(--lc-bg-raised) }`, see-through in Liquid glass (25407,
// 25425): no solid strip across the frost. In Standard it is the raised ground it was.
#[test]
fn a_dialogs_foot_lets_the_frost_through_only_in_liquid() {
    let Some(Drawn::Here(dialogs)) = drawn_as(".lc-dialog") else { panic!("the dialogs are drawn here") };
    for (dialog, foot) in [("tune-modal", "tune-footer"), ("usage-dialog", "usage-foot"), ("setup-card", "setup-foot"),
        ("team-form", "team-dialog-foot"), ("whats-new-splash", "whats-new-foot"), ("import-dialog", "dialog-foot"),
        ("team-card-frame", "dialog-foot"), ("group-settings-dialog", "dialog-foot"), ("feedback-sheet", "dialog-foot"),
        ("routine-templates-dialog", "routine-templates")] {
        let dialog = dialogs.iter().find(|d| d.id == dialog).unwrap();
        for dark in [true, false] {
            let strip = |liquid| info(&shown(dialog, dark, liquid), foot).unwrap_or_else(|| panic!("{foot}")).fill;
            assert_eq!(strip(true), crate::look::parse_color(glass_css_value(dark, "--lc-bg-raised:")).unwrap(),
                "{foot} in Liquid, dark {dark}");
            assert_eq!(strip(false), Look::new(dark).c("bg-raised"), "{foot} in Standard, dark {dark}");
        }
    }
}

// shell.css:25478-25488: on the panel the sidebar's quiet words and icons are a step stronger, wide or compact.
#[test]
fn the_sidebars_quiet_words_are_a_step_stronger_only_in_liquid() {
    let inks = |rt: &Runtime<State>, key: &str| {
        let all = rt.elements();
        let at = all.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}")).path.clone();
        all.iter().filter(|e| e.path == at || e.path.starts_with(&format!("{at}/"))).filter_map(|e| e.text_color).collect::<Vec<_>>()
    };
    for dark in [true, false] {
        for liquid in [true, false] {
            let plain = Look::new(dark);
            let quiet = plain.c(if liquid { "text-secondary" } else { "text-muted" });
            let rt = shown(&float("sidebar", raised, crate::team_scene, nothing), dark, liquid);
            for key in ["sidebar-ready-words", "sidebar-add-mark"] {
                assert_eq!(inks(&rt, key), [quiet], "{key}, dark {dark}, Liquid {liquid}");
            }
            // The rail's + is rune-kit's button, which takes its ink from the kit.
            let rail = alone("rail", raised, crate::team_scene, |s, _| over_page(s, |p| Some(crate::rail::rail(s, p))));
            let rt = shown(&rail, dark, liquid);
            assert_eq!(inks(&rt, "rail-add-button"), [quiet], "the rail's +, dark {dark}, Liquid {liquid}");
        }
    }
}

// The wide sidebar's foot clears the panel's edge as the rail's does (shell.css:25486 `padding-bottom`).
#[test]
fn the_sidebars_foot_sits_inside_its_panel() {
    liquid_rule(".lc-sidebar", "padding-bottom: var(--lc-liquid-inset);");
    let below = |look| {
        let rt = drawn(state(look, true, true));
        let (side, foot) = (info(&rt, "sidebar").unwrap().rect, info(&rt, "sidebar-footer").unwrap().rect);
        side[1] + side[3] - (foot[1] + foot[3])
    };
    assert!(below(LookChoice::Standard).abs() < 0.01);
    assert!((below(LookChoice::Liquid) - GLASS_INSET).abs() < 0.01);
}

// shell.css:25519-25521: under the pointer the message box's rim turns to `--lc-border-hover`, its shine and shadow
// kept, and the hairline Standard draws round it (8710-8712) is not there.
#[test]
fn the_message_boxs_rim_is_lighter_under_the_pointer_only_in_liquid() {
    let rule = liquid_rule(".lc-composer__box:hover", "box-shadow");
    assert!(rule.contains("inset 0 0 0 0.5px var(--lc-border-hover), inset 0 1px 0 var(--lc-liquid-rim-top), 0 10px 30px rgba(0, 0, 0, 0.22)"), "{rule}");
    let same = |a: Color, b: Color| [a.r - b.r, a.g - b.g, a.b - b.b, a.a - b.a].iter().all(|d| d.abs() < 0.002);
    for dark in [true, false] {
        let hairline = Look::new(dark).c("border-hairline").premul(1.0);
        for liquid in [true, false] {
            let mut rt = shown(&float("composer-box", raised, crate::thread_next_scene, |s| s.draft.focused = false), dark, liquid);
            let at_rest = rt.presented_pose("composer-box").unwrap().shadows().to_vec();
            let (x, y) = rt.find("composer-box").expect("the message box");
            rt.pointer_move(x, y);
            for _ in 0..8 { rt.frame(0.05); }
            rt.settle_all();
            rt.frame(0.05);
            let hovered = rt.presented_pose("composer-box").unwrap().shadows().to_vec();
            let card = info(&rt, "composer-box").unwrap().rect;
            let outlined = rt.instances.iter().any(|i| i.fill == [0.0; 4] && i.params[0] > 0.0 && i.border == hairline
                && i.rect.iter().zip(card).all(|(px, pt)| (px / i.params[3] - pt).abs() <= 2.5));
            assert_eq!(outlined, !liquid, "Standard's hairline, dark {dark}, Liquid {liquid}");
            if !liquid {
                assert_eq!(hovered, at_rest, "Standard's box has no rim to light");
                continue;
            }
            let rim = |shadows: &[rune::Shadow]| shadows.iter().find(|s| s.inset && s.spread == LIQUID_COMPOSER_RIM).unwrap().color;
            assert!(same(rim(&at_rest), rgba(glass_css_value(dark, "--lc-liquid-rim:"))), "{:?}", rim(&at_rest));
            assert!(same(rim(&hovered), Look::new(dark).c("border-hover")), "{:?}", rim(&hovered));
            assert_eq!(hovered.len(), at_rest.len());
            assert_eq!(hovered[1..], at_rest[1..], "the shine and the shadow stay");
            rt.pointer_move(700.0, 100.0);
            for _ in 0..8 { rt.frame(0.05); }
            rt.settle_all();
            rt.frame(0.05);
            let after = rt.presented_pose("composer-box").unwrap().shadows().to_vec();
            assert!(same(rim(&after), rim(&at_rest)), "and it goes back: {:?}", rim(&after));
        }
    }
}

// shell.css:18623-18631 `.lc-railflyout__row { background: transparent }`: the rail's card is one of the frosted
// floats, and a row that is not picked lets it through.
#[test]
fn the_rail_cards_rows_let_the_frost_through_only_in_liquid() {
    let Some(Drawn::Here(cards)) = drawn_as(".lc-railflyout") else { panic!("the rail's card is drawn here") };
    let card = Float {
        seed: |s| {
            s.demo = true;
            s.teammates = vec![a_teammate("tm_wren", "Wren")];
            s.rail_open = Some("tm_wren".into());
            s.recent = vec![engine::ConversationRow {
                id: "m_01".into(), title: "Ship it".into(), teammate: "Wren".into(), started_by: "the person".into(),
                state: "completed".into(), updated: "2026-09-08T12:00:00Z".into(),
            }];
        },
        ..alone(cards[0].id, cards[0].normal, nothing, cards[0].view)
    };
    for dark in [true, false] {
        let row = |liquid| info(&shown(&card, dark, liquid), "rail-row-m_01").expect("the conversation's row").fill;
        assert_eq!(row(true), Color::TRANSPARENT);
        assert_eq!(row(false), raised_2(&Look::new(dark)));
    }
}

// shell.css:25494-25501 and 25513-25517 frost every float, however many are open. Rune counts blurs from the bottom
// up, so with too little room it is the dialog or the palette on top that would lose its frost.
#[test]
fn what_floats_together_is_all_frosted() {
    let all = float("command-palette", raised_2, crate::thread_next_scene, |s| {
        crate::open_find(s);
        s.thread_away = true;
        s.jump_hover = true;
        a_row_menu(s);
        s.usage_panel.open = true;
        s.palette_open = true;
    });
    let mut rt = shown(&all, true, true);
    // The find bar takes room from the thread, which then ends in view and puts the way down away (`on_at_bottom`):
    // it is scrolled up again here.
    rt.update(|s, _| s.thread_away = true);
    for _ in 0..8 { rt.frame(0.05); }
    for id in ["composer-box", "find-bar", "jump-to-bottom", "row-menu", "usage-dialog", "command-palette"] {
        assert_blur(&rt, id);
    }
    let blurs = rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_BACKDROP_BLUR).count();
    assert!(blurs >= 8, "with the dims under the dialog and the palette: {blurs}");
    assert!(blurs < rune::MAX_BACKDROP_BLURS, "and there is room for more: {blurs}");
}

// A known difference (window_glass.rs `liquid_composer`): shell.css:25513-25517 outweighs the `:focus-within` ring of
// 8714-8733 with a shadow that has no ring, so Electron's box shows no focus in Liquid glass. Here it does.
#[test]
fn the_message_box_shows_the_keyboards_focus_in_liquid_too() {
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let focus = css.split_once("\n.lc-composer__box:focus-within {").unwrap().1.split_once("\n}").unwrap().0;
    assert!(focus.contains("box-shadow: 0 0 0 1px var(--lc-focus-edge-box), 0 0 0 3px var(--lc-focus-glow);"), "{focus}");
    assert!(!liquid_rule(".lc-composer__box", "box-shadow").contains("--lc-focus"), "Electron's Liquid box has a ring now: drop the note");
    for dark in [true, false] {
        for liquid in [true, false] {
            let ringed = |focused: bool| {
                let rt = shown(&float("composer-box", raised, crate::thread_next_scene,
                    if focused { |s| s.draft.focused = true } else { |s| s.draft.focused = false }), dark, liquid);
                let card = info(&rt, "composer-box").unwrap().rect;
                let edge = Look::new(dark).c("focus-edge-box").premul(1.0);
                rt.instances.iter().any(|i| i.fill == [0.0; 4] && i.params[0] > 0.0
                    && i.border.iter().zip(edge).all(|(a, b)| (a - b).abs() < 0.002)
                    && i.rect.iter().zip(card).all(|(px, pt)| (px / i.params[3] - pt).abs() <= 2.5))
            };
            assert!(ringed(true), "the ring with the keys in it, dark {dark}, Liquid {liquid}");
            assert!(!ringed(false), "and none without, dark {dark}, Liquid {liquid}");
        }
    }
}

/// `token` as `dark`'s page says it: the Liquid block's own value in Liquid glass, else Standard's.
fn page_token(token: &str, dark: bool, liquid: bool) -> Color {
    if liquid {
        crate::look::parse_color(glass_css_value(dark, &format!("--lc-{token}:"))).unwrap()
    } else {
        Look::new(dark).c(token)
    }
}

// shell.css:25384-25385, "the surfaces inside it (cards, fields, controls, bubbles) are washes of white instead of solid
// greys, so they sit on the glass rather than cover it": on the page itself, not only in what floats. In Standard each
// is the ground it was.
#[test]
fn the_pages_own_surfaces_are_washes_only_in_liquid() {
    let whats_new = float("app-window", raised, |s| {
        crate::pages::show(s, crate::pages::Page::Settings);
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::WhatsNew);
        s.home.changelog = crate::changelog::entries(
            &(0..17).map(|n| format!("## 0.{}.0 - 2026-09-23\n\n### New\n\n- Change {n}.\n", 281 - n)).collect::<String>());
        s.home.changelog_read = true;
        s.home.changelog_shown = 2;
    }, nothing);
    let home = float("app-window", raised, |s| {
        crate::apply_team(s, vec![a_teammate("tm_wren", "Wren")]);
        s.demo = true;
        s.settings_panel.agents = Some(Vec::new());
        crate::pages::show(s, crate::pages::Page::Home);
    }, nothing);
    for dark in [true, false] {
        for liquid in [true, false] {
            let at = format!("dark {dark}, Liquid {liquid}");
            let rt = shown(&whats_new, dark, liquid);
            // `.lc-release__version` (6078-6086), `.lc-button` (686-690), `.lc-settings__navitem.is-current` (5984-5985)
            // and `.lc-search` in the sidebar.
            for (key, ground) in [("release-version-0.281.0", "bg-raised"), ("whats-new-older", "bg-control"),
                ("settings-nav-whatsnew", "bg-selected"), ("sidebar-search-box", "bg-raised-2")] {
                let drawn = info(&rt, key).unwrap_or_else(|| panic!("{key}, {at}"));
                assert_eq!(drawn.fill, page_token(ground, dark, liquid), "{key} is on --lc-{ground}, {at}");
            }
            assert_eq!(info(&rt, "release-version-0.281.0").unwrap().border, page_token("border-card", dark, liquid), "{at}");
            // `.lc-hometeam__card` on Home.
            let rt = shown(&home, dark, liquid);
            let card = info(&rt, "home-card-tm_wren").unwrap_or_else(|| panic!("the team card, {at}"));
            assert_eq!((card.fill, card.border), (page_token("bg-raised", dark, liquid), page_token("border-card", dark, liquid)), "{at}");
        }
    }
}

// shell.css:5957-5960 and 5984-5988: the rule for the page you are on comes after `:hover`, so the pointer changes nothing
// about its ground. Rune lays a hover over the fill, and over a wash a second one would show.
#[test]
fn the_page_you_are_on_keeps_its_ground_under_the_pointer_in_liquid() {
    let settings = float("app-window", raised, |s| {
        crate::pages::show(s, crate::pages::Page::Settings);
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
    }, nothing);
    for dark in [true, false] {
        let mut rt = shown(&settings, dark, true);
        let rest = rt.painted_fill("settings-nav-app").expect("the page's entry");
        let (x, y) = rt.find("settings-nav-app").unwrap();
        rt.pointer_move(x, y);
        for _ in 0..8 { rt.frame(0.05); }
        assert_eq!(info(&rt, "settings-nav-app").unwrap().hover, 1.0, "the pointer is on it");
        assert!((rt.painted_fill("settings-nav-app").unwrap().a - rest.a).abs() < 0.002, "dark {dark}");
    }
}

// shell.css:7514 `color-mix(in srgb, var(--lc-tile) 11%, var(--lc-bg-raised))`. CSS mixes a see-through colour by how much
// of it there is: 11% of a solid hue over .045 of white is .15 in all, and most of what shows is the hue.
#[test]
fn a_hue_mixed_into_a_wash_is_not_drowned_by_it() {
    use crate::look::controls::mix_in;
    let (hue, solid) = (color("#3060c0"), color("#191c1d"));
    assert_eq!(mix_in(solid, hue, 0.11), solid.mix(hue, 0.11), "over a solid ground, as it was");
    let mixed = mix_in(Color::WHITE.alpha(0.045), hue, 0.11);
    let share = 0.11 / (0.11 + 0.045 * 0.89);
    assert!((mixed.a - (0.11 + 0.045 * 0.89)).abs() < 0.001, "{}", mixed.a);
    let red = rune::color::srgb_encode(mixed.r);
    assert!((red - (48.0 / 255.0 * share + (1.0 - share))).abs() < 0.002, "{red}");
}

/// What the sheet says `--lc-<name>` is in Liquid glass: the light block's word where it has one, else the dark block's,
/// which light inherits (shell.css:25390-25416, 25418-25434).
fn liquid_sheet_value(dark: bool, name: &str) -> &'static str {
    let block = |selector: &str| GLASS_CSS.split_once(selector).unwrap().1.split_once('}').unwrap().0;
    let said = |block: &'static str| block.lines()
        .find_map(|line| line.trim().strip_prefix(&format!("--lc-{name}:")).map(|v| v.trim().trim_end_matches(';')));
    let light = if dark { None } else { said(block(":root[data-look='liquid'][data-theme='light'] {")) };
    light.or_else(|| said(block(":root[data-look='liquid'] {"))).unwrap_or_else(|| panic!("--lc-{name} in Liquid"))
}

// shell.css:25404-25415 (light 25424-25433): Liquid glass clears the window's and the sidebar's own grounds
// (`--lc-bg-window: transparent`, `--lc-bg-sidebar: transparent`) and makes every surface inside the page a wash, the
// chrome's strips (`--lc-bg-chrome`), both bubbles and the message box's ground (`--lc-chat-bg`) included. A page, a
// dialog and the sidebar each read every one of them so, but for the three dark keeps as they are in Standard.
#[test]
fn every_ground_the_sheet_gives_the_page_in_liquid_is_the_one_it_reads() {
    let dark_block = GLASS_CSS.split_once(":root[data-look='liquid'] {").unwrap().1.split_once('}').unwrap().0;
    let grounds: Vec<&str> = dark_block.lines()
        .filter_map(|line| line.trim().strip_prefix("--lc-")?.split_once(':').map(|(name, _)| name))
        .filter(|name| name.starts_with("bg-") || *name == "chat-bg" || *name == "border-card").collect();
    assert_eq!(grounds, ["bg-window", "bg-chrome", "bg-sidebar", "bg-raised", "bg-raised-2", "bg-selected", "bg-bubble-user",
        "bg-bubble-peer", "bg-field", "bg-control", "chat-bg", "border-card"]);
    for dark in [true, false] {
        for name in &grounds {
            let kept = dark && crate::look::DARK_KEEPS.contains(name);
            let want = if kept { Look::new(dark).c(name) } else { crate::look::parse_color(liquid_sheet_value(dark, name)).unwrap() };
            for place in [Glass::Page, Glass::Sidebar] {
                assert_eq!(Look::on_glass(dark, place).c(name), want, "--lc-{name}, dark {dark}, {place:?}");
            }
        }
    }
}

fn on_settings(s: &mut State) {
    crate::pages::show(s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
}
fn on_rooms(s: &mut State) {
    crate::pages::show(s, crate::pages::Page::Rooms);
}
fn on_benchmarks(s: &mut State) {
    crate::pages::show(s, crate::pages::Page::Benchmarks);
}

// shell.css:25404 `--lc-bg-window: transparent` and 25489-25491 (`.lc-body > :not(.lc-sidebar, .lc-context)` paints
// nothing): in Liquid glass Settings, Rooms and Benchmarks lie over the smoked ground as the conversation does, with no
// ground of their own. In Standard each is the window's ground (tokens.css:221, light 819), as it was.
#[test]
fn settings_rooms_and_benchmarks_paint_no_ground_of_their_own_in_liquid() {
    let pages: [(fn(&mut State), &[&str]); 3] = [(on_settings, &["settings-shell", "settings-pane"]),
        (on_rooms, &["rooms-screen"]), (on_benchmarks, &["benchmarks-screen"])];
    for (seed, keys) in pages {
        let page = float("app-window", raised, seed, nothing);
        for dark in [true, false] {
            for liquid in [true, false] {
                let rt = shown(&page, dark, liquid);
                let ground = if liquid { Color::TRANSPARENT } else { Look::new(dark).c("bg-window") };
                for key in keys {
                    let drawn = info(&rt, key).unwrap_or_else(|| panic!("{key}, dark {dark}, Liquid {liquid}"));
                    assert_eq!(drawn.fill, ground, "{key}, dark {dark}, Liquid {liquid}");
                }
            }
        }
    }
}

// shell.css:949-956 `.lc-bubble { background: var(--lc-bg-bubble-user) }`, a wash in Liquid glass
// (25410, light 25428), and `--lc-bg-window` clear (25404). The page's palette has the clear window, and light's wash;
// dark keeps the bubble's own ground, a known difference. Standard's are tokens.css's.
#[test]
fn the_pages_palette_has_no_window_ground_in_liquid_and_only_light_washes_the_bubble() {
    for dark in [true, false] {
        let (plain, glass) = (Palette::new(dark), Palette::new(dark).on_glass());
        assert_eq!((plain.bg, plain.your_bubble), (Look::new(dark).c("bg-window"), Look::new(dark).c("bg-bubble-user")), "dark {dark}");
        assert_eq!(glass.bg, Color::TRANSPARENT, "dark {dark}");
        let bubble = if dark { plain.your_bubble } else { crate::look::parse_color(liquid_sheet_value(dark, "bg-bubble-user")).unwrap() };
        assert_eq!(glass.your_bubble, bubble, "dark {dark}");
    }
}

// shell.css:14377 (`.lc-picker__check`) and 11053 (`.lc-pettile__tick`) ink their marks with `--lc-bg-window`, clear in
// Liquid glass (25404), so Electron's picked box is a plain square there. Here the mark is drawn in every look.
#[test]
fn a_ticked_box_shows_its_tick_in_every_look() {
    fn box_drawn(s: &State, _: &mut Cx<State>) -> El {
        let l = Look::of(&page_palette(s, s.appearance.unwrap()));
        el().w_full().h_full().child(crate::compare_view::pick_check(&l, true).key("picked"))
    }
    for dark in [true, false] {
        for liquid in [true, false] {
            let rt = shown(&alone("picked", raised, nothing, box_drawn), dark, liquid);
            let ink = rt.elements().into_iter().find_map(|e| e.text_color).expect("the tick is drawn");
            let ground = info(&rt, "picked").unwrap().fill;
            assert_eq!((ink, ground), (Look::new(dark).c("bg-window"), Look::new(dark).c("text-primary")), "dark {dark}, Liquid {liquid}");
            assert_eq!(ink.a, 1.0, "dark {dark}, Liquid {liquid}");
        }
    }
}

// shell.css:14880-14889 `.lc-compare__head { position: sticky; background: var(--lc-bg-window) }`: the answers scroll
// under the columns' names. In Liquid glass that ground is clear (25404), so here the names are on frost instead.
#[test]
fn compares_column_names_are_never_over_bare_answers() {
    fn compare(s: &State, _: &mut Cx<State>) -> El {
        crate::compare_view::view(s, &page_palette(s, s.appearance.unwrap()))
    }
    for dark in [true, false] {
        for liquid in [true, false] {
            let rt = shown(&alone("compare-head-a", raised, a_judged_comparison, compare), dark, liquid);
            let head = rt.elements().into_iter()
                .find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("compare-head-"))).expect("a column's head");
            let key = head.key.clone().unwrap();
            if liquid {
                assert_eq!(head.fill, liquid_float(dark), "dark {dark}");
                assert_blur(&rt, &key);
            } else {
                assert_eq!(head.fill, Look::new(dark).c("bg-window"), "dark {dark}");
            }
        }
    }
}

// shell.css:25494-25501 outweighs `.lc-selectionask:hover`: the frost holds under the pointer. In Standard the chip
// takes the chosen ground.
#[test]
fn the_ask_chip_keeps_its_frost_under_the_pointer() {
    let chip = alone("selection-ask", raised_2, |s| {
        s.selection_ask = Some(crate::side_chat::SelectionAskState { scope: "m1/ledger-item-1".into(), text: "A line".into() });
    }, |s, _| over_page(s, |p| crate::side_chat::selection_ask_chip(s, p)));
    for dark in [true, false] {
        for liquid in [true, false] {
            let mut rt = shown(&chip, dark, liquid);
            let rest = rt.painted_fill("selection-ask").unwrap();
            let (x, y) = rt.find("selection-ask").unwrap();
            rt.pointer_move(x, y);
            for _ in 0..8 { rt.frame(0.05); }
            assert_eq!(rt.painted_fill("selection-ask").unwrap() == rest, liquid, "dark {dark}, Liquid {liquid}");
        }
    }
}

// shell.css:10663,13272: `.lc-scrim--top` starts under the title bar and pads to 120 from the window's top, whatever the
// bar's height, which Liquid glass makes 50 (25396).
#[test]
fn the_palette_sits_120_from_the_windows_top_in_every_look() {
    for liquid in [true, false] {
        let rt = shown(&float("command-palette", raised, crate::team_scene, |s| s.palette_open = true), true, liquid);
        let top = info(&rt, "command-palette").expect("the palette is open").rect[1];
        assert!((top - 120.0).abs() < 0.6, "{top}, Liquid {liquid}");
    }
}

// shell.css:25481 `--lc-text-muted: var(--lc-text-secondary)` on `.lc-sidebar`: its captions, drawn from the palette,
// are the step stronger too.
#[test]
fn the_sidebars_captions_are_a_step_stronger_only_in_liquid() {
    let sidebar = float("sidebar", raised, |s| {
        crate::team_scene(s);
        s.recent_total = Some(s.recent.len() + 40);
    }, nothing);
    for dark in [true, false] {
        for liquid in [true, false] {
            let ink = info(&shown(&sidebar, dark, liquid), "sidebar-listed-of").expect("how much is listed").text_color;
            assert_eq!(ink, Some(Look::new(dark).c(if liquid { "text-secondary" } else { "text-muted" })), "dark {dark}, Liquid {liquid}");
        }
    }
}

// shell.css:439-452 `.lc-updatebanner { background: var(--lc-bg-raised) }`: a card of the page, so a wash over the glass.
#[test]
fn the_update_line_is_a_wash_only_in_liquid() {
    let banner = alone("update-banner", raised, |s| {
        s.settings_panel.update.phase = locust_core::updates::AppUpdatePhase::Ready;
        s.settings_panel.update.available_version = Some("0.900.0".into());
    }, |s, _| el().w_full().h_full().children(crate::update_banner::view(s, &page_palette(s, s.appearance.unwrap()))));
    for dark in [true, false] {
        for liquid in [true, false] {
            let drawn = info(&shown(&banner, dark, liquid), "update-banner").expect("the update is ready");
            assert_eq!((drawn.fill, drawn.border), (page_token("bg-raised", dark, liquid), page_token("border-card", dark, liquid)),
                "dark {dark}, Liquid {liquid}");
        }
    }
}
