//! A measured page entry, not a reference PNG. Electron has no case for its ACP section heading's type.
use super::*;
use rune::{Env, Runtime};

#[test]
fn your_own_agents_is_a_settings_section_heading_not_a_second_page_title() {
    // Screens.tsx:2831–2837; shell.css:25727–25733, including the 4px margin.
    let font = own_agents_heading_style();
    assert_eq!((font.size, font.weight, font.tracking), (13.0, 600.0, 0.0));
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::Off, rune::FontSmoothing::On] {
            let mut s = State::default();
            crate::pages::show(&mut s, crate::pages::Page::Settings);
            s.settings_panel.page = Some(SettingsPageId::Runtimes);
            let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
            fonts.set_font_smoothing(smoothing);
            let mut rt = Runtime::with_text(s, |s, cx| view(s, &Palette::new(cx.system_dark())),
                (1215.0, 1700.0), Env::new(dark, 1.0), fonts);
            rt.frame(0.0);
            let elements = rt.elements();
            let heading = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("acp-agents-heading"))
                .expect("the ACP heading through Settings > AI agents");
            assert_eq!(heading.text.as_deref(), Some("Your own agents"));
            assert_eq!(heading.role, "heading");
            assert!((heading.rect[3] - 13.0 * 1.55).abs() < 0.5, "{:?}", heading.rect);
            let lede = elements.iter().find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with("Any agent that speaks the Agent Client Protocol")))
                .expect("the matching section's lede");
            assert!((lede.rect[1] - (heading.rect[1] + heading.rect[3]) - 4.0).abs() < 0.25,
                "heading {:?}, lede {:?}", heading.rect, lede.rect);
        }
    }
}
