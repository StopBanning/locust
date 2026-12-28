//! FeedbackDialog.tsx and feedback-says-what-it-sends.test.tsx at 3f8b2e0b2.
//! The production window is driven without an external mail app, web browser or OS file picker.
use super::*;
use rune::{ElementInfo, Env, Mods, Runtime};
use std::time::Duration;

fn window(conversation: Option<&str>, suppress: bool) -> Runtime<State> {
    let mut s = State::default();
    s.feedback_dialog.suppress_os_open = suppress;
    open(&mut s, conversation.map(str::to_owned));
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    let mut rt = Runtime::with_text(s, crate::view, (920.0, 690.0), Env::new(true, 1.0), fonts);
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..24 {
        rt.frame(0.02);
    }
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn paste(rt: &mut Runtime<State>, words: &str) {
    press(rt, "feedback-description");
    rt.paste(words);
    settle(rt);
}

fn keyed(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn words(rt: &Runtime<State>, key: &str) -> String {
    let e = keyed(rt, key);
    e.text.or(e.label).unwrap()
}

fn os_name() -> &'static str {
    // FeedbackDialog.tsx:164. The Electron test is SSR (Windows fallback); this is the actual local window.
    match std::env::consts::OS {
        "macos" => "macOS",
        "linux" => "Linux",
        _ => "Windows",
    }
}

// case: is Claude Code's: a title, one box, Cancel and Send -- Send off until something is written
#[test]
fn feedback_opens_its_own_focused_box_and_cancel_does_not_send() {
    let mut rt = window(None, true);
    let sheet = keyed(&rt, "feedback-sheet");
    assert_eq!(sheet.label.as_deref(), Some("Send feedback"));
    assert_eq!(sheet.role, "dialog");
    let desc = keyed(&rt, "feedback-description");
    assert_eq!(desc.role, "textbox");
    assert_eq!(desc.label.as_deref(), Some("Describe the issue"));
    assert!(desc.focused, "opening the sheet focuses its only message box");
    assert!(!keyed(&rt, "feedback-send").focusable);
    press(&mut rt, "feedback-send");
    assert!(rt.state.feedback_dialog.last_sent.is_none());
    assert!(rt.state.feedback_dialog.open);
    assert_eq!(words(&rt, "feedback-cancel"), "Cancel");
    paste(&mut rt, "Draft feedback");
    press(&mut rt, "feedback-cancel");
    assert!(!rt.state.feedback_dialog.open);
    assert!(rt.state.feedback_dialog.last_sent.is_none());
}

// case: also offers Email and Save as a file, off until something is written, and says where each goes
#[test]
fn feedback_private_actions_wait_for_words_then_use_their_own_destinations() {
    let mut rt = window(None, true);
    assert_eq!(words(&rt, "feedback-save"), "Save as a file");
    assert_eq!(words(&rt, "feedback-email"), "Email");
    let destinations = words(&rt, "feedback-destinations");
    for phrase in ["Email opens your mail app to support@locust.lol", "Save as a file keeps all of it", "Send opens a public GitHub issue"] {
        assert!(destinations.contains(phrase), "{destinations}");
    }
    paste(&mut rt, "   ");
    for key in ["feedback-save", "feedback-email", "feedback-send"] {
        assert!(!keyed(&rt, key).focusable, "{key} should wait for words");
        press(&mut rt, key);
        assert!(rt.state.feedback_dialog.last_sent.is_none());
    }
    paste(&mut rt, "The panel stays blank.");
    press(&mut rt, "feedback-email");
    let Some(FeedbackSent::Email(mail)) = &rt.state.feedback_dialog.last_sent else { panic!("Email did not act") };
    let mail = url::Url::parse(mail).unwrap();
    assert_eq!(mail.scheme(), "mailto");
    assert_eq!(mail.path(), "support@locust.lol");
    assert!(mail.query_pairs().any(|(k, v)| k == "body" && v.contains("The panel stays blank.")));
    press(&mut rt, "feedback-save");
    let Some(FeedbackSent::File(file)) = &rt.state.feedback_dialog.last_sent else { panic!("Save did not act") };
    assert!(file.contains("The panel stays blank."));
}

// case: says what goes with it, that it is public, and that the person sends it on GitHub
#[test]
fn feedback_says_it_opens_a_public_issue_without_sending_it_for_you() {
    let mut rt = window(None, true);
    assert_eq!(words(&rt, "feedback-claim"), format!(
        "This report will include your description and your Locust and {} versions. It opens on GitHub as a public issue that anyone can read, and you send it from there.", os_name()
    ));
    assert!(rt.find("feedback-include-conversation").is_none());
    paste(&mut rt, "The plan card stayed empty.");
    assert!(rt.state.feedback_dialog.last_sent.is_none());
    press(&mut rt, "feedback-send");
    let Some(FeedbackSent::Issue(issue)) = &rt.state.feedback_dialog.last_sent else { panic!("Send did not act") };
    let issue = url::Url::parse(issue).unwrap();
    assert_eq!(issue.host_str(), Some("github.com"));
    assert_eq!(issue.path(), "/StopBanning/locust/issues/new");
    assert!(issue.query_pairs().any(|(_, body)| body.contains("The plan card stayed empty.")));
}

// case: offers the conversation it was opened from, unticked, and does not claim to send it
#[test]
fn feedback_includes_the_conversation_only_after_its_checkbox_is_pressed() {
    let thread = "You: hi";
    let mut rt = window(Some(thread), true);
    let include = keyed(&rt, "feedback-include-conversation");
    assert_eq!(include.role, "checkbox");
    assert_eq!(include.label.as_deref(), Some("Include this conversation"));
    assert!(!rt.state.feedback_dialog.include_conversation);
    assert!(!words(&rt, "feedback-claim").contains("this conversation,"));
    paste(&mut rt, "Feedback.");
    press(&mut rt, "feedback-send");
    let issue_body = |s: &State| {
        let Some(FeedbackSent::Issue(issue)) = &s.feedback_dialog.last_sent else { panic!("no issue") };
        url::Url::parse(issue).unwrap().query_pairs().find(|(key, _)| key == "body").unwrap().1.into_owned()
    };
    assert!(!issue_body(&rt.state).contains(thread));
    press(&mut rt, "feedback-include-conversation");
    assert!(rt.state.feedback_dialog.include_conversation);
    assert!(words(&rt, "feedback-claim").contains(", this conversation,"));
    assert!(!issue_body(&rt.state).contains(thread), "ticking alone does not send or change a prior report");
    press(&mut rt, "feedback-send");
    assert!(issue_body(&rt.state).contains(thread));
}

// case: is what was asked and what was said, and how a turn ended when it went wrong
#[test]
fn feedback_conversation_lists_the_questions_the_replies_and_a_failed_turn() {
    use locust_core::report_problem::{ReportTurn, conversation_text};
    let txt = conversation_text(&[
        ReportTurn { prompt: "List the files".into(), reply: "Three files.".into(), failed_message: None },
        ReportTurn { prompt: "Count the lines".into(), reply: String::new(),
            failed_message: Some("The runtime did not answer in time.".into()) },
    ], "Wren (Codex CLI, GPT-5.6 Luna)");
    for phrase in ["You: List the files", "Wren (Codex CLI, GPT-5.6 Luna): Three files.", "You: Count the lines",
        "Wren (Codex CLI, GPT-5.6 Luna): (nothing said)", "(the turn failed: The runtime did not answer in time.)"] {
        assert!(txt.contains(phrase), "{txt}");
    }
    assert!(!txt.contains("(the turn failed)\n\nYou: List"));
}

// Code-only: FeedbackDialog.tsx:147–154. Enter types a new line; only Ctrl/Cmd+Enter sends.
#[test]
fn feedback_chord_sends_and_the_editor_clamps_its_own_utf16_limit() {
    let mut rt = window(None, true);
    paste(&mut rt, &"🥑".repeat(1001));
    assert_eq!(rt.state.feedback_dialog.description.text.encode_utf16().count(), 2000);
    for mods in [Mods { ctrl: true, ..Default::default() }, Mods { cmd: true, ..Default::default() }] {
        let mut rt = window(None, true);
        paste(&mut rt, "First line");
        rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        settle(&mut rt);
        assert_eq!(rt.state.feedback_dialog.description.text, "First line\n");
        assert!(rt.state.feedback_dialog.last_sent.is_none());
        rt.key(KeyEvent { key: Key::Enter, mods });
        settle(&mut rt);
        assert!(matches!(rt.state.feedback_dialog.last_sent, Some(FeedbackSent::Issue(_))));
    }
}

struct Scratch(std::path::PathBuf);
impl Scratch {
    fn new(stem: &str) -> Self {
        let root = std::env::temp_dir().join(format!("locust-feedback-{stem}-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        Self(root)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

#[test]
fn feedback_file_picker_keeps_other_actions_off_and_only_writes_to_a_chosen_path() {
    let folder = Scratch::new("save-port");
    let target = folder.0.join("chosen.md");
    let mut rt = window(None, false);
    paste(&mut rt, "Keep this on this machine.");
    press(&mut rt, "feedback-save");
    let (kind, opts) = rt.file_dialog().expect("native Save picker requested, but no OS picker is launched");
    assert_eq!(kind, rune::FileDialogKind::Save);
    assert_eq!(opts.file_name.as_deref(), Some("locust-report.md"));
    for key in ["feedback-email", "feedback-send", "feedback-save"] {
        assert!(!keyed(&rt, key).focusable, "only one destination can be chosen while Save is pending");
    }
    let file_unsent = !target.exists() && rt.state.feedback_dialog.last_sent.is_none();
    assert!(file_unsent);
    rt.resolve_file_dialog(None).unwrap();
    settle(&mut rt);
    assert!(rt.state.feedback_dialog.open && keyed(&rt, "feedback-save").focusable);
    assert_eq!(rt.state.feedback_dialog.description.text, "Keep this on this machine.");
    press(&mut rt, "feedback-save");
    rt.resolve_file_dialog(Some(target.clone())).unwrap();
    settle(&mut rt);
    let deadline = std::time::Instant::now()+Duration::from_secs(30);
    while rt.state.feedback_dialog.saving {
        assert!(std::time::Instant::now()<deadline,"the accepted save has not answered");
        rt.update_if(|s,_| crate::desktop_open_ui::poll(s));
        std::thread::yield_now();
    }
    settle(&mut rt);
    assert!(std::fs::read_to_string(&target).unwrap().contains("Keep this on this machine."));
    assert_eq!(rt.state.feedback_dialog.saved_path.as_deref(), target.to_str());
    assert!(words(&rt, "feedback-saved").starts_with("Saved to "));
}

#[test]
fn feedback_ignores_a_stale_file_picker_reply_after_the_sheet_has_reopened() {
    let folder = Scratch::new("stale-port");
    let target = folder.0.join("stale.md");
    let mut rt = window(None, false);
    paste(&mut rt, "Words from the closed sheet.");
    press(&mut rt, "feedback-save");
    assert!(rt.file_dialog().is_some());
    // Browser, OS picker and state handovers are all between frames. This queues the native
    // callback as if it arrived after the old sheet went away and the person opened another.
    rt.update(|s, _| {
        close(s);
        open(s, None);
        s.feedback_dialog.description.insert("New sheet.");
    });
    settle(&mut rt);
    rt.resolve_file_dialog(Some(target.clone())).unwrap();
    settle(&mut rt);
    assert!(!target.exists(), "closing the old sheet invalidates its file-picker result");
    assert_eq!(rt.state.feedback_dialog.description.text, "New sheet.");
    assert!(rt.state.feedback_dialog.last_sent.is_none());
    assert!(rt.state.feedback_dialog.saved_path.is_none());
    assert!(rt.state.feedback_dialog.error.is_none());
    assert!(rt.state.feedback_dialog.open && keyed(&rt, "feedback-save").focusable);
}

// Code-only measures: Electron shell.css:10705–10731,10821–10861,11262–11288,20535–20578.
#[test]
fn feedback_draws_the_pinned_dialog_field_checkbox_and_action_bands() {
    let mut rt = window(Some("You: hi"), true);
    rt.update(|s, _| s.feedback_dialog.error = Some("Your browser could not be opened. What you wrote is still here.".into()));
    settle(&mut rt);
    let n = |key| keyed(&rt, key);
    let l = Look::new(true);
    let close = |got: f32, want: f32| assert!((got - want).abs() <= 0.5, "{got} instead of {want}");
    let sheet = n("feedback-sheet");
    close(sheet.rect[2], 560.0);
    close(sheet.radius, 14.0);
    assert_eq!(sheet.fill, l.c("bg-raised-2"));
    let input = n("feedback-description");
    close(input.rect[3], 120.0);
    close(input.radius, l.t.px("radius-button"));
    assert_eq!(input.fill, l.c("bg-raised"));
    let checkbox = n("feedback-checkbox");
    let label = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Include this conversation")).unwrap();
    close(label.rect[0] - checkbox.rect[0] - checkbox.rect[2], l.t.px("space-3"));
    assert_eq!(label.text_color, Some(l.c("text-secondary")));
    assert_eq!(n("feedback-claim").text_color, Some(l.c("text-muted")));
    assert_eq!(n("feedback-error").text_color, Some(l.c("amber-text")));
    assert_eq!(n("feedback-destinations").text_color, Some(l.c("text-muted")));
    let (cancel, save, email, send) = (n("feedback-cancel"), n("feedback-save"), n("feedback-email"), n("feedback-send"));
    close(cancel.rect[3], 30.0);
    for action in [&save, &email, &send] { close(action.rect[3], 32.0); }
    for ghost in [&save, &email] {
        assert_eq!(ghost.fill, Color::TRANSPARENT);
        assert_eq!(ghost.border, l.c("border-strong"));
    }
    let gap = |a: &ElementInfo, b: &ElementInfo| b.rect[0] - a.rect[0] - a.rect[2];
    assert!(gap(&cancel, &save) > 10.0 && gap(&save, &email) > 10.0);
    close(gap(&cancel, &save), gap(&save, &email));
    close(gap(&email, &send), 10.0);
}

#[test]
fn feedback_a_press_from_a_closed_sheet_cannot_open_an_issue_for_its_replacement() {
    let mut rt = window(None, true);
    paste(&mut rt, "Old draft.");
    let (x, y) = rt.find("feedback-send").expect("ready Send");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    // The queued reactive press closes over the first sheet, before the next window commit.
    close(&mut rt.state);
    open(&mut rt.state, None);
    rt.state.feedback_dialog.description.insert("New draft.");
    settle(&mut rt);
    assert!(rt.state.feedback_dialog.last_sent.is_none());
    assert_eq!(rt.state.feedback_dialog.description.text, "New draft.");
    assert!(rt.state.feedback_dialog.open);
}

// Code-only state: Electron shell.css:20552–20558 gives the textarea a native vertical resize grip.
#[test]
fn feedback_resizes_vertically_without_opening_a_destination() {
    let mut rt = window(None, true);
    let before = keyed(&rt, "feedback-description");
    let move_grip = |rt: &mut Runtime<State>, dx: f32, dy: f32| {
        let (x, y) = rt.find("feedback-resize-description").unwrap();
        rt.pointer_down(x, y);
        rt.frame(0.016);
        rt.pointer_move(x + dx, y + dy);
        rt.frame(0.016);
        rt.pointer_up(x + dx, y + dy);
        settle(rt);
    };
    move_grip(&mut rt, 20.0, 40.0);
    let taller = keyed(&rt, "feedback-description");
    assert_eq!(taller.rect[2], before.rect[2], "the native grip never widens the field");
    assert_eq!(taller.rect[3], before.rect[3] + 40.0);
    move_grip(&mut rt, 0.0, -90.0);
    assert_eq!(keyed(&rt, "feedback-description").rect[3], 120.0);
    assert!(rt.state.feedback_dialog.last_sent.is_none());
}

// case: FeedbackDialog.tsx:166 and shell.css:20572–20578, the refusal uses the
// same pretty wrapping as the other report claims. No renderer test pins this CSS.
// Chromium's Range rects at 244px put "this order." on the second line.
#[test]
fn feedback_the_drawn_claim_avoids_a_one_word_last_line() {
    const FIXTURE: &str = "What Ada is given on every turn, in this order.";
    let expected = ["What Ada is given on every turn, in", "this order."]
        .map(|line| line.chars().filter(|ch| !ch.is_whitespace()).count());
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let mut s = State::default();
            open(&mut s, None);
            s.feedback_dialog.error = Some(FIXTURE.into());
            let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
            fonts.set_font_smoothing(smoothing);
            // 244px of prose, plus the shared frame's 32px gutter, 2px edge and 36px
            // inner padding (shell.css:10707–10713,10758–10773).
            let mut rt = Runtime::with_text(s, |s, cx| {
                row().w_full().h_full().center().child(view(s, &Palette::new(cx.system_dark())))
            }, (314.0, 690.0), Env::new(dark, 1.0), fonts);
            settle(&mut rt);
            let [x, y, w, h] = keyed(&rt, "feedback-error").rect;
            let leading = Look::new(dark).t.px("text-description") * type_::LEADING;
            assert!((w - 244.0).abs() < 0.5, "claim is {w}px at {dark}/{smoothing:?}");
            assert!((h - 2.0 * leading).abs() < 0.5);
            let mut glyphs = [0; 2];
            for glyph in rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH) {
                let [gx, gy, gw, gh] = glyph.rect;
                let gx = gx + gw * 0.5;
                let gy = gy + gh * 0.5;
                if gx >= x && gx < x + w && gy >= y && gy < y + h {
                    glyphs[((gy - y) / leading).floor() as usize] += 1;
                }
            }
            assert_eq!(glyphs, expected, "painted glyphs per line at {dark}/{smoothing:?}");
        }
    }
}

#[test]
fn feedback_button_hands_over_report_words_not_an_address() {
    // apps/desktop/src/main/report-problem.test.ts:66–69
    // case: hands over the words, never a URL
    let mut rt = window(None, true);
    let words = "https://example.invalid/custom?subject=other&body=words";
    paste(&mut rt, words);
    assert!(rt.state.feedback_dialog.last_sent.is_none(), "typing never opens a report");
    press(&mut rt, "feedback-send");
    let Some(FeedbackSent::Issue(issue)) = &rt.state.feedback_dialog.last_sent else {
        panic!("the actual Send button reaches the issue preview");
    };
    let url = url::Url::parse(issue).unwrap();
    assert_eq!(format!("{}{}", url.origin().ascii_serialization(), url.path()), report_problem::REPORT_DESTINATION);
    let pairs: Vec<_> = url.query_pairs().collect();
    assert_eq!(pairs.len(), 1);
    assert_eq!(pairs[0].0, "body");
    assert!(pairs[0].1.starts_with(words), "an authored URL is just report text");
}

#[test]
fn job249_feedback_held_browser_then_late_refusal_preserves_the_reopened_draft() {
    use std::sync::{Arc, Mutex, mpsc, atomic::{AtomicUsize, Ordering}};
    let mut rt = Box::new(window(None, false));
    paste(&mut rt, "First made-up report.");
    let (entered, entries) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let held = Arc::new(Mutex::new(held));
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    crate::desktop_open_ui::TEST_EXTERNAL.with(|slot| {
        *slot.borrow_mut() = Some(Arc::new(move |url| {
            entered.send(url.starts_with("https://")).unwrap();
            if count.fetch_add(1, Ordering::SeqCst) == 0 { held.lock().unwrap().recv().unwrap(); }
            Err("made-up browser refusal".into())
        }));
    });
    let (woke, wakes) = mpsc::channel();
    crate::desktop_open_ui::setup(&rt.state, Arc::new(move || { let _ = woke.send(()); }));
    press(&mut rt, "feedback-send");
    assert!(entries.recv_timeout(Duration::from_secs(8)).unwrap());
    assert!(rt.state.feedback_dialog.open);
    assert!(!keyed(&rt, "feedback-send").focusable, "the actual send control is off while activation is held");
    press(&mut rt, "feedback-send");
    assert!(entries.try_recv().is_err(), "second press did not start another opener");
    close(&mut rt.state);
    open(&mut rt.state, None);
    paste(&mut rt, "A different made-up report.");
    release.send(()).unwrap();
    let land = |rt: &mut Runtime<State>| {
        loop {
            if rt.update_if(|s, _| crate::desktop_open_ui::poll(s)) { break; }
            wakes.recv_timeout(Duration::from_secs(8)).unwrap();
        }
        settle(rt);
    };
    land(&mut rt);
    assert!(rt.state.feedback_dialog.open);
    assert!(rt.state.feedback_dialog.error.is_none());
    assert_eq!(rt.state.feedback_dialog.description.text, "A different made-up report.");
    press(&mut rt, "feedback-send");
    assert!(entries.recv_timeout(Duration::from_secs(8)).unwrap());
    land(&mut rt);
    assert_eq!(words(&rt, "feedback-error"), "Your browser could not be opened. What you wrote is still here.");
    assert_eq!(rt.state.feedback_dialog.description.text, "A different made-up report.");
    assert!(rt.state.feedback_dialog.open);
    crate::desktop_open_ui::TEST_EXTERNAL.with(|slot| { slot.borrow_mut().take(); });
}

#[test]
fn job254_c706_report_write_runs_off_the_window_and_its_receipt_cannot_reach_the_reopened_sheet() {
    use std::sync::{Arc,Mutex,mpsc};
    let folder = Scratch::new("held-report");
    let target = folder.0.join("report.md");
    let mut rt = Box::new(window(None,false));
    let (sent,entered) = mpsc::channel();
    let (release,held) = mpsc::channel();
    let held = Mutex::new(held);
    let window_thread = std::thread::current().id();
    TEST_REPORT_WRITE.with(|slot| *slot.borrow_mut()=Some(Arc::new(move |path,content| {
        let actual = std::thread::current().id();
        sent.send(actual).unwrap();
        // The broken synchronous road must return and fail the assertion,
        // not hang the test's own thread.
        if actual != window_thread {
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        }
        std::fs::write(path,content)
    })));
    struct Reset;
    impl Drop for Reset { fn drop(&mut self) { TEST_REPORT_WRITE.with(|slot| slot.borrow_mut().take()); } }
    let _reset = Reset;
    paste(&mut rt,"Local synthetic report.");
    press(&mut rt,"feedback-save");
    rt.resolve_file_dialog(Some(target.clone())).unwrap();
    settle(&mut rt);
    assert_ne!(entered.recv_timeout(Duration::from_secs(30)).unwrap(),window_thread,
        "the chooser reply must not write on the window");
    assert!(!target.exists());
    assert!(!keyed(&rt,"feedback-save").focusable,"accepted write remains busy");
    // Closing and opening another sheet must not cancel an accepted write,
    // nor may its result update the new sheet.
    rt.update(|s,_| { close(s); open(s,None); });
    settle(&mut rt);
    paste(&mut rt,"New sheet text.");
    release.send(()).unwrap();
    let until=std::time::Instant::now()+Duration::from_secs(30);
    loop {
        let mut landed=false;
        rt.update_if(|s,_| {landed=crate::desktop_open_ui::poll(s);landed});
        if landed { break; }
        assert!(std::time::Instant::now()<until,"the write receipt must land");
        std::thread::yield_now();
    }
    settle(&mut rt);
    assert!(std::fs::read_to_string(&target).unwrap().contains("Local synthetic report."));
    assert_eq!(rt.state.feedback_dialog.description.text,"New sheet text.");
    assert!(rt.state.feedback_dialog.saved_path.is_none() && rt.state.feedback_dialog.last_sent.is_none());
    assert!(rt.state.feedback_dialog.error.is_none() && keyed(&rt,"feedback-save").focusable);
}
// The actual feedback form accepts 2,000 UTF-16 units. Even a shorter
// description of non-Latin text can exceed an encoded URL's bound.
#[test]
fn job254_f1111_oversized_report_refuses_link_destinations_without_losing_the_description() {
    let mut rt = Box::new(window(None,true));
    let description="确认窗口中的文字。".repeat(125);
    paste(&mut rt,&description);
    assert_eq!(rt.state.feedback_dialog.description.text,description);
    press(&mut rt,"feedback-send");
    assert!(rt.state.feedback_dialog.last_sent.is_none(),"an oversized address was handed to the browser road");
    assert_eq!(rt.state.feedback_dialog.error.as_deref(),Some("This report is too long for a GitHub issue link. Save as a file to keep all of it."));
    assert_eq!(rt.state.feedback_dialog.description.text,description);
    press(&mut rt,"feedback-email");
    assert!(rt.state.feedback_dialog.last_sent.is_none(),"an oversized address was handed to the mail road");
    assert_eq!(rt.state.feedback_dialog.error.as_deref(),Some("This report is too long for an email link. Save as a file to keep all of it."));
    assert_eq!(rt.state.feedback_dialog.description.text,description);
    press(&mut rt,"feedback-save");
    let Some(FeedbackSent::File(report))=&rt.state.feedback_dialog.last_sent else {panic!("the whole file remains available")};
    assert!(report.contains(&description), "the file keeps the full description");
}

#[test]
fn job254_f1111_email_does_not_launch_an_address_over_its_smaller_limit() {
    let mut rt=Box::new(window(None,true));
    let description="A".repeat(1800);
    paste(&mut rt,&description);
    press(&mut rt,"feedback-email");
    assert!(rt.state.feedback_dialog.last_sent.is_none());
    assert_eq!(rt.state.feedback_dialog.error.as_deref(),Some("This report is too long for an email link. Save as a file to keep all of it."));
    // The same report fits the issue limit; do not block the other destination.
    press(&mut rt,"feedback-send");
    let Some(FeedbackSent::Issue(url))=&rt.state.feedback_dialog.last_sent else {panic!("the issue link fits")};
    assert!(url.len()<=report_problem::MAX_REPORT_URL);
    assert!(url::Url::parse(url).unwrap().query_pairs().any(|(_,body)|body.contains(&description)));
}
