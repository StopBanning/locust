use super::*;
use std::path::{Path, PathBuf};

/// `.lc-steps__line`: a quiet line that opens what it names, its words in the reading face and the arrow after them.
/// `.lc-steps__line { padding: 2px 0 }` (shell.css:2018): a step line's padding, static or a button.
pub(super) const STEP_LINE_PAD_Y: f32 = 2.0;

/// Room `opens_inside` leaves past a disclosure's edges for what it draws just outside them at rest: Rune's keyboard
/// focus ring is 3 pt outside its row (`default_focus_ring`), and a ring set by hand 2 pt out and 2 wide.
const OPENING_CLIP_ROOM: f32 = 4.0;

/// A disclosure that opens and shuts inside its own drawn rect (Big Brother, 6 Dec, M5). Its rows land in their places
/// at once while its height, and the row under it, glide there; clipped to the height it has reached, the opened rows
/// push the row below instead of drawing across it. The clip is the disclosure's box let out by `OPENING_CLIP_ROOM` on
/// every side (padding, taken back by as much negative margin, so nothing moves), so a focus ring keeps its room.
/// Electron's `.lc-steps` opens in one frame, with no height to clip; the glide is Rune's.
fn opens_inside(key: &str, e: El) -> El {
    col()
        .key(format!("opens-inside/{key}"))
        .self_stretch()
        .padding(OPENING_CLIP_ROOM)
        .mx(-OPENING_CLIP_ROOM)
        .my(-OPENING_CLIP_ROOM)
        .clip_rounded(crate::look::shape::ACTIVITY_DRAWERS_OPENING_CLIP)
        .child(e)
}

pub(super) fn disclosure(key: String, label: String, open: bool, p: &Palette) -> El {
    let words = step_words(&key, label.clone(), None, p).truncate();
    steps_disclosure(key, label, words, Vec::new(), open, p)
}

/// `.lc-steps__line`'s gap, `var(--lc-space-3)`: between the words, each outcome, and the arrow.
pub(super) const STEP_LINE_GAP: f32 = 6.0;

/// The closed group is prose, not a control-height label, and reads beside the reply's own words, so it is set by them.
fn step_line_font(l: &crate::look::controls::Look) -> rune::TextStyle {
    let line = crate::look::type_::STEP_LINE;
    rune::TextStyle { size: line.size, ..l.ty.control }.lh(line.line_px())
}

/// A step line's outcomes after its words (ActivityCard.tsx `shownTrace.slice(1)` as `.lc-steps__extra`): each in the
/// line's own type, never giving way (`flex: none`), led by a muted "·" `--lc-space-3` before it (`::before`), amber
/// when it says something went wrong (`.lc-steps__extra.is-amber`), else the line's muted ink.
fn step_extras(key: &str, rest: &[&locust_core::steps_line::Segment], l: &crate::look::controls::Look) -> Vec<El> {
    rest.iter()
        .map(|seg| {
            // A quiet outcome inherits the line's ink, so brightens with it under the pointer; the dot keeps its own.
            let said = text(seg.text.clone()).font(step_line_font(l));
            let said = if seg.amber { said.color(l.c("amber-text")) } else { said.color(l.c("text-muted")).group_color(l.c("text-secondary")) };
            row()
                .key(format!("fold-extra/{key}/{}", seg.key))
                .center_y()
                .gap(STEP_LINE_GAP)
                .child(text("\u{b7}").font(step_line_font(l)).color(l.c("text-muted")))
                .child(said)
        })
        .collect()
}

/// LineCounts.tsx:11–19 emits a separating whitespace text node. It
/// collapses inside the steps and activity flex wrappers: shell.css:2073–2077
/// gives steps space-3, and :1978–1982 gives the finished activity space-4.
fn folded_line_counts(added: usize, removed: usize, gap: f32, p: &Palette) -> El {
    let mark = |n, plus| text(if plus {
        locust_core::changes::line_counts(n, 0)
    } else {
        locust_core::changes::line_counts(0, n)
    }).font(type_::SIDEBAR_MONO_CAPTION.lh(type_::SIDEBAR_MONO_CAPTION.size * type_::LEADING))
        .color(super::changes_panel::line_count_ink(p, plus));
    row()
        .gap(gap)
        .children((added > 0).then(|| mark(added, true)))
        .children((removed > 0).then(|| mark(removed, false)))
}

fn step_words(key: &str, text: String, amber: Option<rune::Color>, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let words = rune::text(text).key(format!("fold-words/{key}")).font(step_line_font(&l)).color(amber.unwrap_or(l.c("text-muted")));
    // Amber words keep their ink under the pointer (`.lc-steps__text.is-amber`).
    if amber.is_some() { words } else { words.group_color(l.c("text-secondary")) }
}

/// The folded step line with its outcomes: the words (amber when the line itself says what failed,
/// `.lc-steps__text.is-amber`), the outcomes, then the arrow.
fn steps_disclosure(key: String, label: String, words: El, extras: Vec<El>, open: bool, p: &Palette) -> El {
    // ActivityCard.tsx's folded line (`.lc-steps__line`): the words, then the arrow after them, the line only as wide
    // as what it says, muted, and brighter under the pointer (`:hover { color: var(--lc-text-secondary) }`). The arrow
    // led the words here, so a row read as a tree, and nothing changed under the pointer (REVIEW-visual finding 10).
    // Its parts' keys lead with the part, so nothing reading the row's own key as a prefix takes them for more rows.
    let l = crate::look::controls::Look::of(p);
    let chevron = if open { &crate::look::icons::CHEVRON_DOWN } else { &crate::look::icons::CHEVRON_RIGHT };
    let lit = l.c("text-secondary");
    row()
        .key(format!("fold/{key}"))
        .self_start()
        .center_y()
        .gap(STEP_LINE_GAP)
        .py(STEP_LINE_PAD_Y)
        .hover_group()
        .child(words)
        .children(extras)
        .child(crate::look::controls::glyph(&l, chevron, 12.0, Some(l.c("text-muted"))).key(format!("fold-arrow/{key}")).group_color(lit))
        .role("button")
        .label(label)
        .expanded(open)
        .on_press(move |s: &mut State| {
            s.activity_open.insert(key.clone(), !open);
        })
}

/// Verbose (⌘O, transcriptView.ts): every step group and every row in it starts open, unless the person opened or
/// closed it themselves (ActivityCard `isOpen`: a toggle wins, then verbose).
pub(super) fn verbose(s: &State) -> bool {
    s.settings_panel.settings.verbose()
}

pub(super) fn tool_result(
    status: ledger::Status,
    d: &ledger::ToolDetail,
    finished: bool,
) -> String {
    let finished = finished || d.finished;
    if status == ledger::Status::Running {
        return (if finished {
            "did not report"
        } else if d.helper {
            "working on it"
        } else {
            "running"
        })
        .into();
    }
    if matches!(d.runtime_status.as_str(), "declined" | "refused") {
        return d.runtime_status.clone();
    }
    if status == ledger::Status::Failed {
        return if !d.helper
            && let Some(code) = d.exit_code
        {
            format!("failed · exit {code}")
        } else {
            "failed".into()
        };
    }
    if d.background {
        return match d.background_ended.as_str() {
            "completed" => {
                if d.helper {
                    "reported back"
                } else {
                    "done"
                }
            }
            "failed" => "failed",
            "stopped" => "stopped",
            "stopped-with-run" => {
                if d.helper {
                    "stopped when the run ended"
                } else {
                    "stopped"
                }
            }
            "ended" => "ended",
            _ => {
                if finished {
                    "did not report"
                } else if d.helper {
                    "working in the background"
                } else {
                    "running"
                }
            }
        }
        .into();
    }
    if d.helper {
        "reported back".into()
    } else if let Some(code) = d.exit_code {
        format!("exit {code}")
    } else {
        "done".into()
    }
}

/// `shellResultClass`: the colour of a command's verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ShellBadge {
    Ok,
    Failed,
    Running,
    Stalled,
}

pub(super) fn shell_badge(status: ledger::Status, d: &ledger::ToolDetail, finished: bool) -> ShellBadge {
    let finished = finished || d.finished;
    if status == ledger::Status::Running {
        return if finished { ShellBadge::Stalled } else { ShellBadge::Running };
    }
    if matches!(d.runtime_status.as_str(), "declined" | "refused") {
        return ShellBadge::Stalled;
    }
    if status == ledger::Status::Failed {
        return ShellBadge::Failed;
    }
    if d.background {
        return match d.background_ended.as_str() {
            "completed" => ShellBadge::Ok,
            "failed" => ShellBadge::Failed,
            "" => if finished { ShellBadge::Stalled } else { ShellBadge::Running },
            _ => ShellBadge::Stalled,
        };
    }
    ShellBadge::Ok
}

const SURELY_FITS_A_ROW: usize = 60;

/// The command is behind the fold, not on the row: the row led with a description, or the command runs past its
/// first line (the row draws one line) or past what a row fits. Electron leaves such a command out of the fold too.
pub(super) fn shell_command_folded(summary: &str, arguments: &str) -> bool {
    if arguments.trim().is_empty() { return false; }
    let command = locust_core::shell_words::displayed_command(arguments);
    // A row fits about 90 characters and takes the middle out of a longer command; what surely fits is the foot's limit.
    if command.lines().count() > 1 || command.chars().count() > SURELY_FITS_A_ROW { return true; }
    if summary.is_empty() { return false; }
    let one_line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let summary = one_line(&locust_core::shell_words::displayed_command(summary));
    let command = one_line(&command);
    summary != command
}

/// `.lc-filerow.is-shell`: the command first, then its verdict in a green, red, amber or quiet badge, then the
/// quiet words after it ("no output", the time it took). A chevron only when something is behind it (`is-static`).
fn shell_heading(key: String, label: String, result: &str, badge: ShellBadge, badges: Vec<El>, took: Option<String>, badge_help: Option<&str>, command_help: Option<String>, background: Option<&'static str>, in_steps: bool, expandable: bool, open: bool, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let marker = format!(" · {result}");
    let (title, rest) = match label.rfind(&marker) {
        Some(at) => (label[..at].to_owned(), label[at + marker.len()..].trim_start_matches(" · ").to_owned()),
        None => (label.clone(), String::new()),
    };
    let (fg, bg) = match badge {
        ShellBadge::Ok => (l.c("green-text"), l.c("green-tint")),
        ShellBadge::Failed => (l.c("red"), l.c("red-tint")),
        ShellBadge::Stalled => (l.c("amber-text"), l.c("amber-tint")),
        ShellBadge::Running => (l.c("text-muted"), l.c("bg-raised-2")),
    };
    // ActivityCard.tsx:771–818 and shell.css:2127–2140,2229–2242:
    // keep the terminal glyph, the command, and its verdict together. Only
    // a duration has margin-left:auto (shell.css:2380–2387).
    let gap = l.t.px("space-5");
    let mono = l.ty.mono.lh(l.ty.mono.size * 1.5);
    let mut title = text(title).key(format!("{key}/command")).font(mono).color(l.c("text-secondary"))
        .shrink().min_w(0.0).truncate_middle();
    if let Some(command) = command_help { title = title.help(command); }
    let mark = crate::look::controls::glyph(&l, &crate::look::icons::TERMINAL, 14.0, Some(l.c("violet")))
        .key(format!("{key}/command-terminal")).shrink_weight(0.0);
    let mut badge = el().key(format!("{key}/badge")).px(l.t.px("space-2")).py(1.0)
        .radius(l.t.px("radius-control")).fill(bg)
        .shrink_weight(0.0).child(text(result.to_owned()).font(mono).color(fg));
    if let Some(help) = badge_help { badge = badge.help(help); }
    let mut details = row().key(format!("{key}/details")).center_y().gap(gap)
        .shrink_weight(0.0).children(badges).child(badge);
    let suffix = if let Some(took) = took.as_deref() {
        rest.strip_suffix(took).unwrap_or(&rest).trim_end_matches(" · ")
    } else { &rest };
    // BackgroundBadge (ActivityCard.tsx:1312–1327) is a fact,
    // separate from the verdict; only the exact recorded suffix is a badge.
    let mut suffix=suffix.to_owned();
    if let Some(fact)=background {
        let mut mark=el().key(format!("{key}/background")).radius(l.t.px("radius-control"))
            .px(l.t.px("space-2")).py(1.0).shrink_weight(0.0)
            .child(text(fact).font(type_::COMMAND_NOTE.mono().lh(type_::COMMAND_NOTE.size*1.5)).color(l.c("text-muted")));
        if fact=="when the run ended" {
            if let Some(help)=badge_help{mark=mark.help(help);}
        }
        details=details.child(mark);
        // The established label may contain a progress sentence before
        // the fact, and "no output" after it. Remove just the last
        // exact fact that tool_row_label appended, retaining both.
        let mut parts:Vec<_>=suffix.split(" · ").collect();
        if let Some(at)=parts.iter().rposition(|part|*part==fact){parts.remove(at);}
        suffix=parts.join(" · ");
    }
    if !suffix.is_empty() {
        details = details.child(text(suffix.to_owned()).font(mono).color(l.c("text-muted")).shrink_weight(0.0));
    }
    // Inside the step's opened list its later rule wins (shell.css:2105–2108).
    let inset = if in_steps { l.t.px("space-4") } else { gap };
    let mut line = row().w_full().gap(gap).py(l.t.px("space-4")).px(inset).center_y()
        .label(label).child(mark).child(title).child(details);
    if let Some(took) = took {
        // Grow the elapsed-time element's parent, not the already complete title;
        // justify_end provides the auto margin without adding another gap.
        let size = l.t.px("text-mono-label");
        let timing = rune::TextStyle { size, line_height: size * type_::LEADING, ..l.ty.mono };
        line = line.child(row().grow(1.0).justify_end().child(
            text(took).font(timing).color(l.c("text-muted")).key(format!("{key}/took"))
        ));
    }
    if expandable {
        let chevron = if open { &crate::look::icons::CHEVRON_DOWN } else { &crate::look::icons::CHEVRON_RIGHT };
        line = line.child(crate::look::controls::glyph(&l, chevron, 12.0, Some(l.c("text-muted")))
            .key(format!("arrow/{key}")).shrink_weight(0.0));
        line.key(key.clone()).role("button").expanded(open).focusable(true).hover(l.c("hover-surface"))
            .focus_ring(STEP_FOCUS_WIDTH, STEP_FOCUS_OFFSET, l.c("focus-ring"))
            .on_press(move |s: &mut State| {
                s.activity_open.insert(key.clone(), !open);
            })
    } else {
        line.key(key)
    }
}

/// ActivityCard.tsx ReachBadge (0.578): a command that acted on programs this run did not start says so on its row, in
/// a few words, the whole sentence on hover. In Auto no card is asked, so the row is the only place left to say that
/// `taskkill //F //IM python.exe` stopped every Python on the computer. Not on a refused or declined command: it never
/// ran.
fn reach_badge(s: &State, key: &str, d: &ledger::ToolDetail, p: &Palette) -> Option<El> {
    if matches!(d.runtime_status.as_str(), "declined" | "refused") {
        return None;
    }
    let reach = locust_core::command_reach::command_reach(Some(&d.arguments))?;
    let l = crate::look::controls::Look::of(p);
    let badge_key = format!("{key}/reach/{}", reach.kind.as_str());
    let badge = el()
        .key(badge_key.clone())
        .label(reach.said.clone())
        .px(4.0).py(1.0)
        .radius(l.t.px("radius-control"))
        .box_shadow(rune::Shadow{spread:1.0,inset:true,color:l.c("amber-tint"),..Default::default()})
        .child(text(reach.short.clone()).font(type_::COMMAND_NOTE.mono().lh(type_::COMMAND_NOTE.size*1.5)).color(l.c("amber-text")));
    Some(super::hover::tip(s, &l, &badge_key, &reach.said, badge))
}

/// Codex's Windows sandbox never started this command (0.736, core `codex_failure`): the row says so in a few words,
/// the whole sentence on hover, where it said only "failed" (ActivityCard.tsx `SandboxBadge`).
fn sandbox_never_started(status: ledger::Status, d: &ledger::ToolDetail) -> bool {
    status == ledger::Status::Failed && locust_core::codex_failure::sandbox_did_not_start(Some(&d.output))
}

fn sandbox_badge(s: &State, key: &str, status: ledger::Status, d: &ledger::ToolDetail, p: &Palette) -> Option<El> {
    if !sandbox_never_started(status, d) {
        return None;
    }
    let l = crate::look::controls::Look::of(p);
    let said = locust_core::codex_failure::SANDBOX_DID_NOT_START;
    let badge_key = format!("{key}/sandbox");
    let badge = el()
        .key(badge_key.clone())
        .label(said)
        .px(l.t.px("space-2")).py(1.0)
        .radius(l.t.px("radius-control"))
        .box_shadow(rune::Shadow { spread: 1.0, inset: true, color: l.c("amber-tint"), ..Default::default() })
        .child(text("sandbox did not start").font(type_::COMMAND_NOTE.mono().lh(type_::COMMAND_NOTE.size * 1.5)).color(l.c("amber-text")));
    Some(super::hover::tip(s, &l, &badge_key, said, badge))
}

pub(super) fn is_shell_tool(name: &str) -> bool {
    locust_core::command_outcomes::is_shell(name)
}

/// Real activity events distinguish commands by their typed detail. Keep
/// the name-only fallback for old synthetic tool rows.
fn step_shell(name:&str,d:&ledger::ToolDetail)->bool {
    d.recorded_step.as_ref().map_or_else(||is_shell_tool(name),|r|r.kind==locust_core::steps_line::Kind::Shell)
}

pub(super) fn thought_headline(text: &str) -> Option<&str> {
    locust_core::thread_words::split_thought_headline(text).map(|(headline, _)| headline)
}

pub(super) fn without_headline(text: &str) -> &str {
    locust_core::thread_words::split_thought_headline(text).map_or(text, |(_, body)| body)
}

pub(super) fn tool_row_label(
    name: &str,
    status: ledger::Status,
    summary: &str,
    d: &ledger::ToolDetail,
    finished: bool,
) -> String {
    let result = tool_result(status, d, finished);
    // ActivityCard's tool and file rows say a live call is "still running"; a command's own badge says "running".
    let shell_like = step_shell(name,d) || matches!(name.to_lowercase().as_str(), "bash" | "shell" | "exec_command" | "commandexecution" | "run_command" | "manage_task");
    let result = if result == "running" && !d.helper && !shell_like { "still running".to_owned() } else { result };
    // A connector call names the server as its tool and the tool as its name (mcpToolParts).
    let mcp = locust_core::mcp_names::mcp_tool_parts(name);
    let title = if summary.trim().is_empty() && let Some(parts) = &mcp {
        parts.tool.clone()
    } else {
        locust_core::tool_fold::shown_name_with_target(name, summary, &d.arguments, &d.display_target)
    };
    let title = title.as_str();
    // A shell row names what ran, with the host and its quoting stripped (shellCommandText, withoutShellWrapper).
    let shell_title;
    let title = if step_shell(name,d) {
        let command = locust_core::shell_words::displayed_command(title);
        shell_title = command.lines().next().unwrap_or("").trim().to_owned();
        shell_title.as_str()
    } else {
        title
    };
    let title = if d.helper {
        let generic = locust_core::tool_fold::shown_name(name, "", "");
        locust_core::activity_entries::helper_description(name, if title == generic { "" } else { title })
    } else { title };
    // A tool the app has words for reads as what it did (activityEntries' `toolWords(..).did`, 0.610): Codex's image
    // tool was the row "imageGeneration done".
    let known = (!d.helper).then(|| locust_core::steps_line::tool_did(name, 1)).flatten().map(|did| {
        let mut chars = did.chars();
        chars.next().map(|first| first.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default()
    });
    let title = known.as_deref().unwrap_or(title);
    let mut label = if d.helper {
        let mut row = format!(
            "{title} · {}subagent",
            if d.helper_type.is_empty() {
                String::new()
            } else {
                format!("{} ", d.helper_type)
            }
        );
        if !d.children.is_empty() {
            row.push_str(&format!(
                " · {} {}",
                d.children.len(),
                if d.children.len() == 1 {
                    "call"
                } else {
                    "calls"
                }
            ));
        }
        row.push_str(&format!(" · {result}"));
        row
    } else {
        let tool_word = if let Some(parts) = &mcp {
            parts.server.as_str()
        } else if locust_core::mcp_names::is_bare_connector_tool(name) {
            "a connector"
        } else if matches!(name.to_lowercase().as_str(), "bash" | "shell" | "exec_command" | "commandexecution" | "run_command" | "manage_task") {
            // A shell row already says what ran; a word beside it would only repeat it.
            ""
        } else {
            let word = locust_core::activity_entries::file_tool_word(name);
            if word == name && !matches!(word, "Read" | "Write" | "Edit" | "Grep" | "Glob" | "WebSearch" | "WebFetch" | "Image") {
                ""
            } else {
                word
            }
        };
        if tool_word.is_empty() || locust_core::activity_entries::tool_name(name, title).is_none() {
            format!("{title} · {result}")
        } else {
            format!("{title} · {tool_word} · {result}")
        }
    };
    if d.helper
        && status == ledger::Status::Done
        && !d.output.trim().is_empty()
        && result == "reported back"
    {
        // The summary as words, on one line (ActivityCard `helperResult` -> `plainSummary`, 0.625): no Markdown marks.
        label.push_str(&format!(
            " · {}",
            locust_core::thread_words::plain_summary(&d.output).chars().take(160).collect::<String>()
        ));
    }
    if result == "working in the background" && !d.progress.is_empty() {
        label.push_str(&format!(" · {}", d.progress));
    }
    // BackgroundBadge is shell-only (ActivityCard.tsx:1298); helpers already say it in tool_result.
    if d.background && !d.helper {
        label.push_str(if d.background_ended == "stopped-with-run" {
            " · when the run ended"
        } else {
            " · in the background"
        });
    }
    if step_shell(name,d)
        && d.output_reported
        && d.output.trim().is_empty()
        && status != ledger::Status::Running
    {
        label.push_str(" · no output");
    }
    if step_shell(name,d) && let Some(took) = command_took(status, d) {
        label.push_str(&format!(" · {took}"));
    }
    label
}

/// ActivityCard.tsx:767,815: a quiet duration on a finished command.
fn command_took(status: ledger::Status, d: &ledger::ToolDetail) -> Option<String> {
    let refused = matches!(d.runtime_status.as_str(), "declined" | "refused");
    (!d.background && !refused && status != ledger::Status::Running)
        .then(|| d.duration_ms.filter(|ms| *ms >= 1000).map(ledger::duration_text)).flatten()
}

pub(super) fn activity_drawer_key(scope: &str, item: &ledger::Item) -> String {
    match item {
        ledger::Item::Plan { id, .. } => format!("{scope}/plan/{id}"),
        ledger::Item::Thought { id, .. } => format!("{scope}/{id}"),
        ledger::Item::Tool { detail, .. } => format!("{scope}/{}", detail.id),
        _ => format!("{scope}/item"),
    }
}

/// A plan with no run behind it is the teammate's answer, not a card (ThreadItems.tsx `PlanSteps` with no outcomes): an
/// ordered list beside the face, numbered rather than given states, with no PLAN label and no counter. Past nine steps
/// the ordinal gutter widens so the text column stays flush (`is-wide`). No steps draws nothing.
pub(super) fn plan_answer(steps: &[ledger::PlanStep], scope: &str, p: &Palette) -> Option<El> {
    if steps.is_empty() {
        return None;
    }
    let l = crate::look::controls::Look::of(p);
    let wide = steps.len() > 9;
    let gutter = if wide { ANSWER_GUTTER_WIDE } else { ANSWER_GUTTER };
    let gap = l.t.px("space-3");
    let mut list = col().w_full().gap(gap).key(format!("{scope}/plan-answer{}", if wide { "/is-wide" } else { "" }));
    for (index, step) in steps.iter().enumerate() {
        list = list.child(
            row()
                .w_full()
                .items_start()
                .gap(gap)
                .child(
                    text(format!("{}", index + 1))
                        .font(ANSWER_ORDINAL)
                        .color(l.c("text-muted"))
                        .align(rune::Align::End)
                        .w(gutter)
                        .key(format!("{scope}/plan-ordinal/{index}")),
                )
                .child(text(step.text.clone()).font(type_::plan_prose(ANSWER_STEP)).color(l.c("text-primary")).grow(1.0).shrink().wrap().key(format!("{scope}/plan-answer-step/{index}"))),
        );
    }
    // The thread keys each item it draws, so the list's own key sits one level in; `.lc-plan.is-answer { margin:
    // var(--lc-space-3) 0 0 }` (shell.css:9938-9942 at 3f8b2e0b2) puts the list a `--lc-space-3` under what comes
    // before it.
    Some(col().w_full().pt(gap).child(list))
}

/// `.lc-plan__step` (shell.css:9914-9922 at 3f8b2e0b2) is the mono face, tracked `-0.01em`; `.lc-plan.is-answer
/// .lc-plan__step` (:9944-9951) sets it at the body's `--lc-text-body` (13.5) in `--lc-text-primary`, on the reply's
/// prose leading.
const ANSWER_STEP: rune::TextStyle = type_::REPLY_LIST.mono().tracking(-0.01 * type_::REPLY_BASE_PX);
/// `.lc-plan__ordinal` (:9953-9960): `--lc-text-mono-caption` (11.5) in the step's mono face and tracking, muted, on the
/// step's line height so it sits on the step's first line, its baseline in the step's pixel row (`align-items: baseline`;
/// rune aligns no baselines).
const ANSWER_ORDINAL: rune::TextStyle = type_::REPLY_LIST_MARKER.tracking(-0.01 * type_::REPLY_LIST_MARKER.size);
/// `.lc-plan__ordinal { flex: 0 0 18px; text-align: right }` (:9954-9955).
const ANSWER_GUTTER: f32 = 18.0;
/// `.lc-plan.is-answer.is-wide .lc-plan__ordinal { flex-basis: 24px }` (:9964-9966).
const ANSWER_GUTTER_WIDE: f32 = 24.0;

/// ThreadItems.tsx PlanCard (`.lc-plancard`): a card with a head ("PLAN", how many are done) over the steps, each with
/// its marker: green once done, a pulsing dot on the step underway, faded when the run ended without reaching it.
/// The unticked count's words on hover (ThreadItems.tsx PlanSteps): the checklist is the runtime's bookkeeping, not a
/// check of the work.
pub(super) const UNTICKED_STOPPED: &str = "The run stopped before checking these off its list: see what it ran below.";
pub(super) const UNTICKED_ENDED: &str =
    "The run ended without checking these off its list. That is the runtime's checklist, not a check of the work: see what it ran below.";

/// The plan's own marker is independent of what the live line is doing.
const PLAN_ORB: &str = "listening";

fn plan_card(s: &State, id: &str, steps: &[ledger::PlanStep], finished: bool, stopped: bool, underway: bool, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let done = steps.iter().filter(|r| r.state == "done").count();
    let unreached = steps.len() - done;
    // shell.css:29,9879–9888,9914–9927: both sizes inherit the unitless prose leading.
    let mono = |size: f32| rune::TextStyle::new(size, 400.0).mono().lh(size * crate::look::type_::LEADING);
    let head_mono = |size: f32| mono(size).tracking(0.08 * size);
    let mut counts = row().gap(l.t.px("space-3")).center_y().child(text(format!("{done} of {} done", steps.len())).font(head_mono(crate::look::type_::PLAN_DONE_COUNT_PX)).color(l.c("text-muted")));
    // AMBER ONLY WHEN THE RUN STOPPED SHORT (0.368): after a run that completed, the count is said in the header's own
    // voice; amber says interrupted.
    if finished && unreached > 0 {
        let (ink, why, key) = if stopped {
            (l.c("amber-text"), UNTICKED_STOPPED, format!("{id}/plan-unreached/is-stopped"))
        } else {
            (l.c("text-muted"), UNTICKED_ENDED, format!("{id}/plan-unreached"))
        };
        let count = el().key(key.clone()).label(why).child(text(format!("{unreached} not checked off")).font(head_mono(crate::look::type_::PLAN_UNREACHED_COUNT_PX)).color(ink));
        counts = counts
            .child(text("·").font(head_mono(crate::look::type_::PLAN_COUNT_SEPARATOR_PX)).color(l.c("text-muted")))
            .child(super::hover::tip(s, &l, &key, why, count));
    }
    use crate::look::orb::{Surface, view as orb};
    let underway = underway && !finished;
    // The orb follows PLAN, so the word stands at the head's left edge whether or not a turn is underway. Its 24 is
    // held to a caption's height, so showing it cannot grow the head (shell.css:9869–9877).
    let head_orb = underway.then(|| orb(format!("{id}/plan-head-orb"), "solving", Surface::PlanHead, s, p.dark))
        .flatten();
    let title = row().center_y().gap(l.t.px("space-4"))
        .child(text("PLAN").font(head_mono(crate::look::type_::PLAN_CARD_TITLE_PX)).color(l.c("text-muted")).key(format!("{id}/plan-head-word")))
        .children(head_orb.map(|orb| orb.my(-l.t.px("space-3")).shrink_weight(0.0)));
    let head = row()
        .key(format!("{id}/plan-head"))
        .w_full()
        .center_y()
        .justify_between()
        .py(8.0)
        .px(12.0)
        .gap(8.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout()
        .child(title)
        .child(counts.key(format!("{id}/plan-head-counts")));
    let mut list = col().w_full().gap(8.0).pt(12.0).px(12.0).pb(12.0);
    for (index, step) in steps.iter().enumerate() {
        // `.lc-plan__step.is-running` is the step's state, finished or not; only the pulse stops once the run has.
        let is_running = step.state == "running";
        let running = is_running && !finished;
        let is_done = step.state == "done";
        let (edge, fill, ink) = if is_done {
            (l.c("green-border"), Some(l.c("green-tint")), l.c("green-text"))
        } else if is_running {
            (l.c("lime-border-strong"), None, l.c("lime-text"))
        } else {
            (l.c("border-card"), None, l.c("text-muted"))
        };
        // The orb REPLACES the pulsing pip rather than joining it: two things pulsing on one row is the row saying
        // "now" twice. Only while a turn is underway; nothing pulses once the run has stopped.
        let orb = (running && underway).then(|| {
            orb(format!("{id}/plan-orb/{PLAN_ORB}"), PLAN_ORB, Surface::PlanStep, s, p.dark)
        }).flatten();
        let mark = orb.unwrap_or_else(|| {
            // A done step wears the check in its filled green ring (ThreadItems.tsx `<Icon name="check" size={11} />`),
            // never a dot, which read as one more pending step.
            let mut dot = if is_done {
                crate::look::controls::glyph(&l, &crate::look::icons::CHECK, 11.0, Some(ink)).key(format!("{id}/plan-check/{index}"))
            } else {
                el().size(6.0, 6.0).radius(crate::look::shape::ACTIVITY_DRAWERS_PLAN_CARD_MARK).fill(ink)
            };
            if running {
                dot = dot.cycle(Cycle { period: crate::look::motion::PLAN_DOT_CYCLE_SECONDS, phase: 0.0, stops: &[(0.0, 0.35), (0.5, 1.0), (1.0, 0.35)], still: 1.0, fps: crate::look::motion::PLAN_DOT_CYCLE_FPS }).key(format!("{id}/plan-dot/{index}/is-pulsing"));
            }
            dot
        });
        // Keep one column for the words. The 20px running orb overhangs its
        // 16px slot by two points on either side.
        let height = if is_running { 20.0 } else { 16.0 };
        let mut marker = row().key(format!("{id}/plan-marker/{index}")).size(16.0, height)
            .shrink_weight(0.0).center().child(mark.shrink_weight(0.0));
        if !is_running {
            marker = marker.mt(2.0)
                .radius(crate::look::shape::ACTIVITY_DRAWERS_PLAN_CARD_MARKER).border(1.0, edge);
            if let Some(fill) = fill {
                marker = marker.fill(fill);
            }
        }
        let words = rune::TextStyle {
            weight: if is_running { 500.0 } else { 400.0 },
            ..mono(crate::look::type_::PLAN_STEP_WORDS_PX)
        }.tracking(-0.01 * crate::look::type_::PLAN_STEP_WORDS_PX);
        let ink_words = if is_running { l.c("text-primary") } else if is_done { l.c("text-secondary") } else { l.c("text-muted") };
        let mut line = row().w_full().items_start()
            .gap(l.t.px("space-4")).child(marker)
            .child(text(step.text.clone()).font(type_::plan_prose(words)).color(ink_words).grow(1.0).shrink().wrap());
        if finished && !is_done {
            line = line.opacity(0.55);
        }
        list = list.child(line);
    }
    col()
        .w_full()
        .radius(crate::look::shape::ACTIVITY_DRAWERS_PLAN_CARD_SURFACE)
        .border(1.0, l.c("border-card")).border_layout()
        .fill(l.c("bg-raised"))
        .clip_rounded(crate::look::shape::ACTIVITY_DRAWERS_PLAN_CARD_SURFACE)
        .child(head)
        .child(list)
}

/// A changed file's row's Copy: the file as it reads now, from the folder its turn ran in (the teammate may work
/// elsewhere since, where the same path is another project's file), read as a handed file's Copy reads it
/// (`text_files::read_for_copy`); a file that cannot be read says why.
fn copy_whole_file(s: &mut State, tx: &mut Tx, path: &str, authority: &CloudFileAuthority, key: &str) {
    let (file,roots) = if let Some(side)=&authority.beside {
        super::handed_files::copy_beside_file(s,side,key,path);
        return;
    }else if let Some(column) = &authority.column {
        match column.file_for_copy_with_root(s, path) {
            Ok((file,root)) => (file,vec![root]),
            Err(Some(why)) => return refuse_foot_copy(s, tx, key, why),
            Err(None) => return,
        }
    } else {
        let ran_in = authority.mission.as_deref()
            .and_then(|id| s.ledger.as_ref()?.snapshot.turn_metas.iter().find(|turn| turn.mission_id == id))
            .and_then(|turn| turn.cwd.clone()).filter(|folder| std::path::Path::new(folder).is_absolute());
        let Some(folder) = ran_in.map(std::path::PathBuf::from) else {
            return refuse_foot_copy(s, tx, key, UNREACHABLE_FILE);
        };
        let (file, roots) = (folder.join(path), vec![folder]);
        if !crate::file_menu::inside_on_disk(&file, &roots) {
            return refuse_foot_copy(s, tx, key, UNREACHABLE_FILE);
        }
        (file,roots)
    };
    // ActivityCard.tsx:65–75,630–633 and CopyButton.tsx:31–50:
    // the row owns the receipt, not the words read from the file.
    match locust_core::text_files::read_for_copy_checked(path, &file,&roots) {
        Ok(text) => crate::reply_actions::request_copy_for(tx, text, key.to_owned()),
        Err(why) => refuse_foot_copy(s, tx, key, &why),
    }
}

/// A row per file, each folded but the one `default` names (or every one, in verbose mode). A new Markdown file opens
/// as the document it is, and a new web page as the page, run beside the conversation.
// ActivityCard.tsx:671–702,1102–1153 and shell.css:2127–2140,2233–2242,2332–2380.
fn activity_row(l: &crate::look::controls::Look, in_steps: bool) -> El {
    row().w_full().min_w(0.0).center_y().gap(l.t.px("space-5"))
        .px(l.t.px(if in_steps { "space-4" } else { "space-5" })).py(l.t.px("space-4"))
}
fn activity_path(l: &crate::look::controls::Look, words: String) -> El {
    text(words).font(l.ty.mono.lh(l.ty.mono.size * type_::LEADING))
        .color(l.c("text-secondary")).min_w(0.0).shrink().truncate()
}
fn activity_tag(l: &crate::look::controls::Look, words: String, ink: &str) -> El {
    let size = l.t.px("text-mono-label");
    text(words).font(rune::TextStyle { size, line_height: size * type_::LEADING,
        tracking: size * 0.14, ..l.ty.mono }).color(l.c(ink)).shrink_weight(0.0)
}
fn activity_result(l: &crate::look::controls::Look, words: String, ink: &str) -> El {
    text(words).font(l.ty.mono.lh(l.ty.mono.size * type_::LEADING)).color(l.c(ink))
}
fn activity_toggle(line: El, key: String, label: String, open: bool, l: &crate::look::controls::Look) -> El {
    let toggle = key.clone();
    line.key(format!("fold/{key}")).role("button").label(label).expanded(open)
        .focusable(true).hover(l.c("hover-surface")).focus_ring(STEP_FOCUS_WIDTH, STEP_FOCUS_OFFSET, l.c("focus-ring"))
        .child(files_chevron(l, open, &key).shrink_weight(0.0))
        .on_press(move |s: &mut State| { s.activity_open.insert(toggle.clone(), !open); })
}
fn helper_result_ink(status: ledger::Status, detail: &ledger::ToolDetail, _finished: bool) -> &'static str {
    if status == ledger::Status::Running {
        "amber-text"
    } else if status == ledger::Status::Failed || detail.background_ended == "failed" {
        "red-text"
    } else if detail.background && detail.background_ended != "completed" {
        "amber-text"
    } else { "text-muted" }
}
fn helper_call_row(item: &ledger::Item, p: &Palette, s: &State, scope: &str, authority: &CloudFileAuthority, finished: bool) -> El {
    use crate::look::icons;
    let l = crate::look::controls::Look::of(p);
    let ledger::Item::Tool { name, summary, status, detail } = item else { return col() };
    let folder = authority.folder(s);
    let files = locust_core::activity_entries::files(item);
    let icon = |glyph: &'static rune::Icon, ink| crate::look::controls::glyph(&l, glyph, 14.0, Some(l.c(ink))).shrink_weight(0.0);
    if !files.is_empty() {
        let mut rows = col().w_full();
        for f in files {
            let path = &f.file.path;
            let shown = locust_core::path_words::display_path(path, folder.as_deref());
            let mut row = activity_row(&l, false).role("listitem")
                .child(icon(&icons::FILE, "text-muted"))
                .child(authority.file_menu(s, path, activity_path(&l, shown).help(path.clone())))
                .child(activity_tag(&l, f.file.status.clone(), "text-muted"));
            if f.large { row = row.child(activity_tag(&l, "LARGE".into(), "amber-text")); }
            if let Some((added, removed)) = f.row_counts() { row = row.child(folded_line_counts(added, removed, l.t.px("space-3"), p)); }
            rows = rows.child(row);
        }
        return rows;
    }
    let shell = step_shell(name, detail) && !detail.helper;
    let target = locust_core::tool_fold::shown_name_with_target(name, summary, &detail.arguments, &detail.display_target);
    let (word, ink) = if *status == ledger::Status::Running {
        (if finished || detail.finished { "did not report" } else { "running" }, "amber-text")
    } else if matches!(detail.runtime_status.as_str(), "refused" | "declined") {
        (detail.runtime_status.as_str(), "amber-text")
    } else if *status == ledger::Status::Failed {
        ("failed", "red-text")
    } else { ("done", "text-muted") };
    let file = locust_core::activity_entries::unreported(item).is_some();
    let mut row = activity_row(&l, false).role("listitem");
    if detail.helper {
        let generic = locust_core::tool_fold::shown_name(name, "", "");
        row = row.child(icon(&icons::USERS, "text-muted"))
            .child(activity_path(&l, locust_core::activity_entries::helper_description(name, if target == generic { "" } else { &target }).to_owned()))
            .child(activity_tag(&l, if detail.helper_type.is_empty() { "subagent".into() } else { format!("{} subagent", detail.helper_type) }, "text-muted"));
    } else if shell {
        let command = if detail.arguments.trim().is_empty() { summary } else { &detail.arguments };
        let title = locust_core::shell_words::displayed_command(&target);
        row = row.child(icon(&icons::TERMINAL, "violet")).child(activity_path(&l, title).key(format!("{}/command", activity_drawer_key(scope, item))).help(locust_core::shell_words::displayed_command(command)));
    } else {
        let shown = locust_core::path_words::display_path(&target, folder.as_deref());
        let path = activity_path(&l, shown).help(target.clone());
        let path = if crate::file_menu::looks_like_file_path(&target) { authority.file_menu(s, &target, path) } else { path };
        row = row.child(icon(if file { &icons::FILE } else { &icons::ACTIVITY }, "text-muted")).child(path);
        let tag = locust_core::activity_entries::file_tool_word(name);
        if !tag.is_empty() { row = row.child(activity_tag(&l, tag.to_owned(), "text-muted")); }
    }
    let mut outcome = activity_result(&l, word.into(), ink).key(format!("helper-call-result/{}", activity_id(item)));
    if shell && matches!(detail.runtime_status.as_str(), "refused" | "declined") {
        outcome = outcome.help(if detail.output.is_empty() { "Refused before it ran".to_owned() }
            else { format!("Refused before it ran: {}", detail.output) });
    }
    row.child(outcome)
}
fn file_rows(files: &[locust_core::activity_entries::FileEntry], default: Option<&str>, p: &Palette, s: &State, scope: &str, authority: &CloudFileAuthority, helper_call: bool) -> El {
    let mut rows = col().w_full().gap(4.0);
    for entry in files {
        let key = format!("{scope}/{}", entry.key);
        let open = s.activity_open.get(&key).copied().unwrap_or(verbose(s) || (default == Some(entry.key.as_str())
            && !authority.column.as_ref().is_some_and(|column| column.page_is_pinned(&entry.file.path))));
        // ActivityCard.tsx: "large" when it is, and counts only when they are the change's own (fileRowCounts).
        let mut label = format!("{} {}", entry.file.path, entry.file.status);
        if entry.large { label.push_str(" · large"); }
        if let Some((a, d)) = entry.row_counts().filter(|(a, d)| a + d > 0) {
            label.push(' ');
            label.push_str(&locust_core::changes::line_counts(a, d));
        }
        // ActivityCard.tsx's file row: Open it in the viewer beside the conversation where one can (a conversation with a
        // folder), Copy the whole file as it is now (0.649, not for a deleted one), and Show it in the file manager.
        // None of them hands the file to the system to run.
        let folder = authority.folder(s);
        let shown = locust_core::path_words::relative_path(&entry.file.path, folder.as_deref());
        let l = crate::look::controls::Look::of(p);
        let path = &entry.file.path;
        let name = crate::file_menu::file_base_name(path);
        let duplicate = files.iter().filter(|other| crate::file_menu::file_base_name(&other.file.path) == name).count() > 1;
        let tooltip = if helper_call { path.clone() } else if authority.here == Some(false) {
            format!("{shown}\n{CLOUD_FILES_ELSEWHERE}")
        } else { locust_core::path_words::display_path(path, folder.as_deref()) };
        let mut filename = activity_row(&l, true).grow(1.0).shrink()
            .child(file_badge(path, p).a11y_hidden())
            .child(text(name.clone()).font(rune::TextStyle { weight: 500.0, ..type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING) })
                .color(l.c("text-primary")).shrink().truncate().help(tooltip.clone()));
        if duplicate {
            if let Some(dir) = shown.rsplit(['/', '\\']).filter(|part| !part.is_empty()).nth(1) {
                filename = filename.child(text(dir.to_owned()).font(type_::BODY).color(l.c("text-muted")).max_w_frac(0.30).shrink().truncate());
            }
        }
        if let Some(status) = match entry.file.status.as_str() {
            "ADDED" => Some("new"), "DELETED" => Some("deleted"), "RENAMED" => Some("renamed"), _ => None
        } { filename = filename.child(text(status).font(type_::BODY).color(l.c("text-muted"))); }
        if entry.large { filename = filename.child(text("large").font(type_::BODY).color(l.c("amber-text"))); }
        if let Some((added, removed)) = entry.row_counts() {
            filename = filename.child(super::changes_panel::line_count_marks(added, removed, p));
        }
        let filename = authority.file_menu(s, path, activity_toggle(filename, key.clone(), label, open, &l).help(tooltip));
        let mut heading = row().w_full().center_y().hover(l.c("hover-surface")).child(filename);
        if authority.can_open_here() && folder.is_some() {
            let open = authority.clone();
            let path = entry.file.path.clone();
            heading = heading.child(foot_icon(&l, format!("{key}/view"), format!("Open {shown}"), &crate::look::icons::MAXIMIZE).on_press(move |s: &mut State| {
                open.open(s, &path);
            }));
        }
        if authority.show_disk_actions() && entry.file.status != "DELETED" {
            let copy = authority.clone();
            let path = entry.file.path.clone();
            let copy_key = format!("{key}/copy");
            let refusal = s.copy_feedback.as_ref().filter(|feedback| {
                super::reply_actions::copy_label(Some(feedback), &copy_key, std::time::Instant::now()) == "Not copied"
            }).and_then(|feedback| feedback.refusal.as_deref());
            let button = foot_copy(s, &l, copy_key.clone(), &shown);
            heading = heading.child(if let Some(why) = refusal { button.help(why) } else { button }
                .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                    if copy.files_on_disk_now(s) {
                        copy_whole_file(s, tx, &path, &copy, &copy_key);
                    } else if copy.column.is_some() {
                        // ActivityCard.tsx:65–72,629–634 and CopyButton.tsx:44–50.
                        refuse_foot_copy(s, tx, &copy_key, locust_core::text_files::NOT_THERE);
                    }
                }));
        }
        if authority.show_disk_actions() {
            let reveal = entry.file.path.clone();
            let scope_key = key.clone();
            let reveal_here = authority.clone();
            heading = heading.child(foot_icon(&l, format!("{key}/reveal"), format!("Show {shown} in the file manager"), &crate::look::icons::FOLDER).mr(l.t.px("space-4"))
                .on_press(move |s: &mut State| {
                    reveal_here.reveal(s, &scope_key, &reveal);
                }));
        }
        let mut card = col().w_full().child(heading);
        if open {
            card = card.child(match locust_core::changes::new_document(&entry.file) {
                Some(locust_core::changes::NewDocument::Markdown) => doc_preview_with_disk(s, &key, entry, p, DocKind::Document, authority),
                Some(locust_core::changes::NewDocument::Page) if authority.column.is_none() && authority.beside.is_none() && authority.show_disk_actions() => doc_preview_as(s, &key, entry, p, DocKind::Page),
                Some(locust_core::changes::NewDocument::Table) => doc_preview_with_disk(s, &key, entry, p, DocKind::Table, authority),
                _ if authority.column.is_some()||authority.beside.is_some() => super::review_changes::file_diff_in_column(s, &key, folder.as_deref(), &entry.file, entry.truncated, entry.reported, p),
                _ => super::review_changes::file_diff_reported(s, None, false, &entry.file, entry.truncated, entry.reported, p),
            });
        }
        if authority.show_disk_actions() && entry.file.status != "DELETED"
            && let Some(pic) = authority.picture(s, &entry.file.path, open, p)
        {
            card = card.child(pic);
        }
        rows = rows.child(card);
    }
    // ActivityCard.tsx `revealNotice`: a Show the host refused says why under the rows, in the host's words; a Show that
    // works needs none (the file manager comes to the front). Only a refusal one of these rows asked for is theirs.
    if let Some((err_scope, err)) = &s.handed_file_refusal
        && files.iter().any(|entry| *err_scope == format!("{scope}/{}", entry.key))
    {
        // ActivityCard.tsx:1026; shell.css:2209–2214: ordinary muted words.
        let l = crate::look::controls::Look::of(p);
        rows = rows.child(text(err.clone()).font(type_::LABEL).color(l.c("text-muted")).key(format!("{err_scope}/notice")).w_full().wrap_anywhere());
    }
    rows
}

fn compact_sheet_preview(entry: &locust_core::activity_entries::FileEntry, p: &Palette) -> El {
    let name = crate::file_menu::file_base_name(&entry.file.path);
    let tsv = crate::file_menu::file_extension(&entry.file.path) == "tsv";
    let workbook = locust_core::office::read_csv(&name, &locust_core::changes::document_text_of(&entry.file), tsv);
    crate::sheet_view::compact(&workbook, p)
}

// ActivityCard.tsx:1017–1018 and missionView.ts:557: a request turned down before running never adds a picture,
// even if the path already names a readable file in the workspace.
fn tool_allows_picture(item: &ledger::Item) -> bool {
    matches!(item, ledger::Item::Tool { status, detail, .. }
        if *status != ledger::Status::Failed && !matches!(detail.runtime_status.as_str(), "declined" | "refused"))
}

fn file_without_diff(item: &ledger::Item, path: &str, observed: bool, s: &State, p: &Palette, scope: &str, authority: &CloudFileAuthority) -> El {
    let ledger::Item::Tool { name, status, detail, .. } = item else { return el() };
    let teammate = selected_conversation(s).map(|(teammate, _)| teammate);
    let owned_folder = authority.folder(s);
    let folder = owned_folder.as_deref();
    let shown = locust_core::path_words::display_path(path, folder);
    let seen = observed || detail.runtime_status.contains("on disk") || detail.runtime_status.contains("from disk");
    let runtime = authority.column.as_ref().map(|col| col.runtime.as_str())
        .or_else(|| teammate.and_then(|t| t.runtime.as_deref())).map(locust_core::engine::runtime_name);
    if !seen {
        // The new path-only calls use Electron's unreported file row, not a made-up patch
        // (ActivityCard.tsx:949–1012). Keep the steps and finished receipt in the same words.
        if matches!(name.as_str(), "write_file" | "edit_file") {
            let reported_by = (!detail.reported_by.is_empty()).then_some(detail.reported_by.as_str());
            let row = unreported_file_row(item, path, folder, p, reported_by.map(locust_core::carry_on::display_name).or(runtime), authority.here.is_some(), detail.finished || s.ledger.as_ref().is_some_and(|pane| !pane.snapshot.running));
            return if crate::file_menu::looks_like_file_path(path) { authority.file_menu(s, path, row) } else { row };
        }
        let words = if detail.runtime_status == "result too large to keep" { "result too large to keep".into() }
        else if *status == ledger::Status::Running { "not confirmed".into() }
        else if authority.here.is_some() { "changed on your cloud computer".into() }
        else { runtime.map_or_else(|| "change not reported".into(), |name| format!("{name} did not report the change")) };
        let row = row().w_full().items_start().gap(crate::look::controls::Look::of(p).t.px("space-5"))
            .child(reported_file_badge(path, name, p))
            .child(text(format!("{shown} · {words}")).font(type_::LABEL).color(p.muted).grow(1.0).shrink().wrap_anywhere());
        return if crate::file_menu::looks_like_file_path(path) { authority.file_menu(s, path, row) } else { row };
    }

    let mut line = row().key(format!("{scope}/seen/{path}")).w_full().gap(6.0).center_y()
        .child(file_badge(path, p))
        .child(authority.file_menu(s, path, text(shown.clone()).font(type_::LABEL).color(p.text)));
    let tool = locust_core::activity_entries::file_tool_word(name);
    if detail.runtime_status.starts_with("reported by the runtime") && !matches!(tool, "" | "changed" | "observed_edit" | "edit") {
        line = line.child(text(tool.to_owned()).font(type_::LABEL).color(p.muted));
    }
    line = line.child(text("changed · seen on disk").font(type_::LABEL).color(p.muted));
    if authority.can_open_here() && let Some(folder) = folder
        && crate::file_menu::inside_on_disk(&std::path::Path::new(folder).join(path), &[std::path::PathBuf::from(folder)])
    {
        let target = crate::reply_actions::FileTarget { path: path.to_owned(), start: 0, end: 0 };
        let open = authority.clone();
        line = line.child(text("Open").key(format!("{scope}/seen/{path}/view")).role("button").focusable(true)
            .label(format!("Open {}", crate::file_menu::file_base_name(path)))
            .font(type_::LABEL).color(p.secondary)
            .on_press(move |s: &mut State| {
                open.open(s, &target.path);
            }));
    }
    line
}

/// ShellOutputFoot, ActivityCard.tsx:148–190, keeps its own receipt, not
/// the reply Copy control's single shared receipt. Match the particular text
/// and page visit: a changed tool output never inherits an older copy result.
#[derive(Clone, Copy)]
enum ShellCopyClock { Pending, Asked, Until(f64) }

pub(super) struct ShellOutputCopy {
    body: String,
    view: ShellOutputView,
    token: std::rc::Rc<()>,
    clock: ShellCopyClock,
}

// A page visit alone is unchanged when switching conversation to conversation
// (or compare to compare). Each receipt/press belongs to the actual shown view.
// The tool scope below names its column; the view protects against a stale
// click or completion after switching the whole comparison.
#[derive(Clone, PartialEq, Eq)]
struct ShellOutputView {
    visit: u64,
    conversation: String,
    compare: Option<String>,
}

fn shell_output_view(s: &State) -> ShellOutputView {
    ShellOutputView {
        visit: s.page_visit,
        conversation: crate::messages::conversation_history_key(s),
        compare: s.compare.active_id.clone(),
    }
}

#[cfg(test)]
pub(super) fn job240_hold_shell_copy_for_guard(s:&mut State) {
    let view=shell_output_view(s);
    s.shell_output_copied.insert("synthetic-output".into(),ShellOutputCopy {
        body:"made-up printed words".into(),view,token:std::rc::Rc::new(()),clock:ShellCopyClock::Asked,
    });
}

pub(super) fn poll_shell_output_copies(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let before = s.shell_output_copied.len();
    if before == 0 { return false; }
    let view = shell_output_view(s);
    let hold = crate::look::motion::REPLY_COPY_SUCCESS_HOLD;
    s.shell_output_copied.retain(|_, receipt| {
        if receipt.view != view { return false; }
        match receipt.clock {
            ShellCopyClock::Pending => true,
            ShellCopyClock::Asked => {
                receipt.clock = ShellCopyClock::Until(now + hold.as_secs_f64());
                tx.wake_after(hold);
                true
            }
            ShellCopyClock::Until(until) => now < until,
        }
    });
    s.shell_output_copied.len() != before
}

fn shell_output_foot(s: &State, key: &str, output: &str, l: &crate::look::controls::Look) -> El {
    let body = output.trim_end();
    let total = body.split('\n').count();
    let view = shell_output_view(s);
    let copied = s.shell_output_copied.get(key).is_some_and(|receipt|
        receipt.view == view && receipt.body == body && !matches!(receipt.clock, ShellCopyClock::Pending));
    let label = if copied { "Copied".to_owned() } else {
        format!("Copy all {total} {}", if total == 1 { "line" } else { "lines" })
    };
    let body = body.to_owned();
    let key = key.to_owned();
    let muted = l.c("text-muted");
    let lit = l.c("text-primary");
    // shell.css:13621–13641: the foot is within the output recess,
    // 6px below its last line; 4px gap, description (13px).
    row().key(format!("shell-output-copy/{key}")).self_start().center_y()
        .mt(l.t.px("space-3")).focus_ring(2.0, 2.0, l.c("green"))
        .gap(l.t.px("space-2")).hover_group().cursor(rune::Cursor::Pointer)
        .role("button").label(label.clone()).focusable(true)
        .child(crate::look::controls::glyph(l, &crate::look::icons::COPY, 12.0, Some(muted)).group_color(lit))
        .child(text(label).font(l.ty.body).color(muted).group_color(lit))
        .on_press_tx(move |s: &mut State, tx| {
            if shell_output_view(s) != view { return; }
            let token = std::rc::Rc::new(());
            s.shell_output_copied.insert(key.clone(), ShellOutputCopy {
                body: body.clone(), view: view.clone(), token: token.clone(), clock: ShellCopyClock::Pending,
            });
            let key = key.clone();
            let view = view.clone();
            tx.copy_with_status(body.clone(), move |s: &mut State, written, tx| {
                if shell_output_view(s) != view || !s.shell_output_copied.get(&key).is_some_and(|receipt|
                    std::rc::Rc::ptr_eq(&receipt.token, &token)) { return; }
                if written {
                    s.shell_output_copied.get_mut(&key).unwrap().clock = ShellCopyClock::Asked;
                    tx.wake_after(std::time::Duration::ZERO);
                } else {
                    s.shell_output_copied.remove(&key);
                }
            });
        })
}

pub(super) fn activity_item(item: &ledger::Item, p: &Palette, s: &State, scope: &str) -> El {
    activity_item_with_files(item, p, s, scope, locust_core::activity_entries::files(item), &CloudFileAuthority::default(), false, false)
}
/// A lone step in the thread, with the turn it belongs to.
pub(super) fn activity_item_for_thread(item: &ledger::Item, p: &Palette, s: &State, scope: &str, mission: Option<&str>) -> El {
    activity_item_with_files(item, p, s, scope, locust_core::activity_entries::files(item), &CloudFileAuthority::of(s, mission), false, false)
}
pub(super) fn activity_plan_for_column(item: &ledger::Item, p: &Palette, s: &State, scope: &str, column: &super::compare_view::ColumnFiles) -> El {
    activity_item_with_files(item, p, s, scope, Vec::new(), &CloudFileAuthority::column(column), false, false)
}

fn activity_item_with_files(item: &ledger::Item, p: &Palette, s: &State, scope: &str, files: Vec<locust_core::activity_entries::FileEntry>, authority: &CloudFileAuthority, in_steps: bool, helper_call: bool) -> El {
    let finished = authority.beside.as_ref().map_or_else(||authority.column.as_ref().map_or_else(
        || s.ledger.as_ref().is_some_and(|pane| !pane.snapshot.running), |col| !col.running),|side|!side.running);
    if let ledger::Item::Plan { id, steps, finished: ended, stopped, .. } = item
        && !steps.is_empty()
    {
        // Thread.tsx `underway={runningOrb !== undefined}`: whether the live line is up, and nothing about it.
        let underway = authority.beside.as_ref().map_or_else(||authority.column.as_ref().map_or_else(|| super::messages::live_sweeping(s), |col| col.running),|side|side.running);
        let scoped = (authority.beside.is_some()||authority.column.is_some()).then(|| format!("{scope}/{id}"));
        return plan_card(s, scoped.as_deref().unwrap_or(id), steps, finished || *ended, *stopped, underway, p);
    }
    if files.is_empty() && !locust_core::activity_entries::files(item).is_empty() {
        let key = format!("{scope}/step/{}", activity_id(item));
        let open = s.activity_open.get(&key).copied().unwrap_or(verbose(s));
        let mut step = col().w_full().child(disclosure(key, "Step change".into(), open, p));
        if open { step = step.child(activity_item_with_files(item, p, s, scope, locust_core::activity_entries::files(item), authority, true, helper_call)); }
        return step;
    }
    if !files.is_empty() {
        let default = locust_core::activity_entries::default_open(&files).map(str::to_owned);
        return file_rows(&files, default.as_deref(), p, s, scope, authority, helper_call);
    }
    if let Some((name, _, _)) = locust_core::activity_entries::unreported(item) {
        let row = file_without_diff(item, name, false, s, p, scope, authority);
        return if helper_call { row.help(name.to_owned()) } else { row };
    }
    let label = match item {
        ledger::Item::Tool {
            name,
            status,
            summary,
            detail: d,
        } => {
            // A file the call acted on reads relative to the conversation's folder, and Locust's own copies as the
            // file they copy (displayPath); a command or a sentence is left as it is.
            let folder = authority.folder(s);
            let path_like = !summary.is_empty() && !summary.contains(char::is_whitespace) && (summary.contains('/') || summary.contains('\\'));
            let shown = if path_like && !step_shell(name,d) { locust_core::path_words::display_path(summary, folder.as_deref()) } else { summary.clone() };
            tool_row_label(name, *status, &shown, d, finished)
        }
        ledger::Item::Plan {
            steps,
            finished: ended,
            ..
        } => {
            let finished = finished || *ended;
            let done = steps.iter().filter(|r| r.state == "done").count();
            format!(
                "PLAN · {done} of {} done{}",
                steps.len(),
                if finished && done < steps.len() {
                    format!(" · {} not checked off", steps.len() - done)
                } else {
                    String::new()
                }
            )
        }
        ledger::Item::Thought {
            text, duration_ms, ..
        } => {
            let mut label = duration_ms
                .filter(|ms| *ms >= 500)
                .map(|ms| format!("Thought for {}", ledger::duration_text(ms)))
                .unwrap_or_else(|| "Thought".into());
            if let Some(headline) = thought_headline(text) {
                label.push_str(&format!(" · {headline}"));
            }
            label
        }
        _ => return col(),
    };
    let key = activity_drawer_key(scope, item);
    // ActivityCard.tsx:665–671: helper calls stay shut even when the surrounding rows open by default.
    let helper_calls = matches!(item, ledger::Item::Tool { detail, .. } if detail.helper && !detail.children.is_empty());
    let open = s
        .activity_open
        .get(&key)
        .copied()
        .unwrap_or(!helper_calls && (verbose(s) || matches!(item, ledger::Item::Plan { .. })));
    let expandable = match item {
        // A thought that is only its headline already said everything on its row.
        ledger::Item::Thought { text, .. } => !without_headline(text).trim().is_empty(),
        ledger::Item::Tool { name, summary, detail, .. } if step_shell(name,detail) && !detail.helper => {
            !detail.output.trim().is_empty() || shell_command_folded(summary, &detail.arguments) || !detail.children.is_empty()
        }
        ledger::Item::Tool { detail, .. } => {
            !detail.arguments.is_empty() || !detail.output.is_empty() || !detail.children.is_empty()
        }
        ledger::Item::Plan { steps, .. } => !steps.is_empty(),
        _ => false,
    };
    let shell = match item {
        ledger::Item::Tool { name, summary, status, detail } if step_shell(name,detail) && !detail.helper => {
            let badges = [reach_badge(s, &key, detail, p), sandbox_badge(s, &key, *status, detail, p)].into_iter().flatten().collect();
            // missionView.ts:423 maps refused/declined status *only* to the
            // recorded output as refusal detail. ActivityCard.tsx:1256–1259.
            let help = if matches!(detail.runtime_status.as_str(), "declined" | "refused") {
                Some(if detail.output.is_empty() { "Refused before it ran".to_owned() }
                    else { format!("Refused before it ran: {}", detail.output) })
            } else if detail.background && detail.background_ended == "stopped-with-run" {
                Some("The teammate's run ended while this was still running in the background, and the work stopped with it. Ask for it again and it can run in the foreground.".to_owned())
            } else { None };
            let command_help = helper_call.then(|| {
                // A described command still has its command in arguments. Older
                // scalar summaries are the command itself (HelperCalls :1128).
                let command = if detail.arguments.trim().is_empty() { summary } else { &detail.arguments };
                locust_core::shell_words::displayed_command(command)
            });
            let background=detail.background.then(||if detail.background_ended=="stopped-with-run"{"when the run ended"}else{"in the background"});
            Some((tool_result(*status, detail, finished), shell_badge(*status, detail, finished), badges, command_took(*status, detail), help, command_help,background))
        }
        _ => None,
    };
    let l = crate::look::controls::Look::of(p);
    // Each heading is built in a frame of its own (thread_view::apart): together they took this function from 112 KB to 176.
    let heading = if let ledger::Item::Tool { name, summary, status, detail } = item && detail.helper { super::thread_view::apart(|| {
        // The helper's summary is one flexible cell, rather than part of a step disclosure label.
        // ActivityCard.tsx:671–702,1183–1209; shell.css:12377–12385.
        let target = locust_core::tool_fold::shown_name_with_target(name, summary, &detail.arguments, &detail.display_target);
        let generic = locust_core::tool_fold::shown_name(name, "", "");
        let description = locust_core::activity_entries::helper_description(name, if target == generic { "" } else { &target });
        let result = tool_result(*status, detail, finished);
        let outcome = if result == "reported back" && !detail.output.trim().is_empty() {
            format!("{result} · {}", locust_core::thread_words::plain_summary(&detail.output))
        } else if result == "working in the background" && !detail.progress.is_empty() {
            format!("{result} · {}", detail.progress)
        } else { result };
        let mut row = activity_row(&l, in_steps)
            .child(crate::look::controls::glyph(&l, &crate::look::icons::USERS, 14.0, Some(l.c("text-muted"))).shrink_weight(0.0))
            .child(activity_path(&l, description.to_owned()).key(format!("helper-path/{key}")))
            .child(activity_tag(&l, if detail.helper_type.is_empty() { "subagent".into() } else { format!("{} subagent", detail.helper_type) }, "text-muted").key(format!("helper-type/{key}")));
        if !detail.children.is_empty() {
            row = row.child(activity_tag(&l, format!("{} {}", detail.children.len(), if detail.children.len() == 1 { "call" } else { "calls" }), "text-muted"));
        }
        let mut result = activity_result(&l, outcome, helper_result_ink(*status, detail, finished)).key(format!("helper-result/{key}")).grow(1.0).min_w(0.0).shrink().truncate();
        if !detail.output.is_empty() { result = result.help(detail.output.clone()); }
        row = row.child(result);
        if !detail.children.is_empty() && !helper_call { activity_toggle(row, key.clone(), label.clone(), open, &l) } else { row }
    }) } else if let Some((result, badge, badges, took, help, command_help,background)) = shell {
        shell_heading(key.clone(), label, &result, badge, badges, took, help.as_deref(), command_help, background,in_steps, expandable, open, p)
    } else if let ledger::Item::Thought { .. } = item { super::thread_view::apart(|| {
        let row = activity_row(&l, in_steps).child(crate::look::controls::glyph(&l, &crate::look::icons::THOUGHT, 14.0, Some(l.c("text-muted"))))
            .child(activity_path(&l, label.clone()).color(l.c("text-muted")));
        if expandable { activity_toggle(row, key.clone(), label.clone(), open, &l) } else { row }
    }) } else if expandable {
        disclosure(key.clone(), label, open, p)
    } else {
        super::thread_view::apart(|| el().w_full().padding(8.0).child(text(label.clone()).font(type_::LABEL).color(p.muted).w_full().shrink().wrap_anywhere()))
    };
    // HelperCalls :1138: name/target title, not the completion status.
    let heading = if helper_call {
        if let ledger::Item::Tool { name, summary, detail, .. } = item
            && !step_shell(name,detail) && !detail.helper {
            let title = if let Some(did) = locust_core::steps_line::tool_did(name, 1) {
                let mut chars = did.chars();
                chars.next().map(|first| first.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default()
            } else {
                let target = locust_core::tool_fold::shown_name_with_target(name, summary, &detail.arguments, &detail.display_target);
                locust_core::path_words::relative_path(&target, authority.folder(s).as_deref())
            };
            heading.help(title)
        } else { heading }
    } else { heading };
    let heading = match item {
        ledger::Item::Tool { name, summary, detail, .. }
            if !step_shell(name,detail) && crate::file_menu::looks_like_file_path(summary) =>
                authority.file_menu(s, summary, heading),
        _ => heading,
    };
    let mut card = col().w_full().gap(4.0);
    if matches!(item, ledger::Item::Plan { .. }) {
        card = card.radius(crate::look::shape::ACTIVITY_DRAWERS_ACTIVITY_ITEM_WITH_FILES_CARD).border(1.0, p.hairline);
    }
    card = card.child(heading);
    if open && (!matches!(item, ledger::Item::Tool { detail, .. } if detail.helper) || helper_calls && !helper_call) {
        // Under the chevron, not flush with it; a command and its output in the code face on a quiet well.
        let l = crate::look::controls::Look::of(p);
        let code = rune::TextStyle::new(crate::look::type_::ACTIVITY_COMMAND_PREVIEW_PX, 400.0).mono().lh(17.0);
        let mut body = if matches!(item, ledger::Item::Tool { detail, .. } if detail.helper) { col().w_full() } else { col().w_full().pl(20.0).pr(4.0).pb(6.0).gap(8.0) };
        match item {
            ledger::Item::Tool { name, summary, detail: d, status, .. } => {
                // A shell row already shows its command; the fold repeats it only when the row led with a
                // description, or showed just the first of its lines (ActivityCard.tsx: `entry.title !== undefined`).
                let shell = step_shell(name,d) && !d.helper;
                let command_shown = shell && !shell_command_folded(summary, &d.arguments);
                if !d.helper && !d.arguments.is_empty() && !command_shown {
                    let preview = if shell { locust_core::shell_words::displayed_command(&d.arguments) } else { d.arguments.clone() };
                    body = body.child(
                        el().w_full().padding(10.0).radius(crate::look::shape::ACTIVITY_DRAWERS_ACTIVITY_ITEM_WITH_FILES_CORNER).fill(l.c("hover-surface")).child(text(preview).font(code).color(l.c("text-secondary")).w_full().wrap_anywhere().selectable(true)),
                    );
                }
                // Opened, the sandbox's sentence is said above what Codex printed (`lc-shellwhy`).
                if step_shell(name,d) && !d.helper && sandbox_never_started(*status, d) {
                    body = body.child(text(locust_core::codex_failure::SANDBOX_DID_NOT_START).font(type_::LABEL).color(l.c("amber-text")).w_full().wrap().key(format!("{key}/sandbox-why")));
                }
                if !d.helper && !d.output.trim().is_empty() {
                    let all_key = format!("{key}/output");
                    let all = s.activity_open.get(&all_key).copied().unwrap_or(false);
                    let output=ledger::bounded_output(&d.output,all);
                    let lines: Vec<_>=d.output.trim_end().split('\n').collect();
                    if shell {
                        // ActivityCard.tsx:93–148, shell.css:13558–13641: a
                        // recessed shell output; only the failure's tail is bright.
                        let code = type_::SIDEBAR_MONO_CAPTION.lh(type_::SIDEBAR_MONO_CAPTION.size * 1.5);
                        let failed = *status == ledger::Status::Failed;
                        let line = |words: String, ink| text(words).font(code).color(l.c(ink))
                            .w_full().shrink().wrap_anywhere().selectable(true);
                        let mut recess = col().key(format!("shell-output/{key}")).self_stretch().ml(14.0).mb(4.0)
                            .px(8.0).py(6.0).border_sides([0.0,0.0,0.0,2.0], l.c("border-card"))
                            .border_layout().fill(l.c("bg-raised-2"));
                        if !all && lines.len()>16 {
                            let label = format!("{} more lines",lines.len()-16);
                            recess = recess.child(line(lines[..8].join("\n"), "text-secondary"))
                                .child(row().key(format!("fold/{all_key}")).w_full().my(4.0).py(2.0).center()
                                    .role("button").label(label.clone()).focusable(true).expanded(false)
                                    .border_sides([1.0,0.0,1.0,0.0],l.c("border-card")).border_layout()
                                    .hover(l.c("bg-raised")).hover_group().focus_ring(2.0,2.0,l.c("green"))
                                    .child(text(label).font(code).color(l.c("text-muted")).group_color(l.c("text-primary")))
                                    .on_press(move |s: &mut State| { s.activity_open.insert(all_key.clone(),true); }))
                                .child(line(lines[lines.len()-8..].join("\n"), if failed { "text-primary" } else { "text-secondary" }));
                        } else {
                            recess = recess.child(line(output, if failed && !all { "text-primary" } else { "text-secondary" }));
                        }
                        body = body.child(recess.child(shell_output_foot(s, &key, &d.output, &l)));
                    } else if !all && lines.len()>16 {
                        body=body.child(text(lines[..8].join("\n")).font(code).color(l.c("text-muted")).w_full().shrink().wrap_anywhere().selectable(true));
                        body=body.child(disclosure(all_key,format!("{} more lines",lines.len()-16),false,p));
                        body=body.child(text(lines[lines.len()-8..].join("\n")).font(code).color(l.c("text-muted")).w_full().shrink().wrap_anywhere().selectable(true));
                    } else { body=body.child(text(output).font(code).color(l.c("text-muted")).w_full().shrink().wrap_anywhere().selectable(true)); }
                }
                // A helper's own calls, one step in, each saying how it ended (HelperCalls).
                if !d.children.is_empty() {
                    if d.helper { body = super::thread_view::apart(|| {
                        let mut calls = col().w_full().role("list").label("What the helper did")
                            .key(format!("{key}/helper-calls")).ml(14.0 + l.t.px("space-5"))
                            .border_sides([0.0, 0.0, 0.0, 1.0], l.c("border-hairline")).border_layout();
                        for child in &d.children { calls = calls.child(helper_call_row(child, p, s, &key, authority, finished || d.finished)); }
                        body.child(calls)
                    }); } else {
                        for child in &d.children { body = body.child(activity_item_with_files(child, p, s, &key,
                            locust_core::activity_entries::files(child), authority, false, true)); }
                    }
                }
            }
            ledger::Item::Plan { steps, finished: ended, .. } => {
                let finished=finished || *ended;
                for (n, step) in steps.iter().enumerate() {
                    let mark = if step.state=="done" {"✓"} else if step.state=="running" && !finished {"●"} else {"○"};
                    body=body.child(text(format!("{mark} {}. {}", n+1, step.text)).font(type_::LABEL.prose()).color(if step.state=="running" && !finished {p.text} else {p.muted}).wrap_anywhere());
                }
            }
            ledger::Item::Thought { text: words, .. }
                // Multi-item thought rows keep the full text under the headline button (ActivityCard.tsx:866).
                if !words.is_empty() => {
                    body=body.child(Markdown::new(words.clone()).selectable(true).render(&markdown_style(p).prose_family()).w_full());
                }
            _=>{}
        }
        card = card.child(body);
    }
    opens_inside(&key, card)
}

#[cfg(test)]
pub(super) fn is_activity(item: &ledger::Item) -> bool {
    matches!(
        item,
        ledger::Item::Tool { .. } | ledger::Item::Thought { .. }
    )
}
pub(super) fn activity_id(item: &ledger::Item) -> &str {
    match item {
        ledger::Item::Tool { detail, .. } => &detail.id,
        ledger::Item::Thought { id, .. } | ledger::Item::Plan { id, .. } => id,
        _ => "",
    }
}
/// DocPreview.tsx `MAX` of `.lc-docpreview__page` (shell.css:2411-2417 at 3f8b2e0b2): the page is cut at 340.
pub(super) const DOC_PAGE_MAX_H: f32 = 340.0;
/// `.lc-docpreview__page.is-clipped` (shell.css:2419-2422): `mask-image: linear-gradient(to bottom, #000 72%,
/// transparent)`, whole to 72% of the page's height and fading to nothing at its foot.
pub(super) const DOC_PAGE_WHOLE: f32 = 0.72;

/// Which DocPreview is open (DocPreview.tsx's three bodies).
#[derive(Clone, Copy, PartialEq, Eq)]
enum DocKind {
    Document,
    Page,
    Table,
}

/// `.lc-docpreview` (shell.css:2401-2405 at 3f8b2e0b2): a band across the card, a hairline above and below it, on
/// `--lc-bg-raised`; `.lc-docpreview.is-change` (:2407-2409) keeps the lines and drops the fill.
fn doc_band(l: &crate::look::controls::Look, key: &str, as_change: bool) -> El {
    let band = col().key(format!("{key}/docpreview")).w_full().border_sides([1.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout();
    if as_change { band } else { band.fill(l.c("bg-raised")) }
}

/// `.lc-docpreview__switch` (shell.css:2464-2478): a bare word in the foot's 13 muted, pushed to the right
/// (`margin-left: auto`), secondary and underlined under the pointer. A press SETS the view (DocPreview.tsx
/// `setAsChange(true)` / `setAsChange(false)`), never flips it, so two presses before the next frame land where one does.
fn doc_switch(l: &crate::look::controls::Look, s: &State, key: &str, label: &str, to_change: bool) -> El {
    let as_change_key = format!("{key}/as-change");
    let hover_key = format!("{key}/switch-hover/{to_change}");
    let hovered = s.activity_open.get(&hover_key).copied().unwrap_or(false);
    let spans = if hovered { vec![rune::Span::new(0, label.len()).underline(l.c("text-secondary"))] } else { Vec::new() };
    text(label.to_owned())
        .key(format!("{key}/switch"))
        .font(l.ty.body)
        .color(l.c(if hovered { "text-secondary" } else { "text-muted" }))
        .spans(spans)
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .cursor(rune::Cursor::Pointer)
        .on_hover_change(move |s: &mut State, on, _| {
            if on { s.activity_open.insert(hover_key.clone(), true); } else { s.activity_open.remove(&hover_key); }
        })
        .on_press(move |s: &mut State| {
            s.activity_open.insert(as_change_key.clone(), to_change);
        })
}

/// `.lc-docpreview__foot` (shell.css:2424-2431): a row 8 apart, padded 4/12/6, in 13 muted.
fn doc_foot(l: &crate::look::controls::Look, key: &str) -> El {
    let t = l.t;
    row()
        .key(format!("{key}/foot"))
        .w_full()
        .center_y()
        .gap(t.px("space-4"))
        .pt(t.px("space-2"))
        .px(t.px("space-5"))
        .pb(t.px("space-3"))
}

/// `.lc-docpreview__open` (shell.css:2433-2452): the chat bar's chip, 26 high, padded 0/8, a hairline control edge
/// round a pill on the control fill, the foot's words in primary after a 12 file glyph (DocPreview.tsx `<Icon
/// name="file" size={12} />`), 6 apart; under the pointer the hover edge on the hover wash.
fn doc_open(l: &crate::look::controls::Look, key: &str, name: &str, path: String, authority: CloudFileAuthority) -> El {
    let t = l.t;
    let words = format!("Open {name}");
    row()
        .key(format!("{key}/open"))
        .h(26.0)
        .px(t.px("space-4"))
        .gap(6.0)
        .center_y()
        .radius(crate::look::shape::ACTIVITY_DRAWERS_DOC_OPEN_PILL)
        .border(1.0, l.c("border-control"))
        .border_layout()
        .fill(l.c("bg-control"))
        .hover(l.c("hover-surface"))
        .hover_border(l.c("border-hover"))
        .role("button")
        .label(words.clone())
        .focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .cursor(rune::Cursor::Pointer)
        .child(crate::look::controls::glyph(l, &crate::look::icons::FILE, 12.0, Some(l.c("text-primary"))).key(format!("{key}/open-icon")))
        .child(text(words).key(format!("{key}/open-words")).font(l.ty.body).color(l.c("text-primary")))
        .on_press(move |s: &mut State| {
            authority.open(s, &path); // Open the written file, not the inline diff.
        })
}

/// DocPreview.tsx: a new file shown as what it is, in its band. A Markdown file is the page it is (the renderer a
/// reply uses), cut at 340 and faded when cut; a CSV or TSV its first rows; a web page the page. The foot holds Open
/// where there is a folder to open it from (Electron's `onOpen`), "The rest is in the file." when the page is cut (or
/// "Only its start was recorded here." when the record holds only its start; never for a page), and "Show the
/// change", which shows its diff with "Show it as a document" to come back.
fn doc_preview_as(s: &State, key: &str, entry: &locust_core::activity_entries::FileEntry, p: &Palette, kind: DocKind) -> El {
    doc_preview_with_disk(s, key, entry, p, kind, &CloudFileAuthority::default())
}

fn doc_preview_with_disk(s: &State, key: &str, entry: &locust_core::activity_entries::FileEntry, p: &Palette, kind: DocKind, authority: &CloudFileAuthority) -> El {
    let l = crate::look::controls::Look::of(p);
    let t = l.t;
    let name = entry.file.path.replace('\\', "/").rsplit('/').next().unwrap_or(&entry.file.path).to_owned();
    if s.activity_open.get(&format!("{key}/as-change")).copied().unwrap_or(false) {
        let diff = if let Some(side)=&authority.beside {
            super::review_changes::file_diff_in_column(s,key,side.folder().and_then(|path|path.to_str()),&entry.file,entry.truncated,entry.reported,p)
        }else if let Some(column) = &authority.column {
            let folder = column.folder().and_then(|root| root.to_str());
            super::review_changes::file_diff_in_column(s, key, folder, &entry.file, entry.truncated, entry.reported, p)
        } else {
            super::review_changes::file_diff_reported(s, None, false, &entry.file, entry.truncated, entry.reported, p)
        };
        return doc_band(&l, key, true)
            .child(diff)
            .child(doc_foot(&l, key).child(el().grow(1.0)).child(doc_switch(&l, s, key, "Show it as a document", false)));
    }
    let clipped_key = format!("{key}/clipped");
    let clipped = kind == DocKind::Document && s.activity_open.get(&clipped_key).copied().unwrap_or(false);
    let body = match kind {
        DocKind::Page => page_preview(s, key, entry, p),
        DocKind::Table => compact_sheet_preview(entry, p)
            .pt(t.px("space-4"))
            .px(t.px("space-5"))
            .pb(t.px("space-2")),
        DocKind::Document => {
            // `.lc-docpreview__page` (shell.css:2411-2417): padded 12/16/6, in the prose face at `--lc-text-prose` (the
            // reply's own renderer draws it so), at most 340 high with the rest hidden. Electron measures
            // `scrollHeight > clientHeight + 1` after layout; the window reads the written page's height the same way.
            let pad = (t.px("space-5"), t.px("space-6"), t.px("space-3"));
            let document = locust_core::changes::document_text_of(&entry.file);
            let written = if let Some(side)=&authority.beside {
                super::reply_actions::reply_beside(s,&document,false,p,side)
            }else if authority.column.is_some() {
                // Column documentation is recorded text. It cannot borrow inline file controls from the thread.
                Markdown::new(&document).omit_unavailable_images().selectable(true)
                    .render(&super::reply_actions::reply_style(p, &s.settings_panel.settings.reply_size))
            } else {
                super::reply_actions::reply_with_copy(s, &document, false, false, p)
            }.key(format!("{key}/written"))
                .on_layout(move |s: &mut State, [_, _, _, h]| {
                    let cut = h + pad.0 + pad.2 > DOC_PAGE_MAX_H + 1.0;
                    if s.activity_open.get(&clipped_key).copied().unwrap_or(false) != cut {
                        s.activity_open.insert(clipped_key.clone(), cut);
                    }
                });
            let fade = if clipped { DOC_PAGE_MAX_H * (1.0 - DOC_PAGE_WHOLE) } else { 0.0 };
            col()
                .key(format!("{key}/doc-page{}", if clipped { "/is-clipped" } else { "" }))
                .w_full()
                .max_h(DOC_PAGE_MAX_H)
                .pt(pad.0)
                .px(pad.1)
                .pb(pad.2)
                .clip_fade_linear(0.0, 0.0, 0.0, fade)
                .child(written)
        }
    };
    let mut foot = doc_foot(&l, key);
    if authority.can_open_here() && authority.folder(s).is_some() {
        foot = foot.child(doc_open(&l, key, &name, entry.file.path.clone(), authority.clone()));
    }
    if (clipped || entry.truncated) && kind != DocKind::Page {
        // `.lc-docpreview__note` (shell.css:2460-2462): muted, in the foot's 13.
        let note = if entry.truncated { "Only its start was recorded here." } else { "The rest is in the file." };
        foot = foot.child(text(note).key(format!("{key}/note")).font(l.ty.body).color(l.c("text-muted")));
    }
    foot = foot.child(el().grow(1.0)).child(doc_switch(&l, s, key, "Show the change", true));
    let label = format!("{name}, as written");
    doc_band(&l, key, false).role("region").label(label).child(body).child(foot)
}

/// DocPreview.tsx's PagePreview (0.425): a new web page, run. Electron frames it inside the card in an iframe 360
/// high, and so does this window on a Mac (page_card_ui.rs). Elsewhere it has no web view, so it says where the page
/// runs, in the place and voice of `.lc-docpreview__framewait` (shell.css:21260-21265: padded 12, 13 muted), and its
/// Page runs it at its own address in the browser beside the conversation.
fn page_preview(s: &State, key: &str, entry: &locust_core::activity_entries::FileEntry, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let name = entry.file.path.replace('\\', "/").rsplit('/').next().unwrap_or(&entry.file.path).to_owned();
    if let Some(page) = super::page_card_ui::page(s, &l, key, &name, &entry.file.path) {
        return page;
    }
    col()
        .w_full()
        .gap(l.t.px("space-3"))
        .padding(l.t.px("space-5"))
        .key(format!("{key}/page"))
        .role("region")
        .label(format!("{name}, running"))
        .child(text(super::reply_page_ui::RUNS_APART).key(format!("{key}/framewait")).font(l.ty.body).color(l.c("text-muted")).w_full().wrap_anywhere())
        .child(row().child(super::reply_page_ui::page_control(format!("{key}/run"), entry.file.path.clone(), p)))
}

/// How many of a finished turn's changed files show before "Show N more" (ActivityCard.tsx `FILE_ROWS_SHOWN`).
pub(super) const FILE_ROWS_SHOWN: usize = 5;

/// The thread's recorded run folder, never the selected teammate's new default.
pub(super) fn foot_workspace(s: &State) -> Option<String> {
    let mate = selected_conversation(s).map(|(t, _)| t);
    match super::thread_view::conversation_run_folder(s, mate) {
        native::RunFolder::Here(path) if !path.as_os_str().is_empty() => Some(path.to_string_lossy().into_owned()),
        _ => None,
    }
}

const CLOUD_FILES_ELSEWHERE: &str = "On your cloud computer, not in this folder yet";

#[derive(Clone, Default)]
struct CloudFileAuthority {
    mission: Option<String>,
    here: Option<bool>,
    column: Option<super::compare_view::ColumnFiles>,
    beside: Option<super::beside::BesideFiles>,
}

impl CloudFileAuthority {
    fn column(column: &super::compare_view::ColumnFiles) -> Self {
        Self { column: Some(column.clone()), ..Default::default() }
    }

    fn beside(side:&super::beside::BesideFiles)->Self {
        Self{beside:Some(side.clone()),..Default::default()}
    }
    fn folder(&self, s: &State) -> Option<String> {
        if let Some(side)=&self.beside{return side.folder().map(|path|path.to_string_lossy().into_owned());}
        match &self.column {
            Some(column) => column.folder().map(|p| p.to_string_lossy().into_owned()),
            None => selected_conversation(s).and_then(|(t, _)| t.folder.clone()),
        }
    }

    fn open(&self, s: &mut State, path: &str) {
        if let Some(side)=&self.beside {
            side.open(s,super::reply_actions::FileTarget{path:path.into(),start:0,end:0});
        } else if let Some(column) = &self.column {
            column.open(s, path);
        } else if self.files_on_disk_now(s) {
            super::reply_actions::open_file(s, super::reply_actions::FileTarget { path: path.to_owned(), start: 0, end: 0 });
        }
    }

    fn reveal(&self, s: &mut State, key: &str, path: &str) {
        if let Some(side)=&self.beside {super::handed_files::reveal_beside_file_at(s,side,key,path);}
        else if let Some(column) = &self.column {
            column.reveal(s, key, path);
        } else if self.files_on_disk_now(s) {
            super::handed_files::reveal_handed_file(s, key, path);
        }
    }

    fn file_menu(&self, s: &State, path: &str, item: El) -> El {
        if self.beside.is_some(){item}else{super::reply_actions::activity_file_menu(item, s, path, self.mission.as_deref(), self.column.as_ref())}
    }

    fn picture(&self, s: &State, path: &str, after_preview: bool, p: &Palette) -> Option<El> {
        if self.beside.is_some(){return None;}
        if let Some(column) = &self.column {
            super::step_pictures::column_activity_picture(s, column, path, after_preview, p)
        } else {
            super::step_pictures::activity_file_picture(s, path, after_preview, p)
        }
    }

    fn of(s: &State, mission: Option<&str>) -> Self {
        let here = mission.and_then(|id| super::messages::cloud_files_here(s, id));
        Self { mission: mission.map(str::to_owned), here, ..Default::default() }
    }

    // RoomScreen.tsx:1308–1315 supplies no onOpenFile. Copy and Show
    // still belong to the exact member's recorded folder.
    fn can_open_here(&self)->bool {
        self.show_disk_actions() && self.beside.as_ref().is_none_or(|side|!side.is_room())
    }

    fn show_disk_actions(&self) -> bool {
        self.here != Some(false) && self.column.as_ref().is_none_or(|column| column.folder().is_some())
            && self.beside.as_ref().is_none_or(|side|side.folder().is_some())
    }

    fn files_on_disk_now(&self, s: &State) -> bool {
        self.beside.as_ref().is_none_or(|side|side.active(s)&&side.folder().is_some())
            && self.column.as_ref().is_none_or(|column| column.folder().is_some_and(std::path::Path::is_dir))
            && self.mission.as_deref().and_then(|id| super::messages::cloud_files_here(s, id)) != Some(false)
    }
}


#[derive(Clone)]
struct FilesPress {
    conversation: Option<String>,
    beside_source: Option<(std::ops::RangeInclusive<usize>, std::sync::Arc<[ledger::Item]>)>,
    source: Option<(PathBuf, std::ops::RangeInclusive<usize>, std::sync::Arc<[ledger::Item]>)>,
    workspace: Option<String>,
    tip: Option<String>,
    files_key: String,
    file_authority: CloudFileAuthority,
}

impl FilesPress {
    fn new(s: &State, turn: &[ledger::Item], scope: &str, workspace: Option<String>, mission: Option<&str>) -> Self {
        let conversation = s.ledger.as_ref().and_then(|p| p.conversation.conversation_id.clone());
        let source = s.ledger.as_ref().and_then(|pane| {
            let index = scope.rsplit('/').next()?.parse::<usize>().ok()?;
            let start = index.checked_sub(turn.len())?;
            let range = start..=index;
            let rows = pane.items.get(range.clone())?;
            (rows[..turn.len()] == *turn && matches!(rows.last(), Some(ledger::Item::Trace(_))))
                .then(|| (pane.dir.clone(), range, std::sync::Arc::from(rows)))
        });
        Self {
            conversation, source, beside_source:None, workspace, file_authority: CloudFileAuthority::of(s, mission),
            tip: s.ledger.as_ref().map(|p| p.snapshot.tip.clone()), files_key: format!("{scope}/files"),
        }
    }

    fn new_beside(s:&State,turn:&[ledger::Item],scope:&str,side:&super::beside::BesideFiles)->Self {
        let beside_source=side.items(s).and_then(|items|{
            let index=scope.rsplit('/').next()?.parse::<usize>().ok()?;
            let start=index.checked_sub(turn.len())?;
            let range=start..=index;
            let rows=items.get(range.clone())?;
            (rows[..turn.len()]==*turn && matches!(rows.last(),Some(ledger::Item::Trace(_))))
                .then(||(range,std::sync::Arc::from(rows)))
        });
        Self{conversation:None,source:None,beside_source,
            workspace:side.folder().map(|p|p.to_string_lossy().into_owned()),tip:None,
            files_key:format!("{scope}/files"),file_authority:CloudFileAuthority::beside(side)}
    }
    fn current(&self, s: &State) -> bool {
        if let Some(side)=&self.file_authority.beside {
            let Some((range,rows))=&self.beside_source else{return false;};
            return side.active(s) && side.items(s).is_some_and(|items|items.get(range.clone())==Some(rows.as_ref()));
        }
        let Some(pane) = s.ledger.as_ref() else { return false };
        let Some((dir, range, rows)) = &self.source else { return false };
        self.conversation == pane.conversation.conversation_id
            && *dir == pane.dir
            && self.tip.as_deref() == Some(pane.snapshot.tip.as_str())
            && pane.items.get(range.clone()) == Some(rows.as_ref())
            && self.workspace == foot_workspace(s)
    }

    fn row_current(&self, s: &State) -> bool {
        self.current(s) && s.activity_open.get(&self.files_key).copied().unwrap_or(true)
    }

}

/// Resolve the recorded path on disk. A display alias for a cloud or compare copy is not file authority.
fn foot_file(root: &str, path: &str) -> Option<PathBuf> {
    let root=PathBuf::from(root);
    locust_core::file_authority::checked_regular_file(&root.join(path),&[root]).ok()
}

fn files_chevron(l: &crate::look::controls::Look, open: bool, key: &str) -> El {
    let icon = if open { &crate::look::icons::CHEVRON_DOWN } else { &crate::look::icons::CHEVRON_RIGHT };
    crate::look::controls::glyph(l, icon, 12.0, Some(l.c("text-muted"))).key(format!("fold-arrow/{key}"))
}

fn file_badge(path: &str, p: &Palette) -> El {
    super::file_icons::badge(path, p.dark).key(format!("filetype/{path}")).a11y_hidden()
}

/// A report can contain just a tool id and no path. That is not a
/// file name. Named edits use the same Catppuccin set as counted edits.
fn reported_file_badge(path: &str, tool: &str, p: &Palette) -> El {
    if path.is_empty() || path == tool {
        let l = crate::look::controls::Look::of(p);
        crate::look::controls::glyph(&l, &crate::look::icons::FILE, 14.0, Some(l.c("text-muted"))).a11y_hidden()
    } else {
        file_badge(path, p)
    }
}

pub(super) fn foot_icon(l: &crate::look::controls::Look, key: String, label: String, icon: &'static rune::Icon) -> El {
    // ActivityCard.tsx:620,644 — Open and Show use the 13px maximize and folder glyphs.
    foot_action(l, key, label.clone(), label, icon, 13.0)
}

fn foot_action(l: &crate::look::controls::Look, key: String, label: String, help: String, icon: &'static rune::Icon, size: f32) -> El {
    // shell.css:2168–2206 — the fixed file controls sit as one group at the right edge.
    row().size(26.0, 26.0).center().radius(l.t.px("radius-control"))
        .key(key).role("button").label(label).help(help).focusable(true)
        .hover(l.c("hover-surface")).hover_group().focus_ring(2.0, -2.0, l.c("focus-ring"))
        .child(crate::look::controls::glyph(l, icon, size, Some(l.c("text-muted"))).group_color(l.c("text-secondary")))
}

fn foot_copy(s: &State, l: &crate::look::controls::Look, key: String, shown: &str) -> El {
    use super::reply_actions::{CLIPBOARD_REFUSED, copy_accessible_name, copy_label, copy_receipt};
    use crate::look::icons;
    let word = copy_label(s.copy_feedback.as_ref(), &key, std::time::Instant::now());
    let help = if word == "Not copied" {
        s.copy_feedback.as_ref().and_then(|f| f.refusal.as_deref()).unwrap_or(CLIPBOARD_REFUSED)
    } else {
        word
    };
    let icon = if word == "Copied" { &icons::CHECK } else { &icons::COPY };
    // CopyButton.tsx:44–50, shell.css:23117–23120: the 12px glyph and an inline receipt.
    foot_action(l, key, copy_accessible_name(word, shown), help.to_owned(), icon, 12.0)
        .children((word != "Copy").then(|| copy_receipt(l, word, l.c("text-secondary"))))
}

fn refuse_foot_copy(s: &mut State, tx: &mut Tx, key: &str, why: &str) {
    use super::reply_actions::{copy_said, settle_copy_feedback};
    let mut feedback = settle_copy_feedback(key, false, std::time::Instant::now());
    feedback.refusal = Some(why.to_owned());
    s.copy_feedback = Some(feedback);
    tx.wake_after(copy_said(false).1);
}

/// ActivityCard.tsx:67 (`readWholeFile`): the words for a changed file this window cannot reach.
const UNREACHABLE_FILE: &str = "Locust could not reach that file.";

fn refuse_unreachable(s: &mut State, scope: &str) {
    s.handed_file_refusal = Some((scope.to_owned(), UNREACHABLE_FILE.to_owned()));
}

/// A files-card row's Open (ActivityCard.tsx:609-622): the file as it is now, in the panel beside the conversation.
fn foot_open(guard: &FilesPress, path: &str, scope: &str) -> impl Fn(&mut State) + Clone + 'static {
    let (epoch, path, root, scope) = (guard.clone(), path.to_owned(), guard.workspace.clone(), scope.to_owned());
    move |s: &mut State| {
        if epoch.row_current(s) && epoch.file_authority.files_on_disk_now(s) {
            if epoch.file_authority.beside.is_some(){epoch.file_authority.open(s,&path)}
            else{open_in_folder(s,root.as_deref(),&path,&scope)}
        }
    }
}

pub(super) fn open_in_folder(s: &mut State, root: Option<&str>, path: &str, scope: &str) {
    let reached = root.and_then(|root| {
        let file = foot_file(root, path)?;
        let in_folder = file.strip_prefix(Path::new(root).canonicalize().ok()?).ok()?.to_string_lossy().into_owned();
        Some((root.to_owned(), in_folder))
    });
    let Some((root, in_folder)) = reached else { return refuse_unreachable(s, scope) };
    let target = super::reply_actions::FileTarget { path: in_folder, start: 0, end: 0 };
    super::reply_actions::open_file_in(s, target, Some(Path::new(&root)));
}

/// A files-card row's Show in the file manager (ActivityCard.tsx:636-646).
fn foot_reveal(guard: &FilesPress, path: &str, scope: &str) -> impl Fn(&mut State) + Clone + 'static {
    let (epoch, path, root, scope) = (guard.clone(), path.to_owned(), guard.workspace.clone(), scope.to_owned());
    move |s: &mut State| {
        if epoch.row_current(s) && epoch.file_authority.files_on_disk_now(s) {
            if epoch.file_authority.beside.is_some(){epoch.file_authority.reveal(s,&scope,&path)}
            else{reveal_in_folder(s,root.as_deref(),&path,&scope)}
        }
    }
}

fn reveal_in_folder(s: &mut State, root: Option<&str>, path: &str, scope: &str) {
    let Some(file) = root.and_then(|root| foot_file(root, path)) else { return refuse_unreachable(s, scope) };
    #[cfg(test)]
    { s.handed_file_refusal = reveal_finished_file(&file).err().map(|err| (scope.to_owned(), err)); }
    #[cfg(not(test))]
    {
        let visit = s.page_visit;
        let scope = scope.to_owned();
        let root = root.unwrap_or_default().to_owned();
        let path = path.to_owned();
        crate::desktop_open_ui::request(s, move || {
            let current = foot_file(&root, &path).filter(|current| current == &file).ok_or_else(|| UNREACHABLE_FILE.to_owned())?;
            reveal_finished_file(&current)
        }, move |s, result| {
            if s.page_visit == visit { s.handed_file_refusal = result.err().map(|err| (scope, err)); }
        });
    }
}

fn finished_file_row(
    entry: &locust_core::activity_entries::FileEntry,
    default: Option<&str>,
    duplicate: bool,
    guard: &FilesPress,
    p: &Palette,
    s: &State,
    scope: &str,
) -> El {
    use crate::look::icons;
    let l = crate::look::controls::Look::of(p);
    let key = format!("{scope}/{}", entry.key);
    let open = s.activity_open.get(&key).copied().unwrap_or(verbose(s) || default == Some(entry.key.as_str()));
    let path = &entry.file.path;
    let shown = locust_core::path_words::relative_path(path, guard.workspace.as_deref());
    let tooltip = locust_core::path_words::display_path(path, guard.workspace.as_deref());
    let tooltip = if guard.file_authority.show_disk_actions() { tooltip } else { format!("{tooltip}\n{CLOUD_FILES_ELSEWHERE}") };
    let name = crate::file_menu::file_base_name(path);
    let toggle = key.clone();
    let epoch = guard.clone();
    let mut expand = row().grow(1.0).min_w(0.0).center_y().gap(l.t.px("space-5"))
        .px(l.t.px("space-5")).py(l.t.px("space-4"))
        .key(format!("fold/{key}")).role("button").label(name.clone()).help(tooltip.clone()).focusable(true)
        .expanded(open).cursor(rune::Cursor::Pointer)
        .on_press(move |s: &mut State| {
            if epoch.row_current(s) { s.activity_open.insert(toggle.clone(), !open); }
        })
        .child(file_badge(path, p).a11y_hidden())
        .child(text(name).font(rune::TextStyle { weight: 500.0, ..type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING) })
            .color(l.c("text-primary")).shrink().truncate().help(tooltip));
    if duplicate {
        if let Some(dir) = shown.rsplit(|c| c == '/' || c == '\\').filter(|part| !part.is_empty()).nth(1) {
            expand = expand.child(text(dir.to_owned()).font(type_::BODY).color(l.c("text-muted")).max_w_frac(0.30).shrink().truncate());
        }
    }
    let status = match entry.file.status.as_str() {
        "ADDED" => Some("new"),
        "DELETED" => Some("deleted"),
        "RENAMED" => Some("renamed"),
        _ => None,
    };
    if let Some(status) = status {
        expand = expand.child(text(status).font(type_::BODY).color(l.c("text-muted")));
    }
    if entry.large && entry.row_counts().is_none() {
        expand = expand.child(text("large").font(type_::BODY).color(l.c("amber-text")));
    }
    if let Some((added, removed)) = entry.row_counts() {
        expand = expand.child(super::changes_panel::line_count_marks(added, removed, p));
    }
    expand = guard.file_authority.file_menu(s, path, expand.child(files_chevron(&l, open, &key)));
    let mut heading = row().key(format!("{key}/line")).w_full().center_y().hover(l.c("hover-surface")).child(expand);
    // ActivityCard.tsx:609-646: Open, Copy and Show on every counted file, whatever the window knows of the folder; a
    // file it cannot reach is refused in words (ActivityCard.tsx:67 `readWholeFile`), never a press that does nothing.
    if guard.file_authority.show_disk_actions() {
        if guard.file_authority.can_open_here() {
            heading = heading.child(foot_icon(&l, format!("{key}/view"), format!("Open {shown}"), &icons::MAXIMIZE)
                .on_press(foot_open(guard, path, &key)));
        }
        if entry.file.status != "DELETED" {
            let epoch = guard.clone();
            let path = path.to_owned();
            let root = guard.workspace.clone();
            let copy_key = format!("{key}/copy");
            heading = heading.child(foot_copy(s, &l, copy_key.clone(), &shown)
                .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                    if !epoch.row_current(s) || !epoch.file_authority.files_on_disk_now(s) { return; }
                    if let Some(side)=&epoch.file_authority.beside{
                        super::handed_files::copy_beside_file(s,side,&copy_key,&path);
                        return;
                    }
                    let Some(file) = root.as_deref().and_then(|root| foot_file(root, &path)) else { return refuse_foot_copy(s, tx, &copy_key, UNREACHABLE_FILE) };
                    match locust_core::text_files::read_for_copy(&path, &file) {
                        Ok(words) => super::reply_actions::request_copy_for(tx, words, copy_key.clone()),
                        Err(why) => refuse_foot_copy(s, tx, &copy_key, &why),
                    }
                }));
        }
        heading = heading.child(foot_icon(&l, format!("{key}/reveal"), format!("Show {shown} in the file manager"), &icons::FOLDER)
            .mr(l.t.px("space-4")).on_press(foot_reveal(guard, path, &key)));
    }
    let mut card = col().w_full().child(heading);
    if open {
        // Same document and diff paths as the steps drawer, including Duet's DocPreview unchanged.
        card = card.child(match locust_core::changes::new_document(&entry.file) {
            Some(locust_core::changes::NewDocument::Markdown) => doc_preview_with_disk(s, &key, entry, p, DocKind::Document, &guard.file_authority),
            Some(locust_core::changes::NewDocument::Page) if guard.file_authority.beside.is_none() && guard.file_authority.show_disk_actions() => doc_preview_as(s, &key, entry, p, DocKind::Page),
            Some(locust_core::changes::NewDocument::Table) => doc_preview_with_disk(s, &key, entry, p, DocKind::Table, &guard.file_authority),
            _ if guard.file_authority.beside.is_some()=>super::review_changes::file_diff_in_column(s,&key,guard.workspace.as_deref(),&entry.file,entry.truncated,entry.reported,p),
            _ => super::review_changes::file_diff_reported(s, None, false, &entry.file, entry.truncated, entry.reported, p),
        });
    }
    if guard.file_authority.show_disk_actions() && entry.file.status != "DELETED"
        && let Some(pic) = guard.file_authority.picture(s,path,open,p)
    {
        card = card.child(pic);
    }
    opens_inside(&key, card)
}

pub(super) fn reveal_finished_file(file: &Path) -> Result<(), String> {
    #[cfg(test)]
    return Err(file.to_string_lossy().into_owned());
    #[cfg(not(test))]
    crate::file_menu::reveal_checked(file)
}

/// ActivityCard.tsx:945–1013: a named edit with no diff is an informative line, not an empty disclosure. `runtime` is the
/// one that ran the turn, in runtimes.ts words, as the card was told it (`turn_runtime`).
fn unreported_file_row(item: &ledger::Item, path: &str, workspace: Option<&str>, p: &Palette, runtime: Option<&str>, ran_on_cloud: bool, finished: bool) -> El {
    let ledger::Item::Tool { name, status, summary, detail } = item else { return el() };
    let l = crate::look::controls::Look::of(p);
    let style = type_::SIDEBAR_MONO_CAPTION.lh(type_::SIDEBAR_MONO_CAPTION.size * type_::LEADING);
    let shown = locust_core::path_words::display_path(path, workspace);
    let (outcome, ink) = if *status == ledger::Status::Running {
        (if finished { "not confirmed" } else { "still running" }.into(), "amber-text")
    } else if *status == ledger::Status::Failed && matches!(name.as_str(), "write_file" | "edit_file") {
        if matches!(detail.runtime_status.as_str(), "refused" | "declined") {
            (detail.runtime_status.clone(), "amber-text")
        } else {
            ("failed".into(), "red-text")
        }
    } else if detail.runtime_status == "result too large to keep" {
        ("result too large to keep".into(), "text-muted")
    } else if ran_on_cloud {
        ("changed on your cloud computer".into(), "text-muted")
    } else {
        (format!("{} did not report the change", runtime.unwrap_or("the runtime")), "text-muted")
    };
    let mut line = row().w_full().center_y().gap(l.t.px("space-5")).px(l.t.px("space-5")).py(l.t.px("space-4"))
        .child(reported_file_badge(path, name, p));
    // ActivityCard.tsx:962–970 retains the path span even when no path was
    // recorded. Its zero-width flex slot still leaves a space-5 gap before
    // the tool tag. The projected fallback is only the tag, never a path.
    let unnamed = summary.is_empty() && path == name;
    if unnamed {
        line = line.child(el().key("unreported-empty-path").w(0.0).a11y_hidden());
    } else {
        line = line.child(text(shown).font(style).color(l.c("text-secondary")).help(path.to_owned()).shrink().truncate());
    }
    if !name.is_empty() && (unnamed || name != path) {
        // shell.css:2332–2337: statuses in this static row use the tracked
        // mono label; the proportional override at :2343–2349 only follows a
        // counted file's .lc-filerow__name, not the static path span.
        let word = if unnamed { name.to_owned() } else { locust_core::activity_entries::file_tool_word(name).to_owned() };
        line = line.child(activity_tag(&l, word, "text-muted"));
    }
    let mut result = text(outcome).font(style).color(l.c(ink)).shrink().truncate();
    if *status == ledger::Status::Running && finished {
        // ActivityCard.tsx:992–1001: a finished turn's unsettled edit is not confirmed,
        // and its tooltip explains that it may have changed the file.
        result = result.help(format!("{} started this change and never said it finished. The file may still have changed.", runtime.unwrap_or("The runtime")));
    }
    line.child(result)
}

/// ActivityCard.tsx:906-943: a file the host saw change and could not diff is a file row like the counted ones, padded
/// as `.lc-filerow` (shell.css:2127-2140), named by its name after its FileTypeIcon, the runtime's own word unless it is
/// "changed", then "changed · seen on disk"; Open and Show at the right edge, and no Copy (it has no text it read).
fn finished_seen_row(item: &ledger::Item, path: &str, duplicate: bool, guard: &FilesPress, p: &Palette, s: &State, scope: &str) -> El {
    use crate::look::icons;
    let ledger::Item::Tool { name: tool, .. } = item else { return el() };
    let l = crate::look::controls::Look::of(p);
    let key = format!("{scope}/seen/{path}");
    let shown = locust_core::path_words::relative_path(path, guard.workspace.as_deref());
    let tooltip = locust_core::path_words::display_path(path, guard.workspace.as_deref());
    let caption = type_::SIDEBAR_MONO_CAPTION.lh(type_::SIDEBAR_MONO_CAPTION.size * type_::LEADING);
    let mut line = row().grow(1.0).min_w(0.0).center_y().gap(l.t.px("space-5")).px(l.t.px("space-5")).py(l.t.px("space-4"))
        .child(file_badge(path, p).a11y_hidden())
        .child(guard.file_authority.file_menu(s, path, text(crate::file_menu::file_base_name(path))
            .font(rune::TextStyle { weight: 500.0, ..type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING) })
            .color(l.c("text-primary")).shrink().truncate().help(tooltip)));
    if duplicate {
        if let Some(dir) = shown.rsplit(|c| c == '/' || c == '\\').filter(|part| !part.is_empty()).nth(1) {
            line = line.child(text(dir.to_owned()).font(type_::BODY).color(l.c("text-muted")).max_w_frac(0.30).shrink().truncate());
        }
    }
    // missionView.ts:521 (`tool: detail.tool === detail.name ? undefined : detail.tool`), ActivityCard.tsx:919.
    let word = locust_core::activity_entries::file_tool_word(tool);
    if !tool.is_empty() && tool != path && word != "changed" {
        line = line.child(text(word.to_owned()).font(type_::BODY).color(l.c("text-muted")));
    }
    line = line.child(text("changed · seen on disk").font(caption).color(l.c("text-muted")));
    // The file as it is now, so nothing on the row can go stale: its presses are not held to the turn as the counted
    // rows' are (`FilesPress`), as the host's row never was.
    let (open_root, open_path, open_key) = (guard.workspace.clone(), path.to_owned(), key.clone());
    let (root, file, scope_key) = (guard.workspace.clone(), path.to_owned(), key.clone());
    let row = row().key(key.clone()).w_full().center_y().hover(l.c("hover-surface")).child(line);
    if !guard.file_authority.show_disk_actions() { return row; }
    let on_disk = guard.clone();
    let reveal = guard.clone();
    let row=if guard.file_authority.can_open_here(){row.child(foot_icon(&l, format!("{key}/view"), format!("Open {shown}"), &icons::MAXIMIZE).on_press(move |s: &mut State| {
        if on_disk.file_authority.files_on_disk_now(s) {
            if on_disk.file_authority.beside.is_some(){if on_disk.row_current(s){on_disk.file_authority.open(s,&open_path)}}
            else{open_in_folder(s,open_root.as_deref(),&open_path,&open_key);}
        }
    }))}else{row};
    row.child(foot_icon(&l, format!("{key}/reveal"), format!("Show {shown} in the file manager"), &icons::FOLDER)
            .mr(l.t.px("space-4")).on_press(move |s: &mut State| {
                if reveal.file_authority.files_on_disk_now(s) {
                    if reveal.file_authority.beside.is_some(){if reveal.row_current(s){reveal.file_authority.reveal(s,&scope_key,&file)}}
                    else{reveal_in_folder(s,root.as_deref(),&file,&scope_key);}
                }
            }))
}

/// The runtime a turn's files card names (Thread.tsx:675 `runtimeDisplayName(item.reportedBy)`): the turn's first call's
/// sourceAdapter (missionView.ts:4167), in runtimes.ts words; "the runtime" when none was reported (ActivityCard.tsx:1012).
fn turn_runtime(turn: &[ledger::Item]) -> Option<&str> {
    turn.iter().find_map(|item| match item { ledger::Item::Tool { detail, .. } => Some(detail.reported_by.as_str()), _ => None })
        .filter(|runtime| !runtime.is_empty()).map(locust_core::carry_on::display_name)
}

/// Thread.tsx:668 mounts ActivityCard's files variant before the trace, then Undo below the trace.
pub(super) fn turn_foot_card(turn: &[ledger::Item], p: &Palette, s: &State, scope: &str, mission: Option<&str>) -> Option<El> {
    turn_foot_card_at(turn,p,s,scope,mission,None)
}
pub(super) fn turn_foot_card_beside(turn:&[ledger::Item],p:&Palette,s:&State,scope:&str,side:&super::beside::BesideFiles)->Option<El>{
    turn_foot_card_at(turn,p,s,scope,None,Some(side))
}
fn turn_foot_card_at(turn:&[ledger::Item],p:&Palette,s:&State,scope:&str,mission:Option<&str>,side:Option<&super::beside::BesideFiles>)->Option<El>{
    use locust_core::turn_foot::Row;
    let workspace=if let Some(side)=side{side.folder().map(|p|p.to_string_lossy().into_owned())}else{foot_workspace(s)};
    let foot=locust_core::turn_foot::turn_foot(turn,workspace.as_deref())?;
    let guard=if let Some(side)=side{FilesPress::new_beside(s,turn,scope,side)}else{FilesPress::new(s,turn,scope,workspace,mission)};
    let l = crate::look::controls::Look::of(p);
    let key = format!("{scope}/files");
    let open = s.activity_open.get(&key).copied().unwrap_or(true);
    let undone = mission.is_some_and(|m| crate::turn_undo::put_back(s, m));
    let heading = locust_core::turn_foot::files_heading(foot.edited, foot.seen, undone);
    let counts = foot.rows.iter().try_fold((0, 0), |(a, d), row| match row {
        Row::File { entry, .. } => entry.row_counts().map(|(x, y)| (a + x, d + y)),
        // ActivityCard.tsx:410-413: totals add the file rows only (an unreported change is not one) and only when every
        // file row's counts are known.
        Row::Unreported { .. } => Some((a, d)),
    });
    let epoch = guard.clone();
    let toggle = key.clone();
    let radius = l.t.px("radius-card");
    // ActivityCard.tsx:520 `button.lc-activity` inside the `.lc-card` (:492): shell.css:1958-1972 gives the head a box of
    // its own, its border and radius the card's, its padding inside that border.
    let mut header = row().key(format!("fold/{key}")).w_full().center_y().gap(l.t.px("space-5"))
        .radius(radius).border(1.0, l.c("border-card")).border_layout()
        .px(l.t.px("space-5")).py(l.t.px("space-4")).hover(l.c("hover-surface"))
        .role("button").label(heading.clone()).focusable(true).expanded(open)
        .on_press(move |s: &mut State| {
            if epoch.current(s) { s.activity_open.insert(toggle.clone(), !open); }
        })
        .child(crate::look::controls::glyph(&l, &crate::look::icons::DIFF, 14.0, Some(l.c("text-secondary"))))
        .child(text(heading).font(type_::SIDEBAR_MONO_CAPTION.lh(type_::SIDEBAR_MONO_CAPTION.size * type_::LEADING))
            .color(l.c("text-secondary")).shrink().truncate())
        .child(el().grow(1.0));
    if let Some((a, d)) = counts {
        header = header.child(folded_line_counts(a, d, l.t.px("space-4"), p).key(format!("{key}/totals")));
    }
    let mut card = col().w_full().key(format!("{scope}/turn-foot")).radius(radius).border(1.0, l.c("border-card"))
        .border_layout().fill(l.c("bg-raised")).clip_rounded(radius).child(header.child(files_chevron(&l, open, &key)));
    if open {
        let file = |r: &Row| match r {
            Row::File { entry, .. } => entry.file.path.clone(),
            Row::Unreported { path, .. } => path.clone(),
        };
        let mut named = std::collections::HashMap::<String, usize>::new();
        for r in &foot.rows {
            *named.entry(crate::file_menu::file_base_name(&file(r)).to_lowercase()).or_default() += 1;
        }
        let entries: Vec<_> = foot.rows.iter().filter_map(|r| match r { Row::File { entry, .. } => Some(entry.clone()), _ => None }).collect();
        let page = locust_core::activity_entries::new_page_entry(&entries).map(str::to_owned);
        let all_key = format!("{scope}/files/all");
        // Electron ActivityCard.tsx:479–489: exactly seven all show. Eight produces “Show 3 more”.
        let capped = !verbose(s) && !s.activity_open.get(&all_key).copied().unwrap_or(false) && foot.rows.len() > FILE_ROWS_SHOWN + 2;
        let shown = if capped { &foot.rows[..FILE_ROWS_SHOWN] } else { &foot.rows[..] };
        let mut list = col().w_full().border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout();
        for row in shown {
            let shown = match row {
                Row::File { entry, .. } => {
                    let dup = named[&crate::file_menu::file_base_name(&entry.file.path).to_lowercase()] > 1;
                    finished_file_row(entry, page.as_deref(), dup, &guard, p, s, scope)
                }
                Row::Unreported { at, path, observed } if !observed => {
                    let row = unreported_file_row(&turn[*at], path, guard.workspace.as_deref(), p, turn_runtime(turn), guard.file_authority.here.is_some(), true);
                    if crate::file_menu::looks_like_file_path(path) { guard.file_authority.file_menu(s, path, row) } else { row }
                },
                Row::Unreported { at, path, .. } => {
                    let dup = named[&crate::file_menu::file_base_name(path).to_lowercase()] > 1;
                    finished_seen_row(&turn[*at], path, dup, &guard, p, s, scope)
                }
            };
            let picture_path = match row {
                Row::Unreported { at, path, .. } if tool_allows_picture(&turn[*at]) => Some(path.as_str()),
                _ => None,
            };
            list = list.child(shown);
            if guard.file_authority.beside.is_none() && guard.file_authority.show_disk_actions() && let Some(path) = picture_path
                && let Some(pic) = crate::step_pictures::activity_picture(s, path, p)
            {
                list = list.child(pic);
            }
        }
        if capped {
            let words = format!("Show {} more", foot.rows.len() - FILE_ROWS_SHOWN);
            list = list.child(row().key(format!("{scope}/files/more")).w_full()
                .px(l.t.px("space-5")).py(l.t.px("space-3")).hover(l.c("hover-surface")).hover_group()
                .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout()
                .role("button").label(words.clone()).focusable(true)
                .child(text(words).font(type_::SIDEBAR_MONO_CAPTION).color(l.c("text-muted")).group_color(l.c("text-secondary")))
                .on_press(move |s: &mut State| {
                    if guard.row_current(s) { s.activity_open.insert(all_key.clone(), true); }
                }));
        }
        if let Some((owned, err)) = &s.handed_file_refusal
            && (entries.iter().any(|entry| *owned == format!("{scope}/{}", entry.key))
                || foot.rows.iter().any(|r| matches!(r, Row::Unreported { observed: true, path, .. } if *owned == format!("{scope}/seen/{path}"))))
        {
            list = list.child(text(err.clone()).font(type_::BODY).color(l.c("text-muted")).w_full().wrap()
                .px(l.t.px("space-5")).py(l.t.px("space-4")));
        }
        card = card.child(list);
    }
    Some(card)
}

// shell.css:2086–2090: the child list hangs from a hairline below its step line.
const STEP_LIST_LEFT_MARGIN: f32 = 5.0;
const STEP_LIST_HAIRLINE: f32 = 1.0;
// shell.css:2044–2047: the keyboard-only step outline.
const STEP_FOCUS_WIDTH: f32 = 2.0;
const STEP_FOCUS_OFFSET: f32 = 2.0;

fn step_list(key: &str, l: &crate::look::controls::Look) -> El {
    col().key(format!("step-list/{key}")).self_stretch()
        .mt(l.t.px("space-3")).mb(l.t.px("space-2")).ml(STEP_LIST_LEFT_MARGIN)
        .border_sides([0.0, 0.0, 0.0, STEP_LIST_HAIRLINE], l.c("border-hairline")).border_layout()
}

// shell.css:2094–2103: pure thought prose is quiet and has its own inset.
fn step_thought_inset(block: El, l: &crate::look::controls::Look) -> El {
    block.pl(l.t.px("space-4")).py(l.t.px("space-2"))
}

fn step_thought_words(words: &str, p: &Palette, l: &crate::look::controls::Look) -> El {
    // The thought rule changes the size, not the paragraph's leading (shell.css:1470–1472).
    let size = l.t.px("text-control");
    let style = markdown_style(p).text(l.c("text-muted"))
        .body_font(l.ty.control.lh(size * type_::PROSE_LEADING))
        .list_font(l.ty.control.lh(size * type_::LEADING)).prose_family();
    Markdown::new(without_headline(words).trim().to_owned()).selectable(true).render(&style).w_full()
}

/// What a group of steps works out from its steps alone (O36): its changed files, which parses every patch
/// (`net_entries`), and its line (`steps_line`). A thread builds every shown group on every rebuild, and most groups
/// never change after their turn, so each group keeps what it last worked out with the steps it came from, and works
/// it out again only when those steps, the folder or the open state differ.
struct GroupFacts {
    items: Vec<ledger::Item>,
    workspace: Option<String>,
    open: bool,
    entries: std::rc::Rc<Vec<(usize, locust_core::activity_entries::FileEntry)>>,
    line: std::rc::Rc<locust_core::steps_line::StepsLine>,
    /// The pictures the steps read or wrote, oldest first, each once.
    pictures: std::rc::Rc<Vec<String>>,
    used: u64,
}

/// Groups kept: a long thread shows at most `EARLIER_ROWS_SHOWN` (400) rows, so this holds every group on screen
/// with room for the last thread; past it, the least recently used half goes.
const GROUP_FACTS_KEPT: usize = 1024;

thread_local! {
    static GROUP_FACTS: std::cell::RefCell<(u64, HashMap<String, GroupFacts>)> = std::cell::RefCell::new((0, HashMap::new()));
}

fn group_facts(
    key: &str, items: &[ledger::Item], finished: bool, workspace: Option<&str>, open: bool,
) -> (std::rc::Rc<Vec<(usize, locust_core::activity_entries::FileEntry)>>, std::rc::Rc<locust_core::steps_line::StepsLine>, std::rc::Rc<Vec<String>>) {
    GROUP_FACTS.with(|kept| {
        let (tick, groups) = &mut *kept.borrow_mut();
        *tick += 1;
        if let Some(held) = groups.get_mut(key)
            && held.open == open
            && held.workspace.as_deref() == workspace
            && held.items.as_slice() == items
        {
            held.used = *tick;
            return (held.entries.clone(), held.line.clone(), held.pictures.clone());
        }
        let entries = std::rc::Rc::new(locust_core::activity_entries::net_entries(items, workspace));
        let line = std::rc::Rc::new(locust_core::steps_line::steps_line(items, finished, workspace, open));
        let pictures = std::rc::Rc::new(group_pictures(items, &entries));
        if groups.len() >= GROUP_FACTS_KEPT && !groups.contains_key(key) {
            let mut ages: Vec<u64> = groups.values().map(|g| g.used).collect();
            ages.sort_unstable();
            let cut = ages[ages.len() / 2];
            groups.retain(|_, g| g.used > cut);
        }
        groups.insert(key.to_owned(), GroupFacts {
            items: items.to_vec(), workspace: workspace.map(str::to_owned), open,
            entries: entries.clone(), line: line.clone(), pictures: pictures.clone(), used: *tick,
        });
        (entries, line, pictures)
    })
}

/// The picture one step's own row draws under it when it is open: a successful Read's file, or a change with no diff.
fn step_picture_path(item: &ledger::Item, has_diff: bool) -> Option<&str> {
    match item {
        ledger::Item::Tool { name, summary, detail, .. }
            if !has_diff && tool_allows_picture(item) && locust_core::activity_entries::file_tool_word(name) == "Read" =>
        {
            [summary.as_str(), detail.arguments.as_str()].into_iter().map(str::trim).find(|s| !s.is_empty())
        }
        ledger::Item::Tool { .. } if !has_diff && tool_allows_picture(item) =>
            locust_core::activity_entries::unreported(item).map(|(path, _, _)| path),
        _ => None,
    }
}

/// Every picture the open group would draw, oldest first; one touched twice stands where it was last touched.
fn group_pictures(items: &[ledger::Item], entries: &[(usize, locust_core::activity_entries::FileEntry)]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for (i, item) in items.iter().enumerate().filter(|(_, item)| tool_allows_picture(item)) {
        let mut paths = locust_core::activity_summary::unreported_paths(item);
        if paths.is_empty() {
            paths.extend(step_picture_path(item, entries.iter().any(|(at, _)| *at == i)).map(str::to_owned));
        }
        for path in paths.into_iter().filter(|path| locust_core::image_files::is_image_path(path)) {
            found.retain(|kept| *kept != path);
            found.push(path);
        }
    }
    found
}

/// Previews a closed step line shows; the older pictures are the number before them.
const STEP_LINE_PICTURES: usize = 3;

/// The small pictures at the right end of a closed step line, as Claude draws them (Colin, 24 Dec 2026): the newest
/// three, and how many older ones there are. A refused or missing picture takes no place.
fn step_line_pictures(key: &str, paths: &[String], s: &State, authority: &CloudFileAuthority, l: &crate::look::controls::Look) -> Option<El> {
    use super::step_pictures::Small;
    if authority.beside.is_some(){return None;}
    let mut shown = Vec::new();
    let (mut places, mut older) = (STEP_LINE_PICTURES, paths.len());
    for path in paths.iter().rev() {
        if places == 0 { break; }
        older -= 1;
        match super::step_pictures::small_picture(s, authority.column.as_ref(), path) {
            Small::None => continue,
            // Its place is kept, so an older picture never stands in it for a moment.
            Small::Coming => {}
            Small::Drawn(image) => {
                let (authority, file) = (authority.clone(), path.clone());
                shown.extend(super::step_pictures::small_card(&image, path, l, move |s: &mut State| authority.open(s, &file)));
            }
        }
        places -= 1;
    }
    if shown.is_empty() { return None; }
    shown.reverse();
    let more = (older > 0).then(|| text(format!("+{older}")).key(format!("step-pictures-more/{key}")).font(step_line_font(l)).color(l.c("text-muted")));
    Some(row().key(format!("step-pictures/{key}")).center_y().gap(STEP_LINE_GAP).shrink_weight(0.0).children(more).children(shown))
}

#[cfg(test)]
pub(super) fn activity_group(items: &[ledger::Item], p: &Palette, s: &State, scope: &str) -> El {
    activity_group_for_thread(items, p, s, scope, locust_core::steps_fold::GroupPosition::Ordinary, None)
}

pub(super) fn activity_group_for_thread(
    items: &[ledger::Item], p: &Palette, s: &State, scope: &str, position: locust_core::steps_fold::GroupPosition, mission: Option<&str>,
) -> El {
    activity_group_with_authority(items, p, s, scope, position, &CloudFileAuthority::of(s, mission))
}

pub(super) fn activity_group_for_column(
    items: &[ledger::Item], p: &Palette, s: &State, scope: &str, position: locust_core::steps_fold::GroupPosition, column: &super::compare_view::ColumnFiles,
) -> El {
    activity_group_with_authority(items, p, s, scope, position, &CloudFileAuthority::column(column))
}

pub(super) fn activity_group_beside(items:&[ledger::Item],p:&Palette,s:&State,scope:&str,
    position:locust_core::steps_fold::GroupPosition,side:&super::beside::BesideFiles)->El {
    activity_group_with_authority(items,p,s,scope,position,&CloudFileAuthority::beside(side))
}

pub(super) fn activity_item_beside(item:&ledger::Item,p:&Palette,s:&State,scope:&str,side:&super::beside::BesideFiles)->El {
    activity_item_with_files(item,p,s,scope,locust_core::activity_entries::files(item),&CloudFileAuthority::beside(side),false,false)
}

fn activity_group_with_authority(
    items: &[ledger::Item], p: &Palette, s: &State, scope: &str, position: locust_core::steps_fold::GroupPosition, authority: &CloudFileAuthority,
) -> El {
    use locust_core::steps_fold::GroupPosition;
    let key = format!("{scope}/group/{}", activity_id(&items[0]));
    let clip_key = key.clone();
    // Thread.tsx:499–505 folds even a live group by default. ActivityCard.tsx:360–369
    // closes one the run has moved past only if neither the person nor verbose mode opened it.
    let open = match (s.activity_open.get(&key).copied(), verbose(s), position) {
        (Some(open), _, _) => open,
        (None, true, _) => true,
        (None, false, GroupPosition::Superseded) => false,
        (None, false, GroupPosition::Live | GroupPosition::Ordinary) => false,
    };
    let finished = items.iter().filter_map(|i| if let ledger::Item::Tool { detail, .. } = i { Some(detail.finished) } else { None }).all(|f| f);
    let folder = authority.folder(s);
    let workspace = folder.as_deref();
    // The line is `stepsLine`'s (Thread.tsx: the closed line, or the open one, which drops a lone thought's preview):
    // ActivityCard.tsx:493–518 and shell.css:2050–2083: only the sentence gives way.
    // Outcomes, mono line counts and the disclosure chevron keep their own boxes.
    // Both are worked out once while the group's steps stay the same (O36, `group_facts`).
    let (entries, line, pictures) = group_facts(&key, items, finished, workspace, open);
    let counts = locust_core::activity_entries::header_counts_of(&entries);
    let mut label = line.segments[0].text.clone();
    let rest: Vec<&locust_core::steps_line::Segment> = line.segments[1..].iter().collect();
    let l = crate::look::controls::Look::of(p);
    // The outcomes ride the line, after its words (`.lc-steps__extra`), never a caption under it (Colin, 29 Nov 22:33:
    // "tiny captions under rows"); a line that is itself the failure is amber (`.lc-steps__text.is-amber`).
    let mut extras = step_extras(&key, &rest, &l);
    let amber = line.segments[0].amber.then(|| l.c("amber-text"));
    // A thought that is only its headline has nothing to open onto (ActivityCard 0.875, Colin's frame of 13 Nov:
    // "Waiting for script output" opened onto an empty quote bar). The headline is already the line, so such a
    // thought draws nothing inside the step, and a step with nothing else inside is a line with no chevron.
    let headline_only = |item: &ledger::Item| matches!(item, ledger::Item::Thought { text, .. } if (items.len() == 1 || !text.trim().is_empty()) && without_headline(text).trim().is_empty());
    let listed: Vec<&ledger::Item> = items.iter().filter(|item| !headline_only(item)).collect();
    // The line's place in the thread, kept as it grows (missionView's steps key).
    let group_key = key.clone();
    let words = step_words(&key, line.segments[0].text.clone(), amber, p)
        .first_line_that_fits(line.shorter.clone(), Some(line.title.clone()));
    let heading = if listed.is_empty() {
        // `.lc-steps__line.is-static` (shell.css, 0.875): the same line as the button form, `padding: 2px 0` and the
        // control size, muted, on the reply's edge; only the chevron and the press are gone (Colin, 29 Nov: rows
        // staggered, a static step sat 2 right of the others in smaller type).
        row().key(format!("fold/{key}")).self_start().max_w_frac(1.0).center_y().gap(STEP_LINE_GAP).py(STEP_LINE_PAD_Y)
            .child(words).children(extras)
    } else {
        // shell.css:2044–2047, and ActivityCard.tsx:501: a native browser button activates
        // on Return and Space and uses the same keyboard-only focus outline as other controls.
        let enter_key = key.clone();
        if let Some((added, removed)) = counts.filter(|(a, d)| a + d > 0) {
            label.push(' ');
            label.push_str(&locust_core::changes::line_counts(added, removed));
            extras.push(folded_line_counts(added, removed, l.t.px("space-3"), p)
                .key(format!("fold-counts/{key}")).shrink_weight(0.0));
        }
        steps_disclosure(key, label, words, extras, open, p)
            .max_w_frac(1.0)
            .focusable(true)
            .radius(l.t.px("radius-control"))
            .focus_ring(STEP_FOCUS_WIDTH, STEP_FOCUS_OFFSET, l.c("focus-ring"))
            .on_key(move |s: &mut State, ev, tx| {
                if ev.key != rune::Key::Enter || ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo {
                    return false;
                }
                if !tx.key_repeat() {
                    s.activity_open.insert(enter_key.clone(), !open);
                }
                true
            })
    };
    // One shape open or closed, so opening the line by keyboard leaves the focus where it was.
    let heading = if pictures.is_empty() || !authority.show_disk_actions() {
        heading
    } else {
        let small = if open { None } else { step_line_pictures(&clip_key, &pictures, s, authority, &l) };
        row().key(format!("step-line/{clip_key}")).w_full().center_y().justify_between().gap(l.t.px("space-5"))
            .child(row().shrink().child(heading)).children(small)
    };
    let mut group = col().w_full().key(group_key).child(heading);
    if listed.is_empty() {
        return opens_inside(&clip_key, group);
    }
    if open {
        let mut list = step_list(&clip_key, &l);
        if let [ledger::Item::Thought { text: words, .. }] = listed.as_slice() && !words.trim().is_empty() {
            // The lone thought is both the list and the thought block (ActivityCard.tsx:550–553).
            list = step_thought_inset(list, &l).child(step_thought_words(words, p, &l));
        } else {
            list = list.pl(l.t.px("space-4"));
            // The disclosure line already summarizes these calls. Under it, draw each actual
            // call once, in its original order (ActivityCard.tsx:565, 976–1014).
            for (i, item) in items.iter().enumerate() {
                if headline_only(item) {
                    continue;
                }
                // Beside other steps, a thought is its words, not a second headline or a new fold.
                if let ledger::Item::Thought { text: words, .. } = item && !words.trim().is_empty() {
                    list = list.child(
                        step_thought_inset(col().key(format!("{scope}/steps-thought/{}", activity_id(item))).w_full(), &l)
                            .child(step_thought_words(words, p, &l)),
                    );
                    continue;
                }
                let paths = locust_core::activity_summary::unreported_paths(item);
                if paths.is_empty() {
                    let files: Vec<_> = entries.iter().filter(|(at, _)| *at == i).map(|(_, f)| f.clone()).collect();
                    // ActivityCard.tsx:1018: the image of a successful Read sits under the actual call, not under the fold.
                    let picture_path = step_picture_path(item, !files.is_empty());
                    list = list.child(activity_item_with_files(item, p, s, scope, files, authority, true, false));
                    if authority.show_disk_actions() && let Some(path) = picture_path
                        && let Some(pic) = authority.picture(s, path, false, p)
                    {
                        list = list.child(pic);
                    }
                } else {
                    let mut rows = col().w_full();
                    for path in paths {
                        rows = rows.child(file_without_diff(item, &path, false, s, p, scope, authority));
                        // ActivityCard.tsx:1017: a failed/refused change does not get a thumbnail.
                        if authority.show_disk_actions() && tool_allows_picture(item)
                            && let Some(pic) = authority.picture(s, &path, false, p)
                        {
                            rows = rows.child(pic);
                        }
                    }
                    list = list.child(rows);
                }
            }
        }
        group = group.child(list);
    }
    opens_inside(&clip_key, group)
}

#[cfg(test)]
#[path = "thread_words_drawn_tests.rs"]
mod thread_words_drawn_tests;

#[cfg(test)]
#[path = "note_code_tests.rs"]
mod note_code_tests;

#[cfg(test)]
#[path = "thought_line_tests.rs"]
mod thought_line_tests;
#[cfg(test)]
#[path = "claude_thinking_row_tests.rs"]
mod claude_thinking_row_tests;

#[cfg(test)]
#[path = "background_helper_tests.rs"]
mod background_helper_tests;
#[cfg(test)]
#[path = "tool_words_rows_tests.rs"]
mod tool_words_rows_tests;

#[cfg(test)]
#[path = "plan_unticked_tests.rs"]
mod plan_unticked_tests;
#[cfg(test)]
#[path = "plan_underway_tests.rs"]
mod plan_underway_tests;

#[cfg(test)]
#[path = "nothing_still_running_tests.rs"]
mod nothing_still_running_tests;

#[cfg(test)]
#[path = "reach_says_so_tests.rs"]
mod reach_says_so_tests;

#[cfg(test)]
#[path = "thread_items_port_tests.rs"]
mod thread_items_port_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_tool(id: &str, name: &str, summary: &str, running: bool) -> ledger::Item {
        ledger::Item::Tool {
            name: name.into(),
            summary: summary.into(),
            detail: Box::new(ledger::ToolDetail {
                recorded_step: None,
                id: id.into(),
                observed_edit: false,
                patch: None,
                reported_by: String::new(),
                parent: String::new(),
                arguments: String::new(),
                display_target: String::new(),
                output: String::new(),
                output_reported: false,
                runtime_status: String::new(),
                duration_ms: None,
                exit_code: if running { None } else { Some(0) },
                helper: false,
                helper_type: String::new(),
                background: false,
                finished: !running,
                progress: String::new(),
                background_ended: String::new(),
                children: Vec::new(),
                after_end: false,
            }),
            status: if running {
                ledger::Status::Running
            } else {
                ledger::Status::Done
            },
        }
    }

    // ActivityCard.tsx:573,918 and shell.css:2253–2262. Both
    // counted and seen-file rows cap a duplicate's directory at 30%.
    #[test]
    fn job232_duplicate_file_directories_have_the_same_cap(){
        let dir="long-directory-".repeat(14);
        let path=format!("{dir}/same.txt");
        let mut item=sample_tool("duplicate-file","edit",&path,false);
        if let ledger::Item::Tool{detail,..}=&mut item{
            detail.patch=Some(locust_core::activity_entries::Patch{
                text:format!("--- a/{path}\n+++ b/{path}\n@@ -1 +1 @@\n-before\n+after\n"),
                added:1,removed:1,truncated:false
            });
        }
        let view=|(s,item,path):&(State,ledger::Item,String),_:&mut rune::Cx<(State,ledger::Item,String)>|{
            let p=Palette::new(true);
            let guard=FilesPress::new(s,std::slice::from_ref(item),"fixture",None,None);
            let files=locust_core::activity_entries::files(item);
            col().w_full().gap(8.).child(finished_file_row(&files[0],None,true,&guard,&p,s,"counted"))
                .child(finished_seen_row(item,path,true,&guard,&p,s,"seen"))
        };
        let mut rt=Box::new(rune::Runtime::new((State::default(),item,path),view,(640.,500.),rune::Env::new(true,1.)));
        rt.frame(0.);
        let all=rt.elements();
        let dirs:Vec<_>=all.iter().filter(|e|e.text.as_deref()==Some(dir.as_str())).collect();
        assert_eq!(dirs.len(),2);
        for label in dirs{
            let parent=&all[label.parent.unwrap()];
            assert!(label.rect[2]<=parent.rect[2]*0.30+1.,"directory takes more than 30%: {:?} of {:?}",label.rect,parent.rect);
            let same_name=all.iter().find(|e|e.text.as_deref()==Some("same.txt")&&e.path.starts_with(&format!("{}/",parent.path))).unwrap();
            assert!(same_name.rect[2]>30.,"the file itself has room");
        }
    }

    #[test]
    fn the_files_card_uses_the_net_patch_and_keeps_step_evidence_behind_disclosure() {
        let mut items = vec![];
        for (id, observed, added) in [("step", false, 1), ("host", true, 2)] {
            let mut item = sample_tool(id, "edit", "README.md", false);
            if let ledger::Item::Tool {detail,..} = &mut item {
                detail.observed_edit = observed;
                detail.patch = Some(locust_core::activity_entries::Patch {
                    text: if added == 1 { "--- a/README.md\n+++ b/README.md\n@@ -1 +1 @@\n-old\n+new\n" } else { "--- a/README.md\n+++ b/README.md\n@@ -1,2 +1,2 @@\n-old\n-draft\n+new\n+ready\n" }.into(),
                    added, removed: added, truncated: false,
                });
            }
            items.push(item);
        }
        let mut s = State::default();
        s.activity_open.insert("conv/group/step".into(), true);
        let nodes = group_nodes(&items, &mut s);
        let said = nodes.iter().filter_map(|e| e.text.as_deref()).collect::<Vec<_>>().join("\n");
        counted_row(&nodes, "fold/conv/host/file/0", &["README.md", "+2", "−2"]);
        assert!(!said.contains("+3"), "{said}");
        assert!(said.contains("Step change"), "{said}");
        assert!(!nodes.iter().any(|e| e.key.as_deref()==Some("fold/conv/step/file/0")));
        s.activity_open.insert("conv/step/step".into(), true);
        counted_row(&group_nodes(&items, &mut s), "fold/conv/step/file/0", &["README.md", "+1", "−1"]);
    }

    fn group_nodes(items: &[ledger::Item], s: &mut State) -> Vec<rune::ElementInfo> {
        let taken = std::mem::take(s);
        let mut rt = rune::Runtime::new(
            (taken, items.to_vec()),
            |(s, items), _| activity_group(items, &Palette::new(true), s, "conv"),
            (600.0, 400.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let out = rt.elements();
        *s = rt.state.0;
        out
    }

    fn group_text(items: &[ledger::Item], s: &mut State) -> String {
        group_nodes(items, s).into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
    }

    // ActivityCard.tsx:570–587 puts name, optional status, large fact and
    // counts in separate cells. Check all actual row descendants in order:
    // a flat old label must not satisfy the count and position witnesses.
    fn counted_row(nodes: &[rune::ElementInfo], key: &str, wanted: &[&str]) {
        let matches: Vec<_> = nodes.iter().filter(|e| e.key.as_deref() == Some(key) && !e.exiting).collect();
        assert_eq!(matches.len(), 1, "one counted row: {key}");
        let root = matches[0];
        let prefix = format!("{}/", root.path);
        let cells: Vec<_> = nodes.iter().filter(|e| e.path.starts_with(&prefix) && !e.exiting)
            .filter_map(|e| e.text.as_deref().filter(|t| !t.trim().is_empty()).map(|t| (t,e.rect))).collect();
        assert_eq!(cells.iter().map(|(t,_)| *t).collect::<Vec<_>>(), wanted, "{key}: {cells:?}");
        assert!(cells.windows(2).all(|pair| pair[0].1[0] <= pair[1].1[0]), "cells read left to right: {cells:?}");
    }

    // Ported from renderer/src/the-newest-group-stays-folded.test.tsx & a-growing-group-shows-its-rows.test.tsx
    #[test]
    fn activity_group_stays_folded_until_opened_and_then_shows_every_row() {
        let items = vec![
            sample_tool("t1", "read_file", "Read Cargo.toml", false),
            sample_tool("t2", "exec_command", "cargo test", true),
        ];
        let mut s = State::default();
        let folded_text = group_text(&items, &mut s);
        // stepsLine's counts: mixed kinds name nothing (0.610).
        assert!(folded_text.contains("Read a file, ran a command"), "{folded_text}");
        assert!(!folded_text.contains("Read Cargo.toml"));
        assert!(!folded_text.contains("cargo test"));

        s.activity_open.insert("conv/group/t1".into(), true);
        let open_text = group_text(&items, &mut s);
        assert!(open_text.contains("Read Cargo.toml"));
        assert!(open_text.contains("cargo test"));
    }

    #[test]
    fn named_files_without_a_diff_reach_separate_headless_rows() {
        let items = vec![sample_tool("t1", "file_change", "C:/w/README.md\nC:/w/src/prices.ts", false)];
        let mut s = State::default();
        s.activity_open.insert("conv/group/t1".into(), true);
        let said = group_text(&items, &mut s);
        assert!(said.contains("Edited 2 files"), "{said}");
        assert!(said.contains("C:/w/README.md · change not reported"), "{said}");
        assert!(said.contains("…/src/prices.ts · change not reported"), "{said}");
        assert_eq!(said.matches("change not reported").count(), 2);
        assert!(!said.contains("file_change"));
    }

    /// ActivityCard.tsx:554–565, 949–1012: the open activity has each call's own target.
    /// Job 145 keeps the command as a separate command row and removes the extra summary in the open Native list.
    #[test]
    fn an_opened_group_lists_each_read_and_keeps_the_command() {
        let mut items = vec![
            sample_tool("t1", "read_file", "a.ts", false),
            sample_tool("t2", "read_file", "b.ts", false),
            sample_tool("t3", "read_file", "c.ts", false),
            sample_tool("t4", "exec_command", "cargo test", false),
        ];
        for item in &mut items[..3] {
            if let ledger::Item::Tool { detail, .. } = item { detail.exit_code = None; }
        }
        let mut s = State::default();
        s.activity_open.insert("conv/group/t1".into(), true);
        let said = group_text(&items, &mut s);
        assert_eq!(said.matches("Read 3 files").count(), 1, "only the header summarizes: {said}");
        assert!(!said.contains("a.ts, b.ts, c.ts"), "not another summary: {said}");
        let positions = ["a.ts · Read · done", "b.ts · Read · done", "c.ts · Read · done", "cargo test"]
            .map(|row| said.find(row).unwrap_or_else(|| panic!("missing {row}: {said}")));
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]), "{said}");
    }

    fn thought(id: &str, words: &str) -> ledger::Item {
        ledger::Item::Thought { id: id.into(), text: words.into(), duration_ms: Some(2_000) }
    }

    fn group_buttons(items: &[ledger::Item], s: &mut State) -> usize {
        let taken = std::mem::take(s);
        let mut rt = rune::Runtime::new(
            (taken, items.to_vec()),
            |(s, items), _| activity_group(items, &Palette::new(true), s, "conv"),
            (600.0, 400.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let n = rt.elements().into_iter().filter(|e| e.role == "button").count();
        *s = rt.state.0;
        n
    }

    /// a-step-with-nothing-inside-is-a-line.test.tsx: a step whose only thought is its headline is a line with no
    /// chevron, since there is nothing to press for; it says the headline and nothing else.
    #[test]
    fn a_step_whose_thought_is_only_its_headline_is_a_line_with_nothing_to_press() {
        let items = vec![thought("th1", "**Waiting for script output**")];
        let mut s = State::default();
        assert_eq!(group_buttons(&items, &mut s), 0, "no chevron to press");
        // Even if it had been opened before, nothing opens under it.
        s.activity_open.insert("conv/group/th1".into(), true);
        assert_eq!(group_text(&items, &mut s), "Waiting for script output");
        assert_eq!(group_buttons(&items, &mut s), 0);
    }

    /// a-step-with-nothing-inside-is-a-line.test.tsx: a thought with words under its headline still opens onto
    /// them, without the headline said twice.
    #[test]
    fn a_step_whose_thought_has_words_under_its_headline_still_opens_onto_them() {
        let items = vec![thought("th1", "**Clarifying control 18 source**\n\nThe grid reads row 18 from the fixture.")];
        let mut s = State::default();
        assert_eq!(group_buttons(&items, &mut s), 1);
        s.activity_open.insert("conv/group/th1".into(), true);
        let said = group_text(&items, &mut s);
        assert!(said.contains("The grid reads row 18 from the fixture."), "{said}");
        assert_eq!(said.matches("Clarifying control 18 source").count(), 1, "the headline once: {said}");
    }

    /// a-step-with-nothing-inside-is-a-line.test.tsx: in a step with tool calls, a thought that is only its headline
    /// names the step and draws no row of its own inside it.
    #[test]
    fn a_headline_only_thought_names_the_step_and_draws_no_row_inside_it() {
        let items = vec![thought("th1", "**Checking the build**"), sample_tool("t1", "exec_command", "cargo build", false)];
        let mut s = State::default();
        assert!(group_text(&items, &mut s).contains("Checking the build"));
        s.activity_open.insert("conv/group/th1".into(), true);
        let said = group_text(&items, &mut s);
        assert!(said.contains("cargo build"), "{said}");
        assert!(!said.contains("Thought for"), "no row for the headline-only thought: {said}");
        assert_eq!(said.matches("Checking the build").count(), 1, "the headline is said once, on the step line, not again as a row: {said}");
    }

    /// A thought row elsewhere (a helper's calls) whose text is only its headline is not a button either.
    #[test]
    fn a_thought_row_that_is_only_its_headline_does_not_open() {
        let item = thought("th9", "**Reading the fixture**");
        let s = State::default();
        let mut rt = rune::Runtime::new((s, item), |(s, item), _| activity_item(item, &Palette::new(true), s, "conv"), (600.0, 200.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        assert!(els.iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("Reading the fixture"))));
        assert!(!els.iter().any(|e| e.role == "button"), "nothing to open");
    }

    /// mcp-tool-rows.test.ts, on the row: a connector call reads as its tool and its server, not one machine name.
    #[test]
    fn a_connector_call_reads_as_its_tool_and_its_server() {
        let ledger::Item::Tool { status, detail, .. } = sample_tool("m1", "x", "", false) else { unreachable!() };
        let label = tool_row_label("mcp__claude_ai_Robinhood__get_watchlists", status, "", &detail, true);
        assert!(label.starts_with("get_watchlists · Robinhood · "), "{label}");
        assert!(!label.contains("mcp__"), "{label}");
    }

    // Electron missionView.ts railToolName and ActivityCard.tsx tool text, through the actual mounted tool row.
    #[test]
    fn a_targetless_standalone_tool_does_not_repeat_a_raw_id_or_shell_verb() {
        for (tool, said) in [("odd_widget", "Used odd widget"), ("run_command", "Ran a command")] {
            let item = sample_tool("fallback", tool, "", false);
            let mut rt = rune::Runtime::new((State::default(), item), |(s, item), _| activity_item(item, &Palette::new(true), s, "conv"), (600.0, 200.0), rune::Env::new(true, 1.0));
            rt.frame(0.0);
            let texts: Vec<_> = rt.elements().into_iter().filter_map(|e| e.text).collect();
            if tool == "run_command" {
                // ActivityCard.tsx places the command and status in separate elements.
                assert!(texts.iter().any(|text| text == said), "{texts:?}");
                assert!(texts.iter().any(|text| text == "exit 0"), "{texts:?}");
            } else {
                assert!(texts.iter().any(|text| text.starts_with(&format!("{said} · "))), "{texts:?}");
            }
            assert!(!texts.iter().any(|text| text.contains(tool) || text.contains("Ran Ran")), "{texts:?}");
        }
    }

    #[test]
    fn antigravity_rows_read_like_claude() {
        let ledger::Item::Tool { status, detail, .. } = sample_tool("m1", "x", "", false) else { unreachable!() };
        let check = tool_row_label("manage_task", status, "", &detail, true);
        assert!(check.starts_with("Checked on a command · "), "{check}");
        assert!(!check.contains("manage_task"), "{check}");
        let mut refused = detail.clone();
        refused.runtime_status = "refused".into();
        let shell = tool_row_label("run_command", ledger::Status::Failed, "git status", &refused, true);
        assert_eq!(shell, "git status · refused");
    }

    /// a-helpers-calls-fold-under-its-row.test.tsx, drawn: the helper row counts its calls and stays folded until
    /// pressed; opened, it shows what the helper did, each call saying how it ended.
    #[test]
    fn a_helpers_calls_count_on_its_row_and_open_onto_each_call() {
        let mut helper = sample_tool("h1", "Agent", "Count the files", false);
        if let ledger::Item::Tool { detail, .. } = &mut helper {
            detail.helper = true;
            detail.helper_type = "Explore".into();
            // A Glob has no exit code: it says how it ended in words.
            let mut glob = sample_tool("g1", "Glob", "**/*", false);
            if let ledger::Item::Tool { detail, .. } = &mut glob {
                detail.exit_code = None;
            }
            detail.children = vec![glob];
        }
        let items = vec![helper];
        let mut s = State::default();
        s.activity_open.insert("conv/group/h1".into(), true);
        let shut = group_nodes(&items, &mut s);
        assert!(shut.iter().any(|e| e.text.as_deref()==Some("1 call")));
        assert!(!shut.iter().any(|e| e.label.as_deref()==Some("What the helper did")), "folded until pressed");
        let key = activity_drawer_key("conv", &items[0]);
        s.activity_open.insert(key, true);
        let open = group_nodes(&items, &mut s);
        assert!(open.iter().any(|e| e.role=="list" && e.label.as_deref()==Some("What the helper did")));
        assert!(open.iter().any(|e| e.text.as_deref()==Some("**/*")));
        assert!(open.iter().any(|e| e.key.as_deref()==Some("helper-call-result/g1") && e.text.as_deref()==Some("done")));
    }
    fn mounted_helper_calls() -> rune::Runtime<State> {
        fn view(s: &State, _: &mut rune::Cx<State>) -> El {
            let mut helper = sample_tool("h1", "Agent", "Count the files", false);
            let mut glob = sample_tool("g1", "Glob", "**/*", false);
            if let ledger::Item::Tool { detail, .. } = &mut glob {
                detail.exit_code = None;
            }
            if let ledger::Item::Tool { detail, .. } = &mut helper {
                detail.helper = true;
                detail.helper_type = "Explore".into();
                detail.children = vec![glob];
            }
            activity_item(&helper, &Palette::new(true), s, "conv")
        }
        let mut s = State::default();
        s.settings_panel.settings.transcript_view = "verbose".into();
        let mut rt = rune::Runtime::new(s, view, (600.0, 400.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    // ActivityCard.tsx:1108,1138: a helper's file and file-like tool result expose the
    // same secondary-click menu as its parent's calls. Nonpath commands do not.
    #[test]
    fn job206_helper_path_rows_have_the_shared_file_menu() {
        let mut s = State::default();
        crate::scenes::thread_files_turn(&mut s, false);
        let mut rt = rune::Runtime::new(s, |s, _| {
            let mut helper = sample_tool("helper-menu", "Agent", "Inspect the folder", false);
            let mut changed = sample_tool("file-menu", "Edit", "notes/changed.txt", false);
            if let ledger::Item::Tool { detail, .. } = &mut changed {
                detail.patch = Some(locust_core::activity_entries::Patch {
                    text: "diff --git a/notes/changed.txt b/notes/changed.txt\n--- a/notes/changed.txt\n+++ b/notes/changed.txt\n@@ -1 +1 @@\n-before\n+after\n".into(),
                    added: 1, removed: 1, truncated: false,
                });
            }
            // An absolute recorded path must not be replaced by the shortened
            // display name in this nested title (ActivityCard.tsx:1108).
            let mut absolute = sample_tool("absolute-menu", "Edit", "/fixture/project/attachments/far.txt", false);
            if let ledger::Item::Tool { detail, .. } = &mut absolute {
                detail.patch = Some(locust_core::activity_entries::Patch {
                    text: "diff --git a//fixture/project/attachments/far.txt b//fixture/project/attachments/far.txt\n--- a//fixture/project/attachments/far.txt\n+++ b//fixture/project/attachments/far.txt\n@@ -1 +1 @@\n-old\n+new\n".into(),
                    added: 1, removed: 1, truncated: false,
                });
            }
            let found = sample_tool("path-menu", "Read", "notes/found.txt", false);
            let nonpath = sample_tool("plain-menu", "Search", "ordinary words", false);
            let mut shell = sample_tool("shell-menu", "Bash", "Try a command", false);
            if let ledger::Item::Tool { detail, .. } = &mut shell {
                detail.arguments = "bash -lc 'echo one && echo two'".into();
                detail.runtime_status = "refused".into();
                detail.output = "Not allowed here".into();
            }
            if let ledger::Item::Tool { detail, .. } = &mut helper {
                detail.helper = true;
                detail.helper_type = "Explore".into();
                detail.children = vec![changed, absolute, found, nonpath, shell];
            }
            let p = Palette::new(true);
            col().w_full().h_full().child(activity_item(&helper, &p, s, "conv"))
                .children(crate::context_menu::view(s, &p, (800.0, 1000.0), None))
        }, (800.0, 1000.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let (x, y) = rt.find("fold/conv/helper-menu").unwrap();
        rt.pointer_down(x, y); rt.pointer_up(x, y); rt.frame(0.05);
        rt.settle_all(); rt.frame(0.05);
        // ActivityCard.tsx:1108,1128,1138: each child keeps its recorded title;
        // the described command's hover still names the whole command. The
        // refusal's own badge says what the recorded refusal reported.
        let items = rt.elements();
        for title in ["notes/changed.txt", "/fixture/project/attachments/far.txt", "notes/found.txt", "ordinary words",
            "echo one && echo two", "Refused before it ran: Not allowed here"] {
            assert!(items.iter().any(|e| !e.exiting && e.help.as_deref() == Some(title)), "missing helper hover: {title}");
        }
        let command = items.iter().find(|e| e.key.as_deref() == Some("conv/helper-menu/shell-menu/command")).unwrap();
        assert_eq!(command.help.as_deref(), Some("echo one && echo two"));
        for (words, name) in [("notes/changed.txt", "changed.txt"), ("notes/found.txt", "found.txt")] {
            let node = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains(words)))
                .unwrap_or_else(|| panic!("missing helper path {words}"));
            let [x, y, w, h] = node.rect;
            rt.secondary_down(x + w / 2.0, y + h / 2.0);
            rt.secondary_up(x + w / 2.0, y + h / 2.0);
            rt.frame(0.05);
            assert_eq!(rt.state.row_menu.as_ref().map(|m| m.title.as_str()), Some(name));
            assert!(rt.elements().into_iter().any(|e| e.role == "menuitem" && e.label.as_deref() == Some("Copy file name")));
            rt.update(|s, _| s.row_menu = None);
            rt.frame(0.05);
        }
        let node = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains("ordinary words"))).unwrap();
        let [x, y, w, h] = node.rect;
        rt.secondary_down(x + w / 2.0, y + h / 2.0); rt.secondary_up(x + w / 2.0, y + h / 2.0);
        rt.frame(0.05);
        assert!(rt.state.row_menu.is_none());
    }

    // case: count on the helper row and stay folded until it is pressed
    // Electron: apps/desktop/src/renderer/src/a-helpers-calls-fold-under-its-row.test.tsx:66.
    // ActivityCard.tsx:670–685; shell.css:12387–12392 (--lc-space-5, --lc-border-hairline).
    #[test]
    fn the_mounted_helper_counts_its_calls_and_starts_folded() {
        let rt = mounted_helper_calls();
        let rows = rt.elements();
        assert!(rows.iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("1 call"))), "count is named on the collapsed helper row");
        assert!(!rows.iter().any(|e| e.label.as_deref() == Some("What the helper did")), "helper calls must start closed");
    }

    // case: open onto each call, one step in, saying how it ended
    // Electron: apps/desktop/src/renderer/src/a-helpers-calls-fold-under-its-row.test.tsx:73.
    // ActivityCard.tsx:687–688; shell.css:12389–12392 (--lc-space-5, --lc-border-hairline).
    #[test]
    fn pressing_the_mounted_helper_indents_the_call_and_reports_done() {
        let mut rt = mounted_helper_calls();
        let key = "fold/conv/h1";
        let (x, y) = rt.find(key).expect("expandable helper row");
        let (head, _) = rt.presented(key).expect("helper row rectangle");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        let rows = rt.elements();
        assert!(rows.iter().any(|e| e.role == "list" && e.label.as_deref() == Some("What the helper did")), "press exposes the helper calls");
        let glob = rows.iter().find(|e| e.text.as_deref().is_some_and(|t| t.contains("**/*"))).expect("expanded helper exposes its Glob");
        assert!(glob.rect[0] > head[0], "the Glob starts inside the helper's inset");
        let done = rows.iter().find(|e| e.key.as_deref()==Some("helper-call-result/g1") && e.text.as_deref()==Some("done")).expect("the expanded Glob reports done");
        assert!(done.rect[0] > glob.rect[0] + glob.rect[2], "the outcome follows its own call");
    }

    #[test]
    fn an_unnamed_helper_reaches_the_window_as_unnamed() {
        let mut item=sample_tool("h", "Task", "", false);
        if let ledger::Item::Tool { detail, .. }=&mut item { detail.helper=true; }
        // Assert the actual row builder, used by both the open group and helper drawers.
        if let ledger::Item::Tool {name,summary,status,detail}=&item {
            assert_eq!(tool_row_label(name,*status,summary,detail,true), "a subagent, unnamed · subagent · reported back");
        }
    }

    #[test]
    fn completion_patches_reach_the_headless_change_rows() {
        let mut item = sample_tool("t1", "apply_patch", "apply_patch", false);
        if let ledger::Item::Tool { detail, .. } = &mut item {
            detail.patch = Some(locust_core::activity_entries::Patch {
                text: "--- a/src/billing.ts\n+++ b/src/billing.ts\n@@ -1 +1 @@\n-old\n+new\n".into(),
                added: 900, removed: 900, truncated: false,
            });
        }
        let mut s = State::default();
        s.activity_open.insert("conv/group/t1".into(), true);
        let nodes = group_nodes(&[item], &mut s);
        counted_row(&nodes, "fold/conv/t1/file/0", &["billing.ts", "+1", "−1"]);
        let said = nodes.iter().filter_map(|e| e.text.as_deref()).collect::<Vec<_>>().join("\n");
        assert!(said.contains("old") && said.contains("new"), "{said}");
        assert!(!said.contains("900") && !said.contains("change not reported"), "{said}");
    }

    #[test]
    fn repeated_patch_reports_draw_once_and_keep_one_total() {
        let mut first = sample_tool("t1", "apply_patch", "notes.md", false);
        if let ledger::Item::Tool { detail, .. } = &mut first {
            detail.patch = Some(locust_core::activity_entries::Patch { text: "--- a/notes.md\n+++ b/notes.md\n@@ -1 +1,2 @@\n a\n+ALPHA-TOUCHED\n".into(), added:1, removed:0, truncated:false });
        }
        let mut second = first.clone();
        if let ledger::Item::Tool { detail, .. } = &mut second { detail.id="t2".into(); }
        let mut s=State::default(); s.activity_open.insert("conv/group/t1".into(),true);
        let nodes=group_nodes(&[first,second],&mut s);
        let matching: Vec<_> = nodes.iter().filter(|e| e.role=="button" && e.key.as_ref().is_some_and(|k| k.starts_with("fold/conv/") && k.ends_with("/file/0"))).collect();
        assert_eq!(matching.len(),1,"one file row after repeated patch receipt");
        counted_row(&nodes,matching[0].key.as_deref().unwrap(), &["notes.md", "+1"]);
        let said = nodes.iter().filter_map(|e| e.text.as_deref()).collect::<Vec<_>>().join("\n");
        assert!(!said.contains("+2"),"{said}");
    }

    // a-large-diff-says-the-right-counts.test.tsx: a cut excerpt's lines are never shown as the change's counts.
    fn cut_lines() -> String {
        let mut out = vec!["--- a/src/big.ts".to_owned(), "+++ b/src/big.ts".to_owned(), "@@ -1,1700 +1,1700 @@".to_owned()];
        out.extend((1..=747).map(|i| format!("-line {i}")));
        out.join("\n")
    }

    fn edit(text: String, added: usize, removed: usize, truncated: bool) -> ledger::Item {
        let mut item = sample_tool("t1", "edit", "src/big.ts", false);
        if let ledger::Item::Tool { detail, .. } = &mut item {
            detail.patch = Some(locust_core::activity_entries::Patch { text, added, removed, truncated });
        }
        item
    }

    fn opened(item: ledger::Item) -> Vec<rune::ElementInfo> {
        let mut s = State::default();
        s.activity_open.insert("conv/group/t1".into(), true);
        group_nodes(&[item], &mut s)
    }

    #[test]
    fn never_says_0_with_a_deletion_count_when_lines_were_added_in_a_recorded_large_rewrite() {
        let nodes = opened(edit(cut_lines(), 1700, 1700, true));
        counted_row(&nodes,"fold/conv/t1/file/0",&["big.ts","large","+1700","−1700"]);
        let said = nodes.iter().filter_map(|e| e.text.as_deref()).collect::<Vec<_>>().join("\n");
        assert!(!said.contains("+0"), "{said}");
        assert!(!said.contains("\u{2212}747"), "{said}");
    }

    #[test]
    fn shows_no_counts_and_lets_large_say_it_when_true_counts_cannot_be_known() {
        let text = format!("{}\n--- a/src/other.ts\n+++ b/src/other.ts\n@@ -1,1 +1,1 @@\n-a\n+b\n", cut_lines());
        let nodes = opened(edit(text, 1701, 1701, true));
        // Electron reads this cut patch as one file (the hunk's counts decide) and, one file, trusts the tool's total
        // (diff.ts fileRowCounts: `reported` first): the whole change, never the 747 lines that were kept.
        counted_row(&nodes,"fold/conv/t1/file/0",&["big.ts","large","+1701","\u{2212}1701"]);
        let said = nodes.iter().filter_map(|e| e.text.as_deref()).collect::<Vec<_>>().join("\n");
        assert!(!said.contains("+0"), "{said}");
        assert!(!said.contains("\u{2212}747"), "{said}");
    }

    #[test]
    fn leaves_a_small_diffs_counts_unchanged() {
        let small = "--- a/src/small.ts\n+++ b/src/small.ts\n@@ -1,2 +1,3 @@\n unchanged\n-old\n+new 1\n+new 2".to_owned();
        let mut item = edit(small, 2, 1, false);
        if let ledger::Item::Tool { summary, .. } = &mut item {
            *summary = "src/small.ts".into();
        }
        let nodes = opened(item);
        counted_row(&nodes,"fold/conv/t1/file/0",&["small.ts","+2","−1"]);
        let said = nodes.iter().filter_map(|e| e.text.as_deref()).collect::<Vec<_>>().join("\n");
        assert!(!said.contains("large"), "{said}");
    }

    // a-new-document-reads-as-one.test.tsx: a new Markdown file in the fold reads as its page.
    const NEW_GUIDE: &str = "diff --git a/brand-guide.md b/brand-guide.md\nnew file mode 100644\n--- /dev/null\n+++ b/brand-guide.md\n@@ -0,0 +1,5 @@\n+# Small Bakery Brand Guide\n+\n+## Colour Palette\n+\n+- **Crust** `#6B4226` for headlines";

    fn written(path: &str, patch: &str) -> ledger::Item {
        let mut item = sample_tool("t1", "write", path, false);
        if let ledger::Item::Tool { detail, .. } = &mut item {
            let (a, d) = locust_core::changes::parse(patch).iter().fold((0, 0), |(a, d), f| { let c = f.counts(); (a + c.0, d + c.1) });
            detail.patch = Some(locust_core::activity_entries::Patch { text: patch.into(), added: a, removed: d, truncated: false });
        }
        item
    }

    /// The fold open with its one file open, as Electron's `openByDefault`; and the roles drawn.
    fn doc_fold(item: ledger::Item, folder: bool) -> (String, Vec<(&'static str, String)>) {
        doc_fold_as(item, folder, false)
    }

    fn doc_fold_as(item: ledger::Item, folder: bool, as_change: bool) -> (String, Vec<(&'static str, String)>) {
        let mut s = State::default();
        if as_change {
            s.activity_open.insert("conv/t1/file/0/as-change".into(), true);
        }
        s.activity_open.insert("conv/group/t1".into(), true);
        s.activity_open.insert("conv/t1/file/0".into(), true);
        if folder {
            s.teammates.push(crate::Teammate { id: "tm".into(), name: "Iris".into(), role: "Custom".into(), model: None, runtime: Some("opencode".into()), folder: Some("C:/work".into()), runs_in: "ask".into(), account: None, busy: false });
            s.conversations.insert("tm".into(), Default::default());
        }
        let mut rt = rune::Runtime::new((s, vec![item]), |(s, items), _| activity_group(items, &Palette::new(true), s, "conv"), (700.0, 900.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let all = rt.elements();
        (all.iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>().join("\n"), all.iter().map(|e| (e.role, e.label.clone().or(e.text.clone()).unwrap_or_default())).collect())
    }

    #[test]
    fn is_drawn_as_the_page_it_is_with_the_whole_file_one_press_away() {
        let (said, roles) = doc_fold(written("C:/work/brand-guide.md", NEW_GUIDE), true);
        assert!(roles.iter().any(|(r, l)| *r == "region" && l == "brand-guide.md, as written"), "{said}");
        assert!(roles.iter().any(|(r, l)| *r == "heading" && l.contains("Small Bakery Brand Guide")), "{roles:?}");
        assert!(roles.iter().any(|(r, l)| *r == "button" && l == "Open brand-guide.md"), "{roles:?}");
        assert!(roles.iter().any(|(r, l)| *r == "button" && l == "Show the change"), "{roles:?}");
        assert!(!said.contains("## Colour Palette"), "no raw heading marks: {said}");
        assert!(!said.contains("# Small Bakery"), "{said}");
    }

    #[test]
    fn still_opens_a_changed_document_as_its_change_and_a_new_script_as_code() {
        let edited = "diff --git a/brand-guide.md b/brand-guide.md\n--- a/brand-guide.md\n+++ b/brand-guide.md\n@@ -1,3 +1,3 @@\n # Small Bakery Brand Guide\n-Warm and plain.\n+Warm, plain and proud.\n ## Colour Palette";
        let (said, roles) = doc_fold(written("C:/work/brand-guide.md", edited), true);
        assert!(!roles.iter().any(|(r, _)| *r == "region"), "{said}");
        // Both sides drawn as the change, what changed within the line marked apart (diff.ts `pairedSpans`).
        assert!(said.contains("Warm\n and plain\n.") && said.contains("Warm\n, plain and proud\n."), "{said}");
        let (code, roles) = doc_fold(written("C:/work/build.ts", "--- /dev/null\n+++ b/build.ts\n@@ -0,0 +1,1 @@\n+export const x = 1"), true);
        assert!(!roles.iter().any(|(r, _)| *r == "region"), "{code}");
        // Drawn as code: highlighted, so its words are tokens of their own.
        assert!(code.contains("export") && code.contains("const") && code.contains("@@ -0,0 +1 @@"), "{code}");
    }

    #[test]
    fn offers_no_open_where_the_fold_has_no_viewer_to_open() {
        let (_, roles) = doc_fold(written("C:/work/brand-guide.md", NEW_GUIDE), false);
        assert!(roles.iter().any(|(r, l)| *r == "button" && l == "Show the change"));
        assert!(!roles.iter().any(|(_, l)| l == "Open brand-guide.md"), "{roles:?}");
    }

    #[test]
    fn a_new_document_shows_its_change_on_a_press_and_goes_back_to_the_page() {
        let (said, roles) = doc_fold_as(written("C:/work/brand-guide.md", NEW_GUIDE), true, true);
        assert!(!roles.iter().any(|(r, _)| *r == "region"), "{said}");
        assert!(said.contains("@@ -0,0 +1,5 @@"), "the diff: {said}");
        assert!(roles.iter().any(|(r, l)| *r == "button" && l == "Show it as a document"), "{roles:?}");
    }


    /// One shell row drawn alone (ActivityCard's command row), with its elements.
    fn shell_row(command: &str, output: Option<&str>, exit: i32, failed: bool) -> Vec<rune::ElementInfo> {
        let mut item = sample_tool("c1", "shell", "", false);
        if let ledger::Item::Tool { detail, status, .. } = &mut item {
            detail.arguments = command.into();
            detail.output = output.unwrap_or("").into();
            detail.output_reported = output.is_some();
            detail.exit_code = Some(exit.into());
            if failed { *status = ledger::Status::Failed; }
        }
        let mut rt = rune::Runtime::new(
            (State::default(), item),
            |(s, item), _| activity_item(item, &Palette::new(true), s, "conv"),
            (600.0, 200.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.elements()
    }

    fn texts(els: &[rune::ElementInfo]) -> Vec<String> { els.iter().filter_map(|e| e.text.clone()).collect() }
    fn opens(els: &[rune::ElementInfo]) -> usize { els.iter().filter(|e| e.role == "button").count() }
    fn badge_fill(els: &[rune::ElementInfo]) -> Option<rune::Color> { els.iter().find(|e| e.key.as_deref() == Some("conv/c1/badge")).map(|e| e.fill) }

    #[test]
    fn a_clean_run_keeps_a_green_exit_badge_after_the_command() {
        let els = shell_row("seq 1 300", Some("1\n2\n3"), 0, false);
        let t = texts(&els);
        let command = t.iter().position(|x| x == "seq 1 300").expect("the command is drawn");
        let badge = t.iter().position(|x| x == "exit 0").expect("the badge is drawn");
        assert!(command < badge, "{t:?}");
        let l = crate::look::controls::Look::new(true);
        assert_eq!(badge_fill(&els), Some(l.c("green-tint")));
    }

    #[test]
    fn a_failing_run_is_red_and_still_says_so() {
        let els = shell_row("pnpm test billing", Some("FAIL src/billing.test.ts"), 1, true);
        assert!(texts(&els).iter().any(|x| x == "failed · exit 1"), "{:?}", texts(&els));
        let l = crate::look::controls::Look::new(true);
        assert_eq!(badge_fill(&els), Some(l.c("red-tint")));
    }

    #[test]
    fn a_command_that_printed_nothing_says_so_and_does_not_offer_to_open() {
        let els = shell_row("chmod +x run.sh", Some(""), 0, false);
        assert!(texts(&els).iter().any(|x| x == "no output"), "{:?}", texts(&els));
        assert_eq!(opens(&els), 0);
    }

    #[test]
    fn a_command_whose_output_the_runtime_never_reported_is_not_called_empty() {
        let els = shell_row("git status", None, 0, false);
        assert!(!texts(&els).iter().any(|x| x.contains("no output")), "{:?}", texts(&els));
        assert_eq!(opens(&els), 0);
    }

    #[test]
    fn a_command_with_output_offers_to_open() {
        let els = shell_row("ls -la", Some("a\nb"), 0, false);
        assert_eq!(opens(&els), 1);
    }

    #[test]
    fn a_described_or_multi_line_command_opens_onto_the_command() {
        assert!(shell_command_folded("Checked the free route", "curl x"));
        assert!(shell_command_folded("", "cd a\nmake"));
        assert!(!shell_command_folded("", "git status"));
        let (fits, longer) = ("x".repeat(60), "x".repeat(61));
        assert!(!shell_command_folded(&fits, &fits));
        assert!(shell_command_folded(&longer, &longer), "a command too long for its row is whole behind the fold");
        assert!(!shell_command_folded("git  status", "git status"));
        assert!(!shell_command_folded("Checked", ""));
    }

    fn left_edge_items(failed: bool) -> Vec<ledger::Item> {
        let mut edit = sample_tool("e1", "edit", "src/webhook.ts", false);
        if let ledger::Item::Tool { detail, .. } = &mut edit {
            detail.patch = Some(locust_core::activity_entries::Patch {
                text: "--- a/src/webhook.ts\n+++ b/src/webhook.ts\n@@ -1 +1 @@\n-old\n+new\n".into(),
                added: 1, removed: 1, truncated: false,
            });
        }
        let mut run = sample_tool("c1", "shell", "", false);
        if let ledger::Item::Tool { detail, status, .. } = &mut run {
            detail.arguments = if failed { "pnpm test" } else { "rg handleLegacyWebhook src/" }.into();
            detail.output = if failed { "FAIL" } else { "src/webhook.ts:1" }.into();
            detail.output_reported = true;
            detail.exit_code = Some(if failed { 1 } else { 0 });
            if failed { *status = ledger::Status::Failed; }
        }
        if failed { vec![run] } else { vec![edit, run] }
    }

    fn group_elements(items: &[ledger::Item], open: &str) -> Vec<rune::ElementInfo> {
        let mut s = State::default();
        s.activity_open.insert(open.into(), true);
        let mut rt = rune::Runtime::new(
            (s, items.to_vec()),
            |(s, items), _| activity_group(items, &Palette::new(true), s, "conv"),
            (600.0, 400.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.elements()
    }

    #[test]
    fn puts_the_command_before_its_badge_and_the_path_before_done() {
        let els = group_elements(&left_edge_items(false), "conv/group/e1");
        let x = |words: &str| els.iter().find(|e| e.text.as_deref() == Some(words)).map(|e| (e.rect[0], e.rect[1])).unwrap_or_else(|| panic!("{words} not drawn"));
        let (command_x, command_y) = x("rg handleLegacyWebhook src/");
        let (badge_x, badge_y) = x("exit 0");
        let terminal = els.iter().find(|e| e.key.as_deref() == Some("conv/c1/command-terminal"))
            .expect("ActivityCard.tsx:772 draws the terminal mark instead of leaving its inset empty");
        let gap = crate::look::controls::Look::new(true).t.px("space-5");
        assert_eq!(command_x, terminal.rect[0] + terminal.rect[2] + gap, "the command follows its own icon");
        assert!(command_x < badge_x && command_y == badge_y, "the badge follows the command on the same line");
        counted_row(&els, "fold/conv/e1/file/0", &["webhook.ts", "+1", "\u{2212}1"]);
        // A command with nothing behind it keeps the same edge.
        let mut quiet = left_edge_items(false);
        if let ledger::Item::Tool { detail, .. } = &mut quiet[1] { detail.output = String::new(); }
        let els = group_elements(&quiet, "conv/group/e1");
        let command = els.iter().find(|e| e.text.as_deref() == Some("rg handleLegacyWebhook src/")).expect("the quiet command");
        assert_eq!(command.rect[0], command_x, "the static row keeps the same terminal mark and inset");
    }

    #[test]
    fn keeps_a_failures_wording_where_the_row_ends() {
        let els = group_elements(&left_edge_items(true), "conv/group/c1");
        let at = |words: &str| els.iter().find(|e| e.text.as_deref() == Some(words)).map(|e| e.rect[0]).unwrap_or_else(|| panic!("{words} not drawn"));
        assert!(at("pnpm test") < at("failed · exit 1"));
        let l = crate::look::controls::Look::new(true);
        assert_eq!(els.iter().find(|e| e.key.as_deref() == Some("conv/c1/badge")).map(|e| e.fill), Some(l.c("red-tint")));
    }

    // case: times the folded line and the open steps
    #[test]
    fn verbose_opens_every_step_of_a_long_transcript() {
        let items: Vec<ledger::Item> = (0..220)
            .map(|n| {
                let mut item = sample_tool(&format!("s{n}"), "bash", &format!("Checked step {n}"), false);
                if let ledger::Item::Tool { detail, .. } = &mut item {
                    detail.arguments = format!("echo step-{n}");
                    detail.output = format!("done {n}");
                    detail.output_reported = true;
                }
                item
            })
            .collect();
        let draw = |verbose: bool| {
            let mut s = State::default();
            if verbose { s.settings_panel.settings.transcript_view = "verbose".into(); }
            let started = std::time::Instant::now();
            let said = group_text(&items, &mut s);
            (said, started.elapsed())
        };
        let (folded, folded_took) = draw(false);
        let (open, open_took) = draw(true);
        assert!(!folded.contains("done 219"), "Normal draws one line");
        assert!(!folded.contains("Checked step 0"));
        assert!(open.contains("Checked step 0") && open.contains("Checked step 219"));
        assert!(open.contains("done 0") && open.contains("done 219"), "Verbose opens each command's output");
        assert!(folded_took.as_millis() < 2000 && open_took.as_millis() < 2000, "{folded_took:?} {open_took:?}");
        // A row the person closed stays closed in Verbose.
        let mut s = State::default();
        s.settings_panel.settings.transcript_view = "verbose".into();
        s.activity_open.insert("conv/s7".into(), false);
        let said = group_text(&items, &mut s);
        assert!(said.contains("Checked step 7") && !said.contains("done 7\n") && said.contains("done 8"));
    }

    #[test]
    fn verbose_switches_for_this_moment_when_there_is_no_store() {
        let mut s = State::default();
        settings_panel::toggle_transcript_view(&mut s);
        assert!(verbose(&s));
        settings_panel::toggle_transcript_view(&mut s);
        assert!(!verbose(&s));
    }
}

#[cfg(test)]
#[path = "thought_folds_to_one_line_tests.rs"]
mod thought_folds_to_one_line_tests;

#[cfg(test)]
#[path = "codex_sandbox_row_tests.rs"]
mod codex_sandbox_row_tests;

#[cfg(test)]
#[path = "activity_drawers_orb_tests.rs"]
mod activity_drawers_orb_tests;

#[cfg(test)]
#[path = "folded_rows_tests.rs"]
mod folded_rows_tests;

#[cfg(test)]
#[path = "growing_group_tests.rs"]
mod growing_group_tests;

#[cfg(test)]
#[path = "background_command_end_tests.rs"]
mod background_command_end_tests;
#[cfg(test)]
#[path = "shell_row_one_line_tests.rs"]
mod shell_row_one_line_tests;

#[cfg(test)]
#[path = "change_copied_tests.rs"]
mod change_copied_tests;

#[cfg(test)]
#[path = "command_took_tests.rs"]
mod command_took_tests;

#[cfg(test)]
#[path = "antigravity_rows_read_like_claude_tests.rs"]
mod antigravity_rows_read_like_claude_tests;
#[cfg(test)] #[path = "non_shell_arguments_drawer_tests.rs"] mod non_shell_arguments_drawer_tests;

#[cfg(test)]
#[path = "blockers1_sheet_fold_tests.rs"]
mod blockers1_sheet_fold_tests;
#[cfg(test)]
#[path = "activity_group_builds_tests.rs"]
mod activity_group_builds_tests;

#[cfg(test)]
#[path = "activity_shell_output_sweep_tests.rs"]
mod activity_shell_output_sweep_tests;

#[cfg(test)]
#[path = "narrow_file_row_case_tests.rs"]
mod narrow_file_row_case_tests;

#[cfg(test)]
#[path = "step_extras_tests.rs"]
mod step_extras_tests;

#[cfg(test)]
#[path = "doc_preview_port_tests.rs"]
mod doc_preview_port_tests;

#[cfg(test)]
#[path = "disclosure_opens_inside_its_rect_tests.rs"]
mod disclosure_opens_inside_its_rect_tests;

#[cfg(test)]
#[path = "files_card_rows_tests.rs"]
mod files_card_rows_tests;

#[cfg(test)]
#[path = "limit_edits_turn_tests.rs"]
mod limit_edits_turn_tests;

#[cfg(test)]
#[path = "step_line_115_tests.rs"]
mod step_line_115_tests;

#[cfg(test)]
#[path = "codex_public_thought_disclosure_tests.rs"]
mod codex_public_thought_disclosure_tests;

#[cfg(test)]
#[path = "expanded_tool_calls_tests.rs"]
mod expanded_tool_calls_tests;

#[cfg(test)]
#[path = "job233_activity_tests.rs"]
mod job233_activity_tests;
