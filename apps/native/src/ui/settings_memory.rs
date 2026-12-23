//! Settings' one Memory section, distinct from the Memory screen.
use super::*;
use crate::look::controls::{Look, ghost_button};
use crate::workspace_settings::{MEMORY_ASK, MEMORY_KEEP, MEMORY_OFF, MEMORY_WHEN};

const LEDE: &str = "Teammates keep a shared memory per folder, plus a smaller set marked everywhere.";

fn receipt(memories: &serde_json::Value) -> String {
    // App.tsx:9896–9897, Screens.tsx:3055–3059: proposed entries aren't kept, and disabled kept entries still count.
    let items = memories["memories"].as_array().into_iter().flatten();
    let mut kept = 0;
    let mut waiting = 0;
    for memory in items {
        match memory["status"].as_str() {
            Some("kept") => kept += 1,
            Some("proposed") => waiting += 1,
            _ => {}
        }
    }
    let mut words = match kept {
        0 => "Nothing remembered yet.".to_owned(),
        1 => "1 memory kept.".to_owned(),
        n => format!("{n} memories kept."),
    };
    if waiting > 0 {
        words.push_str(&format!(" {waiting} waiting for you."));
    }
    words
}

fn is_showing(s: &State) -> bool {
    crate::pages::is(s, crate::pages::Page::Settings) && shown_page(s) == Some(SettingsPageId::Memory)
}

pub(super) fn section(s: &State, p: &Palette) -> El {
    let l = Look::of(p);
    let mode = &s.settings_panel.settings.memory_mode;
    let profile = s.data.as_ref().map(|store| store.root().to_path_buf());
    // Screens.tsx:3018–3065, shell.css:25627–25636,25727–25754,25788–25812.
    let choice = |value: &'static str, label| {
        let profile = profile.clone();
        components::segmented_choice(&l, &format!("settings-memory-mode-{value}"), label, mode == value)
            .on_press(move |s: &mut State| {
                if !is_showing(s) { return; }
                // App.tsx:4726–4734 writes only memoryMode and keeps the prior choice on a refusal.
                let Some(store) = s.data.as_ref().filter(|store| Some(store.root()) == profile.as_deref()) else { return };
                match workspace_settings::write_settings(store, &serde_json::json!({ "memoryMode": value })) {
                    Ok(saved) => {
                        s.settings_panel.settings.memory_mode = saved.memory_mode;
                        s.settings_panel.error.clear();
                    }
                    Err(error) => s.settings_panel.error = error,
                }
            })
    };
    let note = |key, words: String| text(words).key(key).font(type_::BODY.lh(type_::BODY.size * 1.42))
        .color(l.c("text-primary")).grow(1.0).shrink().min_w(0.0).wrap();
    let modes = components::segmented(&l, "settings-memory-modes", MEMORY_WHEN, [
        choice("auto", MEMORY_KEEP), choice("ask", MEMORY_ASK), choice("off", MEMORY_OFF),
    ]);
    // shell.css:12584–12594, 25795–25803, tokens.css:578: `.lc-settingrow` keeps its 16px (`--lc-space-6`) gap and
    // 44px minimum height (not `.lc-settingline`'s 24px gap / 24px minimum).
    let row_gap = l.t.px("space-6");
    let policy = components::setting_row("settings-memory-policy", note("settings-memory-label", MEMORY_WHEN.to_owned()), modes)
        .min_h(44.0).gap(row_gap).py(11.0);
    let browse = ghost_button(&l, "Open memory").key("open-memory-from-settings")
        .help(crate::keyboard_shortcuts::keys_on("Ctrl 5", if cfg!(target_os = "macos") { "darwin" } else { "" }, false))
        .on_press(|s: &mut State| {
            if is_showing(s) { crate::people_panel::open_memory(s); }
        });
    let history = components::setting_row(
        "settings-memory-history",
        note("settings-memory-receipt", receipt(&s.people_panel.memories)),
        browse,
    ).min_h(44.0).gap(row_gap).py(11.0).border_sides([1.0, 0.0, 0.0, 0.0], l.c("text-primary").alpha(0.08)).border_layout();
    let open = s.settings_panel.folds.is_open("memory");
    // Screens.tsx:1395–1400, 3021–3030; shell.css:12435–12469, 13125–13131,
    // 25738–25739 and 25757–25764. The inline summary occupies an anonymous line
    // whose leading comes from its 13px description parent, not its own 12px type.
    let summary = row().key("how-it-works-memory").role("button").label("How it works").expanded(open)
        .focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring")).gap(6.0).center_y().hover_group()
        .child(text("›").key("settings-memory-more-marker").font(type_::LABEL).w(10.0)
            .color(l.c("text-muted")).group_color(l.c("text-secondary"))
            .rotate(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 })
            .rotate_motion(rune::Curve::tween(crate::look::motion::SETTINGS_MORE_DISCLOSURE_SECONDS, rune::Easing::EASE))
            .a11y_hidden())
        .child(text("How it works").font(type_::LABEL).color(l.c("text-muted")).group_color(l.c("text-secondary")))
        .on_press(|s: &mut State| {
            if is_showing(s) { s.settings_panel.folds.toggle("memory"); }
        });
    let line = row().key("settings-memory-summary-line").w_full().min_h(type_::BODY.line_height)
        .center_y().child(summary);
    let mut fold = col().key("settings-memory-fold").w_full().child(line);
    if open {
        let gap = l.t.px("space-3");
        let mut words = col().key("how-it-works-memory-text").w_full().pt(gap).gap(gap);
        for paragraph in crate::how_it_works::words("memory") {
            words = words.child(text(*paragraph).font(type_::BODY)
                .color(l.c("text-muted")).wrap().pretty_lines());
        }
        fold = fold.child(words);
    }
    components::settings_box(&l, "settings-memory-card",
        col().w_full()
            .child(text("What your team remembers").role("heading").level(2)
                .font(type_::TITLE.lh(type_::BODY.line_height)).color(p.text).mb(4.0))
            // The lede’s 10px and the details’ 6px vertical margins collapse to 10px.
            .child(components::setting_lede(&l, "settings-memory-lede", LEDE).mb(10.0))
            .child(fold)
            .child(col().w_full().mt(4.0).child(policy).child(history)),
    )
}

#[cfg(test)]
#[path = "settings_memory_port_tests.rs"]
mod tests;
