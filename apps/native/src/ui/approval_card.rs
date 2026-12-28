use super::*;

const APPROVAL_REASON_LIMIT: usize = 500; // ApprovalCard.tsx:510, HTML input.maxLength counts UTF-16.
const APPROVAL_REASON_HEIGHT: f32 = 34.0; // shell.css:10821–10829, .lc-input border-box height.

pub(super) struct Form {
    pub(super) shown: std::time::Instant,
    pub(super) denying: bool,
    pub(super) reason: TextEdit,
    pub(super) answers: crate::question_card::Answers,
    pub(super) notice: Option<String>,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            shown: std::time::Instant::now(),
            denying: false, reason: TextEdit::default(), answers: Default::default(), notice: None,
        }
    }
}

/// Take each answer once, including one that belongs to a card on the Board
/// rather than the conversation now shown (App.tsx:4082–4105).
pub(super) fn poll_replies(s: &mut State) -> bool {
    let landed: Vec<_> = s.approval_replies.iter().filter_map(|(id, job)| job.take().map(|result| (id.clone(), result))).collect();
    let changed = !landed.is_empty();
    for (id, result) in landed {
        s.approval_replies.remove(&id);
        reply_finished(s, &id, result);
    }
    changed
}

pub(super) fn sync_approvals(s: &mut State) -> bool {
    let mut changed = poll_replies(s);
    if s.engine != Some(Kind::Native) {
        changed |= !s.pending_approvals.is_empty();
        s.pending_approvals.clear();
        s.approval_forms.clear();
        return changed;
    }
    // App.tsx:9062 selects all requests for the shown run. App.tsx:4082–4097
    // retires exactly the successfully answered request; a failed call leaves it available.
    let Some(answer) = crate::read_engine_presentation(s) else { return changed };
    let waiting = &answer.waiting;
    s.approval_delivered.retain(|id| waiting.iter().any(|card| &card.approval_id == id));
    s.approval_forms.retain(|id, _| waiting.iter().any(|card| &card.approval_id == id));
    let mission = s.ledger.as_ref().map(|pane| pane.snapshot.tip.as_str());
    let next: Vec<_> = waiting.iter().filter(|request| Some(request.mission_id.as_str()) == mission
        && !s.approval_delivered.contains(&request.approval_id)).cloned().collect();
    if !s.pending_approvals.iter().map(|card| &card.approval_id).eq(next.iter().map(|card| &card.approval_id)) {
        for card in &next {
            s.approval_forms.entry(card.approval_id.clone()).or_default();
        }
        changed = true;
    }
    changed |= s.pending_approvals.iter().zip(&next).any(|(was, new)| was.detail != new.detail || was.summary != new.summary);
    s.pending_approvals = next;
    if !s.pending_approvals.is_empty() {
        let status = approval::needs_you_status(s.pending_approvals.len());
        if !s.status.ends_with(&status) || s.status_tone != StatusTone::Amber {
            let id = selected_conversation(s).map(|(t, _)| t.id.clone()).unwrap_or_default();
            set_status(s, &id, &status, StatusTone::Amber);
            changed = true;
        }
    }
    changed
}

/// A pane can change before the first engine poll. Every callback checks the old card's own identity again.
pub(super) fn active_approvals(s: &State) -> impl Iterator<Item = &approval::Request> {
    s.pending_approvals.iter().filter(|card| s.engine != Some(Kind::Native)
        || s.ledger.as_ref().is_some_and(|pane| pane.snapshot.tip == card.mission_id))
}

pub(super) fn active_approval(s: &State) -> Option<&approval::Request> {
    active_approvals(s).next()
}

pub(super) fn active_for<'s>(s: &'s State, id: &str, mission: &str) -> Option<&'s approval::Request> {
    active_approvals(s).find(|card| card.approval_id == id && card.mission_id == mission)
}

pub(super) fn typing_reason(s: &State) -> bool {
    active_approvals(s).any(|card| s.approval_forms.get(&card.approval_id).is_some_and(|form| form.reason.focused))
}

pub(super) fn dismiss(s: &mut State, id: &str) {
    s.pending_approvals.retain(|card| card.approval_id != id);
    s.approval_forms.remove(id);
    s.approval_delivered.insert(id.to_owned());
}

fn reply_finished(s: &mut State, id: &str, result: Result<(), String>) {
    let shown = active_approvals(s).any(|card| card.approval_id == id);
    let board = crate::home_panel::board_reply_finished(s, id, &result);
    match result {
        Ok(()) => {
            dismiss(s, id);
            if shown && active_approval(s).is_none() {
                s.status = "Working…".into();
                s.status_tone = StatusTone::Green;
            }
        }
        Err(words) => {
            // Preview cards never have a host, and aren't part of the actual pending list.
            if s.engine != Some(Kind::Native) && !board {
                dismiss(s, id);
            } else if s.approval_forms.contains_key(id) {
                s.approval_forms.entry(id.to_owned()).or_default().notice = Some(words.clone());
            }
            if shown {
                s.status = words;
                s.status_tone = StatusTone::Amber;
            }
        }
    }
}

pub(super) fn reply(
    s: &mut State, id: &str, work: impl FnOnce(String) -> Result<(), String> + Send + 'static,
) {
    if s.approval_replies.contains_key(id) {
        return;
    }
    if s.engine != Some(Kind::Native) {
        let result = work(id.to_owned());
        reply_finished(s, id, result);
        return;
    }
    reply_on_worker(s, id, work);
}

/// The Board answers the real engine too. Reuse its one per-card request,
/// including the waker inherited from the window's approval job. Do not
/// start a second answer merely because the same card is open in another view.
pub(super) fn reply_on_worker(
    s: &mut State, id: &str, work: impl FnOnce(String) -> Result<(), String> + Send + 'static,
) {
    if s.approval_replies.contains_key(id) { return; }
    s.approval_forms.entry(id.to_owned()).or_default().notice = None;
    let job = s.waiting.sibling();
    #[cfg(test)]
    let before_reply = s.before_approval_reply.clone();
    job.request(id.to_owned(), move |id| {
        // A panicked host still leaves the card answerable; Latest cannot
        // wake a request whose callback unwinds before it returns a receipt.
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            #[cfg(test)]
            if let Some(before) = before_reply {
                before(&id)?;
            }
            work(id)
        })).unwrap_or_else(|_| Err("The answer could not be delivered.".into()))
    });
    s.approval_replies.insert(id.to_owned(), job);
}

fn fresh(s: &State, id: &str) -> bool {
    s.approval_forms.get(id).is_none_or(|form| form.shown.elapsed().as_millis() < 500)
}

fn decide(s: &mut State, id: &str, decision: approval::Decision) {
    if decision != approval::Decision::Deny && fresh(s, id) {
        return;
    }
    let reason = edited_reason(s, id);
    reply(s, id, move |id| locust_core::engine_api::api().decide(&id, decision, reason));
}

fn edited_reason(s: &State, id: &str) -> Option<String> {
    s.approval_forms.get(id).map(|form| {
        form.reason.text.split_whitespace().collect::<Vec<_>>().join(" ")
    }).filter(|reason| !reason.is_empty()).map(|reason| locust_core::groups::utf16_prefix(&reason, APPROVAL_REASON_LIMIT))
}

#[cfg(test)]
pub(super) fn decide_pending(s: &mut State, decision: approval::Decision) {
    if let Some(id) = active_approval(s).map(|card| card.approval_id.clone()) {
        decide(s, &id, decision);
    }
}

/// A callback belongs to the card that rendered it, not to the first waiting request.
fn approval_press<F>(card: &approval::Request, act: F) -> impl Fn(&mut State) + 'static + use<F>
where
    F: Fn(&mut State, &str) + 'static,
{
    let id = card.approval_id.clone();
    let mission = card.mission_id.clone();
    move |s| {
        if active_for(s, &id, &mission).is_some() && !s.approval_replies.contains_key(&id) {
            act(s, &id);
        }
    }
}

fn save_approval_rule(s: &mut State, id: &str, effect: crate::approval_rules::RuleEffect) {
    let Some(card) = active_approvals(s).find(|card| card.approval_id == id).cloned() else { return };
    if effect == crate::approval_rules::RuleEffect::Allow && fresh(s, id) {
        return;
    }
    let decision = if effect == crate::approval_rules::RuleEffect::Deny {
        approval::Decision::Deny
    } else {
        approval::Decision::ApproveOnce
    };
    let reason = edited_reason(s, id);
    // This legacy-named engine method saves the rule; the reply is a second host call for the same ID.
    reply(s, id, move |id| {
        let engine = locust_core::engine_api::api();
        rule_then_answer(engine.save_rule_and_decide(&card, effect), || engine.decide(&id, decision, reason))
    });
}

/// When only the answer fails, the words still say the rule is saved: it decides the next request.
fn rule_then_answer(rule: Result<(), String>, answer: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    rule?;
    answer().map_err(|why| format!("The rule is saved. {why}"))
}

fn runtime_display_name(runtime: &str) -> &'static str {
    match runtime {
        "claude" => "Claude Code",
        "acp" => "ACP agent",
        "opencode" => "OpenCode",
        "kilo" => "Kilo",
        "cursor" => "Cursor",
        "copilot" => "GitHub Copilot",
        "antigravity" => "Antigravity",
        "muse" => "Muse Code",
        _ => "Codex CLI",
    }
}

/// U+2060 WORD JOINER: drawn between a flag's dashes and its first letter, never copied.
pub(super) const FLAG_HOLD: char = '\u{2060}';

/// CommandText.tsx (0.837): a command that wraps at its spaces. A line may break after any hyphen, so a flag could be cut
/// from its dash (`powershell.exe" -` / `Command`); each flag's dashes (`(?<=^|\s)-+[^\s-]`) are held to its first letter
/// by a word joiner, and every other place a line could break stays. Returns the text to draw and the joiners' byte
/// ranges, which draw but are not copied: what a copy takes is the command exactly as sent.
pub(super) fn held_command(command: &str) -> (String, Vec<std::ops::Range<usize>>) {
    let chars: Vec<char> = command.chars().collect();
    let (mut shown, mut holds) = (String::with_capacity(command.len()), Vec::new());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '-' && (i == 0 || chars[i - 1].is_whitespace()) {
            let mut end = i;
            while end < chars.len() && chars[end] == '-' {
                end += 1;
            }
            shown.extend(&chars[i..end]);
            if end < chars.len() && !chars[end].is_whitespace() {
                let at = shown.len();
                shown.push(FLAG_HOLD);
                holds.push(at..shown.len());
            }
            i = end;
            continue;
        }
        shown.push(chars[i]);
        i += 1;
    }
    (shown, holds)
}

/// `prefix` then `command` held at its flags (`held_command`), in one text element whose joiners are not copied.
pub(super) fn command_text(prefix: &str, command: &str) -> El {
    let (shown, holds) = held_command(command);
    let mut line = text(format!("{prefix}{shown}"));
    for hold in holds {
        line = line.uncopied(prefix.len() + hold.start..prefix.len() + hold.end);
    }
    line
}

fn plain_action_for(card: &approval::Request) -> Option<locust_core::command_plain::PlainCommand> {
    (card.kind == approval::Kind::Command)
        .then(|| locust_core::command_plain::plain_command(&card.detail))
        .flatten()
}

pub(super) fn cards<'s>(s: &'s State, p: &'s Palette) -> impl Iterator<Item = El> + 's {
    active_approvals(s).map(move |card| render_card(s, card, p))
}

/// The single card is also mounted in paint fixtures.
#[cfg(test)]
pub(super) fn approval_card(s: &State, p: &Palette) -> El {
    cards(s, p).next().unwrap_or_else(|| col().w_full())
}

fn render_card(s: &State, card: &approval::Request, p: &Palette) -> El {
    let rule_hover = |effect| {
        // App.tsx:4122: the list of who owns each conversation, never the engine's own record of its turns.
        let owner = s.mission_owners.get(&card.mission_id).cloned();
        let name = owner.as_ref().and_then(|id| s.teammates.iter().find(|mate| &mate.id == id)).map(|mate| mate.name.as_str());
        approval::rule_title(card, owner, name, effect)
    };
    let form = s.approval_forms.get(&card.approval_id);
    let busy = s.approval_replies.contains_key(&card.approval_id);
    let denying = form.is_some_and(|form| form.denying);
    let empty_reason = TextEdit::default();
    let reason = form.map_or(&empty_reason, |form| &form.reason);
    let notice = form.and_then(|form| form.notice.as_ref());
    let l = crate::look::controls::Look::of(p);
    // `.lc-card__head` (ApprovalCard.tsx): the shield and the title in amber on the left; on the right which program is
    // asking, its mark then its name in the code face (`lc-rail__meta`), so a card says who asks at a glance.
    let amber = l.c("amber-text");
    let is_question = card.kind == approval::Kind::Question;
    // THE CARD SAYS WHO WANTS WHAT, IN PLAIN WORDS (REVIEW-ui-changes-2026-11-26.md change 5, Colin's yes 26 Nov).
    // Electron titles every card "Approval required — exact action" and repeats itself with "Action: Run a command"
    // (ApprovalCard.tsx:366, :387-434); here the title is the teammate and what it wants, the command right under it.
    let who = s.ledger.as_ref().map(|pane| pane.header.name.trim().to_owned()).filter(|name| !name.is_empty())
        .unwrap_or_else(|| runtime_display_name(&card.runtime).to_owned());
    let title = match card.kind {
        approval::Kind::Question => format!("{who} is asking you something"),
        approval::Kind::Command => format!("{who} wants to run a command"),
        approval::Kind::FileChange => format!("{who} wants to change files"),
        approval::Kind::Connector => format!("{who} wants to use a connector"),
    };
    let mut asker = row().key("approval-asker").gap(5.0).center_y().shrink();
    if let Some(mark) = crate::look::controls::agent_mark(&l, &card.runtime, 12.0, l.c("text-muted")) {
        asker = asker.child(mark.key(format!("approval-mark-{}", card.runtime)));
    }
    asker = asker.child(
        text(format!("{}{}", runtime_display_name(&card.runtime), if card.cwd.is_none() { " · this workspace" } else { "" }))
            .key("approval-runtime")
            .font(l.ty.mono.lh(l.ty.mono.size * type_::LEADING))
            .color(l.c("text-muted"))
            .shrink()
            .wrap_anywhere(),
    );
    let head = row()
        .key("approval-head")
        .w_full()
        .center_y()
        .gap(12.0)
        .py(8.0)
        .px(12.0)
        .child(
            row()
                .key("approval-title")
                .gap(6.0)
                .center_y()
                .grow(1.0)
                .shrink()
                .child(crate::look::controls::glyph(&l, &crate::look::icons::SHIELD, 13.0, Some(amber)).key("approval-shield"))
                .child(
                    text(title)
                        .key("approval-title-text")
                        .font(l.ty.control.lh(l.ty.control.size * type_::LEADING))
                        .color(amber)
                        .shrink()
                        .wrap(),
                ),
        )
        .child(asker);
    // `.lc-receipt`: what is asked, as a list of facts, each its label in a column of its own and its value beside it, the
    // values starting at one edge (`grid-template-columns: max-content minmax(0, 60ch)`). The labels are the interface's
    // face, sentence case, a weight up and a shade down (shell.css 0.862, which retired the spaced mono capitals); the
    // exact command and the folder are in the code face (`lc-mono`).
    let secondary = l.c("text-secondary");
    let value_face = type_::BODY;
    let words = |said: String, ink: rune::Color| text(said).font(value_face).color(ink).wrap_anywhere();
    let mut facts: Vec<(&'static str, String, El, String)> = Vec::new();
    let asked_by = s.ledger.as_ref().and_then(|pane| {
        approval::helper_asked_by(approval::tool_use_of(&card.approval_id).as_deref(), &pane.items, Some(pane.header.name.as_str()))
    });
    // A command's title already says what it is (change 5), so the command itself is the first row and no "Action" row
    // repeats the title; any other card keeps Electron's order (ApprovalCard.tsx:387–400: Asked by, Action, Exact).
    let command_first = card.kind == approval::Kind::Command && !card.detail.is_empty();
    if !command_first {
        if let Some(asked_by) = asked_by.clone() {
            facts.push(("Asked by", "approval-asked-by".into(), words(asked_by.clone(), secondary), asked_by));
        }
        facts.push(("Action", "approval-action".into(), words(card.summary.clone(), secondary), card.summary.clone()));
    }
    if !card.detail.is_empty() {
        // A command is drawn held at its flags (ApprovalCard.tsx `CommandText`); a connector call's detail as it is.
        let exact = if card.kind == approval::Kind::Command { command_text("", &card.detail) } else { text(card.detail.clone()) };
        facts.push((
            if card.kind == approval::Kind::Question { "Question" } else { "Exact" },
            "approval-exact".into(),
            exact.font(value_face.mono()).color(secondary).wrap_anywhere(),
            card.detail.clone(),
        ));
    }
    if command_first && let Some(asked_by) = asked_by {
        facts.push(("Asked by", "approval-asked-by".into(), words(asked_by.clone(), secondary), asked_by));
    }
    let careful = plain_action_for(card).is_some_and(|plain| plain.careful);
    if let Some(plain) = plain_action_for(card) {
        let ink = if plain.careful { amber } else { secondary };
        facts.push(("In short", "approval-plain".into(), words(plain.said.clone(), ink), plain.said));
    }
    if let Some(reach) = approval::command_reach_of(card) {
        facts.push(("Reaches", "approval-reach".into(), words(reach.said.clone(), amber), reach.said));
    }
    let place = card.cwd.clone().unwrap_or_else(|| "the project folder".into());
    facts.push(("Where", "approval-where".into(), text(place.clone()).font(value_face.mono()).color(secondary).wrap_anywhere(), place));
    // ApprovalCard.tsx:416–433 collects unknown command effects into one row and has no Reversible row for questions.
    // The two lines of "Effects: Unknown…" on every command are boilerplate a person learns to skip (change 5): they show
    // only for a command the card already calls careful. Known effects (what is sent, whether it can be undone) show.
    for (label, said) in approval::effect_lines(card)
        .into_iter()
        .filter(|(label, _)| !is_question || *label != "Reversible")
        .filter(|(label, _)| *label != "Effects" || careful)
    {
        let key = format!("approval-{}", label.to_lowercase().replace(' ', "-"));
        facts.push((label, key, words(said.clone(), secondary), said));
    }
    let label_face = type_::FACT_LABEL.lh(type_::FACT_LABEL.size * type_::LEADING);
    let label_column = facts.iter().map(|(label, ..)| rune::text::advance(label, label_face)).fold(0.0, f32::max);
    let value_cap = crate::look::controls::ch_width(value_face,60.0);
    // ApprovalCard.tsx:387 renders a dl. shell.css:2826–2845 keeps Chromium's block margins of 1em.
    let mut receipt = col().key("approval-receipt").w_full().my(value_face.size)
        .gap(l.t.px("space-3")).px(l.t.px("space-5")).pb(l.t.px("space-5"));
    for (label, key, value, said) in facts {
        receipt = receipt.child(
            row()
                .key(format!("approval-row-{}", key.trim_start_matches("approval-")))
                .label(format!("{label}: {said}"))
                .w_full()
                .gap(16.0)
                .child(text(label).key(format!("approval-label-{}", key.trim_start_matches("approval-"))).font(label_face).color(secondary).w(label_column).pt(2.0))
                .child(value.key(key).grow(1.0).shrink().max_w(value_cap)),
        );
    }
    let mut body = col().key("approval-body").w_full();
    // `.lc-card.is-pending.is-amber`: raised toward the reader on the pending fill, a translucent amber edge, a 3-point
    // amber ring and the pending shadow (shell.css).
    let shadows = l.t.shadows("shadow-pending");
    let (card_key, radius, fill, edge, glow) =
        (format!("approval-{}", card.approval_id), l.t.px("radius-card"), l.c("bg-pending"), l.c("amber-border"), l.c("amber-tint"));
    let finish = move |patch: El, body: El| -> El {
        let mut card_box = col()
            .key(card_key)
            .w_full()
            .radius(radius)
            .fill(fill)
            // The CSS border takes a point inside the card before the children's own insets (shell.css:1891–1895).
            .padding(1.0)
            .border(1.0, edge)
            .box_shadow(rune::Shadow { spread: 3.0, color: glow, ..rune::Shadow::default() })
            .role("group")
            .label("Approval required");
        for shadow in shadows {
            card_box = card_box.box_shadow(shadow);
        }
        card_box.child(head).child(receipt).child(patch).child(body)
    };
    let patch = if let Some(patch) = &card.patch {
        let who = runtime_display_name(&card.runtime);
        // shell.css:3945–3964; LineCounts.tsx:14–20: one divider, no inset box, no zero counts.
        let patch_caption = rune::TextStyle { size: crate::look::type_::APPROVAL_PATCH_CAPTION_PX, ..l.ty.mono }.lh(crate::look::type_::APPROVAL_PATCH_CAPTION_PX * type_::LEADING);
        let count_face = type_::SIDEBAR_MONO_CAPTION;
        let mut counts = row().key("approval-patch-counts").gap(l.t.px("space-4")).shrink();
        if patch.added > 0 {
            counts = counts.child(text(format!("+{}", patch.added)).font(count_face).color(l.c("diff-add-mark")));
        }
        if patch.removed > 0 {
            counts = counts.child(text(format!("−{}", patch.removed)).font(count_face).color(l.c("diff-del-mark")));
        }
        // The patch's 6px margin collapses with the receipt's larger 1em bottom margin.
        let mut patch_box = col().key("approval-patch").w_full().gap(l.t.px("space-2"))
            .child(row().key("approval-patch-rule").w_full().h(1.0).fill(l.c("border-hairline")))
            .child(
                row().key("approval-patch-head").w_full().px(l.t.px("space-5")).pt(2.0).gap(l.t.px("space-4")).center_y()
                    .child(text(format!("The change, as {who} would apply it"))
                        .font(patch_caption).color(l.c("text-muted")).grow(1.0).shrink().wrap())
                    .child(counts),
            );
        let files = locust_core::changes::parse(&patch.text);
        if files.is_empty() {
            // ApprovalCard.tsx:449–450 uses .lc-settings__note here (shell.css:12872–12876).
            patch_box = patch_box.child(
                text("Codex sent a change this build could not read as a diff.")
                    .key("approval-unreadable-patch")
                    .font(type_::BODY)
                    .color(l.c("text-secondary"))
                    .my(type_::BODY.size)
                    .w_full()
                    .wrap(),
            );
        } else {
            for file in files {
                // ApprovalCard.tsx:455–458, shell.css:2127–2141, 2233–2244, 2332–2337.
                patch_box = patch_box.child(
                    row().key(format!("approval-patch-file/{}", file.path)).w_full().center_y()
                        .gap(l.t.px("space-5")).px(l.t.px("space-5")).py(l.t.px("space-4"))
                        .child(crate::look::controls::glyph(&l, &crate::look::icons::FILE, 14.0, Some(l.c("text-muted"))))
                        .child(text(file.path.clone()).font(count_face).color(l.c("text-secondary"))
                            .min_w(0.0).shrink().truncate())
                        .child(text(file.status.to_string())
                            .font(rune::TextStyle { size: crate::look::type_::APPROVAL_PATCH_LANGUAGE_PX, ..l.ty.mono }.tracking(crate::look::type_::APPROVAL_PATCH_LANGUAGE_PX * 0.14))
                            .color(l.c("text-muted"))),
                );
                // DiffView.tsx draws the change (diff_view.rs): the first two hunks, the unchanged lines folded, what
                // changed within a line marked, and a closing statement of completeness.
                let reported = if patch.truncated { (patch.added, patch.removed) } else { file.counts() };
                let copy = file.after().map(|after| crate::reply_actions::copy_button(s.copy_feedback.as_ref(), after, p));
                patch_box = patch_box.child(crate::diff_view::diff_view(
                    s,
                    crate::diff_view::Place::of("approval", &file),
                    &file,
                    patch.truncated,
                    Some(reported),
                    (None, false),
                    copy,
                    p,
                ));
            }
        }
        patch_box
    } else {
        col()
    };
    // A question is answered, never approved: its choices take the buttons' place.
    if card.kind == approval::Kind::Question && !card.questions.is_empty() {
        body = body.px(12.0).pb(12.0).gap(8.0).child(crate::question_card::questions(s, card, p));
        if let Some(notice) = notice {
            body = body.child(text(notice.clone()).font(type_::LABEL).color(p.amber).w_full().wrap());
        }
        return finish(patch, body);
    }
    if !denying {
        body = body.child(
            row()
                .key("approval-actions")
                .w_full()
                .gap(l.t.px("space-4"))
                .flex_wrap()
                .px(l.t.px("space-5"))
                .pb(l.t.px("space-4"))
                .child(
                    crate::look::controls::primary_button(&l, "Allow once", busy)
                        .opacity(if busy { 0.5 } else { 1.0 }).key("approve-once")
                        .on_press(approval_press(card, |s, id| decide(s, id, approval::Decision::ApproveOnce))),
                )
                .children((!approval::asks_every_time(card)).then(|| {
                    crate::look::controls::ghost_button(&l, "Always allow this session")
                        .key("approve-always").disabled(busy).opacity(if busy { 0.5 } else { 1.0 })
                        .on_press(approval_press(card, |s, id| decide(s, id, approval::Decision::ApproveAlways)))
                }))
                .children(approval::can_save_allow_rule(card).then(|| {
                    let mut button = crate::look::controls::ghost_button(&l, "Allow this command from now on")
                        .key("dont-ask-again").disabled(busy).opacity(if busy { 0.5 } else { 1.0 });
                    if let Some(title) = rule_hover(crate::approval_rules::RuleEffect::Allow) {
                        button = button.help(title);
                    }
                    button.on_press(approval_press(card, |s, id| {
                            save_approval_rule(s, id, crate::approval_rules::RuleEffect::Allow)
                        }))
                }))
                .child(
                    crate::look::controls::deny_button(&l, "Deny…")
                        .key("deny").disabled(busy).opacity(if busy { 0.5 } else { 1.0 })
                        .on_press(approval_press(card, |s, id| {
                            let form = s.approval_forms.entry(id.to_owned()).or_default();
                            form.denying = true;
                            form.reason = TextEdit::default().max_utf16(APPROVAL_REASON_LIMIT);
                            form.reason.focused = true;
                        })),
                ),
        );
    }
    if denying {
        let edit_id = card.approval_id.clone();
        let submit = approval_press(card, |s, id| decide(s, id, approval::Decision::Deny));
        let cancel = approval_press(card, close_denial);
        // shell.css:10821–10830,15223–15246: a 34px field with a 260px basis beside the actions, wrapping if needed.
        // The browser centers the single line inside the border box, leaving 11px to the inner edge.
        let reason_face = l.ty.control.lh(l.ty.control.size * type_::LEADING);
        let reason_inset = (APPROVAL_REASON_HEIGHT - reason_face.line_height - 2.0) / 2.0;
        body = body.child(
            row().key("approval-denial").w_full().flex_wrap().center_y()
                .gap(l.t.px("space-4")).px(l.t.px("space-5")).pb(l.t.px("space-4"))
                .child(
                    text_input(reason, reason_face)
                        .key("approval-reason")
                        .label("Why you are denying it")
                        .single_line()
                        .placeholder("Why? Optional. The teammate reads it and can change course.", p.muted)
                        .color(l.c("text-primary"))
                        .fill(l.c("bg-raised"))
                        .border(1.0, l.c("border-card")).border_layout()
                        .radius(l.t.px("radius-button"))
                        .px(11.0).py(reason_inset)
                        .focus_within_ring(1.0, 0.0, l.c("focus-edge"))
                        .focus_within_glow(3.0, l.c("focus-glow"))
                        .w(260.0)
                        .min_w(0.0)
                        .grow(1.0)
                        .shrink()
                        .h(APPROVAL_REASON_HEIGHT)
                        .on_edit(move |s: &mut State| &mut s.approval_forms.entry(edit_id.clone()).or_default().reason)
                        .on_submit(move |s: &mut State, _: &mut Tx| submit(s))
                        .on_input_key(move |s: &mut State, event: &KeyEvent, _: &mut Tx| {
                            if event.key == Key::Escape {
                                cancel(s);
                                true
                            } else {
                                false
                            }
                        }),
                )
                .child(
                    crate::look::controls::deny_button(
                        &l,
                        if reason.text.trim().is_empty() { "Deny" } else { "Deny and say why" },
                    )
                    .key("approval-confirm-denial").disabled(busy).opacity(if busy { 0.5 } else { 1.0 })
                    .on_press(approval_press(card, |s, id| decide(s, id, approval::Decision::Deny))),
                )
                .child(
                    if approval::can_save_allow_rule(card)
                    {
                        let mut button = crate::look::controls::deny_button(&l, "Never allow this (saves a rule)")
                            .key("approval-save-deny").disabled(busy).opacity(if busy { 0.5 } else { 1.0 });
                        if let Some(title) = rule_hover(crate::approval_rules::RuleEffect::Deny) {
                            button = button.help(title);
                        }
                        button.on_press(approval_press(card, |s, id| {
                                save_approval_rule(s, id, crate::approval_rules::RuleEffect::Deny)
                            }))
                    } else {
                        col()
                    },
                )
                .child(
                    crate::look::controls::ghost_button(&l, "Back")
                        .key("approval-denial-back").disabled(busy).opacity(if busy { 0.5 } else { 1.0 })
                        .on_press(approval_press(card, close_denial)),
                ),
        );
    }
    body = body.child(approval_note(approval::card_note(card), "approval-note", l.c("text-muted"), &l));
    if let Some(notice) = notice {
        body = body.child(approval_note(notice.clone(), "approval-notice", l.c("text-muted"), &l).role("status"));
    }
    finish(patch, body)
}

fn close_denial(s: &mut State, id: &str) {
    if let Some(form) = s.approval_forms.get_mut(id) {
        form.denying = false;
        form.reason.clear();
        form.reason.focused = false;
    }
}

/// ApprovalCard.tsx:559–580; shell.css:15317–15323: text-description, 0 12px 12px insets
/// and pretty line breaking for both the scope sentence and the status receipt.
fn approval_note(words: String, key: &'static str, ink: rune::Color, l: &crate::look::controls::Look) -> El {
    col().w_full().px(l.t.px("space-5")).pb(l.t.px("space-5"))
        .child(text(words).key(key).font(type_::BODY).color(ink).w_full().pretty_lines())

}

#[cfg(test)]
mod tests {
    use super::*;
    use locust_core::approval_patch::ToolPatch;
    use rune::{Env, Runtime};

    fn request(runtime: &str) -> approval::Request {
        approval::Request {
            approval_id: "ap_1".into(),
            mission_id: "mission_1".into(),
            runtime: runtime.into(),
            kind: approval::Kind::FileChange,
            summary: "Edit approval.txt".into(),
            detail: "approval.txt".into(),
            cwd: None,
            requested_at: "2026-09-27T10:00:00.000Z".into(),
            always_covers: None,
            always_key: None,
            data_sent_says: None,
            reversible_says: None,
            patch: Some(ToolPatch {
                text: "--- a/approval.txt\n+++ b/approval.txt\n@@ -1 +1 @@\n-draft\n+keep\n"
                    .into(),
                added: 1,
                removed: 1,
                truncated: false,
            }),
            skippable: false, answer_in: None, claude_input: None,
            questions: Vec::new(),
        }
    }

    fn card_text(runtime: &str) -> String {
        let mut s = State::default();
        s.pending_approvals = vec![request(runtime)];
        let mut rt = Runtime::new(
            s,
            |s, _| approval_card(s, &Palette::new(true)),
            (600.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.elements()
            .into_iter()
            .filter_map(|e| e.text)
            .collect::<Vec<_>>()
            .join("\n")
    }

    // case: is headed by the runtime asking, not by Codex
    #[test]
    fn is_headed_by_the_runtime_asking_not_by_codex() {
        let opencode = card_text("opencode");
        assert!(opencode.contains("The change, as OpenCode would apply it"), "{opencode}");
        assert!(!opencode.contains("as Codex"), "{opencode}");
        let claude = card_text("claude");
        assert!(claude.contains("The change, as Claude Code would apply it"), "{claude}");
    }

    // case: an approval card says which program is asking with its mark
    #[test]
    fn an_approval_card_says_which_program_is_asking_with_its_mark() {
        let mut s = State::default();
        s.pending_approvals = vec![request("copilot")];
        let mut rt = Runtime::new(s, |s, _| approval_card(s, &Palette::new(true)), (600.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let elements = rt.elements();
        assert!(runtime_display_name("copilot").contains("Copilot"));
        let mark = elements.iter().position(|e| e.key.as_deref() == Some("approval-mark-copilot")).expect("the mark");
        let name = elements.iter().position(|e| e.key.as_deref() == Some("approval-runtime") && e.text.as_deref().is_some_and(|t| t.starts_with(&runtime_display_name("copilot")))).expect("the name");
        assert!(mark < name, "the mark, then its name");
    }

    #[test]
    fn job231_approval_buttons_keep_their_own_half_opacity_while_the_answer_waits(){
        let mut s=State::default();
        s.pending_approvals=vec![request("codex")];
        s.approval_replies.insert("ap_1".into(),Default::default());
        let mut rt=Box::new(Runtime::new(s,|s,_|approval_card(s,&Palette::new(true)),(800.0,900.0),Env::new(true,1.0)));
        rt.frame(0.016);rt.settle_all();rt.frame(0.016);
        for key in ["approve-once","approve-always","deny"] {
            let b=rt.elements().into_iter().find(|e|e.key.as_deref()==Some(key)).unwrap();
            assert!((b.opacity-0.5).abs()<0.001,"{key}: {}",b.opacity);
            assert!(!b.focusable);
            if key=="approve-once"{assert_eq!(b.border_width,1.0);}
        }
        rt.update(|s,_|s.approval_forms.entry("ap_1".into()).or_default().denying=true);
        rt.settle_all();rt.frame(0.016);
        for key in ["approval-confirm-denial","approval-denial-back"] {
            let b=rt.elements().into_iter().find(|e|e.key.as_deref()==Some(key)).unwrap();
            assert!((b.opacity-0.5).abs()<0.001,"{key}: {}",b.opacity);assert!(!b.focusable);
        }
    }

    // case: still says Codex for a request recorded before runtimes were named on it
    #[test]
    fn still_says_codex_for_a_request_recorded_before_runtimes_were_named_on_it() {
        let recorded = card_text("");
        assert!(recorded.contains("The change, as Codex CLI would apply it"), "{recorded}");
    }
}

#[cfg(test)]
#[path = "commands_card_tests.rs"]
mod commands_card_tests;

#[cfg(test)]
#[path = "approval_shape_tests.rs"]
mod approval_shape_tests;

#[cfg(test)]
#[path = "command_wraps_tests.rs"]
mod command_wraps_tests;

#[cfg(test)]
#[path = "approval_active_thread_tests.rs"]
mod approval_active_thread_tests;

#[cfg(test)]
#[path = "approval_secret_rule_tests.rs"]
mod approval_secret_rule_tests;

#[cfg(test)]
#[path = "approval_port_tests.rs"]
mod approval_port_tests;
