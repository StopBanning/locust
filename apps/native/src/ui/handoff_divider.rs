use super::*;

fn side_name(runtime: &str, model: Option<&str>, runtime_label: &str) -> String {
    match model {
        // HandoffDivider.tsx `sideName`: the model as a past turn is named (`modelDisplayName`).
        Some(m) if !m.trim().is_empty() && m != "account-default" => locust_core::teammate_tooltip::model_display_name(runtime, m),
        _ => runtime_label.to_owned(),
    }
}

/// HandoffDivider.tsx `RUNTIME_LABEL`, then every other runtime by its display name: the divider says "Codex".
fn divider_label(runtime: &str) -> &str {
    match runtime {
        "codex" => "Codex",
        "omniroute" => "OmniRoute",
        other => locust_core::carry_on::display_name(other),
    }
}

/// A side as a screen reader says it: the runtime alone, or the model on its runtime.
fn spoken(name: &str, label: &str) -> String {
    if name == label { label.to_owned() } else { format!("{name} on {label}") }
}

/// Whether the next reply goes to another runtime than the conversation's last turn: only then is a choice of what to
/// leave out of the brief sent with it (Composer.tsx: `continuation === undefined || leaveOut.length === 0`).
pub(super) fn crosses_runtimes(s: &State) -> bool {
    preview_route(s).is_some()
}

pub(super) fn view(
    from_meta: Option<&ledger::Metadata>,
    to_meta: &ledger::Metadata,
    p: &Palette,
) -> Option<El> {
    let carried_on = to_meta.started_by_kind.as_deref() == Some("carry-on") || to_meta.carried_on_for.is_some();
    if to_meta.continues_reason.as_deref() != Some("route-switch") && !carried_on {
        return None;
    }
    let l = crate::look::controls::Look::of(p);
    let from_rt = from_meta.map(|m| m.runtime.as_str()).unwrap_or("codex");
    let to_rt = to_meta.runtime.as_str();
    let from_label = divider_label(from_rt);
    let to_label = divider_label(to_rt);
    let from_name = side_name(
        from_rt,
        from_meta.and_then(|m| (!m.model.is_empty()).then_some(m.model.as_str())),
        from_label,
    );
    let to_name = side_name(
        to_rt,
        (!to_meta.model.is_empty()).then_some(to_meta.model.as_str()),
        to_label,
    );

    let said = format!("Handed off from {} to {}", spoken(&from_name, from_label), spoken(&to_name, to_label));
    // `.lc-handoff__title` (shell.css:15421-15428 at 3f8b2e0b2): the line wraps centred, 4 between lines and 6 between
    // its parts, muted; the sides, the arrow and the time at the thread's own 13.5 on its 1.55 line.
    let inherited = type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING);
    let muted = l.c("text-muted");
    // `.lc-handoff__side` (:15439-15447): its runtime's mark at 13, then its name at weight 500, 0.4em apart, never
    // wrapping; titled with the runtime when the name is a model (HandoffDivider.tsx:81,85).
    let side = |runtime: &str, name: String, label: &str, ink: Color| {
        let mut words = row().center_y().gap(0.4 * inherited.size);
        if let Some(mark) = crate::look::controls::agent_mark(&l, runtime, 13.0, ink) {
            words = words.child(mark);
        }
        words = words.child(text(name.clone()).font(rune::TextStyle { weight: 500.0, ..inherited }).color(ink).no_wrap());
        if name != label { words.help(label.to_owned()) } else { words }
    };
    // The receiving side in its brand's colour where it has one (`.lc-handoff__to[data-runtime='claude']`, :15458).
    let to_ink = if to_rt == "claude" { l.c("mark-claude") } else { l.c("text-primary") };
    let mut title = row()
        .key("handoff-title")
        .flex_wrap()
        .justify_center()
        .center_y()
        .gaps(l.t.px("space-2"), l.t.px("space-3"))
        // "Handed off" as the thread's other labels are (the group at :25936): the interface's 12 at weight 600, in
        // secondary, as written.
        .child(text("Handed off").font(rune::TextStyle { weight: 600.0, ..type_::LABEL }).color(l.c("text-secondary")))
        .child(side(from_rt, from_name.clone(), from_label, l.c("text-secondary")))
        .child(text("→").font(inherited).color(muted))
        .child(side(to_rt, to_name.clone(), to_label, to_ink));
    if !to_meta.created_at.is_empty() {
        title = title.child(text(format!("· {}", when(&to_meta.created_at, clock_seconds()))).font(inherited).color(muted));
    }
    // `.lc-handoff__note` (:15466-15470): muted at `--lc-text-description`, centred with the body.
    let note = |words: String, ink: Color| text(words).font(type_::BODY).color(ink).wrap().align(rune::Align::Center);
    // `.lc-handoff__body` (:15411-15419): a column, centred, 4 apart, no wider than 46 of the thread's "0".
    let mut body = col()
        .key("handoff-body")
        .center()
        .gap(l.t.px("space-2"))
        .max_w(46.0 * rune::text::advance("0", type_::BODY_INHERITED))
        .shrink()
        .child(title);

    let unsettled = to_meta.checkpoint_epoch.and_then(|epoch| from_meta?.checkpoint_unsettled.get(&epoch).copied());
    // Not recorded (an older or damaged record) is not zero: nothing is claimed either way.
    let calm = unsettled == Some(0);
    // HandoffDivider.tsx:95-108 on main (3dd0bca, PR #66; Colin, 2026-12-02): a limit says who hit it, once. The first
    // note is Locust's reason for the switch: a provider or a process said as such, anything else as a limit, with
    // "Nothing left half-done." on the same note when nothing was left in doubt.
    let reason = to_meta.carried_on_for.as_deref();
    let a_limit = carried_on && !matches!(reason, Some("provider") | Some("process"));
    // Ask 15: say "Opus" for its recorded quota, not the tool that ran
    // it. Use the same existing model spelling as the seam (HandoffDivider.tsx:71);
    // the shorter note is Colin's wording, not the pinned :95–107 wording.
    let limit_name = if from_rt == "claude" && from_name.split_whitespace().next() == Some("Opus") {
        "Opus"
    } else {
        from_label
    };
    if carried_on {
        let carried_note = match reason {
            Some("provider") => format!(
                "{from_label}’s provider failed before it did anything, so Locust carried the work on with {to_label}."
            ),
            Some("process") => format!(
                "{from_label}’s process failed, so Locust carried the work on with {to_label}."
            ),
            _ => format!("{limit_name} hit its limit.{}", if calm { " Nothing left half-done." } else { "" }),
        };
        body = body.child(note(carried_note, muted));
    }

    // :104-108: the second note, unless a limit's own note already said nothing was left half-done.
    if let Some(unsettled) = unsettled.filter(|_| !(a_limit && calm)) {
        let in_flight = if calm {
            "Nothing left half-done.".to_owned()
        } else {
            format!("{unsettled} action{} had started and never reported back. {to_label} was told to check {} before building on {}.",
                if unsettled == 1 { "" } else { "s" }, if unsettled == 1 { "it" } else { "them" }, if unsettled == 1 { "it" } else { "them" })
        };
        body = body.child(note(in_flight, muted));
    }

    if !to_meta.omitted_briefing.is_empty() {
        // `lc-tone-amber` (HandoffDivider.tsx:113, shell.css:19019): the amber meant for words.
        body = body.child(note(
            format!("Left out of the summary to fit: {}.", locust_core::carry_on::left_out_in_words(&to_meta.omitted_briefing)),
            l.c("amber-text"),
        ));
    }

    if !to_meta.left_out_by_you.is_empty() {
        body = body.child(note(format!("You left out {}.", locust_core::carry_on::left_out_in_words(&to_meta.left_out_by_you)), muted));
    }

    // `.lc-handoff` (:15389-15396): a hairline either side of the words, 12 from them, 6 above and below; a seam
    // between two agents' work, not a card (HandoffDivider.tsx, a separator said whole).
    let rule = || el().grow(1.0).h(1.0).fill(l.c("border-hairline"));
    Some(
        row()
            .w_full()
            .gap(l.t.px("space-5"))
            .my(l.t.px("space-3"))
            .center_y()
            .role("separator")
            .label(said)
            .child(rule())
            .child(body)
            .child(rule()),
    )
}

/// The runtime the next reply goes to, as the composer's model chip reads it (thread_view.rs) and as the send routes
/// it (core `send_from`: with no pick, the conversation's own last route): a pick made here, else the last turn's
/// runtime, else the teammate's own. Electron's `composerRouteFor` (shared/route-at-start.ts:87-99) has the same order.
/// While a turn runs there is no reply to carry yet (App.tsx `continuationNote`, `!liveRunIsActive`), so none.
/// A carry-on removes the pick (main.rs `carry_on_account`); reading the teammate's runtime there left Codec's codex
/// against a Claude turn, and the leave-out strip stayed up under the running carry-on (Colin, 10 Dec, ask 67).
fn next_runtime<'a>(s: &'a State, pick: Option<&'a TurnPick>, pane: &'a LedgerPane, teammate: &'a Teammate) -> &'a str {
    if pane.snapshot.running || s.flight.is_some() {
        return pane.snapshot.turn_metas.last().map(|m| m.runtime.as_str()).unwrap_or("");
    }
    pick.and_then(|pk| pk.runtime.as_deref())
        .or_else(|| pane.snapshot.turn_metas.last().map(|m| m.runtime.as_str()).filter(|r| !r.is_empty()))
        .or(teammate.runtime.as_deref())
        .unwrap_or("codex")
}

/// What the next reply would go to and carry: the address of the preview.
fn preview_route(s: &State) -> Option<(&str, &str, &str)> {
    let target = composer_target(s)?;
    let pane = target.ledger?;
    let conversation = target.conversation_id()?;
    let runtime = next_runtime(s, target.pick(s), pane, target.teammate);
    // Only a reply on another runtime has a handoff to preview: the same runtime reads nothing.
    let tip = pane.snapshot.turn_metas.last()?;
    if tip.runtime == runtime {
        return None;
    }
    Some((conversation, runtime, &tip.mission_id))
}

/// The exact input to Composer.tsx:666, not a size bucket. Comparing borrowed
/// words avoids copying the draft at every data poll or draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PreviewKey {
    conversation: String,
    runtime: String,
    tip: String,
    reply: String,
    left_out: Vec<String>,
}

impl PreviewKey {
    fn new(s: &State, conversation: &str, runtime: &str, tip: &str) -> Self {
        Self { conversation: conversation.into(), runtime: runtime.into(), tip: tip.into(), reply: s.draft.text.clone(), left_out: s.left_out_by_you.clone() }
    }
    fn same_route(&self, conversation: &str, runtime: &str, tip: &str) -> bool {
        self.conversation == conversation && self.runtime == runtime && self.tip == tip
    }
    fn matches(&self, s: &State, conversation: &str, runtime: &str, tip: &str) -> bool {
        self.same_route(conversation, runtime, tip)
            && self.reply == s.draft.text && self.left_out == s.left_out_by_you
    }
}

#[cfg(test)]
fn preview_key(s: &State) -> Option<PreviewKey> {
    let (conversation, runtime, tip) = preview_route(s)?;
    Some(PreviewKey::new(s, conversation, runtime, tip))
}

#[cfg(test)]
pub(super) type PreviewReader = std::sync::Arc<dyn Fn(&str, &str, &str, &[String]) -> Option<String> + Send + Sync>;

fn read_preview(conversation: &str, runtime: &str, reply: &str, left_out: &[String]) -> Option<String> {
    let preview = native::handoff_preview(conversation, runtime, reply, left_out);
    locust_core::carry_on::handoff_preview_line(Some(&preview))
}

#[derive(Default)]
pub(super) struct PreviewClock {
    input: Option<PreviewKey>,
    due: Option<f64>,
    job: rune::Latest<(PreviewKey, Option<String>)>,
}

impl PreviewClock {
    pub(super) fn set_waker(&self, wake: rune::Waker) {
        self.job.set_waker(wake);
    }
}

/// Composer.tsx:657–678: a click answers at once; typing waits 350ms.
/// Changing the continuation or draft invalidates a previous read, even
/// if it has already started. The host composes on a worker, never here.
pub(super) fn refresh_preview(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    let Some((conversation, runtime, tip)) = preview_route(s) else {
        if s.handoff_preview_clock.input.take().is_some() {
            s.handoff_preview_clock.due = None;
            s.handoff_preview_clock.job.cancel();
        }
        return s.handoff_preview.take().is_some();
    };
    if !s.handoff_preview_clock.input.as_ref().is_some_and(|key| key.matches(s, conversation, runtime, tip)) {
        let clicked = s.handoff_preview_clock.input.as_ref().is_some_and(|key| key.left_out != s.left_out_by_you);
        let next = PreviewKey::new(s, conversation, runtime, tip);
        // Composer.tsx:646 and :670–674 keep the last painted preview while
        // this edit is being read, but never borrow one from another conversation.
        let keep_previous = s.handoff_preview.as_ref().is_some_and(|(key, _)| key.same_route(conversation, runtime, tip));
        s.handoff_preview_clock.job.cancel();
        s.handoff_preview_clock.input = Some(next);
        let delay = if clicked { std::time::Duration::ZERO } else { std::time::Duration::from_millis(350) };
        s.handoff_preview_clock.due = Some(now + delay.as_secs_f64());
        if !delay.is_zero() {
            tx.wake_after(delay);
        }
        if !keep_previous {
            s.handoff_preview = None;
        }
        // Remove the one-shot post-input wake marker even when the text on
        // screen is unchanged; the next edit must be able to mount it anew.
        changed = true;
    }
    if s.handoff_preview_clock.due.is_some_and(|due| now >= due) {
        s.handoff_preview_clock.due = None;
        let key = s.handoff_preview_clock.input.as_ref().expect("a due preview has an input").clone();
        #[cfg(test)]
        let reader = s.handoff_preview_reader.clone();
        s.handoff_preview_clock.job.request(key, move |key| {
            #[cfg(test)]
            let line = if let Some(reader) = reader {
                reader(&key.conversation, &key.runtime, &key.reply, &key.left_out)
            } else {
                read_preview(&key.conversation, &key.runtime, &key.reply, &key.left_out)
            };
            #[cfg(not(test))]
            let line = read_preview(&key.conversation, &key.runtime, &key.reply, &key.left_out);
            (key, line)
        });
    }
    if let Some((key, line)) = s.handoff_preview_clock.job.take()
        && s.handoff_preview_clock.input.as_ref() == Some(&key)
    {
        s.handoff_preview = Some((key, line));
        changed = true;
    }
    changed
}

/// Keep the last painted line while editing this continuation; never show a different route's words.
fn preview_line(s: &State) -> Option<String> {
    let (conversation, runtime, tip) = preview_route(s)?;
    s.handoff_preview.as_ref().filter(|(key, _)| key.same_route(conversation, runtime, tip)).and_then(|(_, line)| line.clone())
}

pub(super) fn composer_omissions(s: &State, teammate: &Teammate, p: &Palette) -> Option<El> {
    let target = composer_target(s)?;
    let pane = target.ledger?;
    let tip_meta = pane.snapshot.turn_metas.last()?;
    if next_runtime(s, target.pick(s), pane, teammate) == tip_meta.runtime {
        return None;
    }

    let l = crate::look::controls::Look::of(p);
    let sections = [
        ("earlier", "the earlier messages"),
        ("settled", "the steps it finished"),
        ("summary", "its last reply"),
    ];
    let mut kept = vec!["the task"];
    for (name, words) in sections {
        if !s.left_out_by_you.iter().any(|x| x == name) {
            kept.push(words);
        }
    }
    let carried_line = if kept.len() <= 1 {
        kept.join("")
    } else {
        format!("{} and {}", kept[..kept.len() - 1].join(", "), kept.last().unwrap())
    };
    // LIVE2 #2 (23 Nov): on one row the long line pushed the buttons off the window's edge at 1200 wide. The line wraps
    // on its own row; the buttons wrap on theirs.
    let carried = text(preview_line(s).unwrap_or_else(|| format!("It carries {carried_line}.")))
        .font(l.ty.label)
        .color(l.c("text-muted"))
        .wrap()
        .w_full();
    let mut parts_row = row().w_full().flex_wrap().center_y().gap(6.0);
    for (name, words) in sections {
        let omitted = s.left_out_by_you.iter().any(|x| x == name);
        if omitted {
            continue;
        }
        let name_owned = name.to_owned();
        parts_row = parts_row.child(
            crate::look::controls::button(
                &l,
                &format!("Leave out {words}"),
                crate::look::controls::Tone::Neutral,
                false,
            )
            .key(format!("handoff-omit-{name}"))
            .help(format!("Leave out {words}: it is not sent with this message"))
            .on_press(move |s: &mut State| {
                if !s.left_out_by_you.iter().any(|x| x == &name_owned) {
                    s.left_out_by_you.push(name_owned.clone());
                }
            }),
        );
    }

    let mut box_el = col()
        .key("handoff-omissions")
        .w_full()
        .gap(4.0)
        .px(10.0)
        .py(6.0)
        .radius(crate::look::shape::HANDOFF_DIVIDER_COMPOSER_OMISSIONS_HANDOFF_OMISSIONS)
        .fill(l.c("bg-raised"))
        .child(carried)
        .child(parts_row);

    // Rune's data poll runs before the frame's input handlers. A new draft
    // drawn after those handlers needs its own next data frame, rather than
    // waiting for the old debounce deadline (or a different wake).
    if let Some((conversation, runtime, tip)) = preview_route(s)
        && !s.handoff_preview_clock.input.as_ref().is_some_and(|key| key.matches(s, conversation, runtime, tip))
    {
        box_el = box_el.child(el().key("handoff-preview-needs-read").absolute(0.0, 0.0).size(1.0, 1.0)
            .a11y_hidden().on_layout_tx(|_: &mut State, _, tx| tx.wake_after(std::time::Duration::ZERO)));
    }

    if !s.left_out_by_you.is_empty() {
        box_el = box_el.child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(
                    text(format!(
                        "You are leaving out {}.",
                        locust_core::carry_on::left_out_in_words(&s.left_out_by_you)
                    ))
                    .font(l.ty.label)
                    .color(l.c("text-muted")),
                )
                .child(
                    crate::look::controls::button(
                        &l,
                        "Put back",
                        crate::look::controls::Tone::Neutral,
                        false,
                    )
                    .key("handoff-put-back")
                    .on_press(|s: &mut State| {
                        s.left_out_by_you.clear();
                    }),
                ),
        );
    }

    Some(box_el)
}

#[cfg(test)]
#[path = "handoff_parts_tests.rs"]
mod handoff_parts_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(mission_id: &str, runtime: &str, model: &str) -> ledger::Metadata {
        ledger::Metadata {
            mission_id: mission_id.into(),
            run_id: None,
            prompt: "Ask".into(),
            runtime: runtime.into(),
            model: model.into(),
            effort: None,
            created_at: "2026-10-16T14:05:00.000Z".into(),
            parent: None,
            checkpoint_epoch: None,
            checkpoint_unsettled: Default::default(),
            check_fix: None,
            side: false,
            cli_version: None,
            resolved_route_id: String::new(),
            sandbox: "read-only".into(),
            mode: Some("ask".into()),
            continues_reason: None,
            edited: false,
            started_by_kind: None,
            started_by_voice: false,
            started_by_hop: None,
            started_by_routine: None,
            started_by_step: None,
            relay: None,
            omitted_briefing: vec![],
            left_out_by_you: vec![],
            carried_on_for: None,
            cwd: None,
            cloud_computer: false,
            codex_cloud: false,
            workspace_id: None,
        }
    }

    #[test]
    fn a_reopened_handoff_names_the_recorded_uncertain_actions() {
        for count in [1,2] {
            let mut from=meta("m1","codex","account-default");
            from.checkpoint_unsettled.insert(1,count);
            // A different checkpoint must never replace the selected receipt.
            from.checkpoint_unsettled.insert(2,9);
            let mut to=meta("m2","claude","account-default");
            to.continues_reason=Some("route-switch".into());to.checkpoint_epoch=Some(1);
            let mut rt=rune::Runtime::new((from,to), |(from,to),_| view(Some(from),to,&Palette::new(true)).unwrap(), (600.0,400.0), rune::Env::new(true,1.0));
            rt.frame(0.0);
            let text=rt.elements().into_iter().filter_map(|e|e.text).collect::<Vec<_>>().join("\n");
            let expected=if count==1 {"1 action had started and never reported back. Claude Code was told to check it before building on it."}else{"2 actions had started and never reported back. Claude Code was told to check them before building on them."};
            assert!(text.contains(expected),"{text}");
            assert!(!text.contains("Nothing was in flight"),"{text}");
        }
    }

    /// LIVE2 #2 (23 Nov): at 1200 wide the "Leave out ..." buttons ran off the window's right edge behind the long
    /// "It carries ..." line. Every button stays inside the window at the three drive sizes.
    #[test]
    fn the_leave_out_buttons_stay_inside_the_window() {
        for (w, h) in [(1040.0, 700.0), (1200.0, 800.0), (1600.0, 1000.0)] {
            let mut s = State::default();
            crate::scenes::reviews_handed_scene(&mut s);
            let mut rt = rune::Runtime::new(s, crate::view, (w, h), rune::Env::new(true, 1.0));
            rt.frame(0.0);
            let buttons: Vec<_> = rt.elements().into_iter()
                .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("handoff-omit-")))
                .collect();
            assert!(!buttons.is_empty(), "the scene shows the leave-out buttons at {w}");
            for b in buttons {
                assert!(b.rect[0] + b.rect[2] <= w + 0.5, "{:?} ends at {} past {w}", b.key, b.rect[0] + b.rect[2]);
            }
        }
    }

    #[test]
    fn handoff_divider_renders_models_carried_reason_and_omissions() {
        let p = Palette::new(true);
        let from = meta("m1", "codex", "gpt-6.1-sol");
        let mut to = meta("m2", "claude", "claude-opus-5-5");
        assert!(view(Some(&from), &to, &p).is_none());

        to.continues_reason = Some("route-switch".into());
        to.omitted_briefing = vec!["earlier".into()];
        to.left_out_by_you = vec!["summary".into(), "settled".into()];
        let el = view(Some(&from), &to, &p).expect("switch divider builds");
        let _ = el;

        let mut carried = meta("m3", "claude", "account-default");
        carried.started_by_kind = Some("carry-on".into());
        carried.carried_on_for = Some("provider".into());
        assert!(view(Some(&from), &carried, &p).is_some());
    }

    // --- a-carried-on-turn-is-said-as-locusts.test.tsx ---

    /// Every word the runtime shows, one per line, labels too.
    fn said<S>(rt: &rune::Runtime<S>) -> String {
        rt.elements().into_iter().filter(|e| !e.exiting).flat_map(|e| [e.text, e.label]).flatten().collect::<Vec<_>>().join("\n")
    }

    fn divider_said(to: ledger::Metadata) -> String {
        divider_said_with(to, 0)
    }

    #[test]
    fn a_seam_with_no_count_on_record_claims_nothing_about_what_was_left() {
        for carried in [false, true] {
            let mut to = meta("m2", "claude", "account-default");
            to.continues_reason = Some("route-switch".into());
            to.started_by_kind = carried.then(|| "carry-on".into());
            let from = meta("m1", "codex", "account-default");
            let mut rt = rune::Runtime::new((from, to), |(from, to), _| view(Some(from), to, &Palette::new(true)).expect("a divider"), (700.0, 300.0), rune::Env::new(true, 1.0));
            rt.frame(0.0);
            let words = said(&rt);
            assert!(!words.contains("half-done") && !words.contains("never reported back"), "{words}");
            assert_eq!(words.contains("Codex hit its limit."), carried, "{words}");
        }
    }

    /// The divider with `unsettled` actions left in doubt at the seam (Electron's `unsettledCount`).
    fn divider_said_with(mut to: ledger::Metadata, unsettled: usize) -> String {
        let mut from = meta("m1", "codex", "account-default");
        from.checkpoint_unsettled.insert(1, unsettled);
        to.checkpoint_epoch = Some(1);
        let mut rt = rune::Runtime::new((from, to), |(from, to), _| view(Some(from), to, &Palette::new(true)).expect("a divider"), (700.0, 300.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        said(&rt)
    }

    #[test]
    fn the_divider_says_the_plan_ran_out_and_where_the_work_went() {
        // case: the divider says the plan ran out and where the work went
        // a-carried-on-turn-is-said-as-locusts.test.tsx:38-55 on main (3dd0bca), HandoffDivider.tsx:95-108.
        let mut carried = meta("m2", "claude", "account-default");
        carried.started_by_kind = Some("carry-on".into());
        let plan = divider_said(carried.clone());
        // Colin, 2026-12-02: who hit the limit, once, and nothing about a clean stop.
        assert!(plan.contains("Codex hit its limit. Nothing left half-done."), "{plan}");
        assert_eq!(plan.matches("Nothing left half-done.").count(), 1, "{plan}");
        assert!(!plan.contains("clean stop"), "{plan}");
        // A plain switch of agent is the person's own: nothing half-done, and no limit.
        let mut plain = meta("m2", "claude", "account-default");
        plain.continues_reason = Some("route-switch".into());
        let plain = divider_said(plain);
        assert!(plain.contains("Nothing left half-done."), "{plain}");
        assert!(!plain.contains("hit its limit"), "{plain}");
        assert!(!plain.contains("ran out of its plan"), "{plain}");
        // A limit with actions left in doubt: who hit it, then the count, and never "Nothing left half-done.".
        let unsettled = divider_said_with(carried.clone(), 2);
        assert!(unsettled.contains("Codex hit its limit."), "{unsettled}");
        assert!(unsettled.contains("2 actions had started and never reported back."), "{unsettled}");
        assert!(!unsettled.contains("Nothing left half-done."), "{unsettled}");
        // 0.839: a provider that failed before the turn did anything is said as that, not as a plan.
        carried.carried_on_for = Some("provider".into());
        let provider = divider_said(carried);
        assert!(provider.contains("Codex’s provider failed before it did anything, so Locust carried the work on with Claude Code."), "{provider}");
        assert!(!provider.contains("ran out of its plan"));
    }

    /// The stopped run's card, drawn in the window: Codex's turn stopped, Claude Code offered.
    fn stopped_run(why: &str) -> rune::Runtime<State> {
        let mut s = State::default();
        crate::scenes::carry_on_scene(&mut s);
        for item in s.ledger.iter_mut().flat_map(|pane| pane.items.iter_mut()) {
            if let ledger::Item::CarryOn { why: w, .. } = item {
                *w = why.into();
            }
        }
        let mut rt = rune::Runtime::new(s, crate::view, (1200.0, 900.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(0.05);
        rt
    }

    #[test]
    fn the_stopped_run_says_its_provider_failed_first_and_that_another_agent_can_start_it_clean() {
        // case: the stopped run says its provider failed first, and that another agent can start it clean (0.839)
        let words = said(&stopped_run("provider"));
        assert!(words.contains("stopped on an error before it did anything, so another agent can do the task from the start."), "{words}");
        assert!(!words.contains("ran out of its plan"), "{words}");
    }

    #[test]
    fn names_a_process_crash_on_the_card_and_seam_and_asks_the_next_agent_to_reconcile_unfinished_actions() {
        // case: names a process crash on the card and seam, and asks the next agent to reconcile unfinished actions
        // a-carried-on-turn-is-said-as-locusts.test.tsx:63-70 on main (3dd0bca).
        let card = said(&stopped_run("process"));
        assert!(card.contains("stopped because its process failed."), "{card}");
        assert!(card.contains("reconcile unfinished actions"), "{card}");
        let mut carried = meta("m2", "claude", "account-default");
        carried.started_by_kind = Some("carry-on".into());
        carried.carried_on_for = Some("process".into());
        let seam = divider_said_with(carried.clone(), 1);
        assert!(seam.contains("process failed, so Locust carried the work on"), "{seam}");
        assert!(seam.contains("was told to check it"), "{seam}");
        assert!(!seam.contains("hit its limit"), "{seam}");
        // HandoffDivider.tsx:104 on main: a process failure is not a limit, so with nothing in doubt its seam still
        // says so on a note of its own.
        let calm = divider_said(carried);
        assert!(calm.contains("Codex’s process failed, so Locust carried the work on with Claude Code."), "{calm}");
        assert!(calm.contains("Nothing left half-done."), "{calm}");
    }

    #[test]
    fn the_stopped_run_offers_one_press_that_names_the_agent_and_says_why_a_press_was_refused() {
        // case: the stopped run offers one press that names the agent, and says why a press was refused
        let rt = stopped_run("plan");
        let words = said(&rt);
        assert!(words.contains("Codex CLI ran out of its plan. What it did is kept, and the next agent is told what was done and what is left."), "{words}");
        let presses = rt.elements().into_iter().filter(|e| !e.exiting && e.text.as_deref() == Some("Carry on with Claude Code")).count();
        assert_eq!(presses, 1, "one press, naming the agent: {words}");
        // A press starts the turn: the card steps aside for the send, as Electron's goes to "Starting…".
        let mut s = rt.state;
        let id = s.ledger.as_ref().map(|pane| pane.header.id.clone()).expect("a conversation");
        let conversation = s.ledger.as_ref().and_then(|pane| pane.conversation.conversation_id.clone());
        s.flight = Some(Flight { teammate_id: id, conversation_id: conversation, header: None, after_tip: None, message: None });
        s.demo = false;
        s.sending.request((), |()| Err("This turn was already carried on.".into()));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while s.sending.is_pending() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(poll(&mut s, 0.0, &mut Tx::default()));
        let mut rt = rune::Runtime::new(s, crate::view, (1200.0, 900.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(0.05);
        let refused = said(&rt);
        assert!(refused.contains("This turn was already carried on."), "the refusal is said: {refused}");
    }
}

#[cfg(test)]
#[path = "handoff_carry_reason_tests.rs"]
mod handoff_carry_reason_tests;

#[cfg(test)]
#[path = "handoff_divider_port_tests.rs"]
mod handoff_divider_port_tests;


#[cfg(test)]
#[path = "handoff_note_tests.rs"]
mod handoff_note_tests;

#[cfg(test)]
#[path = "carry_strip_tests.rs"]
mod carry_strip_tests;

#[cfg(test)]
#[path = "carry_reply_129_window_tests.rs"]
mod carry_reply_129_window_tests;
