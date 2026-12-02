//! Feedback and private report dialog (`renderer/src/components/FeedbackDialog.tsx`).
//!
//! Never sends anything without the person's press. Scrubs secrets before any report leaves.

use std::path::PathBuf;

use locust_core::report_problem::{
    self, FeedbackReport, MAX_DESCRIPTION, ReportFacts, SUPPORT_ADDRESS,
};
use rune::{Color, Curve, Easing, El, FileDialogOptions, Key, KeyEvent, Shadow, TextEdit, Tx, col, el, row, text, text_input};

use crate::look::controls::{Look, Tone, button, dialog, ghost_button, primary_button};
use crate::{Palette, State, type_};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeedbackSent {
    Issue(String),
    Email(String),
    File(String),
}

#[derive(Default)]
pub(super) struct Panel {
    pub open: bool,
    pub description: TextEdit,
    pub conversation: Option<String>,
    pub include_conversation: bool,
    pub saved_path: Option<String>,
    pub error: Option<String>,
    pub last_sent: Option<FeedbackSent>,
    // FeedbackDialog.tsx: the private file route shares the same busy gate as Send and Email.
    generation: u64,
    saving: bool,
    description_height: Option<f32>,
    resize_from: Option<f32>,
    /// Test hook: when true, Send/Email record `last_sent` without launching the OS browser/mail app.
    pub suppress_os_open: bool,
    /// The file Show the log last revealed in the file manager.
    pub revealed: Option<PathBuf>,
}

pub(super) fn open(s: &mut State, conversation: Option<String>) {
    let suppress = s.feedback_dialog.suppress_os_open;
    let mut description = TextEdit::default().max_utf16(MAX_DESCRIPTION);
    // FeedbackDialog.tsx:147–148: cap the textarea itself and put focus in it when the sheet opens.
    description.focused = true;
    s.feedback_dialog = Panel {
        open: true,
        description,
        conversation,
        include_conversation: false,
        saved_path: None,
        error: None,
        last_sent: None,
        generation: s.feedback_dialog.generation.wrapping_add(1),
        saving: false,
        description_height: None,
        resize_from: None,
        suppress_os_open: suppress,
        revealed: None,
    };
}

pub(super) fn close(s: &mut State) {
    s.feedback_dialog.open = false;
    s.feedback_dialog.saving = false;
}

pub(super) fn current_facts() -> ReportFacts {
    let platform = match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    ReportFacts {
        version: locust_core::build_info::version().into(),
        commit: locust_core::build_info::commit().into(),
        release: String::new(),
        arch: arch.into(),
        platform: Some(platform.into()),
    }
}

fn current_report(s: &State) -> FeedbackReport {
    let text = s.feedback_dialog.description.text.trim();
    let trimmed: String = text.chars().take(MAX_DESCRIPTION).collect();
    let conversation = if s.feedback_dialog.include_conversation {
        s.feedback_dialog.conversation.clone()
    } else {
        None
    };
    FeedbackReport {
        description: trimmed,
        conversation,
    }
}

fn ready(s: &State) -> bool {
    !s.feedback_dialog.saving && !s.feedback_dialog.description.text.trim().is_empty()
}

fn current(s: &State, generation: u64) -> bool {
    s.feedback_dialog.open && s.feedback_dialog.generation == generation
}

fn open_external(url: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let cmd = ("open", vec![url]);
    #[cfg(target_os = "windows")]
    let cmd = ("cmd", vec!["/c", "start", "", url]);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let cmd = ("xdg-open", vec![url]);
    std::process::Command::new(cmd.0)
        .args(&cmd.1)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("{e}"))
}

fn downloads_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(|h| PathBuf::from(h).join("Downloads"))
        .filter(|p| p.is_dir())
}

pub(super) fn send_issue(s: &mut State) {
    if !ready(s) {
        return;
    }
    let url = report_problem::feedback_url(&current_facts(), &current_report(s));
    s.feedback_dialog.error = None;
    s.feedback_dialog.last_sent = Some(FeedbackSent::Issue(url.clone()));
    if !s.feedback_dialog.suppress_os_open {
        if let Err(_) = open_external(&url) {
            s.feedback_dialog.error =
                Some("Your browser could not be opened. What you wrote is still here.".into());
            return;
        }
        s.feedback_dialog.open = false;
    }
}

pub(super) fn send_email(s: &mut State) {
    if !ready(s) {
        return;
    }
    let url = report_problem::support_mailto_url(&current_facts(), &current_report(s));
    s.feedback_dialog.error = None;
    s.feedback_dialog.last_sent = Some(FeedbackSent::Email(url.clone()));
    if !s.feedback_dialog.suppress_os_open {
        if let Err(_) = open_external(&url) {
            s.feedback_dialog.error =
                Some("Your mail app could not be opened. What you wrote is still here.".into());
            return;
        }
        s.feedback_dialog.open = false;
    }
}

pub(super) fn save_file(s: &mut State, tx: &mut Tx) {
    if !ready(s) {
        return;
    }
    let content = report_problem::report_file_text(&current_facts(), &current_report(s));
    if s.feedback_dialog.suppress_os_open {
        s.feedback_dialog.last_sent = Some(FeedbackSent::File(content));
        return;
    }
    let panel = &mut s.feedback_dialog;
    let generation = panel.generation;
    panel.saving = true;
    panel.error = None;
    let options = FileDialogOptions {
        title: "Save report".into(),
        directory: downloads_dir(),
        file_name: Some("locust-report.md".into()),
        ..Default::default()
    }
    .filter("Markdown", &["md", "txt"]);
    tx.save_file(options, move |s: &mut State, answer, _tx| {
        // A late result belongs to the sheet that asked; never write or alter a reopened sheet.
        if !current(s, generation) {
            return;
        }
        let panel = &mut s.feedback_dialog;
        panel.saving = false;
        match answer {
            Ok(None) => {}
            Ok(Some(path)) => {
                if std::fs::write(&path, &content).is_ok() {
                    let shown = path.display().to_string();
                    panel.saved_path = Some(shown.clone());
                    panel.last_sent = Some(FeedbackSent::File(shown));
                } else {
                    panel.error = Some(
                        "The report could not be saved. What you wrote is still here; Email or Send still work."
                            .into(),
                    );
                }
            }
            Err(_) => {
                panel.error = Some("The report could not be saved. What you wrote is still here.".into());
            }
        }
    });
}

/// Show the log: reveal it in the file manager, never open or run it (`shell.showItemInFolder(errorLog())`). The press
/// carries nothing: the one answer is the data folder's own log.
fn show_log(s: &mut State) {
    let Some(root) = s.data.as_ref().map(|d| d.root().to_path_buf()) else { return };
    let path = locust_core::diagnostic_log::log_path(&root);
    s.feedback_dialog.revealed = Some(path.clone());
    if s.feedback_dialog.suppress_os_open {
        return;
    }
    if crate::file_menu::reveal_path(&path).is_err() {
        s.settings_panel.error = format!("Error log: {}", path.display());
    }
}

pub(super) fn settings_section(_s: &State, p: &Palette) -> El {
    let l = Look::new(p.dark);
    col()
        .w_full()
        .gap(6.0)
        .padding(10.0)
        .child(text("Report a problem".to_owned()).role("heading").level(2).font(type_::TITLE).color(p.text))
        .child(
            text("Every mission is recorded to an append-only ledger on this machine. Nothing is uploaded. The error log records what happened, never what was said.".to_owned())
                .font(type_::LABEL)
                .color(p.secondary)
                .wrap(),
        )
        .child(
            row()
                .gap(8.0)
                .child(
                    ghost_button(&l, "Show the log")
                        .key("settings-show-log")
                        .on_press(show_log),
                )
                .child(
                    primary_button(&l, "Send feedback", false)
                        .key("settings-send-feedback")
                        .on_press(|s: &mut State| {
                            open(s, None);
                        }),
                ),
        )
}

/// .lc-ghostbutton (shell.css:11272–11287). Feedback's disabled ghost buttons keep their ink and opacity.
fn feedback_ghost(l: &Look, label: &str, enabled: bool) -> El {
    let ease = Curve::tween(0.14, Easing::EASE);
    row()
        .h(32.0)
        .px(15.0)
        .center()
        .radius(l.t.px("radius-control"))
        .border(1.0, l.c("border-strong"))
        .border_layout()
        .hover(l.c("hover-surface-strong"))
        .hover_border(l.c("hover-border"))
        .hover_motion(ease, ease)
        .child(text(label).font(l.ty.control).color(l.c("text-secondary")))
        .label(label)
        .role("button")
        .focusable(enabled)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .disabled(!enabled)
}

/// The Chromium checkbox in FeedbackDialog.tsx:159 is not an app switch. The native
/// checkbox is followed by the component's separately styled label, shell.css:20560–20570.
fn conversation_checkbox(l: &Look, checked: bool, generation: u64) -> El {
    let mut box_ = row().size(13.0, 13.0).center().radius(2.0)
        .fill(if checked { rune::color::hex("#0075ff").unwrap() } else { Color::WHITE })
        .border(1.0, if checked { Color::TRANSPARENT } else { rune::color::hex("#767676").unwrap() })
        .a11y_hidden();
    if checked {
        box_ = box_.child(rune::icon(&crate::look::icons::CHECK, 11.0).color(Color::WHITE));
    }
    row().key("feedback-include-conversation")
        .gap(l.t.px("space-3"))
        .center_y()
        .child(box_.key("feedback-checkbox"))
        .child(text("Include this conversation").font(l.ty.body).color(l.c("text-secondary")))
        .label("Include this conversation")
        .role("checkbox")
        .checked(checked)
        .focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .on_press(move |s: &mut State| {
            if current(s, generation) && s.feedback_dialog.conversation.is_some() {
                s.feedback_dialog.include_conversation = !s.feedback_dialog.include_conversation;
            }
        })
}

fn description_key(s: &mut State, event: &KeyEvent, generation: u64) -> bool {
    if event.key == Key::Enter && (event.mods.ctrl || event.mods.cmd) {
        if current(s, generation) {
            send_issue(s);
        }
        true
    } else {
        false
    }
}

const DESCRIPTION_MIN_HEIGHT: f32 = 120.0;

// Chromium's native textarea resize grip, measured in the pinned Electron Linux render.
// shell.css:20552–20558 lets the person resize this field vertically, not horizontally.
static RESIZE_GRIP: rune::Icon = rune::Icon {
    name: "feedback-resize",
    view: 10.0,
    body: r#"<path d="M3 9L9 3M7 9L9 7" fill="none" stroke="currentColor" stroke-width="1"/>"#,
};

fn textarea_field(description: El, generation: u64) -> El {
    let ink = rune::color::hex("#a3a3a3").unwrap();
    col().w_full().child(description).child(
        row().key("feedback-resize-description").size(14.0, 14.0).center()
            .pin(None, None, Some(1.0), Some(1.0))
            .cursor(rune::Cursor::ResizeRow)
            .preserve_focus_on_press(true)
            .a11y_hidden()
            .child(rune::icon(&RESIZE_GRIP, 10.0).color(ink))
            .on_drag(move |s: &mut State, drag: &mut rune::Drag, _| {
                if !current(s, generation) { return; }
                let panel = &mut s.feedback_dialog;
                match drag.phase {
                    rune::Phase::Down => {
                        panel.resize_from = Some(panel.description_height.unwrap_or(DESCRIPTION_MIN_HEIGHT));
                    }
                    rune::Phase::Move => {
                        if let Some(start) = panel.resize_from {
                            panel.description_height = Some((start + drag.dy).max(DESCRIPTION_MIN_HEIGHT));
                        }
                    }
                    _ => panel.resize_from = None,
                }
            }),
    )
}

pub(super) fn view(s: &State, p: &Palette) -> El {
    let l = Look::new(p.dark);
    let can_send = ready(s);
    let generation = s.feedback_dialog.generation;
    let facts = current_facts();

    // .lc-input:where(textarea) plus .lc-feedback__text, shell.css:10821–10861, 20552–20558.
    let size = l.t.px("text-control");
    let focused = s.feedback_dialog.description.focused;
    let mut description = text_input(&s.feedback_dialog.description, l.ty.control.lh(size * 1.6))
        .key("feedback-description")
        .label("Describe the issue")
        .w_full()
        .h(s.feedback_dialog.description_height.unwrap_or(DESCRIPTION_MIN_HEIGHT))
        .py(7.0)
        .px(11.0)
        .fill(l.c("bg-raised"))
        .border(1.0, l.c(if focused { "focus-edge" } else { "border-card" }))
        .border_layout()
        .radius(l.t.px("radius-button"))
        .no_focus_ring()
        .color(l.c("text-primary"))
        // Chromium's unstyled ::placeholder, measured in the pinned Linux reference.
        .placeholder("Describe the issue", rune::color::hex("#757575").unwrap())
        .on_edit(|s: &mut State| &mut s.feedback_dialog.description)
        .on_submit(|s: &mut State, _| s.feedback_dialog.description.insert("\n"))
        .on_input_key(move |s: &mut State, event, _| description_key(s, event, generation));
    if focused {
        description = description.box_shadow(Shadow { spread: 3.0, color: l.c("focus-glow"), ..Shadow::default() });
    }
    let mut body = col().key("feedback-body").w_full().gap(l.t.px("space-3"))
        .child(textarea_field(description, generation));
    if s.feedback_dialog.conversation.is_some() {
        body = body.child(conversation_checkbox(&l, s.feedback_dialog.include_conversation, generation));
    }

    // The three paragraphs share the measure and ink; the refusal alone is the amber tone.
    // .lc-feedback__claim and .lc-tone-amber.lc-tone-amber, shell.css:20572–20578, 19019–19021.
    let style = l.ty.body.lh(l.t.px("text-description") * type_::LEADING);
    let ch = rune::text::advance("0", style);
    let claim = |words: String, ink| text(words).font(style).color(l.c(ink)).max_w(62.0 * ch).wrap();
    body = body.child(claim(report_problem::report_claim(
        s.feedback_dialog.include_conversation,
        s.feedback_dialog.conversation.is_some(),
        facts.platform.as_deref(),
    ), "text-muted").key("feedback-claim"));
    if let Some(err) = &s.feedback_dialog.error {
        body = body.child(claim(err.clone(), "amber-text").key("feedback-error"));
    }
    if let Some(saved) = &s.feedback_dialog.saved_path {
        body = body.child(claim(
            format!("Saved to {saved}. Send it to {SUPPORT_ADDRESS}, or attach it to an issue."),
            "text-muted",
        ).key("feedback-saved").role("status").live_region(rune::LiveRegion::Polite));
    }
    body = body.child(claim(format!(
        "Send opens a public GitHub issue (an account is needed). Email opens your mail app to {SUPPORT_ADDRESS}, which only Locust’s makers read; a long conversation may not fit an email, and Save as a file keeps all of it."
    ), "text-muted").key("feedback-destinations"));

    let mut save = feedback_ghost(&l, "Save as a file", can_send).key("feedback-save");
    let mut email = feedback_ghost(&l, "Email", can_send).key("feedback-email");
    let mut send = primary_button(&l, "Send", !can_send)
        .border(1.0, Color::TRANSPARENT).border_layout().key("feedback-send");
    if can_send {
        save = save.on_press_tx(move |s: &mut State, tx| {
            if current(s, generation) { save_file(s, tx); }
        });
        email = email.on_press(move |s: &mut State| {
            if current(s, generation) { send_email(s); }
        });
        send = send.on_press(move |s: &mut State| {
            if current(s, generation) { send_issue(s); }
        });
    } else {
        send = send.opacity(0.38);
    }
    // Electron's foot has no justify-content rule. Both ghost buttons carry margin-left:auto.
    let foot = row().key("feedback-actions").w_full().gap(10.0).center_y()
        .child(button(&l, "Cancel", Tone::Neutral, false).border_layout().key("feedback-cancel").on_press(move |s: &mut State| {
            if current(s, generation) { close(s); }
        }))
        .child(el().grow(1.0)).child(save)
        .child(el().grow(1.0)).child(email)
        .child(send);
    // FeedbackDialog.tsx:135–141: the band holds only the title, without a header close button.
    dialog(&l, "Send feedback", None, body, foot, |_| el()).key("feedback-sheet")
}

#[cfg(test)]
#[path = "a_beta_reports_itself_tests.rs"]
mod a_beta_reports_itself_tests;

#[cfg(test)]
#[path = "feedback_dialog_port_tests.rs"]
mod feedback_dialog_port_tests;
