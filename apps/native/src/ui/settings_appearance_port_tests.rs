//! Appearance mounted as Settings draws it. CSS-only where no Electron renderer case exercises these rows.
use super::*;
use rune::{ElementInfo, Env, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const SCREENS: &str = include_str!("../../../desktop/src/renderer/src/components/Screens.tsx");
const SMOOTH: [rune::FontSmoothing; 2] = [rune::FontSmoothing::On, rune::FontSmoothing::Off];

fn draw(s: &State, _: &mut Cx<State>) -> El {
    super::view(s, &Palette::new(s.appearance.unwrap_or(true)))
}

fn window(smoothing: rune::FontSmoothing) -> Runtime<State> {
    let mut s = State::default();
    s.demo=true;
    s.appearance = Some(true);
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Appearance);
    s.settings_panel.theme = ThemeChoice::Dark;
    s.settings_panel.settings.terminal_faces = true;
    s.settings_panel.settings.plush = false;
    let text = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(s, draw, (947.0, 1000.0), Env::new(true, 1.0), text);
    rt.set_font_smoothing(smoothing);
    rt.frame(0.0);
    rt
}

fn elem(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn says(rt: &Runtime<State>, words: &str) {
    assert!(rt.elements().into_iter().any(|e| !e.exiting && e.text.as_deref() == Some(words)), "missing {words}");
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x,y) = rt.find(key).unwrap_or_else(|| panic!("cannot press {key}"));
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    for _ in 0..24 { rt.frame(0.016); }
}

fn css(selector: &str, property: &str) -> &'static str {
    CSS.rsplit_once(selector).unwrap().1.split('}').next().unwrap().lines().map(str::trim)
        .find_map(|line| line.strip_prefix(property).and_then(|v| v.strip_prefix(':')))
        .unwrap().trim().trim_end_matches(';')
}

fn px(selector: &str, property: &str) -> f32 {
    css(selector, property).strip_suffix("px").unwrap().parse().unwrap()
}

fn near(a: f32, b: f32) { assert!((a-b).abs() < 0.2, "{a} vs {b}"); }

#[test]
fn the_real_settings_mount_places_search_in_navigation_and_the_appearance_rows_in_one_group() {
    // Screens.tsx:2004–2064 and shell.css:5917–5939,25614–25645,25696–25701.
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    for smoothing in SMOOTH {
        let mut rt = window(smoothing);
        let l = crate::look::controls::Look::new(true);
        let nav = elem(&rt, "settings-nav");
        let search = elem(&rt, "settings-search");
        let title = elem(&rt, "settings-appearance-title");
        let frame = elem(&rt, "settings-theme");
        assert_eq!(nav.role, "navigation");
        assert_eq!(search.label.as_deref(), Some("Search settings"));
        near(nav.rect[2], px(".lc-settings__nav {", "width"));
        near(search.rect[0], nav.rect[0]);
        // shell.css:5916–5924 and :18077–18085: overflow-y:auto has no lane when everything fits.
        near(search.rect[2], nav.rect[2]);
        near(search.rect[1], nav.rect[1]);
        near(title.rect[0] - nav.rect[0] - nav.rect[2], l.t.px("space-7"));
        near(title.rect[1] - nav.rect[1], 2.0);
        let title_size = px(".lc-settings__pane .lc-settings__pagehead,\n.lc-settings__pane > :first-child > .lc-settings__heading:first-child:not(.lc-settings__heading--section) {", "font-size");
        near(title.rect[3], title_size * type_::LEADING);
        near(frame.rect[1] - title.rect[1] - title.rect[3], 18.0);
        near(frame.radius, px(".lc-settings__pane .lc-settings__section--line {\n  max-width", "border-radius"));
        assert_eq!(frame.fill, l.c("text-primary").alpha(0.035));
        let mut y = frame.rect[1];
        for key in ["settings-theme-row", "settings-line-reply-size", "settings-line-code-font", "settings-line-terminal-faces",
            "settings-face-legend-row", "settings-line-plush", "settings-line-sidebar"] {
            let row = elem(&rt, key);
            assert!(row.rect[1] > y, "{key} is earlier than its preceding row");
            assert!(row.rect[1] + row.rect[3] <= frame.rect[1] + frame.rect[3] + 0.2);
            y = row.rect[1];
        }
        assert!(!rt.elements().into_iter().any(|e| e.label.as_deref() == Some("Close")));
        rt.set_viewport((947.0, 300.0), 1.0);
        rt.frame(0.016);
        near(elem(&rt, "settings-search").rect[2], nav.rect[2] - px("\n::-webkit-scrollbar {", "width"));
    }
}

#[test]
fn terminal_and_plush_show_electrons_preview_shapes_and_hit_targets_in_both_font_smoothings() {
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    for smoothing in SMOOTH {
        let rt = window(smoothing);
        let l = crate::look::controls::Look::new(true);
        let legend = elem(&rt, "settings-face-legend");
        let legend_words = elem(&rt, "settings-face-legend-name");
        near(legend.rect[2], px("\n.lc-facelegend {", "min-width"));
        near(legend_words.rect[3], type_::BODY.size * 1.2);
        near(legend.rect[3], 40.0 + px("\n.lc-facelegend {", "gap") + legend_words.rect[3] + 4.0);
        for (which, label, shapes, on) in [
            ("terminal-faces", "Terminal faces", ["droid","ghost","cat"], true),
            ("plush", "Plush", ["cat","cloud","clover"], false),
        ] {
            let track = elem(&rt, &format!("settings-{which}"));
            assert_eq!(track.role, "radiogroup");
            assert_eq!(track.label.as_deref(), Some(label));
            let strip = elem(&rt, &format!("settings-{which}-preview"));
            let size = px(".lc-settingline__bot {", "width");
            let gap = l.t.px("space-3");
            near(strip.rect[2], 3.0 * size + 2.0 * gap);
            near(track.rect[0] - strip.rect[0] - strip.rect[2], 24.0);
            for (idx, shape) in shapes.into_iter().enumerate() {
                let bot = elem(&rt, &format!("settings-{which}-bot-{shape}"));
                near(bot.rect[0] - strip.rect[0], idx as f32 * (size + gap));
                near(bot.rect[1], strip.rect[1]);
                near(bot.rect[2], size);
                near(bot.rect[3], px(".lc-settingline__bot {", "height"));
            }
            for (suffix, words, state) in [("on", "On", on), ("off", "Off", !on)] {
                let button = elem(&rt, &format!("settings-{which}-{suffix}"));
                assert_eq!(button.role, "radio");
                assert_eq!(button.label.as_deref(), Some(words));
                assert_eq!(button.fill == l.c("segment-thumb"), state);
                near(button.rect[3], px("\n.lc-segmented > .lc-button {", "height"));
            }
        }
    }
}

#[test]
fn terminal_faces_and_plush_presses_set_the_named_option_and_change_their_own_electron_copy() {
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    for smoothing in SMOOTH {
        let mut rt = window(smoothing);
        let terminal_on = "On. A teammate with a screen for a face wears it, its eyes lit code that says what it is doing. Choose each one's face in its look.";
        let terminal_off = "Off. Every teammate keeps its own eyes.";
        let plush_on = "On. Every teammate is soft faux fur, with a shorter pile where it is drawn small.";
        let plush_off = "Off. Every teammate is smooth plastic.";
        for line in [terminal_on, terminal_off, plush_on, plush_off] { assert!(SCREENS.contains(line)); }
        says(&rt, terminal_on);
        says(&rt, plush_off);
        press(&mut rt, "settings-terminal-faces-off");
        assert!(!rt.state.settings_panel.settings.terminal_faces);
        assert!(!rt.state.settings_panel.settings.plush);
        says(&rt, terminal_off);
        press(&mut rt, "settings-plush-on");
        assert!(!rt.state.settings_panel.settings.terminal_faces);
        assert!(rt.state.settings_panel.settings.plush);
        says(&rt, plush_on);
        press(&mut rt, "settings-terminal-faces-on");
        assert!(rt.state.settings_panel.settings.terminal_faces);
        says(&rt, terminal_on);
        press(&mut rt, "settings-plush-off");
        assert!(!rt.state.settings_panel.settings.plush);
        says(&rt, plush_off);
    }
}

#[test]
fn stale_old_frame_press_does_not_write_a_hidden_appearance_option() {
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    let mut rt = window(rune::FontSmoothing::Off);
    let (x,y) = rt.find("settings-terminal-faces-off").unwrap();
    rt.pointer_down(x,y);
    // A search draws every Appearance row (Screens.tsx:3069–3475 render on `shownPage` alone), so the row goes only
    // when the search moves the pane to another page: "trash" is Privacy's (settingsPages.ts:150).
    rt.update(|s, _| s.settings_panel.search.replace_text("trash"));
    rt.pointer_up(x,y);
    for _ in 0..24 { rt.frame(0.016); }
    assert!(rt.state.settings_panel.settings.terminal_faces);
    assert!(!rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some("settings-terminal-faces-off")));
}

// Screens.tsx:3094-3103: Settings → Memory's "Open memory" opens the Memory page itself, not Team.
#[test]
fn open_memory_in_settings_opens_the_memory_page_not_team() {
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    let mut rt = window(rune::FontSmoothing::On);
    rt.update(|s, _| s.settings_panel.page = Some(SettingsPageId::Memory));
    rt.frame(0.1);
    press(&mut rt, "open-memory-from-settings");
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Team), "the people page opens");
    assert!(rt.state.people_panel.memory_tab && rt.state.people_panel.tab == 1, "on Memory, not Team");
}

#[test]
fn the_appearance_disclosures_turn_on_the_css_duration_at_both_widths() {
    let transition = css(".lc-settings__more > summary::before {", "transition");
    let duration = transition.strip_prefix("transform ").unwrap()
        .strip_suffix("ms ease").unwrap().parse::<f64>().unwrap() / 1000.0;
    let quarter = std::f32::consts::FRAC_PI_2;
    for width in [947.0, 620.0] {
        let mut rt = window(rune::FontSmoothing::Off);
        rt.set_viewport((width, 3500.0), 1.0);
        for _ in 0..16 { rt.frame(0.05); }
        for (id, parent, inset) in [
            ("reply-size", "settings-line-reply-size", 0.0),
            ("send-button", "settings-send-button", 16.0),
            ("boot-screen", "settings-line-boot-screen", 16.0),
        ] {
            let summary = format!("how-it-works-{id}");
            let marker = format!("settings-{id}-more-marker");
            near(elem(&rt, &summary).rect[0] - elem(&rt, parent).rect[0], inset);
            let angle = |rt: &Runtime<State>| rt.presented_pose(&marker).unwrap().rotation();
            near(angle(&rt), 0.0);
            let (x, y) = rt.find(&summary).unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.0);
            rt.frame(duration / 2.0);
            assert!(angle(&rt) > 0.0 && angle(&rt) < quarter, "{id} should still be turning");
            for _ in 0..3 { rt.frame(duration / 2.0); }
            near(angle(&rt), quarter);
        }
    }
}

#[test]
fn boot_screen_is_a_standalone_box_at_wide_and_narrow_widths() {
    let selector = ".lc-settings__pane .lc-settings__section--line {\n  max-width";
    let radius = px(selector, "border-radius");
    let inset = px(".lc-settings__pane {\n  --lc-settings-box:", "--lc-settings-box-pad");
    for width in [947.0, 620.0] {
        let mut rt = window(rune::FontSmoothing::Off);
        rt.set_viewport((width, 2500.0), 1.0);
        for _ in 0..12 { rt.frame(0.05); }
        let card = elem(&rt, "settings-line-boot-screen");
        let row = elem(&rt, "settings-line-boot-screen-row");
        near(card.radius, radius);
        near(row.rect[0] - card.rect[0], inset);
        near(row.rect[1] - card.rect[1], 14.0);
        near(card.rect[2] - row.rect[2], 2.0 * inset);
        assert!(rt.find("settings-line-boot-screen-hairline").is_none());
    }
}

// shell.css:25606–25610,25635–25640: the joined settings inset is
// primary ink at 8%, not the app's hairline. Inspect all actual dividers.
#[test]
fn job235_appearance_uses_the_shared_joined_rule_in_both_palettes() {
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    for dark in [true,false] {
        let mut rt=Box::new(window(rune::FontSmoothing::Off));
        rt.set_viewport((1250.0,2200.0),1.0);
        rt.update(|s,_| {
            s.appearance=Some(dark);
            s.settings_panel.theme=if dark {ThemeChoice::Dark} else {ThemeChoice::Light};
            s.settings_panel.liquid_offered=true;
        });
        for _ in 0..24 {rt.frame(0.016);}
        rt.settle_all();rt.frame(0.016);
        let frame=elem(&rt,"settings-theme");
        let theme=elem(&rt,"settings-theme-row");
        // :13150–13152 has higher specificity than :25618. The heading
        // is the preceding sibling, not the first themed switch section.
        near(theme.rect[1]-frame.rect[1],4.0);
        let ink=crate::look::tokens(dark).color("text-primary").alpha(0.08);
        for name in ["settings-line-look","settings-line-reply-size","settings-line-reply-font","settings-line-code-font",
            "settings-line-terminal-faces","settings-face-legend-row","settings-line-plush","settings-line-sidebar"] {
            let rule=elem(&rt,&format!("{name}-hairline"));
            assert!(rule.visible[2]>0.0 && rule.visible[3]>0.0,"{name} rule is not visible");
            assert_eq!(rule.fill,ink,"{name}");
            near(rule.rect[0],frame.rect[0]+16.0);
            near(rule.rect[2],frame.rect[2]-32.0);
            near(rule.rect[3],1.0);
            let [x,y,w,h]=rule.rect;
            let snapped=[x.round(),y.round(),(x+w).round()-x.round(),(y+h).round()-y.round()];
            assert!(rt.instances.iter().any(|i| i.params[1]==rune::render::KIND_RECT
                && i.rect.into_iter().zip(snapped).all(|(a,b)|(a-b).abs()<0.1)
                && [ink.premul(1.0),ink.premul_srgb(1.0)].into_iter().any(|rgba|
                       i.fill.into_iter().zip(rgba).all(|(a,b)|(a-b).abs()<0.001))),"{name} has no painted inset rule");
        }
    }
}
