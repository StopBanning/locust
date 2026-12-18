//! CSS geometry of the status beside the installed runtime's account column.
use super::*;

#[test]
fn the_runtime_status_gives_the_account_column_its_electron_width() {
    // No Electron geometry case. Scoped cascade: Screens.tsx:2393–2397,2444–2472;
    // shell.css:7700–7702,7714–7717,26156–26189. Screens.tsx:2482–2483 puts
    // Sign in again to the right of Ready (shell.css:5858–5867). Electron measured
    // Ready at 45.890625×18.59375 and Sign in again at 85.75×28.140625. At 648px
    // inside the shell, the text leaves one 12px gap before each of those siblings.
    for dark in [true, false] {
        let palette = Palette::new(dark);
        for smoothing in [rune::FontSmoothing::Off, rune::FontSmoothing::On] {
            let mut s = State::default();
            scene(&mut s);
            let agents = s.settings_panel.agents.as_mut().unwrap();
            agents.retain(|f| f.id == "claude");
            let claude = &mut agents[0];
            claude.ready = true;
            claude.auth = agents::Auth::Authenticated;
            claude.status = agents::Probe::Ready;
            let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
            let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
            fonts.set_font_smoothing(smoothing);
            let mut window = rune::Runtime::with_text(s, |s, cx| section(s, &Palette::new(cx.system_dark())),
                (680.0, 1000.0), rune::Env::new(dark, 1.0), fonts);
            window.frame(0.0);
            let nodes = window.elements();
            let get = |key: &str| nodes.iter().find(|node| node.key.as_deref() == Some(key)).unwrap();
            let tag = get("agents-status-claude");
            let column = get("agents-text-claude");
            let action = get("agents-sign-in-again-claude");
            let text = nodes.iter().find(|node| node.text.as_deref() == Some("Ready")).unwrap();
            let dot = get("agents-status-dot-claude");
            assert_eq!(text.text_color, Some(crate::look::controls::Look::new(palette.dark).c("green-text")));
            assert_eq!(tag.border_width, 0.0);
            assert!((tag.rect[2] - 45.890625).abs() < 0.85, "{:?}", tag.rect);
            assert!((tag.rect[3] - 18.59375).abs() < 0.03, "{:?}", tag.rect);
            assert!((text.rect[0] - dot.rect[0] - 12.0).abs() < 0.01);
            assert!((tag.rect[0] - column.rect[0] - column.rect[2] - 12.0).abs() < 0.01);
            assert!((action.rect[0] - tag.rect[0] - tag.rect[2] - 12.0).abs() < 0.01);
            assert!((action.rect[2] - 85.75).abs() < 0.85, "{:?}", action.rect);
            let width_with_action = 648.0 - 45.890625 - 85.75 - 2.0 * 12.0;
            assert!((column.rect[2] - width_with_action).abs() < 0.85, "{:?}", column.rect);
        }
    }
}
