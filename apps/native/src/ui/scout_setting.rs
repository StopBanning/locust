//! Settings > General > "Scout keeps watch" & "What Scout saw" (`ScoutSetting.tsx`).
//!
//! Covers Scout’s local settings: on/off, model, Look now, goal, notes, the look log,
//! local watches (including `/locust` comments), fixes, cadence, brief, quiet hours,
//! and notifications. The away workflow is not wired here.

use super::*;
use crate::look::controls::{self, Look, Tone};
use crate::scout_cards;
use chrono::FixedOffset;
use locust_core::scout::log::{look_lines, look_name};
use locust_core::scout::types::{
    MAX_SCOUT_GOAL, MAX_SCOUT_NOTE, MAX_SCOUT_NOTES, SCOUT_BRIEF_HOURS, SCOUT_EVERY_MINUTES,
    SCOUT_FIXES_PER_DAY, ScoutChange, ScoutFixSettingsPatch, ScoutState, ScoutWatchesPatch,
    hour_words,
};
use locust_core::scout::view::{
    self, SCOUT_GOAL_HEADING, SCOUT_GOAL_LEDE, SCOUT_GOAL_PLACEHOLDER, SCOUT_NO_MODEL_MESSAGE,
    SCOUT_NOTES_PLACEHOLDER, SCOUT_OFF_LEDE, SCOUT_SAW_HEADING, SCOUT_SAW_LEDE, SCOUT_SAW_PAGE,
    SCOUT_SETTING_HEADING,
};
use rune_kit::Checkbox;

fn platform_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    }
}

/// What Scout reads with, for its teammate as it is now (App.tsx:9765).
fn scout_model_display(s: &State, st: &ScoutState) -> Option<String> {
    let tid = st.settings.teammate_id.as_deref()?;
    let tm = s.teammates.iter().find(|t| t.id == tid)?;
    let runtime = tm.runtime.as_deref()?;
    let model_id = tm.model.as_deref()?.trim();
    if model_id.is_empty() {
        return None;
    }
    // Scout's own catalogue first, else any teammate's for the same agent.
    let listed = s.models.get(tid).into_iter().flatten().chain(s.models.values().flatten())
        .find(|group| group.runtime == runtime)
        .map_or(&[][..], |group| group.models.as_slice());
    Some(scout_cards::scout_model_words(runtime, model_id, listed))
}

fn clip_goal(text: &str) -> String {
    text.chars().take(MAX_SCOUT_GOAL).collect()
}

fn goal_draft(s: &mut State) -> &mut TextEdit {
    let saved = s.scout.goal_pending.as_deref()
        .or_else(|| s.scout.state.as_ref().and_then(|st| st.settings.goal.as_deref()))
        .unwrap_or("");
    s.scout.goal_draft.get_or_insert_with(|| TextEdit::new(saved).html_input_max_length(MAX_SCOUT_GOAL))
}

fn save_goal(s: &mut State) {
    if s.scout.setting_busy { return; }
    let Some(raw) = s.scout.goal_draft.as_ref().map(|e| e.text.clone()) else {
        return;
    };
    let clipped = clip_goal(&raw);
    s.scout.goal_pending = Some(clipped.trim().to_owned());
    s.scout.goal_draft = None;
    scout_cards::apply_change(
        s,
        ScoutChange {
            goal: Some(clipped),
            ..ScoutChange::default()
        },
    );
}

fn save_notes_draft(s: &mut State) {
    if s.scout.setting_busy { return; }
    let Some(text) = s.scout.notes_draft.as_ref().map(|e| e.text.clone()) else {
        return;
    };
    s.scout.notes_pending = Some(text.clone());
    s.scout.notes_draft = None;
    scout_cards::save_notes(s, text);
}

// ScoutSetting.tsx uses the Settings pane's same subrow for watches and dropdowns.
fn scout_heading(l: &Look, heading: impl Into<String>) -> El {
    text(heading.into()).font(rune::TextStyle { weight: 500.0, ..type_::BODY }).color(l.c("text-primary"))
}

fn scout_note(l: &Look, words: impl Into<String>) -> El {
    let style = type_::LABEL.lh(12.0 * 1.42);
    let measure = rune::text::advance("0", style) * 58.0;
    text(words.into()).font(style).color(l.c("text-secondary")).max_w(measure).wrap()
}

fn scout_subline(l: &Look, words: El, control: El) -> El {
    col().w_full().mt(14.0)
        .child(el().w_full().h(1.0).fill(l.c("text-primary").alpha(0.08)))
        .child(row().key("scout-subline-body").w_full().pt(13.0).min_h(24.0).gap(24.0).center_y()
            .child(words.key("scout-subline-copy").grow(1.0).shrink().min_w(0.0))
            .child(control))
}

fn scout_text_subline(l: &Look, content: El) -> El {
    col().w_full().mt(14.0)
        .child(el().w_full().h(1.0).fill(l.c("text-primary").alpha(0.08)))
        .child(content.pt(13.0))
}

fn setting_line(heading: impl Into<String>, lede: impl Into<String>, control: El, l: &Look) -> El {
    scout_subline(l, col().gap(1.0).child(scout_heading(l, heading)).child(scout_note(l, lede)), control)
}

use crate::settings_panel::components::{self, Select, SelectOption};

struct ScoutSelect {
    key: &'static str,
    label: &'static str,
    current: Option<usize>,
    options: Vec<SelectOption>,
    disabled: bool,
    choose: fn(&mut State, usize),
}

impl ScoutSelect {
    fn spec(&self, l: &Look) -> Select<'_> {
        // .lc-select__button is content-sized: its value, the 8px gap and 16px chevron,
        // with .lc-control's horizontal padding on either side.
        let words = self.current.and_then(|i| self.options.get(i)).map_or("", |o| o.words.as_str());
        let width = rune::text::measure(words, &[], l.ty.control, None).0.ceil() + 24.0 + l.t.px("space-3") * 2.0;
        Select { key: self.key, label: self.label, current: self.current, options: &self.options,
            disabled: self.disabled, width, choose: self.choose }
    }
}

fn scout_option(key: impl Into<String>, words: impl Into<String>) -> SelectOption {
    SelectOption { key: key.into(), words: words.into(), disabled: false }
}

fn scout_selects(s: &State) -> Vec<ScoutSelect> {
    let Some(st) = &s.scout.state else { return Vec::new(); };
    let cfg = &st.settings;
    if !cfg.on { return Vec::new(); }
    let busy = s.scout.setting_busy;
    let quiet = view::quiet_choices_with_saved(cfg.quiet);
    let mut selects = vec![
        ScoutSelect {
            key: "scout-every", label: "How often Scout looks", disabled: busy,
            current: SCOUT_EVERY_MINUTES.iter().position(|&minutes| minutes == cfg.every_minutes),
            options: SCOUT_EVERY_MINUTES.iter().map(|&minutes| scout_option(
                format!("scout-every-{minutes}"),
                if minutes == 60 { "Every hour".to_owned() } else { format!("Every {minutes} minutes") },
            )).collect(),
            choose: |s, i| {
                if let Some(&minutes) = SCOUT_EVERY_MINUTES.get(i) {
                    scout_cards::apply_change(s, ScoutChange { every_minutes: Some(minutes), ..Default::default() });
                }
            },
        },
        ScoutSelect {
            key: "scout-brief", label: "Scout’s morning brief", disabled: busy,
            current: cfg.brief_at.and_then(|hour| SCOUT_BRIEF_HOURS.iter().position(|&value| value == hour).map(|i| i + 1))
                .or(Some(0)),
            options: std::iter::once(scout_option("scout-brief-off", "Off")).chain(SCOUT_BRIEF_HOURS.iter().map(|&hour|
                scout_option(format!("scout-brief-{hour}"), format!("At {}", hour_words(hour))))).collect(),
            choose: |s, i| {
                let hour = i.checked_sub(1).and_then(|i| SCOUT_BRIEF_HOURS.get(i).copied());
                scout_cards::apply_change(s, ScoutChange { brief_at: Some(hour), ..Default::default() });
            },
        },
        ScoutSelect {
            key: "scout-quiet", label: "Scout’s quiet hours", disabled: busy,
            current: quiet.iter().position(|(choice, _)| *choice == cfg.quiet),
            options: quiet.iter().enumerate().map(|(i, (_, label))|
                scout_option(format!("scout-quiet-{i}"), label.as_str())).collect(),
            choose: |s, i| {
                let current = s.scout.state.as_ref().and_then(|st| st.settings.quiet);
                if let Some((choice, _)) = view::quiet_choices_with_saved(current).get(i) {
                    scout_cards::apply_change(s, ScoutChange { quiet: Some(*choice), ..Default::default() });
                }
            },
        },
    ];
    if let Some(fixes) = cfg.fixes.as_ref().filter(|f| f.on) {
        let scout = cfg.teammate_id.as_deref();
        let mates: Vec<_> = s.teammates.iter().filter(|t| Some(t.id.as_str()) != scout).collect();
        let picked = mates.iter().position(|t| Some(t.id.as_str()) == fixes.teammate_id.as_deref());
        let mut options = Vec::new();
        if picked.is_none() {
            options.push(scout_option("scout-fixes-mate-placeholder",
                if mates.is_empty() { "Add a teammate first" } else { "Pick a teammate" }));
        }
        options.extend(mates.iter().map(|mate| scout_option(format!("scout-fixes-mate-{}", mate.id), mate.name.as_str())));
        selects.push(ScoutSelect {
            key: "scout-fixes-mate", label: "Who prepares Scout’s fixes", disabled: busy || mates.is_empty(),
            current: Some(picked.unwrap_or(0)), options,
            choose: |s, i| {
                let Some(cfg) = s.scout.state.as_ref().map(|st| &st.settings) else { return; };
                let scout = cfg.teammate_id.as_deref();
                let mates: Vec<_> = s.teammates.iter().filter(|t| Some(t.id.as_str()) != scout).collect();
                let picked = cfg.fixes.as_ref().and_then(|f| f.teammate_id.as_deref());
                let index = if mates.iter().any(|t| Some(t.id.as_str()) == picked) { Some(i) } else { i.checked_sub(1) };
                if let Some(mate) = index.and_then(|i| mates.get(i)) {
                    let teammate_id = mate.id.clone();
                    scout_cards::apply_change(s, ScoutChange { fixes: Some(ScoutFixSettingsPatch {
                        teammate_id: Some(Some(teammate_id)), ..Default::default()
                    }), ..Default::default() });
                }
            },
        });
        selects.push(ScoutSelect {
            key: "scout-fixes-day", label: "Fixes a day", disabled: busy,
            current: SCOUT_FIXES_PER_DAY.iter().position(|&n| n == fixes.per_day),
            options: SCOUT_FIXES_PER_DAY.iter().map(|&n| scout_option(format!("scout-fixes-day-{n}"),
                format!("At most {n} a day"))).collect(),
            choose: |s, i| {
                if let Some(&count) = SCOUT_FIXES_PER_DAY.get(i) {
                    scout_cards::apply_change(s, ScoutChange { fixes: Some(ScoutFixSettingsPatch {
                        per_day: Some(count), ..Default::default()
                    }), ..Default::default() });
                }
            },
        });
    }
    selects
}

pub(super) fn settings_select_menu(s: &State, l: &Look) -> Option<El> {
    scout_selects(s).into_iter().find_map(|select| components::select_menu(l, s, select.spec(l)))
}

fn toggle_line(
    heading: &'static str,
    lede: impl Into<String>,
    checked: bool,
    disabled: bool,
    key: &'static str,
    l: &Look,
    on_toggle: impl Fn(&mut State) + 'static,
) -> El {
    toggle_line_note(heading, scout_note(l, lede), checked, disabled, key, l, on_toggle)
}

fn toggle_line_note(
    heading: &'static str,
    note: El,
    checked: bool,
    disabled: bool,
    key: &'static str,
    l: &Look,
    on_toggle: impl Fn(&mut State) + 'static,
) -> El {
    let mut sw = controls::switch(l, checked, heading, disabled)
        .key(key);
    if !disabled {
        sw = sw.on_press(move |s: &mut State| on_toggle(s));
    }
    scout_subline(l, col().gap(1.0).child(scout_heading(l, heading)).child(note), sw)
}

fn scout_saw_section(s: &State, l: &Look, tz: FixedOffset) -> El {
    let mut sec = col().w_full().gap(1.0).key("scout-saw")
        .child(scout_heading(l, SCOUT_SAW_HEADING))
        .child(scout_note(l, SCOUT_SAW_LEDE));

    if !s.scout.log_open {
        return sec.child(
            row().w_full().child(
                components::control(l, "scout-saw-open", "Show what Scout saw", true, false)
                    .mt(l.t.px("space-2"))
                    .on_press(|s: &mut State| {
                        s.scout.log_open = true;
                        s.scout.log_shown = SCOUT_SAW_PAGE;
                        scout_cards::load_log(s);
                    }),
            ),
        );
    }

    let filter = Checkbox::new(s.scout.log_aside_only)
        .label("Only what it left out")
        .on_toggle(|s: &mut State| {
            s.scout.log_aside_only = !s.scout.log_aside_only;
            s.scout.log_shown = SCOUT_SAW_PAGE;
        })
        .build(l.k)
        .key("scout-saw-aside-only");

    sec = sec.child(
        row()
            .w_full()
            .gap(l.t.px("space-2")).mt(l.t.px("space-2"))
            .center_y()
            .flex_wrap()
            .child(
                controls::quiet_control(l, "Hide", true, false)
                    .role("button")
                    .label("Hide")
                    .key("scout-saw-hide")
                    .on_press(|s: &mut State| {
                        s.scout.log_open = false;
                        s.scout.log_shown = SCOUT_SAW_PAGE;
                    }),
            )
            .child(
                controls::quiet_control(l, "Refresh", false, false)
                    .role("button")
                    .label("Refresh")
                    .key("scout-saw-refresh")
                    .on_press(|s: &mut State| scout_cards::load_log(s)),
            )
            .child(filter),
    );

    if s.scout.log_loading && s.scout.log.is_none() {
        return sec.child(
            scout_note(l, "Reading what Scout saw…").key("scout-log-loading").role("status"),
        );
    }

    match &s.scout.log {
        None => sec,
        Some(Err(_)) => sec.child(
            scout_note(l, "What Scout saw could not be read. Try Refresh.").key("scout-log-refused").role("status"),
        ),
        Some(Ok(snap)) => {
            let entries = view::saw_entries(&snap.entries, s.scout.log_aside_only);
            if entries.is_empty() {
                let empty = if s.scout.log_aside_only {
                    "Nothing left out in these 14 days."
                } else {
                    "No looks yet in these 14 days."
                };
                return sec.child(scout_note(l, empty).key("scout-log-empty").role("status"));
            }
            let total = entries.len();
            let shown = s.scout.log_shown.min(total);
            // ScoutSetting.tsx:143–147, shell.css:25103–25107: one bounded
            // scroll seat with separators, never an unbounded column of cards.
            let mut list = col().w_full().mt(l.t.px("space-2")).max_h(420.0).min_h(0.0)
                .key("scout-saw-list").role("list").label("What Scout saw")
                .border(1.0, l.c("border-hairline")).border_layout()
                .radius(l.t.px("radius-control")).clip_rounded(l.t.px("radius-control"))
                .fill(l.c("bg-raised")).scroll(ScrollSpec { stick_bottom: false });
            for (idx, entry) in entries.iter().take(shown).enumerate() {
                let mut item = col().w_full().gap(2.0).px(6.0).py(4.0)
                    .key(format!("scout-saw-entry-{idx}")).role("listitem")
                    .child(text(look_name(entry, tz)).key(format!("scout-log-date-{idx}"))
                        .font(type_::COMPOSER_CHIP.features("'tnum' 1").lh(type_::COMPOSER_CHIP.size * type_::LEADING))
                        .color(l.c("text-secondary")));
                if idx > 0 {
                    item = item.border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout();
                }
                let style = type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * 1.5);
                for line in look_lines(entry, &snap.held) {
                    item = item.child(row().w_full().pl(18.0).items_start()
                        .child(text("•").font(style).color(l.c("text-primary")).a11y_hidden().ml(-16.0).w(16.0))
                        .child(text(line).font(style).color(l.c("text-primary")).grow(1.0).min_w(0.0).wrap_anywhere()));
                }
                list = list.child(item);
            }
            sec = sec.child(list);
            if total > shown {
                let more = SCOUT_SAW_PAGE.min(total - shown);
                let label = format!("Show {more} more");
                sec = sec.child(
                    controls::quiet_control(l, &label, false, false)
                        .mt(l.t.px("space-2")).self_start().role("button")
                        .label(label)
                        .key("scout-saw-more")
                        .on_press(|s: &mut State| {
                            s.scout.log_shown += SCOUT_SAW_PAGE;
                        }),
                );
            }
            sec
        }
    }
}

/// Only the saved repository's pull request is opened from this row.
fn open_away_pr(s: &mut State, repo: &str, url: &str) {
    let Some(url) = locust_core::scout_away::repo_link(repo, Some(url)) else { return };
    let Some((_, number)) = url.rsplit_once("/pull/") else { return };
    if number.parse::<u64>().is_ok_and(|number| number > 0) {
        crate::published_cards::open_web_link_later(s, &url);
    }
}

fn away_line(s: &State, l: &Look, now: chrono::DateTime<FixedOffset>) -> El {
    use locust_core::scout_away::{ScoutAwaySet, ScoutAwayStatus};
    let (status, busy) = crate::phone_section::scout_away_view(s);
    let mut words = Vec::new();
    let mut actions = row().mt(l.t.px("space-2")).gap(l.t.px("space-2")).center_y().flex_wrap();
    let (on, can_switch) = match status {
        None => (false, false),
        Some(ScoutAwayStatus::Off { blocked, message }) => {
            if let Some(blocked) = blocked { words.push(blocked.clone()); }
            if let Some(message) = message.as_ref().filter(|message| blocked.as_ref() != Some(*message)) {
                words.push(message.clone());
            }
            (false, blocked.is_none())
        }
        Some(ScoutAwayStatus::Cleaning { message }) => {
            words.push(message.clone());
            let mut retry = controls::button(l, "Finish turning off", Tone::Neutral, busy).key("scout-away-cleanup");
            if !busy {
                retry = retry.on_press(|s: &mut State| crate::phone_section::set_scout_away(s, ScoutAwaySet::Off));
            }
            actions = actions.child(retry);
            (false, false)
        }
        Some(ScoutAwayStatus::Waiting { repo, pr, message }) => {
            words.push(format!("Merge the pull request in {repo} to start. Locust notices once it is merged."));
            if let Some(message) = message { words.push(message.clone()); }
            let (repo, pr) = (repo.clone(), pr.clone());
            actions = actions.child(controls::quiet_control(l, "Open the pull request", true, false)
                .key("scout-away-open-pr").on_press(move |s: &mut State| open_away_pr(s, &repo, &pr)));
            (true, true)
        }
        Some(ScoutAwayStatus::On { repo, last_look, outdated, update, message, .. }) => {
            words.push(last_look.as_ref().map_or_else(
                || "No away look yet: the first comes once your computer is off.".into(),
                |last| format!("Last away look: {}.", view::ago(last, now.timestamp_millis())),
            ));
            if let Some(pr) = update {
                words.push(format!("Merge the update in {repo}. The away look goes on as it was until then."));
                let (repo, pr) = (repo.clone(), pr.clone());
                actions = actions.child(controls::quiet_control(l, "Open the pull request", true, false)
                    .key("scout-away-open-pr").on_press(move |s: &mut State| open_away_pr(s, &repo, &pr)));
            } else if *outdated {
                words.push("A newer away look is ready: your own /locust comments reach your phone as you write them. It comes in by a pull request you merge.".into());
                let mut update = controls::quiet_control(l, "Update it", true, busy).key("scout-away-update");
                if !busy {
                    update = update.on_press(|s: &mut State| crate::phone_section::set_scout_away(s, ScoutAwaySet::Update));
                }
                actions = actions.child(update);
            }
            if let Some(message) = message { words.push(message.clone()); }
            (true, true)
        }
    };
    let mut toggle = controls::switch(l, on, "Look while my computer is off", busy || !can_switch).key("scout-away-toggle");
    if can_switch && !busy {
        toggle = toggle.on_press(move |s: &mut State| {
            crate::phone_section::set_scout_away(s, if on { ScoutAwaySet::Off } else { ScoutAwaySet::On });
        });
    }
    let lede = match status {
        Some(ScoutAwayStatus::On { repo, every, private, .. }) => {
            let cadence = if *every == 1 { "every hour" } else { "every two hours" };
            let budget = if *private {
                "It uses about 360 of the 2,000 free Actions minutes your private repository gets each month."
            } else {
                "Actions are free on a public repository."
            };
            format!("On for {repo}. A workflow there looks {cadence} while your computer is off and leaves what it found for your phone; with Locust open it does nothing more. {budget}")
        }
        _ => "When your computer is off, a workflow in this folder’s GitHub repository looks for Scout and your phone shows what it found. Locust adds it with a pull request you merge; it reads with the workflow’s own read-only token, and what it finds is sealed for your devices.".into(),
    };
    let mut copy = col().gap(1.0).child(scout_heading(l, "Look while my computer is off")).child(scout_note(l, lede));
    for note in words {
        copy = copy.child(scout_note(l, note).role("status"));
    }
    scout_subline(l, copy.child(actions), toggle).key("scout-away-setting")
}

pub(super) fn section(s: &State, p: &Palette, check_command: Option<&str>) -> El {
    section_at(s, p, check_command, chrono::Local::now().fixed_offset())
}

pub(super) fn section_at(
    s: &State,
    p: &Palette,
    check_command: Option<&str>,
    now: chrono::DateTime<FixedOffset>,
) -> El {
    let l = Look::of(p);
    let st = s.scout.state.as_ref();
    let on = st.is_some_and(|st| st.settings.on);
    let busy = s.scout.setting_busy;
    let model_name = st.and_then(|st| scout_model_display(s, st));

    let lede = match st {
        Some(st) if st.settings.on => {
            view::setting_on_lede(st.settings.every_minutes, model_name.as_deref())
        }
        _ => SCOUT_OFF_LEDE.to_owned(),
    };

    let mut header_keys = row().gap(l.t.px("space-3")).center_y();
    if on {
        let look_label = "Look now";
        let mut look_btn = controls::quiet_control(l_ref(&l), look_label, true, s.scout.looking || busy)
            .role("button")
            .label(look_label)
            .key("scout-setting-look-now");
        if !s.scout.looking && !busy {
            look_btn = look_btn.on_press(|s: &mut State| scout_cards::look_now(s));
        }
        header_keys = header_keys.child(look_btn);

        if let Some(tid) = st.and_then(|st| st.settings.teammate_id.clone()) {
            header_keys = header_keys.child(
                controls::quiet_control(&l, "Change its model", true, false)
                    .role("button")
                    .label("Change its model")
                    .key("scout-setting-change-model")
                    .on_press(move |s: &mut State| {
                        if crate::pages::is(s, crate::pages::Page::Settings) {
                            crate::pages::show(s, crate::pages::Page::Conversation);
                        }
                        crate::people_panel::open_edit(s, &tid);
                    }),
            );
        }
    }

    let switch_disabled = st.is_none() || busy;
    let mut main_sw = controls::switch(&l, on, SCOUT_SETTING_HEADING, switch_disabled)
        .key("scout-setting-switch");
    if !switch_disabled {
        main_sw = main_sw.on_press(|s: &mut State| {
            let currently_on = s.scout.state.as_ref().is_some_and(|st| st.settings.on);
            if currently_on {
                scout_cards::apply_change(
                    s,
                    ScoutChange {
                        on: Some(false),
                        ..ScoutChange::default()
                    },
                );
            } else {
                let has_tm = s
                    .scout
                    .state
                    .as_ref()
                    .and_then(|st| st.settings.teammate_id.as_ref())
                    .is_some();
                if !has_tm && scout_cards::default_scout_route(s).is_none() {
                    s.scout.setting_message = Some(SCOUT_NO_MODEL_MESSAGE.to_owned());
                } else {
                    scout_cards::turn_on_scout(s, false);
                }
            }
        });
    }
    header_keys = header_keys.child(main_sw);

    // ScoutSetting.tsx:227–249 keeps the state lede on the row, not in a second disclosure.
    let mut head_text = crate::settings_panel::components::line_words(&l, SCOUT_SETTING_HEADING, &lede);

    if let Some(st) = st {
        if st.settings.on {
            if let Some(status) = view::setting_status_line(st, model_name.as_deref(), now) {
                head_text = head_text.child(scout_note(&l, &status).key("scout-last-look").role("status"));
            }
            if let Some(why) = st
                .model_said
                .as_deref()
                .map(str::trim)
                .filter(|w| !w.is_empty())
            {
                head_text = head_text.child(
                    scout_note(&l, &format!("Last look: {why}")).key("scout-model-said").role("status"),
                );
            }
        }
    }
    if let Some(msg) = s
        .scout
        .setting_message
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
    {
        head_text = head_text.child(
            scout_note(&l, msg).role("status"),
        );
    }

    let mut root = col().w_full().child(crate::settings_panel::components::setting_row(
        "scout-setting-line", head_text, header_keys,
    ));

    let Some(st) = st else {
        return crate::settings_panel::components::settings_box(&l, "scout-setting", root);
    };
    if !st.settings.on {
        return crate::settings_panel::components::settings_box(&l, "scout-setting", root);
    }

    // 1. Goal ("What to keep watch for")
    let saved_goal = s
        .scout
        .goal_pending
        .clone()
        .or_else(|| st.settings.goal.clone())
        .unwrap_or_default();
    let goal_fallback;
    let goal_edit = match &s.scout.goal_draft {
        Some(edit) => edit,
        None => {
            goal_fallback = TextEdit::new(&saved_goal).html_input_max_length(MAX_SCOUT_GOAL);
            &goal_fallback
        }
    };
    let goal_dirty = s
        .scout
        .goal_draft
        .as_ref()
        .is_some_and(|e| e.text.trim() != saved_goal);
    let goal_field = text_input(goal_edit, type_::COMPOSER_CHIP.lh(type_::COMPOSER_CHIP.size * 1.5))
        .key("scout-goal-input")
        .w_full()
        .min_h(64.0)
        .px(11.0)
        .py(8.0)
        .radius(l.t.px("radius-button"))
        .border(1.0, l.c("border-card"))
        .border_layout()
        .fill(l.c("bg-raised"))
        .color(l.c("text-primary"))
        .placeholder(SCOUT_GOAL_PLACEHOLDER, p.muted)
        .role("textbox")
        .label("What Scout keeps watch for")
        .disabled(busy)
        .read_only(busy)
        .focusable(!busy);
    let goal_field = if !busy {
        goal_field
            .on_edit(goal_draft)
            .on_input_key(|s: &mut State, event, _tx| {
                if event.key == Key::Enter && (event.mods.ctrl || event.mods.cmd) {
                    save_goal(s);
                    true
                } else if event.key == Key::Enter {
                    // ScoutSetting.tsx:257–261 leaves plain Return to its textarea.
                    // Rune treats Return in a paragraph as submit unless this field takes it.
                    if !s.scout.setting_busy {
                        goal_draft(s).insert("\n");
                    }
                    true
                } else {
                    false
                }
            })
    } else {
        goal_field
    };
    let goal_field = rune::resize_textarea_vertical(goal_field, &s.scout.goal_resize, rune::VerticalTextarea {
        initial_height: 64.0, min_height: 64.0, handle_key: "scout-goal-resize".into(),
    }, |s: &mut State| (!s.scout.setting_busy).then_some(&mut s.scout.goal_resize)).mt(l.t.px("space-2"));
    let mut goal_col = col().w_full().gap(1.0)
        .child(scout_heading(&l, SCOUT_GOAL_HEADING))
        .child(scout_note(&l, SCOUT_GOAL_LEDE))
        .child(goal_field);
    if goal_dirty {
        goal_col = goal_col.child(
            row()
                .gap(l.t.px("space-2")).mt(l.t.px("space-2")).center_y().flex_wrap()
                .child(
                    controls::quiet_control(&l, "Save", true, busy)
                        .role("button")
                        .label("Save")
                        .key("scout-goal-save")
                        .on_press(|s: &mut State| save_goal(s)),
                )
                .child(
                    controls::quiet_control(&l, "Cancel", false, busy)
                        .role("button")
                        .label("Cancel")
                        .key("scout-goal-cancel")
                        .on_press(|s: &mut State| s.scout.goal_draft = None),
                ),
        );
    }
    root = root.child(scout_text_subline(&l, goal_col));

    // 2. Notes ("Scout’s notes")
    let saved_notes = s
        .scout
        .notes_pending
        .clone()
        .unwrap_or_else(|| st.notes.join("\n"));
    let notes_fallback;
    let notes_edit = match &s.scout.notes_draft {
        Some(edit) => edit,
        None => {
            notes_fallback = TextEdit::new(&saved_notes);
            &notes_fallback
        }
    };
    let notes_dirty = s
        .scout
        .notes_draft
        .as_ref()
        .is_some_and(|e| e.text != saved_notes);
    let notes_field = text_input(notes_edit, type_::COMPOSER_CHIP.lh(type_::COMPOSER_CHIP.size * 1.5))
        .key("scout-notes-input")
        .w_full()
        .min_h(64.0)
        .px(11.0)
        .py(8.0)
        .radius(l.t.px("radius-button"))
        .border(1.0, l.c("border-card"))
        .border_layout()
        .fill(l.c("bg-raised"))
        .color(l.c("text-primary"))
        .placeholder(SCOUT_NOTES_PLACEHOLDER, p.muted)
        .role("textbox")
        .label(if saved_notes.is_empty() {
            SCOUT_NOTES_PLACEHOLDER
        } else {
            "Scout’s notes"
        })
        // ScoutSetting.tsx:273: the textarea, not just Save, is disabled
        // throughout the outstanding settings action.
        .disabled(busy)
        .read_only(busy)
        .focusable(!busy);
    let notes_field = if !busy {
        notes_field.on_edit(|s: &mut State| {
            let saved = s
                .scout
                .notes_pending
                .clone()
                .unwrap_or_else(|| {
                    s.scout
                        .state
                        .as_ref()
                        .map(|st| st.notes.join("\n"))
                        .unwrap_or_default()
                });
            if s.scout.notes_draft.is_none() {
                s.scout.notes_opened = Some(saved.clone());
            }
            s.scout
                .notes_draft
                .get_or_insert_with(|| TextEdit::new(&saved))
        })
    } else { notes_field };
    let notes_field = rune::resize_textarea_vertical(notes_field, &s.scout.notes_resize, rune::VerticalTextarea {
        initial_height: type_::COMPOSER_CHIP.size * 1.5 * 4.0 + 18.0, min_height: 64.0,
        handle_key: "scout-notes-resize".into(),
    }, |s: &mut State| (!s.scout.setting_busy).then_some(&mut s.scout.notes_resize)).mt(l.t.px("space-2"));
    let mut notes_col = col().w_full().gap(1.0)
        .child(scout_heading(&l, view::notes_heading(st.notes.len())))
        .child(scout_note(&l, format!(
            "What Scout keeps from its looks, one line each, and reads on every look. Change or clear them here. It keeps the newest {MAX_SCOUT_NOTES} lines, each up to {MAX_SCOUT_NOTE} characters."
        )))
        .child(notes_field);
    if notes_dirty {
        notes_col = notes_col.child(
            row()
                .gap(l.t.px("space-2")).mt(l.t.px("space-2")).center_y().flex_wrap()
                .child(
                    controls::quiet_control(&l, "Save", true, busy)
                        .role("button")
                        .label("Save")
                        .key("scout-notes-save")
                        .on_press(|s: &mut State| save_notes_draft(s)),
                )
                .child(
                    controls::quiet_control(&l, "Cancel", false, busy)
                        .role("button")
                        .label("Cancel")
                        .key("scout-notes-cancel")
                        .on_press(|s: &mut State| s.scout.notes_draft = None),
                ),
        );
    }
    root = root.child(scout_text_subline(&l, notes_col));

    // 3. What Scout saw (read lazily on press)
    root = root.child(scout_text_subline(&l, scout_saw_section(s, &l, *now.offset())));

    // 4. Watches (GitHub, Your /locust comments, Teammates, Folder check)
    let watches = st.settings.watches;
    root = root.child(toggle_line(
        "Pull requests and their checks",
        "Yours, the reviews asked of you, and the default branch’s checks, through the GitHub CLI you signed in.",
        watches.github,
        busy,
        "scout-watch-github",
        &l,
        |s| {
            let next = !s
                .scout
                .state
                .as_ref()
                .map_or(true, |st| st.settings.watches.github);
            scout_cards::apply_change(
                s,
                ScoutChange {
                    watches: Some(ScoutWatchesPatch {
                        github: Some(next),
                        ..ScoutWatchesPatch::default()
                    }),
                    ..ScoutChange::default()
                },
            );
        },
    ));

    root = root.child(toggle_line(
        "Your /locust comments",
        "A comment of yours on this folder's GitHub with a line starting /locust is an ask. Scout brings it to Home with the step drafted; /locust ada names the teammate.",
        watches.comments,
        busy,
        "scout-watch-comments",
        &l,
        |s| {
            let next = !s
                .scout
                .state
                .as_ref()
                .map_or(true, |st| st.settings.watches.comments);
            scout_cards::apply_change(
                s,
                ScoutChange {
                    watches: Some(ScoutWatchesPatch {
                        comments: Some(next),
                        ..ScoutWatchesPatch::default()
                    }),
                    ..ScoutChange::default()
                },
            );
        },
    ));

    root = root.child(toggle_line(
        "Your teammates’ turns",
        "One waiting on you for more than 10 minutes, and one that failed.",
        watches.teammates,
        busy,
        "scout-watch-teammates",
        &l,
        |s| {
            let next = !s
                .scout
                .state
                .as_ref()
                .map_or(true, |st| st.settings.watches.teammates);
            scout_cards::apply_change(
                s,
                ScoutChange {
                    watches: Some(ScoutWatchesPatch {
                        teammates: Some(next),
                        ..ScoutWatchesPatch::default()
                    }),
                    ..ScoutChange::default()
                },
            );
        },
    ));

    let check_lede = match check_command {
        None => scout_note(&l, "Set a check in Settings > Project folder first, such as npm test."),
        Some(cmd) => {
            // ScoutSetting.tsx:308–310: only the actual command is a mono run.
            let before = "When the folder has changed, Scout runs ";
            scout_note(&l, format!("{before}{cmd}, never while a turn is working here. A check that starts failing needs you now."))
                .spans(vec![rune::Span::new(before.len(), before.len() + cmd.len()).mono()])
        }
    };
    let check_disabled = busy || (check_command.is_none() && !watches.check);
    root = root.child(toggle_line_note(
        "This folder’s check",
        check_lede,
        watches.check,
        check_disabled,
        "scout-watch-check",
        &l,
        |s| {
            let next = !s
                .scout
                .state
                .as_ref()
                .map_or(false, |st| st.settings.watches.check);
            scout_cards::apply_change(
                s,
                ScoutChange {
                    watches: Some(ScoutWatchesPatch {
                        check: Some(next),
                        ..ScoutWatchesPatch::default()
                    }),
                    ..ScoutChange::default()
                },
            );
        },
    ));

    // FixesLine keeps its selects inside the words column, beside neither each other’s headings nor the switch.
    let fixes = st.settings.fixes.clone().unwrap_or_default();
    let check_on = watches.check && check_command.is_some();
    let fixes_disabled = busy || (!check_on && !fixes.on);
    let selects = scout_selects(s);
    let mut fixes_text = col().gap(1.0).child(scout_heading(&l, view::SCOUT_FIXES_HEADING))
        .child(scout_note(&l, view::SCOUT_FIXES_LEDE));
    if !check_on {
        fixes_text = fixes_text.child(scout_note(&l, view::SCOUT_FIXES_NEED_CHECK));
    }
    if fixes.on {
        fixes_text = fixes_text.child(row().mt(l.t.px("space-2")).gap(l.t.px("space-2")).flex_wrap()
            .child(components::select(&l, s, selects[3].spec(&l)))
            .child(components::select(&l, s, selects[4].spec(&l))));
    }
    let mut fixes_switch = controls::switch(&l, fixes.on, view::SCOUT_FIXES_HEADING, fixes_disabled).key("scout-fixes-toggle");
    if !fixes_disabled {
        fixes_switch = fixes_switch.on_press(|s: &mut State| {
            let change = toggle_fixes_change(s);
            scout_cards::apply_change(s, change);
        });
    }
    root = root.child(scout_subline(&l, fixes_text, fixes_switch));

    root = root.child(away_line(s, &l, now));

    root = root.child(setting_line(
        "How often it looks",
        "Only while Locust is running. Its model is asked only when something is new.",
        components::select(&l, s, selects[0].spec(&l)),
        &l,
    ).key("scout-cadence-line"));
    root = root.child(setting_line(
        "Morning brief",
        "One card on Home each morning: who waits on you, what finished or failed since yesterday, and how the check stands. The first look from that hour on brings it.",
        components::select(&l, s, selects[1].spec(&l)),
        &l,
    ));
    root = root.child(setting_line(
        "Quiet hours",
        "No looks on its own and nothing in Windows. The first look after them catches up on everything.",
        components::select(&l, s, selects[2].spec(&l)),
        &l,
    ));

    // 8. Wait while you're working
    root = root.child(toggle_line(
        "Wait while you’re working",
        "A look due while your own turn runs waits for it to end, at most 30 minutes.",
        st.settings.wait_while_working,
        busy,
        "scout-wait-working",
        &l,
        |s| {
            let next = !s
                .scout
                .state
                .as_ref()
                .map_or(true, |st| st.settings.wait_while_working);
            scout_cards::apply_change(
                s,
                ScoutChange {
                    wait_while_working: Some(next),
                    ..ScoutChange::default()
                },
            );
        },
    ));

    // 9. The same label on every platform (ScoutSetting.tsx:359).
    root = root.child(toggle_line(
        "Tell me in Windows",
        view::notify_setting_lede(platform_name()),
        st.settings.notify,
        busy,
        "scout-notify",
        &l,
        |s| {
            let next = !s
                .scout
                .state
                .as_ref()
                .map_or(true, |st| st.settings.notify);
            scout_cards::apply_change(
                s,
                ScoutChange {
                    notify: Some(next),
                    ..ScoutChange::default()
                },
            );
        },
    ));

    let mut out = crate::settings_panel::components::settings_box(&l, "scout-setting", root);
    if crate::phone_section::away_mount_needed(s) {
        out = out.on_layout_tx(|s: &mut State, _, tx| crate::phone_section::arm_away_mount(s, tx));
    }
    out
}

fn l_ref(l: &Look) -> &Look {
    l
}

/// Build the `ScoutChange` when the user toggles "Prepare fixes before I look":
/// turning it on without a valid non-Scout teammate picks the first candidate (`ScoutSetting.tsx:49`).
fn toggle_fixes_change(s: &State) -> ScoutChange {
    let fixes_cfg = s
        .scout
        .state
        .as_ref()
        .and_then(|st| st.settings.fixes.as_ref());
    let next = !fixes_cfg.is_some_and(|f| f.on);
    let mut teammate_patch = None;
    if next {
        let scout_id = s
            .scout
            .state
            .as_ref()
            .and_then(|st| st.settings.teammate_id.as_deref());
        let candidates: Vec<&str> = s
            .teammates
            .iter()
            .filter(|t| Some(t.id.as_str()) != scout_id)
            .map(|t| t.id.as_str())
            .collect();
        let picked_valid = fixes_cfg
            .and_then(|f| f.teammate_id.as_deref())
            .is_some_and(|id| candidates.contains(&id));
        if !picked_valid && let Some(&first) = candidates.first() {
            teammate_patch = Some(Some(first.to_owned()));
        }
    }
    ScoutChange {
        fixes: Some(ScoutFixSettingsPatch {
            on: Some(next),
            teammate_id: teammate_patch,
            ..Default::default()
        }),
        ..ScoutChange::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::controls::Look;
    use crate::scout_cards::tests::{click_key, collect_rt_text, render_state};
    use locust_core::scout::ScoutLogSnapshot;
    use locust_core::scout::log::{ScoutAsideWhy, ScoutLogAside, ScoutLogEntry};
    use locust_core::scout::types::{
        ScoutCard, ScoutFact, ScoutQuietHours, ScoutSettings, ScoutState, ScoutToday, ScoutUrgency,
        ScoutWatches,
    };

    fn on_state(
        settings_fn: impl FnOnce(&mut ScoutSettings),
        state_fn: impl FnOnce(&mut ScoutState),
    ) -> ScoutState {
        let mut settings = ScoutSettings::default();
        settings.on = true;
        settings.teammate_id = Some("tm_scout".into());
        settings_fn(&mut settings);
        let mut st = ScoutState {
            settings,
            cards: vec![],
            look_ids: vec![],
            notes: vec![],
            last_look_at: None,
            model_said: None,
            today: None,
        };
        state_fn(&mut st);
        st
    }

    fn fixed_now() -> chrono::DateTime<FixedOffset> {
        chrono::DateTime::parse_from_rfc3339("2026-10-22T12:05:00.000Z").unwrap()
    }

    fn draw_no_cmd(s: &State, _cx: &mut Cx<State>) -> El {
        test_section(s, None)
    }

    fn draw_npm_cmd(s: &State, _cx: &mut Cx<State>) -> El {
        test_section(s, Some("npm test"))
    }

    fn test_section(s: &State, cmd: Option<&str>) -> El {
        let p = Palette::new(true);
        let shell = col().w_full().h_full()
            .child(col().w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
                .child(section_at(s, &p, cmd, fixed_now())));
        if let Some(menu) = settings_select_menu(s, &Look::new(true)) { shell.child(menu) } else { shell }
    }

    fn draw_home_sec(s: &State, _cx: &mut Cx<State>) -> El {
        let l = Look::new(true);
        scout_cards::home_section(s, &l).expect("morning brief section")
    }

    fn away_test_state(outdated: bool, update: Option<&str>) -> State {
        let mut s = State::default();
        s.scout.state = Some(on_state(|_| {}, |_| {}));
        crate::phone_section::set_scout_away_test_status(&mut s, locust_core::scout_away::ScoutAwayStatus::On {
            repo: "acme/app".into(),
            every: 1,
            private: false,
            last_look: Some("2026-10-22T12:00:00Z".into()),
            outdated,
            update: update.map(str::to_owned),
            message: None,
        });
        s
    }

    // case: offers the newer away look, and says what it does
    #[test]
    fn the_real_scout_settings_offer_the_newer_away_look() {
        let rt = render_state(away_test_state(true, None), draw_no_cmd);
        assert!(collect_rt_text(&rt).contains("A newer away look is ready: your own /locust comments reach your phone as you write them."));
        assert!(rt.find("scout-away-update").is_some());
    }

    // case: says the update waits to be merged, and opens its pull request
    #[test]
    fn the_real_scout_settings_open_the_pending_update_pull_request() {
        let url = "https://github.com/acme/app/pull/13";
        let mut rt = render_state(away_test_state(false, Some(url)), draw_no_cmd);
        assert!(collect_rt_text(&rt).contains("Merge the update in acme/app. The away look goes on as it was until then."));
        assert!(rt.find("scout-away-update").is_none());
        // ScoutSetting.tsx renders Away after the local watches. Scroll the nested Settings pane to its button.
        rt.update(|_, tx| tx.scroll_into_view("scout-away-open-pr"));
        rt.frame(0.0);
        click_key(&mut rt, "scout-away-open-pr");
        assert_eq!(rt.state.opened_links, [url]);

        let mut wrong = render_state(away_test_state(false, Some("https://github.com/other/repo/pull/13")), draw_no_cmd);
        wrong.update(|_, tx| tx.scroll_into_view("scout-away-open-pr"));
        wrong.frame(0.0);
        click_key(&mut wrong, "scout-away-open-pr");
        assert!(wrong.state.opened_links.is_empty());
    }

    // case: offers nothing on the newest look
    #[test]
    fn the_real_scout_settings_show_the_last_look_without_an_update() {
        let rt = render_state(away_test_state(false, None), draw_no_cmd);
        let words = collect_rt_text(&rt);
        assert!(words.contains("Last away look: 5 min ago."), "{words}");
        assert!(rt.find("scout-away-update").is_none());
        assert!(rt.find("scout-away-open-pr").is_none());
    }

    // case: off, says what turning it on does
    #[test]
    fn the_off_setting_explains_what_turning_scout_on_does() {
        let mut s = State::default();
        s.scout.state = Some(on_state(|cfg| cfg.on = false, |_| {}));
        let rt = render_state(s, draw_no_cmd);
        // ScoutSetting.tsx:228–247: this is in the primary section, with no More fold.
        assert!(rt.find("more-scout").is_none());
        let rendered = collect_rt_text(&rt);
        assert!(rendered.contains("Turn it on and Scout joins your team"), "{rendered}");
        assert!(rt.find("scout-setting-change-model").is_none());
        assert!(rt.find("scout-watch-comments").is_none());
    }

    // case: on, says what it reads with, offers to change its model, and lists what it watches
    #[test]
    fn the_on_setting_names_the_model_and_its_watches() {
        let mut s = State::default();
        s.scout.state = Some(on_state(|_| {}, |_| {}));
        s.teammates.push(Teammate {
            id: "tm_scout".into(),
            name: "Scout".into(),
            model: Some("opencode/space-bunny-free".into()),
            runtime: Some("opencode".into()),
            role: "Keeps watch".into(),
            account: None,
            busy: false,
            runs_in: "ask".into(),
            folder: None,
        });
        let mut rt = render_state(s, draw_npm_cmd);
        // ScoutSetting.tsx:228–247: this is in the primary section, with no More fold.
        assert!(rt.find("more-scout").is_none());
        let rendered = collect_rt_text(&rt);
        for words in [
            "It reads with Space Bunny Free through OpenCode.",
            "Change its model",
            "Pull requests and their checks",
            "Your teammates’ turns",
        ] {
            assert!(rendered.contains(words), "missing {words:?} in {rendered}");
        }
        assert!(rt.find("scout-setting-change-model").is_some());
        // The native labels are platform-aware. Test the real rendered controls by key.
        assert!(rt.find("scout-setting-look-now").is_some());
        rt.set_viewport((960.0, 2000.0), 1.0);
        rt.frame(0.0);
        // ScoutSetting.tsx:321–323 puts the existing choice behind a closed Select.
        click_key(&mut rt, "scout-every");
        assert!(rt.find("scout-every-10").is_some());
        assert!(rt.find("scout-notify").is_some());
    }

    // case: in Settings, says when it last looked and offers a look now
    #[test]
    fn settings_shows_the_last_look_and_offers_look_now() {
        let mut s = State::default();
        s.scout.state = Some(on_state(|_| {}, |st| {
            st.last_look_at = Some("2026-10-22T12:02:00.000Z".into());
        }));
        let rt = render_state(s, draw_no_cmd);
        let rendered = collect_rt_text(&rt);
        assert!(rendered.contains("Last looked 3 min ago, and nothing needed you."), "{rendered}");
        assert!(rt.find("scout-setting-look-now").is_some());
    }

    // --- 1:1 ports of `scout-settings-say-its-goal-hours-and-day.test.tsx` (7 Part-2a cases) ---

    // case: show what it keeps watch for, in the person’s words, with no Save until it is changed
    #[test]
    fn shows_what_it_keeps_watch_for_with_no_save_until_changed() {
        let mut s = State::default();
        s.scout.state = Some(on_state(
            |cfg| cfg.goal = Some("Keep main’s tests passing.".into()),
            |_| {},
        ));
        let rt = render_state(s, draw_no_cmd);
        let words = collect_rt_text(&rt);
        assert!(words.contains("What to keep watch for"));
        assert!(words.contains("Keep main’s tests passing."));
        assert!(rt.find("scout-goal-save").is_none());

        let mut dirty = State::default();
        dirty.scout.state = Some(on_state(
            |cfg| cfg.goal = Some("Keep main’s tests passing.".into()),
            |_| {},
        ));
        dirty.scout.goal_draft = Some(TextEdit::new("Watch auth regressions"));
        let dirty_rt = render_state(dirty, draw_no_cmd);
        assert!(dirty_rt.find("scout-goal-save").is_some());

        let mut empty = State::default();
        empty.scout.state = Some(on_state(|_| {}, |_| {}));
        let empty_rt = render_state(empty, draw_no_cmd);
        // ScoutSetting.tsx:257–259: the example stays visible as a placeholder, not the field's name.
        let tree = empty_rt.accessibility_tree();
        let goal = tree.nodes.iter().find(|(_, node)| node.author_id() == Some("scout-goal-input"))
            .map(|(_, node)| node).expect("Scout goal in the accessibility tree");
        assert_eq!(goal.placeholder(), Some(SCOUT_GOAL_PLACEHOLDER));
        assert_eq!(goal.label(), Some("What Scout keeps watch for"));
    }

    // case: show Scout’s notes as lines the person can read and change, and how many
    #[test]
    fn shows_scouts_notes_as_lines_and_how_many() {
        let mut s = State::default();
        s.scout.state = Some(on_state(
            |_| {},
            |st| {
                st.notes = vec![
                    "The person merges on Fridays".into(),
                    "2026-10-22: Wren owns the Mac build.".into(),
                ]
            },
        ));
        let rt = render_state(s, draw_no_cmd);
        let words = collect_rt_text(&rt);
        assert!(words.contains("Scout’s notes · 2"));
        assert!(words.contains("The person merges on Fridays\n2026-10-22: Wren owns the Mac build."));
        assert!(words.contains("It keeps the newest 40 lines, each up to 240 characters."));
        // One line each, in the field the person types in (Electron's textarea), not a printed list.
        let field = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("scout-notes-input")).expect("the notes field");
        assert_eq!(field.text.as_deref(), Some("The person merges on Fridays\n2026-10-22: Wren owns the Mac build."));

        let mut empty = State::default();
        empty.scout.state = Some(on_state(|_| {}, |_| {}));
        let empty_rt = render_state(empty, draw_no_cmd);
        assert!(collect_rt_text(&empty_rt).contains(SCOUT_NOTES_PLACEHOLDER));
    }

    // ScoutSetting.tsx:219–223,273–279: the notes textarea is disabled
    // while its save is outstanding. Actual key and button presses exercise
    // the same editor and action-job receipt as the Settings page.
    #[test]
    fn job210_scout_notes_cannot_be_typed_in_during_their_save() {
        use std::sync::{Arc, Mutex, mpsc};
        use std::time::Duration;
        fn poll(s: &mut State, _: f64, _: &mut Tx) -> bool { scout_cards::poll(s) }
        let mut s = State::default();
        s.scout.state = Some(on_state(|_| {}, |_| {}));
        let (started, began) = mpsc::channel();
        let (release, hold) = mpsc::channel();
        let hold = Mutex::new(hold);
        s.scout.notes_work_for_test = Some(Arc::new(move |text| {
            started.send(text.clone()).unwrap();
            hold.lock().unwrap().recv_timeout(Duration::from_secs(30)).expect("release notes save");
            on_state(|_| {}, |st| st.notes = vec![text])
        }));
        let (wake, heard) = mpsc::channel();
        s.scout.action_job.set_waker(Arc::new(move || { let _ = wake.send(()); }));
        let mut rt = render_state(s, draw_no_cmd);
        rt.poll = Some(poll);
        let field = "scout-notes-input";
        let words = |rt: &rune::Runtime<State>| rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(field))
            .and_then(|e| e.text).unwrap_or_default();
        let disabled = |rt: &rune::Runtime<State>| rt.accessibility_tree().nodes.into_iter()
            .find(|(_, n)| n.author_id() == Some(field)).expect("the real notes field").1.is_disabled();
        rt.update(|_, tx| tx.scroll_into_view(field));
        rt.frame(0.0);
        click_key(&mut rt, field);
        rt.key(Key::Text("kept note".into()).into());
        rt.frame(0.0);
        assert_eq!(words(&rt), "kept note");
        assert_eq!(rt.state.scout.notes_opened.as_deref(), Some(""), "the notes as they were when typing began");
        rt.update(|_, tx| tx.scroll_into_view("scout-notes-save"));
        rt.frame(0.0);
        click_key(&mut rt, "scout-notes-save");
        assert_eq!(began.recv_timeout(Duration::from_secs(30)).unwrap(), "kept note");
        rt.update(|_, tx| tx.scroll_into_view(field));
        rt.frame(0.0);
        click_key(&mut rt, field);
        rt.key(Key::Text(" wrong".into()).into());
        rt.frame(0.0);
        assert_eq!(words(&rt), "kept note", "the actual notes box refuses keys while saving");
        assert!(disabled(&rt), "its disabled state is told to assistive technology");
        assert!(began.try_recv().is_err(), "one save only");
        release.send(()).unwrap();
        heard.recv_timeout(Duration::from_secs(30)).expect("the worker wakes its owner");
        rt.frame(0.0);
        assert!(!disabled(&rt), "the actual textarea reopens on its answer");
        assert_eq!(words(&rt), "kept note");
        click_key(&mut rt, field);
        rt.key(Key::End.into());
        rt.key(Key::Text(" again".into()).into());
        rt.frame(0.0);
        assert!(words(&rt).contains("again"), "can type again when the save is over");
    }


    // ScoutSetting.tsx:194–201,246,273: Look now shares the genuine
    // settings act. It must not permit another action or edit while held.
    #[test]
    fn job216_look_now_holds_the_settings_and_notes_until_its_answer() {
        use std::sync::{Arc, Mutex, mpsc};
        use std::time::{Duration, Instant};
        fn poll(s: &mut State, _: f64, _: &mut Tx) -> bool { scout_cards::poll(s) }
        let mut s = State::default();
        s.scout.state = Some(on_state(|_| {}, |_| {}));
        let (started, began) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let held = Mutex::new(held);
        s.scout.look_work_for_test = Some(Arc::new(move || {
            started.send(std::thread::current().id()).unwrap();
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            on_state(|_| {}, |st| st.notes = vec!["kept note".into()])
        }));
        let (wake, woken) = mpsc::channel();
        s.scout.action_job.set_waker(Arc::new(move || { let _ = wake.send(()); }));
        let mut rt = Box::new(render_state(s, draw_no_cmd));
        rt.poll = Some(poll);
        let look = "scout-setting-look-now";
        let field = "scout-notes-input";
        let scroll = |rt: &mut rune::Runtime<State>, key: &'static str| {
            rt.update(|_, tx| tx.scroll_into_view(key));
            rt.frame(0.0);
        };
        let disabled = |rt: &rune::Runtime<State>, key: &str| rt.accessibility_tree().nodes.into_iter()
            .find(|(_, n)| n.author_id() == Some(key)).expect("mounted control").1.is_disabled();
        let words = |rt: &rune::Runtime<State>| rt.elements().into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(field)).and_then(|e| e.text).unwrap_or_default();
        scroll(&mut rt, look);
        // Both are real actions on the last idle frame. The first takes
        // the window's shared action job; the stale settings change must
        // not supersede it or say a refusal about a change never made.
        assert!(rt.accessibility_action(look, rune::accesskit::Action::Click, None));
        assert!(rt.accessibility_action("scout-watch-github", rune::accesskit::Action::Click, None));
        rt.frame(0.0);
        assert_ne!(began.recv_timeout(Duration::from_secs(30)).unwrap(), std::thread::current().id());
        assert!(disabled(&rt, look));
        assert!(disabled(&rt, field));
        assert!(rt.state.scout.setting_message.is_none(), "a stale switch press did not try to change settings");
        click_key(&mut rt, look);
        assert!(began.try_recv().is_err());
        scroll(&mut rt, field);
        click_key(&mut rt, field);
        rt.key(Key::Text("wrong".into()).into());
        rt.frame(0.0);
        assert!(!words(&rt).contains("wrong"));
        release.send(()).unwrap();
        let end = Instant::now() + Duration::from_secs(30);
        while disabled(&rt, field) {
            rt.frame(0.0);
            if disabled(&rt, field) {
                assert!(Instant::now() < end);
                let _ = woken.recv_timeout(Duration::from_millis(20));
            }
        }
        assert_eq!(rt.state.scout.state.as_ref().unwrap().notes, ["kept note"], "the held fake's receipt landed");
        // Rune may materialise a new clean caret draft on the next draw;
        // only an old/dirty draft masking the receipt would be a fault.
        assert!(rt.state.scout.notes_draft.as_ref().is_none_or(|edit| edit.text == "kept note"),
            "a clean caret draft follows the new saved notes");
        rt.settle_all();
        rt.frame(1.0);
        assert_eq!(words(&rt), "kept note");
        assert!(!disabled(&rt, look));
    }


    // ScoutSetting.tsx:273–279: the receiver updates saved notes, not
    // an unsubmitted local change the person made before the look.
    #[test]
    fn job216_a_scout_look_keeps_the_persons_unsaved_edited_notes() {
        use std::sync::Arc;
        use std::time::{Duration, Instant};
        fn poll(s: &mut State, _: f64, _: &mut Tx) -> bool { scout_cards::poll(s) }
        let mut s = State::default();
        s.scout.state = Some(on_state(|_| {}, |_| {}));
        s.scout.look_work_for_test = Some(Arc::new(|| on_state(|_| {}, |st| st.notes = vec!["Scout learned this".into()])));
        let mut rt = Box::new(render_state(s, draw_no_cmd));
        rt.poll = Some(poll);
        let field = "scout-notes-input";
        rt.update(|_, tx| tx.scroll_into_view(field));
        rt.frame(0.0);
        click_key(&mut rt, field);
        rt.key(Key::Text("My unfinished change".into()).into());
        rt.frame(0.0);
        let words = |rt: &rune::Runtime<State>| rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(field)).and_then(|e| e.text).unwrap_or_default();
        assert_eq!(words(&rt), "My unfinished change");
        assert!(rt.accessibility_action("scout-setting-look-now", rune::accesskit::Action::Click, None));
        rt.frame(0.0);
        let end = Instant::now() + Duration::from_secs(30);
        while rt.state.scout.setting_busy {
            rt.frame(0.0);
            assert!(Instant::now() < end);
            std::thread::yield_now();
        }
        rt.settle_all();
        rt.frame(1.0);
        assert_eq!(words(&rt), "My unfinished change");
        assert_eq!(rt.state.scout.state.as_ref().unwrap().notes, ["Scout learned this"]);
        assert!(rt.accessibility_action("scout-notes-cancel", rune::accesskit::Action::Click, None));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0);
        assert_eq!(words(&rt), "Scout learned this");
    }

    #[test]
    fn job216_scout_does_not_start_a_look_behind_an_already_held_settings_press() {
        use std::sync::{Arc, Mutex, mpsc};
        use std::time::{Duration, Instant};
        fn poll(s: &mut State, _: f64, _: &mut Tx) -> bool { scout_cards::poll(s) }
        let mut s = State::default();
        s.scout.state = Some(on_state(|_| {}, |_| {}));
        s.scout.notes_draft = Some(TextEdit::new("Keep this note"));
        let (started, began) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let held = Mutex::new(held);
        s.scout.notes_work_for_test = Some(Arc::new(move |words| {
            started.send(words.clone()).unwrap();
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            on_state(|_| {}, |st| st.notes = vec![words])
        }));
        let (looked, unexpected) = mpsc::channel();
        s.scout.look_work_for_test = Some(Arc::new(move || {
            looked.send(()).unwrap();
            on_state(|_| {}, |_| {})
        }));
        let mut rt = Box::new(render_state(s, draw_no_cmd));
        // Queue both actual controls before the first changes the displayed
        // busy state. The earlier note's job owns the receipt.
        assert!(rt.accessibility_action("scout-notes-save", rune::accesskit::Action::Click, None));
        assert!(rt.accessibility_action("scout-setting-look-now", rune::accesskit::Action::Click, None));
        rt.frame(0.0);
        assert_eq!(began.recv_timeout(Duration::from_secs(30)).unwrap(), "Keep this note");
        assert!(unexpected.try_recv().is_err());
        assert!(rt.state.scout.setting_busy);
        rt.poll = Some(poll);
        release.send(()).unwrap();
        let end = Instant::now() + Duration::from_secs(30);
        while rt.state.scout.setting_busy {
            rt.frame(0.0);
            assert!(Instant::now() < end);
            std::thread::yield_now();
        }
        let field = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("scout-notes-input")).unwrap();
        assert_eq!(field.text.as_deref(), Some("Keep this note"));
        assert!(unexpected.try_recv().is_err());
    }


    #[test]
    fn job216_a_faulted_scout_look_restores_both_settings_controls() {
        use std::sync::Arc;
        use std::time::{Duration, Instant};
        fn poll(s: &mut State, _: f64, _: &mut Tx) -> bool { scout_cards::poll(s) }
        let mut s = State::default();
        s.scout.state = Some(on_state(|_| {}, |_| {}));
        s.scout.look_work_for_test = Some(Arc::new(|| panic!("stand-in look fault")));
        let mut rt = Box::new(render_state(s, draw_no_cmd));
        rt.poll = Some(poll);
        click_key(&mut rt, "scout-setting-look-now");
        let end = Instant::now() + Duration::from_secs(30);
        while rt.state.scout.setting_busy {
            rt.frame(0.0);
            assert!(Instant::now() < end);
            std::thread::yield_now();
        }
        rt.frame(0.0);
        for key in ["scout-setting-look-now", "scout-notes-input"] {
            let node = rt.accessibility_tree().nodes.into_iter().find(|(_, n)| n.author_id()==Some(key)).unwrap().1;
            assert!(!node.is_disabled(), "fault releases the real control: {key}");
        }
    }

    // case: offer the folder’s check only once the folder has a check command, and say which
    #[test]
    fn offers_the_folders_check_only_once_folder_has_check_command() {
        let mut s = State::default();
        s.scout.state = Some(on_state(|_| {}, |_| {}));
        let mut without_rt = render_state(s, draw_no_cmd);
        assert!(
            collect_rt_text(&without_rt)
                .contains("Set a check in Settings > Project folder first, such as npm test.")
        );
        // Pressing the disabled switch without a check command must not toggle or enter busy state.
        click_key(&mut without_rt, "scout-watch-check");
        assert!(!without_rt.state.scout.setting_busy);

        let mut with_check = State::default();
        with_check.scout.state = Some(on_state(
            |cfg| {
                cfg.watches = ScoutWatches {
                    comments: false,
                    github: true,
                    teammates: true,
                    check: true,
                };
            },
            |_| {},
        ));
        let with_rt = render_state(with_check, draw_npm_cmd);
        assert!(collect_rt_text(&with_rt).contains(
            "When the folder has changed, Scout runs npm test, never while a turn is working here."
        ));
        assert!(with_rt.find("scout-watch-check").is_some());
    }

    // case: say quiet hours as a clock reads them, and offer waiting while the person works
    #[test]
    fn says_quiet_hours_as_clock_reads_them_and_offers_wait_while_working() {
        let mut s = State::default();
        s.scout.state = Some(on_state(
            |cfg| cfg.quiet = Some(ScoutQuietHours { from: 22, to: 7 }),
            |_| {},
        ));
        let rt = render_state(s, draw_no_cmd);
        let words = collect_rt_text(&rt);
        assert!(words.contains("Quiet hours"));
        assert!(words.contains("10 PM to 7 AM"));
        assert!(words.contains("Wait while you’re working"));
        assert!(rt.find("scout-wait-working").is_some());
        // On by default, as Electron's aria-checked="true" says it.
        let states = toggle_states(&rt, "scout-wait-working");
        assert!(states.contains(&"checked".to_owned()) && !states.contains(&"unchecked".to_owned()), "{states:?}");
    }

    // case: offer a morning brief at an hour of the morning
    #[test]
    fn offers_morning_brief_at_an_hour_of_the_morning() {
        let mut s = State::default();
        s.scout.state = Some(on_state(|cfg| cfg.brief_at = Some(7), |_| {}));
        let rt = render_state(s, draw_no_cmd);
        let words = collect_rt_text(&rt);
        assert!(words.contains("Morning brief"));
        assert!(words.contains(
            "One card on Home each morning: who waits on you, what finished or failed since yesterday, and how the check stands."
        ));
        assert!(words.contains("At 7 AM"));
    }

    // case: draw a morning brief as one card, its lines under its sentence
    #[test]
    fn draws_morning_brief_as_one_card_its_lines_under_its_sentence() {
        let mut s = State::default();
        let mut fact = ScoutFact::simple(
            "brief:2026-10-22",
            ScoutUrgency::Later,
            "Good morning. Here is where things stand.",
        );
        fact.lines = Some(vec![
            "Waiting on you: Ada, 30 min.".into(),
            "Since yesterday: 4 turns finished, 1 failed.".into(),
        ]);
        s.scout.now_ms = Some(fixed_now().timestamp_millis());
        s.scout.state = Some(on_state(
            |_| {},
            |st| {
                st.cards = vec![ScoutCard {
                    card_id: "card_brief".into(),
                    at: "2026-10-22T12:00:00.000Z".into(),
                    reading: false,
                    take: None,
                    fix: None,
                    fact,
                }];
            },
        ));
        let rt = render_state(s, draw_home_sec);
        let words = collect_rt_text(&rt);
        assert!(words.contains("Morning brief"));
        assert!(words.contains("Good morning. Here is where things stand."));
        assert!(words.contains("Waiting on you: Ada, 30 min."));
        assert!(words.contains("Since yesterday: 4 turns finished, 1 failed."));
    }

    // case: say what today’s looks used
    #[test]
    fn says_what_todays_looks_used() {
        let mut s = State::default();
        s.teammates.push(engine::Teammate {
            id: "tm_scout".into(),
            name: "Scout".into(),
            role: "Custom".into(),
            runtime: Some("opencode".into()),
            model: Some("opencode/deepseek-v4.1-flash-free".into()),
            account: None,
            busy: false,
            runs_in: "local".into(),
            folder: None,
        });
        s.models.insert(
            "opencode".into(),
            vec![engine::Models {
                teammate: None,
                runtime: "opencode".into(),
                model: None,
                effort: None,
                models: vec![engine::Model {
                    id: "opencode/deepseek-v4.1-flash-free".into(),
                    name: "Deepseek V4.1 Flash Free".into(),
                    efforts: vec![],
                }],
            }],
        );
        s.scout.state = Some(on_state(
            |_| {},
            |st| {
                st.today = Some(ScoutToday {
                    day: "2026-10-22".into(),
                    looks: 14,
                    asked: 2,
                    fixes: None,
                });
            },
        ));
        let rt = render_state(s, draw_no_cmd);
        assert!(
            collect_rt_text(&rt)
                .contains("Today: 14 looks, 2 of them read by Deepseek V4.1 Flash Free through OpenCode.")
        );

        let mut quiet_day = State::default();
        quiet_day.scout.state = Some(on_state(
            |_| {},
            |st| {
                st.today = Some(ScoutToday {
                    day: "2026-10-22".into(),
                    looks: 1,
                    asked: 0,
                    fixes: None,
                });
            },
        ));
        let quiet_rt = render_state(quiet_day, draw_no_cmd);
        assert!(
            collect_rt_text(&quiet_rt).contains("Today: 1 look, none of them needing its model.")
        );
    }

    // --- 1:1 port of `scout-settings-show-what-it-saw.test.tsx` (1/1) ---

    #[test]
    fn what_scout_saw_is_offered_once_on_and_reads_nothing_until_opened() {
        let mut off = State::default();
        off.scout.state = Some(ScoutState {
            settings: ScoutSettings::default(),
            cards: vec![],
            look_ids: vec![],
            last_look_at: None,
            model_said: None,
            today: None,
            notes: vec![],
        });
        let off_rt = render_state(off, draw_no_cmd);
        assert!(!collect_rt_text(&off_rt).contains("What Scout saw"));

        let mut on = State::default();
        on.scout.state = Some(on_state(|_| {}, |_| {}));
        let on_rt = render_state(on, draw_no_cmd);
        let words = collect_rt_text(&on_rt);
        assert!(words.contains("What Scout saw"));
        assert!(words.contains(SCOUT_SAW_LEDE));
        assert!(words.contains("Show what Scout saw"));
        assert!(on_rt.find("scout-saw-open").is_some());
        assert!(on_rt.state.scout.log.is_none());
        assert!(!on_rt.state.scout.log_loading);
    }

    // ScoutSetting.tsx:257,273,143–147 and shell.css:25094,25103–25107:
    // drag the actual textarea handle without changing its text or focus, and
    // scroll the single bounded log viewport, not the whole Settings page.
    #[test]
    fn job232_scout_log_scrolls_and_the_real_goal_and_notes_fields_resize() {
        let mut s=State::default();
        s.scout.state=Some(on_state(|_|{},|st|{st.notes=vec!["A saved note".into()];}));
        s.scout.log_open=true;
        s.scout.log=Some(Ok(ScoutLogSnapshot{entries:(0..30).map(|i|ScoutLogEntry{
            at:"2026-10-22T12:00:00.000Z".into(),until:None,looks:i+1,skipped_quiet_hours:true,
            raised:vec![],aside:vec![],off:vec![],github_unread:false,github:None,away:false
        }).collect(),held:vec![]}));
        let mut rt=Box::new(render_state(s,draw_npm_cmd));
        let get=|rt:&rune::Runtime<State>,key:&str|rt.elements().into_iter().find(|e|e.key.as_deref()==Some(key)&&!e.exiting).unwrap();
        for (field,handle,initial) in [("scout-goal-input","scout-goal-resize",64.0),
            ("scout-notes-input","scout-notes-resize",102.0)] {
            rt.update(|_,tx|tx.scroll_key_to(field,0.0));rt.frame(0.0);
            let original=get(&rt,field);
            assert!((original.rect[3]-initial).abs()<=1.0,"initial textarea height: {:?}",original.rect);
            let [x,y,w,h]=get(&rt,field).visible;
            assert!(w>0. && h>0.,"the field really is visible");
            rt.pointer_down(x+w/2.,y+h/2.);rt.pointer_up(x+w/2.,y+h/2.);rt.frame(0.0);
            assert!(get(&rt,field).focused,"the field owns the caret before dragging its grip");
            let (x,y)=rt.find(handle).unwrap();
            rt.pointer_down(x,y);rt.pointer_move(x,y+40.);rt.pointer_up(x,y+40.);rt.frame(0.0);
            let grown=get(&rt,field);
            assert!((grown.rect[3]-original.rect[3]-40.).abs()<1.0,"the mounted grip changes the field: {:?} to {:?}",original.rect,grown.rect);
            assert_eq!(grown.text,original.text);
            assert!(grown.focused,"vertical resize leaves the caret on its field");
        }
        rt.update(|_,tx|tx.scroll_key_to("scout-saw-list",0.0));rt.frame(0.0);
        let list=get(&rt,"scout-saw-list");
        assert!((list.rect[3]-420.).abs()<1.0);
        assert!(rt.layout_audit().iter().any(|p|p.path==list.path&&p.scroll_y));
        let l=Look::new(true);
        let date=get(&rt,"scout-log-date-0");
        assert_eq!(date.text_style.unwrap().size,14.);
        assert_eq!(date.text_color,Some(l.c("text-secondary")));
        let all=rt.elements();
        let line=all.iter().find(|e|e.text.as_deref()==Some("Not taken: Scout’s quiet hours. The first look after them catches up.")).unwrap();
        assert_eq!(line.text_style.unwrap().size,13.5);
        assert_eq!(line.text_color,Some(l.c("text-primary")));
        let [x,y,w,h]=list.visible;
        rt.wheel(x+w/2.,y+h/2.,-100.);
        for _ in 0..8{rt.frame(0.05);}
        assert!(get(&rt,"scout-log-date-0").rect[1]<date.rect[1]-10.);
        assert_eq!(get(&rt,"scout-saw-list").rect,list.rect,"only the log scrolls");
    }

    #[test]
    fn opening_what_scout_saw_pages_by_thirty_and_filters_left_out() {
        let mut entries = Vec::new();
        for i in 0..35 {
            entries.push(ScoutLogEntry {
                at: "2026-10-22T12:00:00.000Z".into(),
                until: None,
                looks: 1,
                skipped_quiet_hours: false,
                raised: vec![],
                aside: if i % 2 == 0 {
                    vec![ScoutLogAside {
                        key: format!("pr:{i}"),
                        said: "quiet draft".into(),
                        why: ScoutAsideWhy::Told,
                    }]
                } else {
                    vec![]
                },
                off: vec![],
                github_unread: false,
                github: None,
                away: false,
            });
        }
        let mut s = State::default();
        s.scout.state = Some(on_state(|_| {}, |_| {}));
        s.scout.log_open = true;
        s.scout.log = Some(Ok(ScoutLogSnapshot {
            entries,
            held: vec![],
        }));

        let mut rt = render_state(s, draw_npm_cmd);
        assert!(rt.find("scout-saw-entry-29").is_some());
        assert!(rt.find("scout-saw-entry-30").is_none());
        assert!(collect_rt_text(&rt).contains("Show 5 more"));

        rt.update(|_, tx| tx.scroll_key_to("scout-saw-more", 0.0));
        rt.frame(0.0);
        click_key(&mut rt, "scout-saw-more");
        assert_eq!(rt.state.scout.log_shown, SCOUT_SAW_PAGE * 2);
        assert!(rt.find("scout-saw-entry-34").is_some());

        // Filter to looks that set something aside (even indices -> 18 entries).
        rt.update(|_, tx| tx.scroll_key_to("scout-saw-aside-only", 0.0));
        rt.frame(0.0);
        click_key(&mut rt, "scout-saw-aside-only");
        assert!(rt.state.scout.log_aside_only);
        assert!(rt.find("scout-saw-entry-17").is_some());
        assert!(rt.find("scout-saw-entry-18").is_none());
    }

    // --- 1:1 port of `a-scout-fix-says-where-it-stands.test.tsx` (1 settings case) ---

    /// The toggle's states as a screen reader hears them (Electron's `aria-checked` and `disabled`).
    fn toggle_states(rt: &rune::Runtime<State>, key: &str) -> Vec<String> {
        fn find<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
            if node["key"] == key {
                return Some(node);
            }
            node["children"].as_array()?.iter().find_map(|child| find(child, key))
        }
        let tree = rt.accessibility_json();
        let node = find(&tree, key).unwrap_or_else(|| panic!("{key} in the accessibility tree"));
        node["states"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect()
    }

    // case: is off until turned on, needs the folder’s check first, and once on names who prepares them and how many a day
    #[test]
    fn fixes_setting_requires_check_first_offers_non_scout_teammates_and_adds_today_fixes() {
        let mut no_check = State::default();
        no_check.scout.state = Some(on_state(|_| {}, |_| {}));
        let mut no_check_rt = render_state(no_check, draw_npm_cmd);
        let words = collect_rt_text(&no_check_rt);
        assert!(words.contains("Prepare fixes before I look"));
        assert!(words.contains("Nothing reaches your folder until you press Apply, and it never pushes or opens a pull request. It runs on that teammate’s plan."));
        assert!(words.contains("Turn on This folder’s check first."));
        let off = toggle_states(&no_check_rt, "scout-fixes-toggle");
        assert!(off.contains(&"unchecked".to_owned()) && off.contains(&"disabled".to_owned()), "{off:?}");
        click_key(&mut no_check_rt, "scout-fixes-toggle");
        assert!(!no_check_rt.state.scout.setting_busy);

        let mut on_fixes = State::default();
        on_fixes.teammates = vec![
            Teammate {
                id: "tm_scout".into(),
                name: "Scout".into(),
                role: "Watch".into(),
                runtime: None,
                model: None,
                account: None,
                busy: false,
                runs_in: "ask".into(),
                folder: None,
            },
            Teammate {
                id: "tm_wren".into(),
                name: "Wren".into(),
                role: "Builder".into(),
                runtime: None,
                model: None,
                account: None,
                busy: false,
                runs_in: "edit".into(),
                folder: None,
            },
        ];
        on_fixes.scout.state = Some(on_state(
            |cfg| {
                cfg.watches.check = true;
                cfg.fixes = Some(locust_core::scout::types::ScoutFixSettings {
                    on: true,
                    teammate_id: Some("tm_wren".into()),
                    per_day: 3,
                });
            },
            |st| {
                st.today = Some(ScoutToday {
                    day: "2026-10-22".into(),
                    looks: 4,
                    asked: 1,
                    fixes: Some(2),
                });
            },
        ));
        let mut rt = render_state(on_fixes, draw_npm_cmd);
        rt.set_viewport((960.0, 2200.0), 1.0);
        rt.frame(0.0);
        let words = collect_rt_text(&rt);
        assert!(!words.contains("Turn on This folder’s check first."));
        assert!(toggle_states(&rt, "scout-fixes-toggle").contains(&"checked".to_owned()));
        assert!(words.contains("Who prepares Scout’s fixes"));
        assert!(words.contains("2 of 3 fixes prepared."));
        // ScoutSetting.tsx:40–46 makes these options visible after opening each Select.
        click_key(&mut rt, "scout-fixes-mate");
        assert!(rt.find("scout-fixes-mate-tm_wren").is_some());
        assert!(rt.find("scout-fixes-mate-tm_scout").is_none());
        rt.update(|s, _| s.settings_panel.select = Default::default());
        rt.frame(0.0);
        click_key(&mut rt, "scout-fixes-day");
        let menu_words = collect_rt_text(&rt);
        assert!(menu_words.contains("At most 1 a day"));
        assert!(menu_words.contains("At most 2 a day"));
        assert!(menu_words.contains("At most 3 a day"));
        assert!(menu_words.contains("At most 5 a day"));
        assert!(rt.find("scout-fixes-day-3").is_some());

        // Without any non-Scout teammate, says to add a teammate first.
        let mut solo = State::default();
        solo.scout.state = Some(on_state(
            |cfg| {
                cfg.watches.check = true;
                cfg.fixes = Some(locust_core::scout::types::ScoutFixSettings {
                    on: true,
                    teammate_id: None,
                    per_day: 2,
                });
            },
            |_| {},
        ));
        let solo_rt = render_state(solo, draw_npm_cmd);
        assert!(collect_rt_text(&solo_rt).contains("Add a teammate first"));

        // Toggling Prepare fixes on without a teammate picks the first non-Scout teammate.
        let mut toggle_on = State::default();
        toggle_on.teammates = rt.state.teammates.clone();
        toggle_on.scout.state = Some(on_state(|cfg| cfg.watches.check = true, |_| {}));
        let patch = toggle_fixes_change(&toggle_on).fixes.unwrap();
        assert_eq!(patch.on, Some(true));
        assert_eq!(patch.teammate_id, Some(Some("tm_wren".to_owned())));
        assert!(toggle_fixes_change(&rt.state).fixes.unwrap().on == Some(false));
    }

    // --- 1:1 port of `scout-settings-say-its-goal-hours-and-day.test.tsx` (1 Part-2b comment watch case) ---

    #[test]
    fn offers_your_own_comment_watch_on_by_default_and_says_how_named_ask_works() {
        let mut s = State::default();
        s.scout.state = Some(on_state(|_| {}, |_| {}));
        let rt = render_state(s, draw_no_cmd);
        let words = collect_rt_text(&rt);
        assert!(words.contains("Your /locust comments"));
        assert!(words.contains("/locust ada names the teammate."));
        assert!(rt.find("scout-watch-comments").is_some());

        let mut off = State::default();
        off.scout.state = Some(on_state(
            |cfg| cfg.watches.comments = false,
            |_| {},
        ));
        let off_rt = render_state(off, draw_no_cmd);
        let off_words = collect_rt_text(&off_rt);
        assert!(off_words.contains("Your /locust comments"));
        assert!(off_rt.find("scout-watch-comments").is_some());
    }
}

#[cfg(test)]
#[path = "scout_setting_port_tests.rs"]
mod scout_setting_port_tests;
