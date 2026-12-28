//! Mounted Models-table and footer probes against the Electron rules, not a second table.
use super::*;
use rune::{ElementInfo, Env, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const COMPONENT: &str = include_str!("../../../desktop/src/renderer/src/components/UsageDialog.tsx");

fn rule(selector: &str) -> &'static str {
    CSS.split_once(&format!("\n{selector} {{")).unwrap().1.split_once('}').unwrap().0
}

fn value<'a>(rule: &'a str, property: &str) -> &'a str {
    rule.lines()
        .find_map(|line| line.trim().strip_prefix(property)?.strip_prefix(':'))
        .unwrap_or_else(|| panic!("missing {property} in {rule}"))
        .trim().trim_end_matches(';')
}

fn px(value: &str) -> f32 {
    value.strip_suffix("px").unwrap().parse().unwrap()
}

fn color(l: &crate::look::controls::Look, css_value: &str) -> rune::Color {
    l.c(css_value.strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap())
}

fn near(actual: f32, expected: f32, what: &str) {
    assert!((actual - expected).abs() <= 0.25, "{what}: drew {actual}, expected {expected}");
}

fn fixture(dark: bool, loading: bool) -> Runtime<State> {
    let clock = chrono::DateTime::parse_from_rfc3339("2026-12-17T12:00:00Z").unwrap();
    let mut summary = usage_summary(&[], UsageRange::Days30, clock.with_timezone(&chrono::Local));
    summary.turns = 2_468;
    summary.models.push(usage::UsageModel {
        runtime: "claude".into(),
        model: "claude-opus-fixture".into(),
        turns: 1_234,
        tokens: Default::default(),
        pay: Default::default(),
    });
    summary.models.push(usage::UsageModel {
        runtime: "codex".into(),
        model: "gpt-5.6-sol".into(),
        turns: 1_234,
        tokens: Default::default(),
        pay: Default::default(),
    });
    let mut s = State::default();
    s.appearance = Some(dark);
    s.usage_panel.open = true;
    s.usage_panel.loading = loading;
    if !loading {
        s.usage_panel.summary = Some(Ok(summary));
    }
    let w = 1215.0;
    let h = 920.0;
    let mut rt = Runtime::with_text(
        s, |s, _| if s.usage_panel.open { view(s, &Palette::new(s.appearance.unwrap_or(true))) } else { col() },
        (w, h), Env::new(dark, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES),
    );
    for _ in 0..32 { rt.frame(0.05); }
    rt
}

fn find<'a>(elements: &'a [ElementInfo], key: &str) -> &'a ElementInfo {
    elements.iter().find(|el| !el.exiting && el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing mounted {key}"))
}

fn right(el: &ElementInfo) -> f32 { el.rect[0] + el.rect[2] }

// case: UsageDialog.tsx:190–224 and shell.css:24319–24408 — columns, track, tabular captions and the table rules.
#[test]
fn the_mounted_models_table_has_electrons_rules_and_share_track() {
    for dark in [true, false] {
        let mut rt = fixture(dark, false);
        let l = crate::look::controls::Look::new(dark);
        let elements = rt.elements();
        let table = find(&elements, "usage-model-table");
        let section = find(&elements, "usage-section-Models");
        near(table.rect[2], section.rect[2], "Models uses the entire width like the Electron table");
        let rows = elements.iter().filter(|node| node.role == "row" && node.path.starts_with(&table.path)).collect::<Vec<_>>();
        assert_eq!(rows.len(), 3, "one header, and each model is its own row");
        assert!(COMPONENT.contains("<tr key={`${model.runtime}:${model.model}`}>"));
        assert_eq!(rows[1].key.as_deref(), Some("usage-model-claude:claude-opus-fixture"));
        assert_eq!(rows[2].key.as_deref(), Some("usage-model-codex:gpt-5.6-sol"));
        for key in ["usage-model-share-track", "usage-model-share-fill"] {
            let paths: std::collections::HashSet<_> = elements.iter()
                .filter(|el| el.key.as_deref() == Some(key)).map(|el| &el.path).collect();
            assert_eq!(paths.len(), 2, "both models have a distinct {key} path");
        }
        let header = rule(".lc-usage__models th");
        let body = rule(".lc-usage__models td");
        let hairline = value(header, "border-bottom").split_once(" solid ").unwrap();
        let width = px(hairline.0);
        let ink = color(&l, hairline.1);
        assert_eq!(rows[0].border, ink, "header rule uses the actual token");
        near(rows[0].border_width, width, "header rule");
        assert_eq!(rows[1].border, ink, "interior row rule uses the actual token");
        near(rows[1].border_width, width, "interior row rule");
        assert_eq!(value(rule(".lc-usage__models tr:last-child td"), "border-bottom"), "0");
        near(rows[2].border_width, 0.0, "no bottom rule below the last row");

        let columns = |row: &ElementInfo, role: &str| {
            elements.iter().filter(|e| e.role == role && e.path.starts_with(&row.path)).collect::<Vec<_>>()
        };
        let th = columns(rows[0], "columnheader");
        let cells = columns(rows[1], "cell");
        assert_eq!(th.len(), 6);
        assert_eq!(cells.len(), 6);
        let expected = COMPONENT.split_once("<thead>").unwrap().1.split_once("</thead>").unwrap().0
            .lines().filter_map(|line| line.trim().strip_prefix("<th "))
            .map(|line| line.split_once('>').unwrap().1.strip_suffix("</th>").unwrap()).collect::<Vec<_>>();
        assert_eq!(th.iter().filter_map(|el| el.text.as_deref()).collect::<Vec<_>>(), expected);
        for (i, (th, td)) in th.into_iter().zip(&cells).enumerate() {
            near(th.rect[0], td.rect[0], &format!("column {i} starts in the same place in every row"));
            near(th.rect[2], td.rect[2], &format!("column {i} keeps its width in every row"));
        }
        assert_eq!(cells[2].text.as_deref(), Some("1,234"));
        assert_eq!(cells[3].text.as_deref(), Some("—"));
        let numeric = rule(".lc-usage__models .is-number");
        assert_eq!(value(numeric, "text-align"), "right");
        assert_eq!(value(numeric, "font-variant-numeric"), "tabular-nums");
        // The line’s padding sits outside its cell’s text box.
        let padding = value(body, "padding").split_whitespace().collect::<Vec<_>>();
        let vertical = px(padding[0]);
        near(rows[2].rect[3], cells[2].rect[3] + vertical * 2.0, "bottom row padding");

        let mark = find(&elements, "usage-model-mark");
        let (_, size) = COMPONENT.split_once("<RuntimeMark runtime={model.runtime} size={").unwrap();
        let size: f32 = size.split_once('}').unwrap().0.parse().unwrap();
        near(mark.rect[2], size, "runtime mark width");
        near(mark.rect[3], size, "runtime mark height");

        let track_css = rule(".lc-usage__sharebar");
        let track = find(&elements, "usage-model-share-track");
        let fill = find(&elements, "usage-model-share-fill");
        near(track.rect[2], px(value(track_css, "width")), "share track width");
        near(track.rect[3], px(value(track_css, "height")), "share track height");
        near(track.radius, px(value(track_css, "border-radius")), "share track radius");
        assert_eq!(track.fill, color(&l, value(track_css, "background")));
        assert_eq!(fill.fill, color(&l, value(rule(".lc-usage__sharefill"), "background")));
        near(fill.rect[2], track.rect[2] / 2.0, "1,234 out of 2,468 paints half the track");
        assert_eq!(value(track_css, "overflow"), "hidden");
        let radius = px(value(track_css, "border-radius")).min(track.rect[3] / 2.0);
        let ink = [fill.fill.r, fill.fill.g, fill.fill.b, fill.fill.a];
        assert!(rt.instances.iter().any(|instance| {
            instance.fill == ink
                && instance.rect.iter().zip(fill.rect).all(|(drawn, measured)| (drawn - measured).abs() <= 1.0)
                && rune::render::unpack_clip_radii(instance.fade[3]) == [radius; 4]
        }), "share fill paints inside the track's rounded clip");
        let percent = elements.iter().find(|el| el.text.as_deref() == Some("50%")).unwrap();
        near(percent.rect[0] - right(track), px(value(rule(".lc-usage__share"), "gap")), "bar to figure gap");
        near(percent.rect[2], px(value(rule(".lc-usage__sharetext"), "min-width")), "figure has its minimum width");
        let model = elements.iter().find(|el| el.help.as_deref() == Some("claude-opus-fixture"))
            .expect("the model name carries its unmodified raw id as hover help");
        assert_ne!(model.text.as_deref(), model.help.as_deref(), "the displayed model name is friendly");
        let [x, y, w, h] = model.rect;
        rt.pointer_move(x + w / 2.0, y + h / 2.0);
        rt.frame(0.0);
        rt.frame(1.0);
        assert_eq!(rt.help_tooltip().map(|(title, _)| title), Some("claude-opus-fixture"));

    }
}

// case: UsageDialog.tsx:234–239 and shell.css:11262–11269,24410–24419 — the receipt and Close exist for every read state.
#[test]
fn the_mounted_loading_and_loaded_footer_uses_electrons_surface_insets_and_help() {
    for dark in [true, false] {
        for loading in [true, false] {
            let mut rt = fixture(dark, loading);
            let l = crate::look::controls::Look::new(dark);
            let nodes = rt.elements();
            let foot = find(&nodes, "usage-foot");
            let note = find(&nodes, "usage-counted");
            let button = find(&nodes, "usage-close-foot");
            let css = rule(".lc-dialog__foot");
            let padding = value(css, "padding").split_whitespace().map(px).collect::<Vec<_>>();
            assert_eq!(foot.fill, color(&l, value(css, "background")));
            let border = value(css, "border-top").split_once(" solid ").unwrap();
            assert_eq!(foot.border, color(&l, border.1));
            near(foot.border_width, px(border.0), "footer top rule");
            near(note.rect[0] - foot.rect[0], padding[3], "footer text inset");
            near(right(foot) - right(button), padding[1], "right Close inset");
            near(button.rect[1] - foot.rect[1], padding[0] + px(border.0), "Close top inset");
            near(button.rect[3], px(value(rule(".lc-button"), "height")), "Close hit target height");
            let counted = COMPONENT.split_once("className=\"lc-usage__note\"").unwrap().1.lines()
                .find(|line| line.trim_start().starts_with("Counted from")).unwrap().trim();
            let expected = if loading {
                counted.to_owned()
            } else {
                format!("Nothing spent beyond your plans and free models. {counted}")
            };
            assert_eq!(note.text.as_deref(), Some(expected.as_str()));
            let scope = COMPONENT.split_once("className=\"lc-usage__note\" title=\"").unwrap().1.split_once('"').unwrap().0;
            assert_eq!(note.help.as_deref(), Some(scope));
            assert!(!nodes.iter().any(|node| node.text.as_deref() == Some(scope)), "the scope is hover help");
            assert!(button.focusable);
            let [x, y, w, h] = note.rect;
            rt.pointer_move(x + w / 2.0, y + h / 2.0);
            rt.frame(0.0);
            rt.frame(1.0);
            assert_eq!(rt.help_tooltip().map(|(title, _)| title), Some(scope));
            let (x, y) = rt.find("usage-close-foot").unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.0);
            assert!(!rt.state.usage_panel.open);
        }
    }
}
