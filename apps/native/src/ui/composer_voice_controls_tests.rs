//! The controls as seen through the app's actual thread composer, with no physical audio or account.
use super::*;

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn rule(selector: &str) -> &'static str {
    CSS.split_once(selector).unwrap().1.split_once('}').unwrap().0
}

fn ready() -> (State, Profile) {
    let (mut s, profile, _) = state("darwin", false, false);
    s.browser.initialized = true;
    s.teammates.push(Teammate {
        id: "tm_voice_box".into(),
        name: "Codec".into(),
        role: "Coding".into(),
        runtime: Some("codex".into()),
        model: None,
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: None,
    });
    s.selected = 0;
    s.conversations.insert("tm_voice_box".into(), Conversation::default());
    (s, profile)
}

fn thread(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(
        s,
        |s, cx| crate::thread_view::thread_view_with_layout(s, &Palette::new(true), Some(cx)),
        (1250.0, 800.0),
        Env::new(true, 1.0),
    );
    rt.settle_all();
    rt.frame(0.0);
    rt
}

fn item(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|el| el.key.as_deref() == Some(key)).unwrap()
}

fn shown<S: 'static>(rt: &Runtime<S>, word: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|el| el.text.as_deref() == Some(word)).unwrap()
}

// case: sits right after voice typing in the chat box
#[test]
fn mic_talk_and_send_share_the_composer_group_with_electron_spacing() {
    assert!(rule(".lc-composer__group {").contains("gap: 12px;"));
    let (s, _profile) = ready();
    let rt = thread(s);
    let items = rt.elements();
    let mic = item(&rt, "voice-typing");
    let talk = item(&rt, "talk");
    let send = item(&rt, "send");
    assert_eq!(items[mic.parent.unwrap()].key.as_deref(), Some("composer-voice-send"));
    assert_eq!(talk.parent, mic.parent);
    // MetalSend.tsx:274–299 mounts the same control in a circle of its own inside the group.
    let metal = &items[send.parent.expect("idle Send lives over the metal ground")];
    assert_eq!(metal.rect, send.rect, "the metal layer adds no space around Send");
    assert_eq!(metal.parent, mic.parent, "the metal seat remains in the mic and Talk group");
    for (left, right) in [(mic, talk.clone()), (talk, send)] {
        assert!((right.rect[0] - left.rect[0] - left.rect[2] - 12.0).abs() < 0.2,
            "12 points of air: {:?} then {:?}", left.rect, right.rect);
    }
}

fn opening(s: &mut State) -> mpsc::Sender<Result<CaptureOpening, String>> {
    let (send, receive) = mpsc::channel();
    s.voice.capture = Some(Capture {
        cancel: Arc::default(),
        target: conversation_draft_key(s),
        generation: 0,
        state: CaptureState::Opening(receive),
    });
    send
}

// Electron code decisions: VoiceButton.tsx aria-label, disabled, and phase copy; .lc-control's size token.
#[test]
fn the_microphone_keeps_its_name_but_can_not_be_pressed_while_it_opens_or_types() {
    assert!(rule(".lc-control {").contains("font-size: var(--lc-text-control);"));
    let token = "--lc-text-control:";
    let size: f32 = TOKENS.lines().find_map(|line| line.trim().strip_prefix(token))
        .unwrap().trim().trim_end_matches(';').trim_end_matches("px").parse().unwrap();
    let (mut s, _profile) = ready();
    let _opening = opening(&mut s);
    let rt = thread(s);
    let mic = item(&rt, "voice-typing");
    assert_eq!(mic.label.as_deref(), Some("Voice typing"));
    assert!(!mic.focusable, "Opening cannot be pressed");
    let starts = shown(&rt, "Starting…");
    let mut sample = Runtime::new(
        size,
        |size, _| row().child(text("Starting…").font(rune::TextStyle { size: *size, weight: 400.0, line_height: 0.0, ..type_::BODY }.features("'tnum' 1"))),
        (450.0, 100.0),
        Env::new(true, 1.0),
    );
    sample.frame(0.0);
    assert!((starts.rect[2] - shown(&sample, "Starting…").rect[2]).abs() < 0.5, "14 point busy word");

    let (mut s, _profile) = ready();
    let (_sender, receive) = mpsc::channel();
    s.voice.capture = Some(Capture {
        cancel: Arc::default(),
        target: conversation_draft_key(&s),
        generation: 0,
        state: CaptureState::Transcribing(receive),
    });
    let rt = thread(s);
    let mic = item(&rt, "voice-typing");
    assert_eq!(mic.label.as_deref(), Some("Voice typing"));
    assert!(!mic.focusable, "Typing cannot be pressed");
    let _ = shown(&rt, "Typing…");
}

// Electron Composer.tsx disables VoiceButton with workingNow && queued !== undefined.
#[test]
fn only_the_current_conversations_waiting_reply_disables_an_idle_microphone() {
    let (mut s, _profile) = ready();
    let key = queue_key_now(&s).unwrap();
    s.opening_teammate = Some("tm_voice_box".into());
    s.queue_rows.push(composer::QueuedRow {
        id: "queued_voice".into(), key, text: "Send after this".into(),
        origin: composer::Origin::Person, attachments: vec![], issue: None,
        restored: false, held: None, retry_at: None, wait_for: None, tries: None, cloud_runtime: None, cloud_after: None,
    });
    let mut rt = thread(s);
    assert!(!item(&rt, "voice-typing").focusable);
    rt.update(|s, _| s.queue_rows[0].key = "somewhere-else".into());
    rt.frame(0.0);
    assert!(item(&rt, "voice-typing").focusable);
}

// Electron VoiceButton.tsx uses elapsed seconds, rounded down, and shows the active edge from CSS.
#[test]
fn recording_makes_a_stop_button_with_a_minute_clock_and_an_inset_line() {
    let (mut s, _profile) = ready();
    let sender = opening(&mut s);
    assert!(sender.send(Ok(CaptureOpening::Record(Mode::OpenAi, Box::new(Mic(Arc::default()))))).is_ok());
    let mut rt = thread(s);
    rt.poll = Some(tick);
    rt.frame(0.0);
    assert_eq!(item(&rt, "voice-typing").label.as_deref(), Some("Stop voice typing"));
    assert!(item(&rt, "voice-typing").focusable);
    let _ = shown(&rt, "0:00");
    rt.frame(61.75);
    let _ = shown(&rt, "1:01");
    assert!(rule(".lc-voice__button.is-recording {").contains("inset 0 0 0 1px currentColor"));
    let pose = rt.presented_pose("voice-typing").unwrap();
    let [shadow] = pose.shadows() else { panic!("one recording edge") };
    assert!(shadow.inset);
    assert_eq!((shadow.x, shadow.y, shadow.blur, shadow.spread), (0.0, 0.0, 0.0, 1.0));
    assert_eq!(shadow.color, crate::look::controls::Look::new(true).c("text-primary"));
}

// Electron VoiceCall.tsx supplies the addressed teammate's name, and an in-call inset line from CSS.
#[test]
fn talk_names_the_addressed_teammate_and_an_active_call_has_an_inset_line() {
    let (s, _profile) = ready();
    let mut rt = thread(s);
    let talk = item(&rt, "talk");
    assert_eq!(talk.label.as_deref(), Some("Talk"));
    assert_eq!(talk.help.as_deref(), Some("Talk to Codec. What you ask goes to Codec in this conversation; the voice is ChatGPT’s."));
    rt.update(|s, _| { let _ = on_call(s, "voice-box", true); });
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(item(&rt, "talk").help.as_deref(), Some("End the call"));
    assert!(rule(".lc-call__button.is-on {").contains("inset 0 0 0 1px var(--lc-lime-border)"));
    let pose = rt.presented_pose("talk").unwrap();
    let [shadow] = pose.shadows() else { panic!("one calling edge") };
    assert!(shadow.inset);
    assert_eq!((shadow.x, shadow.y, shadow.blur, shadow.spread), (0.0, 0.0, 0.0, 1.0));
    assert_eq!(shadow.color, crate::look::controls::Look::new(true).c("lime-border"));
}

const VOICE_BUTTON_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/VoiceButton.tsx");
const PLUS_MENU_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/PlusMenu.tsx");

fn each_composer_window(
    mut prepare: impl FnMut(&mut State),
    mut check: impl FnMut(&mut Runtime<State>, bool),
) {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    for (width, height) in [(1215.0, 800.0), (1900.0, 1000.0)] {
        for dark in [true, false] {
            for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
                let mut s = State::default();
                crate::scenes::empty_scene(&mut s);
                s.browser.initialized = true;
                s.appearance = Some(dark);
                prepare(&mut s);
                let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
                fonts.set_font_smoothing(smoothing);
                let mut rt = Runtime::with_text(s, crate::view, (width, height), Env::new(dark, 1.0), fonts);
                rt.settle_all();
                rt.frame(0.0);
                check(&mut rt, dark);
            }
        }
    }
}

fn assert_voice_typing(rt: &Runtime<State>) -> rune::ElementInfo {
    let mic = item(rt, "voice-typing");
    let send = item(rt, "send");
    assert_eq!(mic.role, "button");
    assert_eq!(mic.label.as_deref(), Some("Voice typing"));
    assert_eq!(mic.help.as_deref(), Some("Type with your microphone"));
    assert!(VOICE_BUTTON_TSX.contains("<Icon name=\"mic\" size={17} />"));
    assert!(rule(".lc-composer__group {").contains("gap: 12px;"));
    assert!(rule(".lc-control {").contains("padding: var(--lc-space-2) var(--lc-space-3);"));
    assert!(TOKENS.contains("--lc-space-2: 4px;") && TOKENS.contains("--lc-space-3: 6px;"));
    assert_eq!((mic.rect[2], mic.rect[3]), (29.0, 25.0), "17px glyph with 4px / 6px control padding");
    assert!((send.rect[0] - mic.rect[0] - mic.rect[2] - 12.0).abs() < 0.5);
    assert!((mic.rect[1] + mic.rect[3]/2.0 - send.rect[1] - send.rect[3]/2.0).abs() < 0.5);
    mic
}

// case: does not draw a microphone on linux
#[test]
fn the_linux_composer_does_not_show_a_microphone() {
    each_composer_window(|s| {
        s.voice.platform = Some("linux");
    }, |rt, _| assert!(rt.find("voice-typing").is_none()));
}

// case: does not draw a microphone on unknown
#[test]
fn the_composer_does_not_show_a_microphone_on_an_unknown_platform() {
    each_composer_window(|s| {
        s.voice.platform = Some("unknown");
    }, |rt, _| assert!(rt.find("voice-typing").is_none()));
}

// case: draws it on a Mac too
#[test]
fn the_paired_mac_scene_draws_voice_typing_beside_send_without_a_live_bridge() {
    // The scene sets the pinned Electron fixture's Mac platform, not the Linux host's.
    each_composer_window(|_| {}, |rt, _| {
        let mic = assert_voice_typing(rt);
        assert!(!mic.focusable, "a fixture cannot offer the system microphone");
        let (x, y) = rt.find("voice-typing").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        assert!(rt.state.voice.capture.is_none() && rt.state.voice.note.is_none());
    });
}

// case: draws it on Windows and loads nothing on mount
#[test]
fn windows_draws_voice_typing_without_opening_the_microphone() {
    each_composer_window(|s| {
        let (ready, _profile, _) = state("win32", false, false);
        s.demo = false;
        s.voice = ready.voice;
    }, |rt, _| {
        assert!(assert_voice_typing(rt).focusable);
        assert!(rt.state.voice.capture.is_none());
    });
}

// Electron VoiceButton.tsx:145–150; the button still exists when the API is not available.
#[test]
fn a_supported_host_without_the_voice_bridge_draws_a_disabled_mic() {
    assert!(VOICE_BUTTON_TSX.contains("disabled={disabled || busy || api === undefined}"));
    each_composer_window(|s| {
        // Remove demo as a reason, so this specifically exercises the absent bridge.
        s.demo = false;
    }, |rt, _| {
        let mic = assert_voice_typing(rt);
        assert!(!mic.focusable);
        assert!(rt.find("talk").is_none(), "dictation and Talk do not have the same display condition");
    });
}

// PlusMenu.tsx:186–195,207–215: collapsed satellites are hidden from the accessible tree, not names
// for the real + or under-box folder button. Expanded, the real window exposes both action names.
#[test]
fn the_plus_exposes_the_two_named_actions_only_while_open() {
    assert!(PLUS_MENU_TSX.contains("aria-hidden={!open}") && PLUS_MENU_TSX.contains("tabIndex={open ? 0 : -1}"));
    each_composer_window(|_| {}, |rt, _| {
        assert_eq!(item(rt, "plus").label.as_deref(), Some("Attach files or choose a folder"));
        assert!(rt.find("plus-attach").is_none() && rt.find("plus-folder").is_none());
        let (x, y) = rt.find("plus").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.settle_all();
        rt.frame(0.0);
        assert_eq!(item(rt, "plus").label.as_deref(), Some("Close the menu"));
        assert_eq!(item(rt, "plus-attach").label.as_deref(), Some("Attach files"));
        assert_eq!(item(rt, "plus-folder").label.as_deref(), Some("Choose a folder — none is chosen yet"));
    });
}

// case: apps/desktop/src/renderer/src/components/VoiceButton.tsx:149–159; shell.css:23661–23663
#[test]
fn the_real_composer_anchors_a_mic_refusal_without_moving_its_box() {
    let (s, _profile) = ready();
    let mut rt = thread(s);
    let before = item(&rt, "composer-box").rect;
    rt.update(|s, _| s.voice.note = Some(NO_WORDS.into()));
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(item(&rt, "composer-box").rect, before);
    assert_mic_popover(&rt, "voice-note", true);
    assert_eq!(item(&rt, "voice-note").text.as_deref(), Some(NO_WORDS));
}

// case: apps/desktop/src/renderer/src/components/VoiceButton.tsx:150–153; shell.css:9110–9112,9153–9156
#[test]
fn the_disabled_microphone_stays_muted_when_the_pointer_enters() {
    for phase in ["opening", "transcribing"] {
        let (mut s, _profile) = ready();
        let _opening;
        let _transcribing;
        let word = if phase == "opening" {
            _opening = opening(&mut s);
            "Starting…"
        } else {
            let (_sender, receive) = mpsc::channel();
            _transcribing = _sender;
            s.voice.capture = Some(Capture {
                cancel: Arc::default(), target: conversation_draft_key(&s), generation: 0, state: CaptureState::Transcribing(receive),
            });
            "Typing…"
        };
        let mut rt = thread(s);
        let l = crate::look::controls::Look::new(true);
        assert!(rule(".lc-control:disabled {").contains("color: var(--lc-text-muted);"));
        let (x, y) = rt.find("voice-typing").unwrap();
        rt.pointer_move(x, y);
        rt.frame(0.3);
        assert_ne!(rt.painted_fill("voice-typing"), Some(l.c("hover-surface")));
        assert_eq!(rt.cursor(), rune::Cursor::Default);
        assert_eq!(shown(&rt, word).text_color, Some(l.c("text-muted")));
        assert!(!item(&rt, "voice-typing").focusable);
    }
}

// case: apps/desktop/src/renderer/src/shell.css:9095–9112 — the usable mic fills only on hover
#[test]
fn the_idle_microphone_paints_its_hover_only_when_pointed_at() {
    let (s, _profile) = ready();
    let mut rt = thread(s);
    let l = crate::look::controls::Look::new(true);
    assert!(rule(".lc-control:hover:not(:disabled) {").contains("background: var(--lc-hover-surface);"));
    assert_eq!(rt.painted_fill("voice-typing"), Some(rune::Color::TRANSPARENT));
    let (x, y) = rt.find("voice-typing").unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.3);
    rt.settle_all();
    rt.frame(0.05);
    assert_eq!(rt.painted_fill("voice-typing"), Some(l.c("hover-surface")));
    rt.pointer_move(1., 1.);
    rt.frame(0.3);
    rt.settle_all();
    rt.frame(0.05);
    assert_eq!(rt.painted_fill("voice-typing"), Some(rune::Color::TRANSPARENT));
}

// case: apps/desktop/src/renderer/src/components/VoiceButton.tsx:150 — pointer-down leaves the draft focused
#[test]
fn the_mic_starts_without_taking_pointer_focus_from_the_composer() {
    let (mut s, _profile) = ready();
    s.draft = rune::TextEdit::new("My own words");
    s.draft.focused = true;
    let mut rt = thread(s);
    assert!(rt.state.draft.focused);
    let (x, y) = rt.find("voice-typing").unwrap();
    rt.pointer_down(x, y);
    rt.frame(0.05);
    assert!(rt.state.draft.focused);
    rt.pointer_up(x, y);
    rt.frame(0.05);
    assert!(rt.state.voice.capture.is_some());
}
