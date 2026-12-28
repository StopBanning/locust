//! Project settings dialog (`apps/desktop/src/renderer/src/components/GroupSettingsDialog.tsx`).
//!
//! Edits a project group's standing instructions (briefed on every future turn after the
//! folder's `LOCUST.md`) and its default route (seeded in the composer when a conversation
//! joins the project).

use crate::look::controls::{Look, Tone, button, dialog, primary_button};
use crate::{composer_target, org, pick_composer_mode, pick_composer_model, Palette, State, TurnPick, LEDGER_TARGET, type_};
use locust_core::groups::{is_valid_route, utf16_prefix, GroupRoute, MAX_GROUP_INSTRUCTIONS_LENGTH};
use rune::{El, Shadow, TextEdit, TextStyle, col, el, row, text, text_input};

const CLAIM: &str = "Briefs every turn started from now on. Turns already run were not briefed.";
const FOOT: &str = "Given after the folder's own LOCUST.md.";
const PLACEHOLDER: &str =
    "Run the tests before calling anything done. Keep changes to the files the task names.";
const ROUTE_CLAIM: &str =
    "Selected in the composer when a conversation joins this project. Each conversation owns its route after that.";
const ROUTE_NONE: &str = "None — each conversation keeps what it has";
const WARN_AT: usize = 3600;

#[derive(Default)]
pub(super) struct Panel {
    pub(super) open: bool,
    generation: u64,
    pub(super) group_id: String,
    pub(super) group_name: String,
    pub(super) saved_instructions: String,
    pub(super) draft: TextEdit,
    draft_height: Option<f32>,
    resizing_from: Option<f32>,
    pub(super) saved_route: Option<GroupRoute>,
    pub(super) route: Option<GroupRoute>,
    pub(super) error: Option<String>,
}

pub(super) fn open(s: &mut State, group_id: &str) {
    let Some(group) = s.org.groups.iter().find(|g| g.group_id == group_id).cloned() else {
        return;
    };
    let mut draft = TextEdit::new(&group.instructions).max_utf16(MAX_GROUP_INSTRUCTIONS_LENGTH);
    draft.focused = true;
    s.group_settings = Panel {
        open: true,
        generation: s.group_settings.generation.wrapping_add(1),
        group_id: group.group_id,
        group_name: group.name,
        saved_instructions: group.instructions,
        draft,
        draft_height: None,
        resizing_from: None,
        saved_route: group.route.clone(),
        route: group.route,
        error: None,
    };
}

pub(super) fn close(s: &mut State) {
    s.group_settings.open = false;
    s.group_settings.error = None;
}

/// The composer's current route (runtime, model, mode, account, effort) for `Use current`.
pub(super) fn current_composer_route(s: &State) -> Option<GroupRoute> {
    let target = composer_target(s)?;
    let (runtime, model, account, effort) = crate::thread_view::route_on_the_chip(s, &target);
    let mode = target.mode(s, &runtime);
    let route = GroupRoute {
        runtime,
        model,
        mode,
        account,
        effort,
    };
    is_valid_route(&route).then_some(route)
}

pub(super) fn seed_route_from_group(s: &mut State, route: &GroupRoute) {
    let target = composer_target(s)
        .map(|target| target.teammate.id.clone())
        .or_else(|| s.teammates.get(s.selected).map(|t| t.id.clone()))
        .unwrap_or_else(|| LEDGER_TARGET.to_owned());
    pick_composer_model(
        s,
        &target,
        TurnPick {
            model: route.model.clone(),
            effort: route.effort.clone(),
            runtime: Some(route.runtime.clone()),
            // A route with no account is this computer's own sign-in, not a route with nothing picked.
            account: Some(route.account.clone()),
        },
    );
    pick_composer_mode(s, route.mode.clone());
}

/// `GroupSettingsDialog.tsx` `routeLabel`: the route in the composer chip's own names (`routeChrome` over
/// `routeModelName`), never a raw model id. The mode and level are not part of the name, as in Electron.
pub(super) fn route_label(_s: &State, route: &GroupRoute) -> String {
    use locust_core::teammate_tooltip::{route_chrome, route_model_name};
    route_chrome(&route.runtime, &route.model, &route_model_name(&route.runtime, &route.model), " / ")
}

pub(super) fn save(s: &mut State) -> bool {
    if !s.group_settings.open {
        return false;
    }
    let Some(store) = s.data.clone() else {
        s.group_settings.error = Some("No native data folder for project settings.".into());
        return false;
    };
    let gid = s.group_settings.group_id.clone();
    let trimmed = utf16_prefix(
        s.group_settings.draft.text.trim(),
        MAX_GROUP_INSTRUCTIONS_LENGTH,
    );
    let inst_changed = trimmed != s.group_settings.saved_instructions.trim();
    let route_changed = s.group_settings.route != s.group_settings.saved_route;
    if !inst_changed && !route_changed {
        return false;
    }
    use locust_core::groups::GroupSettingsSave;
    match org::save_group_settings(&store, &mut s.org, &gid,
        &s.group_settings.saved_instructions, &s.group_settings.saved_route,
        inst_changed.then_some(trimmed.as_str()), route_changed.then(|| s.group_settings.route.clone())) {
        Ok(GroupSettingsSave::Saved(saved)) => {
            s.group_settings.saved_instructions = saved.instructions;
            s.group_settings.saved_route = saved.route;
        }
        Ok(GroupSettingsSave::Changed(live)) => {
            // What was not edited here follows the newer settings. Saving
            // again is deliberate consent to replace those now-seen fields.
            if !inst_changed { s.group_settings.draft.replace_text(&live.instructions); }
            if !route_changed { s.group_settings.route = live.route.clone(); }
            s.group_settings.saved_instructions = live.instructions;
            s.group_settings.saved_route = live.route;
            s.group_settings.error = Some("Project settings changed somewhere else. What you changed is still here: save again to put it in place of the newer settings.".into());
            return false;
        }
        Err(err) => { s.group_settings.error = Some(err); return false; }
    }
    close(s);
    true
}

fn shown_group(s: &State, id: &str, generation: u64) -> bool {
    s.group_settings.open && s.group_settings.group_id == id && s.group_settings.generation == generation
}

// Browser textarea grip (shell.css:10838–10843,20622–20628). Its motion is local to this open dialog.
static INSTRUCTIONS_GRIP: rune::Icon = rune::Icon {
    name: "project-instructions-resize",
    view: 10.0,
    body: r#"<path d="M3 9L9 3M7 9L9 7" fill="none" stroke="currentColor" stroke-width="1"/>"#,
};

fn instructions_field(input: El, panel: &Panel, initial_height: f32) -> El {
    let group_id = panel.group_id.clone();
    let generation = panel.generation;
    let ink = rune::color::hex("#a3a3a3").unwrap();
    col().w_full().child(input).child(
        row().key("group-settings-resize-instructions").size(14.0, 14.0).center()
            .pin(None, None, Some(1.0), Some(1.0))
            .cursor(rune::Cursor::ResizeRow)
            .preserve_focus_on_press(true)
            .a11y_hidden()
            .child(rune::icon(&INSTRUCTIONS_GRIP, 10.0).color(ink))
            .on_drag(move |s: &mut State, event: &mut rune::Drag, _| {
                if !shown_group(s, &group_id, generation) { return; }
                let panel = &mut s.group_settings;
                match event.phase {
                    rune::Phase::Down => panel.resizing_from = Some(panel.draft_height.unwrap_or(initial_height)),
                    rune::Phase::Move => {
                        if let Some(from) = panel.resizing_from {
                            panel.draft_height = Some((from + event.dy).max(104.0));
                        }
                    }
                    _ => panel.resizing_from = None,
                }
            }),
    )
}

pub(super) fn view(s: &State, p: &Palette) -> El {
    let l: Look = crate::window_glass::dialog_look(s, p.dark);
    let panel = &s.group_settings;
    let generation = panel.generation;
    let trimmed_draft = utf16_prefix(panel.draft.text.trim(), MAX_GROUP_INSTRUCTIONS_LENGTH);
    let utf16_len = panel.draft.text.encode_utf16().count();
    let changed = trimmed_draft != panel.saved_instructions.trim() || panel.route != panel.saved_route;
    let clearing = trimmed_draft.is_empty() && !panel.saved_instructions.trim().is_empty();
    let save_label = if clearing { "Clear instructions" } else { "Save" };

    // shell.css:20580–20633. The provenance and counter are the mono label, not interface copy.
    let label = |key, words| text(words).key(key).font(type_::BODY).color(l.c("text-name"));
    let foot_size = l.t.px("text-mono-label");
    let foot_face = TextStyle { size: foot_size, ..type_::BODY }.lh(foot_size * type_::LEADING).mono();
    let foot = |key, words| text(words).key(key).font(foot_face).color(l.c("text-muted")).wrap();
    let claim_width = rune::text::advance("0", type_::BODY) * 62.0;
    let claim = |key, words| text(words).key(key).font(type_::BODY).color(l.c("text-muted")).max_w(claim_width).pretty_lines();
    let small_gap = l.t.px("space-2");
    let section_gap = l.t.px("space-3");
    let mut inst_head = row().w_full().items_baseline().gap(small_gap)
        .child(label("group-settings-instructions-label", "Standing instructions"));
    if utf16_len > WARN_AT {
        inst_head = inst_head.child(el().grow(1.0)).child(
            foot("group-settings-count", format!("{utf16_len} / {MAX_GROUP_INSTRUCTIONS_LENGTH}")),
        );
    }

    // GroupSettingsDialog.tsx:80–92, shell.css:10821–10861,20622–20628.
    // Five lines at 1.6 × 14px, plus 7px on each side and the two border points.
    let face = l.ty.control.lh(l.ty.control.size * 1.6);
    let focused = panel.draft.focused;
    let initial_height = (face.size * 1.6 * 5.0 + 16.0).max(104.0);
    let mut input = text_input(&panel.draft, face)
        .key("group-settings-instructions")
        .label("Standing instructions")
        .w_full()
        .h(panel.draft_height.unwrap_or(initial_height))
        .px(11.0).py(7.0)
        .fill(l.c("bg-raised"))
        .border(1.0, l.c(if focused { "focus-edge" } else { "border-card" })).border_layout()
        .radius(l.t.px("radius-button"))
        .color(l.c("text-primary"))
        .placeholder(PLACEHOLDER, l.c("text-faint"))
        .on_edit(|s: &mut State| &mut s.group_settings.draft);
    if focused {
        input = input.box_shadow(Shadow { spread: 3.0, color: l.c("focus-glow"), ..Shadow::default() });
    }

    let has_route = panel.route.is_some();
    let route_now_label = panel.route.as_ref().map(|r| route_label(s, r)).unwrap_or_else(|| ROUTE_NONE.to_owned());
    let composer_route = current_composer_route(s);
    let route_foot = match (&panel.route, &composer_route) {
        (Some(_), Some(cur)) => format!("Composer now shows {}.", route_label(s, cur)),
        (None, Some(cur)) => format!("Use current takes {} from the composer.", route_label(s, cur)),
        (_, None) => "Pick a teammate in the composer to set a default route here.".to_owned(),
    };
    let use_id = panel.group_id.clone();
    let clear_id = panel.group_id.clone();
    let save_id = panel.group_id.clone();
    let cancel_id = panel.group_id.clone();
    let close_id = panel.group_id.clone();
    // shell.css:20635–20687. The row itself is boxed; the dot and single-line value are inside it.
    let route = row().key("group-settings-route").w_full().center_y().gap(section_gap).px(11.0).py(9.0)
        .fill(l.c("bg-raised")).border(1.0, l.c("border-hairline")).border_layout().radius(l.t.px("radius-button"))
        .child(el().key("group-settings-route-dot").size(6.0, 6.0).radius(crate::look::shape::GROUP_SETTINGS_DIALOG_GROUP_SETTINGS_ROUTE_DOT)
            .fill(l.c(if has_route { "green" } else { "neutral" })))
        .child(text(route_now_label).key("group-settings-route-value").font(type_::BODY)
            .color(l.c(if has_route { "text-secondary" } else { "text-muted" })).grow(1.0).shrink().min_w(0.0).truncate())
        .child(
            row().center_y().gap(small_gap)
                .child(
                    button(&l, "Use current", Tone::Neutral, composer_route.is_none())
                        .key("group-settings-use-current").h(26.0).px(10.0).border_layout()
                        .on_press(move |s: &mut State| {
                            if shown_group(s, &use_id, generation) && let Some(cur) = current_composer_route(s) {
                                s.group_settings.route = Some(cur);
                                s.group_settings.error = None;
                            }
                        }),
                )
                .child(
                    button(&l, "Clear", Tone::Neutral, !has_route)
                        .key("group-settings-clear-route").h(26.0).px(10.0).border_layout()
                        .on_press(move |s: &mut State| {
                            if shown_group(s, &clear_id, generation) {
                                s.group_settings.route = None;
                                s.group_settings.error = None;
                            }
                        }),
                ),
        );

    let mut body = col().key("group-settings-body").w_full().gap(section_gap)
        .child(
            col().key("group-settings-instruction-block").w_full().gap(small_gap)
                .child(inst_head)
                .child(claim("group-settings-instructions-claim", CLAIM))
                .child(instructions_field(input, panel, initial_height))
                .child(foot("group-settings-instructions-foot", FOOT.to_owned())),
        )
        .child(
            col().key("group-settings-route-block").w_full().gap(small_gap).pt(section_gap)
                .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout()
                .child(label("group-settings-route-label", "Default route"))
                .child(claim("group-settings-route-claim", ROUTE_CLAIM))
                .child(route)
                .child(foot("group-settings-route-foot", route_foot)),
        );
    if let Some(error) = &panel.error {
        body = body.child(text(error.clone()).key("group-settings-error").role("alert")
            .font(type_::BODY).color(l.c("red-text")).wrap());
    }

    // shell.css:11317–11341; the transparent primary edge still occupies one point.
    let keep = if clearing {
        // shell.css:20690–20694 overrides the primary face only for Clear instructions.
        row().h(32.0).px(16.0).center_y().radius(l.t.px("radius-button"))
            .fill(l.c("red-tint")).border(1.0, l.c("red-border")).border_layout()
            .focusable(changed).disabled(!changed).role("button").label(save_label)
            .focus_ring(2.0, 2.0, l.c("focus-ring"))
            .child(text(save_label).font(TextStyle { weight: 600.0, ..l.ty.control }).color(l.c("red-text")))
    } else {
        primary_button(&l, save_label, !changed)
            .border(1.0, rune::Color::TRANSPARENT).border_layout()
            .opacity(if changed { 1.0 } else { 0.38 })
    }.key("group-settings-save");
    let actions = row().w_full().center_y().gap(10.0)
        .child(button(&l, "Cancel", Tone::Neutral, false).key("group-settings-cancel").border_layout()
            .on_press(move |s: &mut State| {
                if shown_group(s, &cancel_id, generation) { close(s); }
            }))
        .child(keep.on_press(move |s: &mut State| {
            if shown_group(s, &save_id, generation) {
                save(s);
            }
        }));
    let subtitle = text(panel.group_name.clone()).key("group-settings-name").font(type_::BODY)
        .color(l.c("text-muted")).min_w(0.0).shrink().truncate();
    crate::window_glass::frosted_surface(s, p.dark, dialog(&l, "Project settings", Some(subtitle), body, actions, |close_button| {
        close_button.key("group-settings-close").on_press(move |s: &mut State| {
            if shown_group(s, &close_id, generation) { close(s); }
        })
    })).key("group-settings-dialog").label(format!("Project settings for {}", panel.group_name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Teammate;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TICK: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let n = TICK.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!(
                "locust-group-dlg-{}-{}",
                std::process::id(),
                n
            ));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn test_state() -> (TempDir, State) {
        let dir = TempDir::new();
        let electron = dir.0.join("electron");
        let native = dir.0.join("native");
        std::fs::create_dir_all(&electron).unwrap();
        std::fs::create_dir_all(&native).unwrap();
        let store = crate::store::Store::new(native, electron).unwrap();
        let mut s = State::default();
        s.data = Some(store);
        s.teammates.push(Teammate {
            id: "tm_codec".into(),
            name: "Codec".into(),
            role: "Custom".into(),
            model: Some("gpt-5".into()),
            runtime: Some("codex".into()),
            folder: None,
            runs_in: "ask".into(),
            account: None,
            busy: false,
        });
        // In a new conversation with Codec, not on Home, whose box is nobody's.
        s.selected = 0;
        s.conversations.insert("tm_codec".into(), Default::default());
        crate::pages::show(&mut s, crate::pages::Page::Conversation);
        (dir, s)
    }

    fn all_text(s: &mut State) -> String {
        let taken = std::mem::take(s);
        let mut rt = rune::Runtime::new(
            taken,
            |s, _| view(s, &Palette::new(true)),
            (900.0, 700.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let out = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .collect::<Vec<_>>()
            .join("\n");
        *s = rt.state;
        out
    }

    // Ported from renderer/src/group-settings-dialog.test.tsx (5 it cases)

    #[test]
    fn renders_project_settings_instructions_and_default_route_empty_state() {
        let (_dir, mut s) = test_state();
        let gid = org::create_group(s.data.as_ref().unwrap(), &mut s.org, "Locust").unwrap();
        open(&mut s, &gid);
        let text = all_text(&mut s);
        assert!(text.contains("Project settings"));
        assert!(text.contains("Locust"));
        assert!(text.contains("Standing instructions"));
        assert!(text.contains(CLAIM));
        assert!(text.contains("Default route"));
        assert!(text.contains(ROUTE_NONE));
        assert!(text.contains("Use current"));
        assert!(text.contains("Clear"));
        assert!(text.contains("Cancel"));
        assert!(text.contains("Save"));
    }

    #[test]
    fn shows_character_counter_above_3600_and_clear_instructions_label() {
        let (_dir, mut s) = test_state();
        let gid = org::create_group(s.data.as_ref().unwrap(), &mut s.org, "Locust").unwrap();
        org::set_group_instructions(s.data.as_ref().unwrap(), &mut s.org, &gid, "Saved rule.")
            .unwrap();
        open(&mut s, &gid);

        s.group_settings.draft.replace_text(&"a".repeat(3700));
        let text = all_text(&mut s);
        assert!(text.contains("3700 / 4000"));
        assert!(text.contains("Save"));

        s.group_settings.draft.replace_text("");
        let cleared_text = all_text(&mut s);
        assert!(cleared_text.contains("Clear instructions"));
    }

    #[test]
    fn use_current_and_clear_update_route_and_save_persists_both() {
        let (_dir, mut s) = test_state();
        let gid = org::create_group(s.data.as_ref().unwrap(), &mut s.org, "Locust").unwrap();
        s.picks.insert(
            "tm_codec".into(),
            TurnPick {
                model: "claude-sonnet".into(),
                effort: Some("high".into()),
                runtime: Some("claude".into()),
                account: None,
            },
        );
        s.composer_mode = Some("accept-edits".into());
        open(&mut s, &gid);

        let cur = current_composer_route(&s).unwrap();
        assert_eq!(cur.runtime, "claude");
        assert_eq!(cur.model, "claude-sonnet");
        assert_eq!(cur.mode, "accept-edits");
        assert_eq!(cur.effort.as_deref(), Some("high"));

        s.group_settings.route = Some(cur.clone());
        s.group_settings.draft.replace_text("  Keep tests passing.  ");
        let with_route = all_text(&mut s);
        assert!(with_route.contains("Composer now shows"));

        assert!(save(&mut s));
        assert!(!s.group_settings.open);
        let reloaded = org::load_org(s.data.as_ref().unwrap());
        assert_eq!(reloaded.groups[0].instructions, "Keep tests passing.");
        assert_eq!(reloaded.groups[0].route.as_ref(), Some(&cur));

        // Reopen and clear route
        open(&mut s, &gid);
        s.group_settings.route = None;
        assert!(save(&mut s));
        let reloaded = org::load_org(s.data.as_ref().unwrap());
        assert_eq!(reloaded.groups[0].route, None);
    }

    #[test]
    fn save_does_nothing_when_unchanged_and_refuses_secrets_while_keeping_open() {
        let (_dir, mut s) = test_state();
        let gid = org::create_group(s.data.as_ref().unwrap(), &mut s.org, "Trading").unwrap();
        open(&mut s, &gid);
        assert!(!save(&mut s));
        assert!(s.group_settings.open);

        let secret = format!("Use {}-ant-api03-1234567890abcdefghijklmnop here", "sk");
        s.group_settings.draft.replace_text(&secret);
        assert!(!save(&mut s));
        assert!(s.group_settings.open);
        let err = s.group_settings.error.as_deref().unwrap();
        assert!(err.contains("Trading"), "err: {err}");
        let err_text = all_text(&mut s);
        assert!(err_text.contains("Trading"));
    }

    #[test]
    fn seed_route_from_group_populates_composer_pick_and_mode() {
        let (_dir, mut s) = test_state();
        let route = GroupRoute {
            runtime: "claude".into(),
            model: "claude-opus".into(),
            mode: "plan".into(),
            account: Some("acct_work".into()),
            effort: Some("high".into()),
        };
        seed_route_from_group(&mut s, &route);
        let pick = s.picks.get("tm_codec").unwrap();
        assert_eq!(pick.runtime.as_deref(), Some("claude"));
        assert_eq!(pick.model, "claude-opus");
        assert_eq!(pick.effort.as_deref(), Some("high"));
        assert_eq!(pick.account, Some(Some("acct_work".into())));
        assert_eq!(s.composer_mode.as_deref(), Some("plan"));
    }

    // App.tsx:1622-1636: the project's route replaces the composer's whole route, its account included.
    #[test]
    fn a_project_on_this_computers_sign_in_does_not_run_on_the_teammates_account() {
        let (_dir, mut s) = test_state();
        s.teammates[0].account = Some("acct_work".into());
        let route = GroupRoute { runtime: "codex".into(), model: "gpt-5".into(), mode: "ask".into(), account: None, effort: None };
        seed_route_from_group(&mut s, &route);
        assert_eq!(s.picks.get("tm_codec").unwrap().account, Some(None));
        assert_eq!(current_composer_route(&s).unwrap().account, None);
    }

    #[test]
    fn a_save_over_newer_settings_keeps_the_words_and_goes_through_when_pressed_again() {
        let (_dir, mut s, gid) = trading();
        let store = s.data.clone().unwrap();
        s.group_settings.draft.replace_text("Typed here.");
        locust_core::groups::set_group_instructions(&store, &gid, "Written elsewhere.").unwrap();
        locust_core::groups::set_group_route(&store, &gid, Some(current())).unwrap();
        assert!(!save(&mut s));
        assert!(s.group_settings.open && s.group_settings.error.is_some());
        assert_eq!(s.group_settings.draft.text, "Typed here.");
        assert!(save(&mut s), "{:?}", s.group_settings.error);
        let saved = org::load_org(&store).groups.into_iter().find(|group| group.group_id == gid).unwrap();
        assert_eq!(saved.instructions, "Typed here.");
        assert_eq!(saved.route, Some(current()), "the route set elsewhere stands");
    }

    // group-settings-dialog.test.tsx, by Electron's case names: a group "Trading" and a composer on Codex's own
    // account default in Auto.
    fn trading() -> (TempDir, State, String) {
        let (dir, mut s) = test_state();
        s.teammates[0].model = None;
        s.composer_mode = Some("auto".into());
        let gid = org::create_group(s.data.as_ref().unwrap(), &mut s.org, "Trading").unwrap();
        open(&mut s, &gid);
        (dir, s, gid)
    }

    fn current() -> GroupRoute {
        GroupRoute { runtime: "codex".into(), model: "account-default".into(), mode: "auto".into(), account: None, effort: None }
    }

    /// Whether the Clear beside the route takes a press or focus (drawn either way).
    fn clear_enabled(s: &mut State) -> Option<bool> {
        let taken = std::mem::take(s);
        let mut rt = rune::Runtime::new(taken, |s, _| view(s, &Palette::new(true)), (900.0, 700.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let clear = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("group-settings-clear-route")).map(|e| e.focusable);
        *s = rt.state;
        clear
    }

    // case: is titled for the group, not for one of its two properties
    #[test]
    fn is_titled_for_the_group_not_for_one_of_its_two_properties() {
        let (_dir, mut s, _) = trading();
        let page = all_text(&mut s);
        for words in ["Project settings", "Trading", "Standing instructions", "Default route"] {
            assert!(page.contains(words), "{words} in {page}");
        }
    }

    // case: says the one claim above the box and the provenance below it
    #[test]
    fn says_the_one_claim_above_the_box_and_the_provenance_below_it() {
        let (_dir, mut s, _) = trading();
        let page = all_text(&mut s);
        assert!(page.contains("Briefs every turn started from now on. Turns already run were not briefed."));
        assert!(page.contains("Given after the folder's own LOCUST.md."));
        assert!(!page.contains("Clear it and"));
    }

    // case: shows the counter only once it is worth reading
    #[test]
    fn shows_the_counter_only_once_it_is_worth_reading() {
        let (_dir, mut s, _) = trading();
        assert!(!all_text(&mut s).contains("/ 4000"));
        s.group_settings.draft.replace_text(&"x".repeat(WARN_AT + 1));
        assert!(all_text(&mut s).contains(&format!("{} / 4000", WARN_AT + 1)));
    }

    // case: names the route the way the composer does, and says what Use current would take
    #[test]
    fn names_the_route_the_way_the_composer_does_and_says_what_use_current_would_take() {
        let (_dir, mut s, _) = trading();
        assert_eq!(route_label(&s, &current()), "Codex");
        let none = all_text(&mut s);
        assert!(none.contains("None — each conversation keeps what it has"), "{none}");
        assert!(none.contains("Use current takes Codex from the composer."), "{none}");
        s.group_settings.route = Some(GroupRoute {
            runtime: "opencode".into(),
            model: "opencode/muse-spark-1.3-contributor-free".into(),
            mode: "ask".into(),
            account: None,
            effort: None,
        });
        let routed = all_text(&mut s);
        assert!(routed.contains("OpenCode / Muse Spark 1.3 Contributor Free"), "{routed}");
        assert!(!routed.contains("opencode/muse-spark-1.3-contributor-free"), "{routed}");
        assert!(routed.contains("Composer now shows Codex."), "{routed}");
    }

    // case: disables Clear when there is no route, rather than hiding it
    #[test]
    fn disables_clear_when_there_is_no_route_rather_than_hiding_it() {
        let (_dir, mut s, _) = trading();
        assert_eq!(clear_enabled(&mut s), Some(false), "drawn, and not pressable");
        s.group_settings.route = Some(current());
        assert_eq!(clear_enabled(&mut s), Some(true));
    }

    fn rendered(s: State, build: fn(&State, &mut rune::Cx<State>) -> El) -> rune::Runtime<State> {
        let mut rt = rune::Runtime::new(s, build, (960.0, 740.0), rune::Env::new(true, 1.0));
        settle(&mut rt);
        rt
    }

    fn settle(rt: &mut rune::Runtime<State>) {
        for _ in 0..16 {
            rt.frame(0.05);
        }
    }

    fn press(rt: &mut rune::Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    }

    fn element(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
    }

    // case: shell.css:20614–20620: the claims use muted ink and fit inside 62ch.
    #[test]
    fn project_settings_real_dialog_draws_its_groups_input_and_route() {
        let (_dir, s, _) = trading();
        let rt = rendered(s, crate::view);
        let frame = element(&rt, "group-settings-dialog");
        let l = Look::new(true);
        assert_eq!(frame.rect[2], 560.0, "shell.css:10705–10714");
        assert_eq!(frame.radius, 14.0);
        assert_eq!(frame.fill, l.c("bg-raised-2"));
        assert_eq!(frame.label.as_deref(), Some("Project settings for Trading"));
        let label = element(&rt, "group-settings-instructions-label");
        let claim = element(&rt, "group-settings-instructions-claim");
        let input = element(&rt, "group-settings-instructions");
        let foot = element(&rt, "group-settings-instructions-foot");
        assert!(label.rect[1] < claim.rect[1] && claim.rect[1] < input.rect[1] && input.rect[1] < foot.rect[1]);
        assert_eq!(label.text_color, Some(l.c("text-name")), "shell.css:20603–20606");
        assert_eq!(claim.text_color, Some(l.c("text-muted")), "shell.css:20614–20620");
        let claim_rule = CSS.split(".lc-groupsettings__claim {").nth(1).unwrap().split('}').next().unwrap();
        assert!(claim_rule.contains("max-width: 62ch") && claim_rule.contains("text-wrap: pretty"));
        let route_claim = element(&rt, "group-settings-route-claim");
        for claim in [claim, route_claim] {
            assert!(claim.rect[2] <= rune::text::advance("0", type_::BODY) * 62.0 + 0.5);
        }
        assert_eq!(input.rect[3], 128.0, "five lines at 14 × 1.6, two 7px insets and two 1px edges");
        assert_eq!(input.fill, l.c("bg-raised"));
        assert_eq!(input.border_width, 1.0);
        assert_eq!(foot.text_color, Some(l.c("text-muted")), "shell.css:20630–20633");
        assert!(!element(&rt, "group-settings-save").focusable);
        let actions = element(&rt, "dialog-foot");
        let cancel = element(&rt, "group-settings-cancel");
        let save = element(&rt, "group-settings-save");
        // GroupSettingsDialog.tsx:140–152; shell.css:11262–11270 has no auto margin here.
        assert_eq!(cancel.rect[0] - actions.rect[0], 20.0);
        assert_eq!(save.rect[0] - (cancel.rect[0] + cancel.rect[2]), 10.0);
        assert_eq!(save.border_width, 1.0, "the primary button has a transparent edge, shell.css:11317–11327");
        assert!((save.opacity - 0.38).abs() < 0.01, "shell.css:11338–11341");
        let close = element(&rt, "group-settings-close");
        assert_eq!(&close.rect[2..], &[28.0, 28.0]);
    }

    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

    // case: GroupSettingsDialog.tsx:79 and shell.css:20614–20620 — at the pinned
    // Chromium measure (380px), the final line reads "not briefed.", not "briefed.".
    #[test]
    fn the_project_claim_does_not_strand_briefed() {
        let claim_rule = CSS.split(".lc-groupsettings__claim {").nth(1).unwrap().split('}').next().unwrap();
        assert!(claim_rule.contains("text-wrap: pretty"));
        for dark in [true, false] {
            for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
                let (_dir, s, _) = trading();
                // 380px of text inside the 18px insets, 1px edge and 16px outer margins on both sides.
                let mut rt = rune::Runtime::new(s, |s, cx| {
                    col().w_full().h_full().child(crate::dialog_scrim("group-settings", s, &Palette::new(cx.system_dark()))
                        .child(view(s, &Palette::new(cx.system_dark()))))
                },
                    (450.0, 800.0), rune::Env::new(dark, 1.0));
                rt.set_font_smoothing(smoothing);
                rt.frame(0.0);
                let [x,y,w,h] = element(&rt, "group-settings-instructions-claim").rect;
                assert!((w - 380.0).abs() < 1.0, "the claim is {w}pt wide");
                let last_line = rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH
                    && i.rect[0] >= x && i.rect[0] < x+w
                    && i.rect[1] > y + type_::BODY.line_height - 1.0
                    && i.rect[1] + i.rect[3] < y+h+1.0).count();
                assert_eq!(last_line, "not briefed.".split_whitespace().map(str::len).sum::<usize>());
            }
        }
    }

    // case: shell.css .lc-groupsettings__claim (text-wrap: pretty): at no width does either claim end on one word alone,
    // which plain wrapping leaves at some of these widths.
    #[test]
    fn neither_project_claim_leaves_one_word_on_its_last_line_at_any_width() {
        for (key, words) in [("group-settings-instructions-claim", CLAIM), ("group-settings-route-claim", ROUTE_CLAIM)] {
            let last_word = words.split_whitespace().last().unwrap().chars().filter(|c| !c.is_whitespace()).count();
            for width in (330..=450).step_by(4) {
                let (_dir, s, _) = trading();
                let mut rt = rune::Runtime::new(s, |s, cx| {
                    col().w_full().h_full().child(crate::dialog_scrim("group-settings", s, &Palette::new(cx.system_dark()))
                        .child(view(s, &Palette::new(cx.system_dark()))))
                }, (width as f32, 800.0), rune::Env::new(true, 1.0));
                rt.frame(0.0);
                let [x, y, w, h] = element(&rt, key).rect;
                if h < type_::BODY.line_height * 1.5 {
                    continue; // one line: nothing to balance
                }
                let on_last = rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH
                    && i.rect[0] >= x && i.rect[0] < x + w
                    && i.rect[1] > y + h - type_::BODY.line_height - 1.0
                    && i.rect[1] + i.rect[3] < y + h + 1.0).count();
                assert!(on_last > last_word, "{key} at {width}pt ends on one word ({on_last} glyphs)");
            }
        }
    }

    // case: shell.css:20597–20611: the smaller mono counter shares the label's baseline.
    #[test]
    fn the_instruction_count_sits_on_the_labels_baseline() {
        assert!(CSS.split(".lc-groupsettings__labelrow {").nth(1).unwrap()
            .split('}').next().unwrap().contains("align-items: baseline"));
        let (_dir, mut s, _) = trading();
        s.group_settings.draft.replace_text(&"a".repeat(3601));
        let rt = rendered(s, crate::view);
        let measure = |rt: &rune::Runtime<State>| {
            element(rt, "group-settings-count").rect[1] - element(rt, "group-settings-instructions-label").rect[1]
        };
        let reference = rendered(State::default(), |_, _| {
            let mono_size = Look::new(true).t.px("text-mono-label");
            row().w_full().items_baseline()
                .child(text("Standing instructions").key("group-settings-instructions-label").font(type_::BODY))
                .child(text("3601 / 4000").key("group-settings-count")
                    .font(TextStyle { size: mono_size, ..type_::BODY }.lh(mono_size * type_::LEADING).mono()))
        });
        assert!((measure(&rt) - measure(&reference)).abs() < 0.5);
    }

    // case: shell.css:20635–20687: route controls keep both hairlines inside the 26px row's geometry.
    #[test]
    fn the_route_actions_include_the_border_in_their_padding() {
        assert!(CSS.split(".lc-groupsettings__clear {").nth(1).unwrap()
            .split('}').next().unwrap().contains("padding: 0 10px"));
        let (_dir, s, _) = trading();
        let rt = rendered(s, crate::view);
        let elements = rt.elements();
        for (key, words) in [("group-settings-use-current", "Use current"), ("group-settings-clear-route", "Clear")] {
            let index = elements.iter().position(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap();
            let control = &elements[index];
            let label = elements.iter().find(|e| e.parent == Some(index) && e.text.as_deref() == Some(words)).unwrap();
            assert_eq!(control.rect[3], 26.0);
            assert_eq!(control.border_width, 1.0);
            assert_eq!(label.rect[0] - control.rect[0], 11.0, "{words}");
            assert!((control.rect[0] + control.rect[2] - label.rect[0] - label.rect[2] - 11.0).abs() < 0.6);
        }
    }

    // case: shell.css:10821–10829,10838–10843: the typed text starts inside the hairline and padding.
    #[test]
    fn the_instruction_caret_starts_after_the_border_and_padding() {
        let rule = CSS.split(".lc-input:where(textarea) {").nth(1).unwrap().split('}').next().unwrap();
        assert!(rule.contains("padding: 7px 11px"));
        let (_dir, mut s, _) = trading();
        s.group_settings.draft.replace_text("Draft");
        s.group_settings.draft.set_caret(0);
        let rt = rendered(s, crate::view);
        let input = element(&rt, "group-settings-instructions");
        let caret = input.caret.expect("the focused textarea has a caret");
        assert!((caret[0] - input.rect[0] - 12.0).abs() < 0.5);
    }

    // case: shell.css:10855–10871 (.lc-input:focus-visible): the focused box takes the focus edge and glow; blurred, it
    // goes back to the card border of .lc-input (shell.css:10830–10835).
    #[test]
    fn the_instructions_box_wears_the_focus_edge_only_while_focused() {
        let rule = CSS.split(".lc-input:focus-visible {").nth(1).unwrap().split('}').next().unwrap();
        assert!(rule.contains("border-color: var(--lc-focus-edge)"));
        let l = Look::new(true);
        let (_dir, s, _) = trading();
        assert!(s.group_settings.draft.focused, "the dialog opens with its box focused");
        let rt = rendered(s, crate::view);
        assert_eq!(element(&rt, "group-settings-instructions").border, l.c("focus-edge"));
        let (_dir, mut s, _) = trading();
        s.group_settings.draft.focused = false;
        let rt = rendered(s, crate::view);
        assert_eq!(element(&rt, "group-settings-instructions").border, l.c("border-card"));
    }

    // case: shell.css:20622–20628: vertical resizing follows the pointer without an animation.
    #[test]
    fn the_instruction_grip_tracks_each_drag_frame_then_stops() {
        assert!(CSS.split(".lc-groupsettings__text {").nth(1).unwrap()
            .split('}').next().unwrap().contains("resize: vertical"));
        let (_dir, s, _) = trading();
        let mut rt = rendered(s, |s, _| view(s, &Palette::new(true)));
        let input = "group-settings-instructions";
        let before = element(&rt, input).rect[3];
        let (x, y) = rt.find("group-settings-resize-instructions").unwrap();
        rt.pointer_down(x, y);
        rt.frame(0.016);
        for dy in [15.0, 28.0] {
            rt.pointer_move(x, y + dy);
            assert!(rt.frame(0.016));
            assert_eq!(element(&rt, input).rect[3], before + dy);
        }
        rt.pointer_up(x, y + 28.0);
        rt.frame(0.016);
        assert!(!element(&rt, input).moving);
        assert!(!rt.frame(0.016), "no more frames after the drag");
    }

    #[test]
    fn the_instruction_grip_changes_height_but_never_edits_or_saves_the_draft() {
        // shell.css:20622–20628: vertical resize, with a 104px minimum.
        let (_dir, s, group_id) = trading();
        let mut rt = rendered(s, crate::view);
        let before = element(&rt, "group-settings-instructions");
        let starting_text = rt.state.group_settings.draft.text.clone();
        let drag = |rt: &mut rune::Runtime<State>, dx: f32, dy: f32| {
            let (x, y) = rt.find("group-settings-resize-instructions").unwrap();
            rt.pointer_down(x, y);
            rt.frame(0.016);
            rt.pointer_move(x + dx, y + dy);
            rt.frame(0.016);
            rt.pointer_up(x + dx, y + dy);
            settle(rt);
        };
        drag(&mut rt, 25.0, 42.0);
        let tall = element(&rt, "group-settings-instructions");
        assert_eq!(tall.rect[2], before.rect[2]);
        assert_eq!(tall.rect[3], before.rect[3] + 42.0);
        drag(&mut rt, 0.0, -96.0);
        assert_eq!(element(&rt, "group-settings-instructions").rect[3], 104.0);
        assert_eq!(rt.state.group_settings.draft.text, starting_text);
        let saved = locust_core::groups::load_groups(rt.state.data.as_ref().unwrap()).unwrap();
        let group = saved.groups.into_iter().find(|group| group.group_id == group_id).unwrap();
        assert_eq!(group.instructions, starting_text);
    }

    #[test]
    fn use_current_reads_the_composer_at_press_without_writing_the_group() {
        let (_dir, mut s, _) = trading();
        s.teammates[0].account = Some("acct_saved".into());
        let mut rt = rendered(s, |s, _| view(s, &Palette::new(true)));
        let l = Look::new(true);
        let neutral = element(&rt, "group-settings-route-dot");
        assert_eq!(&neutral.rect[2..], &[6.0, 6.0]);
        assert_eq!(neutral.fill, l.c("neutral"), "shell.css:20645–20655");
        assert_eq!(element(&rt, "group-settings-route-value").text_color, Some(l.c("text-muted")));
        assert!(!element(&rt, "group-settings-clear-route").focusable);
        // Change the already drawn button's input without rebuilding. Explicit None is the computer sign-in.
        rt.state.picks.insert("tm_codec".into(), TurnPick {
            runtime: Some("claude".into()),
            model: "claude-sonnet".into(),
            account: Some(None),
            effort: Some("high".into()),
        });
        press(&mut rt, "group-settings-use-current");
        let route = rt.state.group_settings.route.as_ref().unwrap();
        assert_eq!((&*route.runtime, &*route.model, route.account.as_deref()), ("claude", "claude-sonnet", None));
        assert_eq!(route.effort.as_deref(), Some("high"));
        assert_eq!(element(&rt, "group-settings-route-dot").fill, l.c("green"));
        assert_eq!(element(&rt, "group-settings-route-value").text_color, Some(l.c("text-secondary")));
        assert!(org::load_org(rt.state.data.as_ref().unwrap()).groups[0].route.is_none());
    }

    #[test]
    fn clear_disables_itself_then_save_keeps_the_intended_clear() {
        let (_dir, mut s, gid) = trading();
        let store = s.data.clone().unwrap();
        org::set_group_instructions(&store, &mut s.org, &gid, "Old instructions.").unwrap();
        org::set_group_route(&store, &mut s.org, &gid, Some(current())).unwrap();
        open(&mut s, &gid);
        s.group_settings.draft.replace_text("");
        let mut rt = rendered(s, |s, _| view(s, &Palette::new(true)));
        press(&mut rt, "group-settings-clear-route");
        assert!(rt.state.group_settings.route.is_none());
        assert!(!element(&rt, "group-settings-clear-route").focusable);
        let save = element(&rt, "group-settings-save");
        assert_eq!(save.fill, Look::new(true).c("red-tint"), "shell.css:20690–20694");
        assert_eq!(save.label.as_deref(), Some("Clear instructions"), "even when the route changed");
        assert_eq!(org::load_org(&store).groups[0].route, Some(current()), "Clear only changes the draft");
        press(&mut rt, "group-settings-save");
        assert!(!rt.state.group_settings.open);
        let reloaded = org::load_org(&store);
        assert!(reloaded.groups[0].instructions.is_empty() && reloaded.groups[0].route.is_none());
    }

    #[test]
    fn save_on_a_changed_group_does_not_overwrite_its_newer_instructions() {
        let (_dir, mut s, gid) = trading();
        let store = s.data.clone().unwrap();
        s.group_settings.draft.replace_text("Old draft");
        s.group_settings.route = Some(current());
        let mut rt = rendered(s, |s, _| view(s, &Palette::new(true)));
        locust_core::groups::set_group_instructions(&store, &gid, "Newer instructions.").unwrap();
        press(&mut rt, "group-settings-save");
        assert!(rt.state.group_settings.open);
        assert_eq!(element(&rt, "group-settings-error").role, "alert");
        let kept = org::load_org(&store);
        assert_eq!(kept.groups[0].instructions, "Newer instructions.");
        assert!(kept.groups[0].route.is_none(), "neither draft field was written");
    }

    #[test]
    fn job256_s6_a_refused_combined_save_keeps_both_original_fields() {
        let (_dir, mut s, gid) = trading();
        let store = s.data.clone().unwrap();
        org::set_group_instructions(&store, &mut s.org, &gid, "The old words.").unwrap();
        open(&mut s, &gid);
        s.group_settings.draft.replace_text("The new words.");
        // Simulate a refused route receipt without an account or runtime launch.
        let mut route = current(); route.mode = "unknown-mode".into();
        s.group_settings.route = Some(route);
        let mut rt = Box::new(rendered(s, |s, _| view(s, &Palette::new(true))));
        press(&mut rt, "group-settings-save");
        assert!(rt.state.group_settings.open);
        assert!(rt.state.group_settings.error.is_some());
        assert_eq!(rt.state.group_settings.draft.text, "The new words.");
        let saved = org::load_org(&store);
        assert_eq!(saved.groups[0].instructions, "The old words.");
        assert!(saved.groups[0].route.is_none());
    }

    #[test]
    fn closing_project_settings_discards_the_draft_without_writing() {
        let (_dir, mut s, _) = trading();
        s.group_settings.draft.replace_text("Do not save");
        let mut rt = rendered(s, crate::view);
        press(&mut rt, "group-settings-close");
        assert!(!rt.state.group_settings.open);
        assert!(org::load_org(rt.state.data.as_ref().unwrap()).groups[0].instructions.is_empty());
    }

    #[test]
    fn a_save_press_cannot_write_from_a_reopened_dialog_for_the_same_project() {
        // GroupSettingsDialog.tsx:51–57,145–152: each mounted dialog owns its own draft and Save.
        let (_dir, mut s, gid) = trading();
        let store = s.data.clone().unwrap();
        s.group_settings.draft.replace_text("Old draft");
        let mut rt = rendered(s, |s, _| view(s, &Palette::new(true)));
        let (x, y) = rt.find("group-settings-save").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        close(&mut rt.state);
        open(&mut rt.state, &gid);
        rt.state.group_settings.draft.replace_text("Replacement draft");
        rt.frame(0.0);
        assert!(rt.state.group_settings.open);
        assert!(org::load_org(&store).groups[0].instructions.is_empty());
        assert_eq!(rt.state.group_settings.draft.text, "Replacement draft");
    }

}

#[cfg(test)]
#[path = "model_one_name_tests.rs"]
mod model_one_name_tests;
