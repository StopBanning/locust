// voice-typing-in-a-browser-says-where-its-setup-is.test.tsx. The page in the browser is Electron's own, served as it
// is (desk-page.ts:91), and says what the computer answers it: what these prove, through the real phone link and the
// window's own voice owner, is that each answer it chooses its words from is the computer's, and that nothing it asks
// can set voice typing up from there.
const DESK_VOICE_KEY: &str = "fixture_voice_key";
struct DeskVoiceKeychain;
impl locust_core::own_models::SecretBox for DeskVoiceKeychain {
    fn available(&self) -> bool { true }
    fn seal(&self, value: &str) -> Result<String, String> { Ok(value.chars().rev().collect()) }
    fn open(&self, value: &str) -> Result<String, String> { self.seal(value) }
}
#[derive(Default)]
struct DeskVoiceService(std::sync::atomic::AtomicUsize);
impl locust_core::voice_typing::TranscriptionTransport for DeskVoiceService {
    fn send(&self, request: locust_core::voice_typing::TranscriptionRequest<'_>) -> Result<(u16, Vec<u8>), ()> {
        assert!(request.authorization.ends_with(DESK_VOICE_KEY));
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok((200, br#"{"text":"Words."}"#.to_vec()))
    }
}

struct DeskVoiceWindow {
    _root: TempRoot,
    relay: FakeRelay,
    rt: Box<rune::Runtime<State>>,
    browser: DeskBrowser,
    service: Arc<DeskVoiceService>,
    q: u64,
}
impl DeskVoiceWindow {
    /// A window that `settings` were saved in, held by a paired browser.
    #[inline(never)]
    fn new(tag: &str, platform: &'static str, settings: serde_json::Value) -> Self {
        let (root, store) = temp_store(tag);
        let relay = FakeRelay::new();
        let service = Arc::new(DeskVoiceService::default());
        let mut rt = Box::new(headless_phone_window(store, &relay));
        rt.state.appearance = Some(false);
        rt.state.voice = crate::voice_panel::Panel::typing_test(platform, service.clone(), Arc::new(DeskVoiceKeychain));
        crate::voice_panel::host(&mut rt.state).unwrap().save(&settings).unwrap();
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        let browser = pair_desk_browser(&mut rt, &relay);
        take_window(&mut rt, &relay, &browser);
        Self { _root: root, relay, rt, browser, service, q: 1 }
    }
    /// One call from the browser and its sealed answer: `ok`, and the value or the words of the refusal.
    fn ask(&mut self, channel: &str, args: &[DeskValue]) -> (bool, serde_json::Value) {
        self.q += 1;
        let id = format!("voice-{}", self.q);
        desk_frame(&self.relay, &self.browser, self.q, serde_json::json!([{ "kind": "call", "id": id, "channel": channel,
            "args": locust_core::desk_host::desk_encode_args(args) }]));
        let (relay, browser) = (&self.relay, &self.browser);
        pump_until(&mut self.rt, channel, |_| job219_desk_answer(relay, browser, &id).is_some());
        let answer = job219_desk_answer(relay, browser, &id).unwrap();
        if answer["ok"] == true {
            (true, serde_json::from_str(answer["value"].as_str().unwrap()).unwrap_or_default())
        } else {
            (false, answer["message"].clone())
        }
    }
    fn uploads(&self) -> usize { self.service.0.load(Ordering::SeqCst) }
}
fn desk_voice_recording() -> [DeskValue; 2] {
    [DeskValue::Bytes(locust_core::voice_typing::wav(&[0, 16, -16]).unwrap()), DeskValue::Json(serde_json::json!("openai"))]
}

// case: says allowing OpenAI is done on the computer, instead of asking here
// case: says a refusal for what it is, not a microphone to check
// case: records here and types through the computer once it is allowed there
#[test]
fn a_browser_types_through_this_computer_only_once_this_computer_allowed_it() {
    let mut w = DeskVoiceWindow::new("desk-voice-allow", "darwin", serde_json::json!({ "mode": "openai", "key": DESK_VOICE_KEY }));
    let (ok, settings) = w.ask("voice:settings-read", &[]);
    assert_eq!((ok, &settings), (true, &serde_json::json!({ "mode": "openai", "hasKey": true, "openaiConsent": false })));
    assert_eq!(w.ask("voice:ready", &[DeskValue::Json(serde_json::json!("openai"))]), (true, serde_json::json!(false)));
    // Allowing it, or changing any of it, is refused there in the words the page then shows.
    for channel in ["voice:openai-consent", "voice:settings-save", "voice:download"] {
        assert_eq!(w.ask(channel, &[]), (false, serde_json::json!("This works in Locust on your computer.")), "{channel}");
    }
    let (ok, said) = w.ask("voice:transcribe", &desk_voice_recording());
    assert_eq!((ok, &said["ok"], &said["message"]),
        (true, &serde_json::json!(false), &serde_json::json!("Allow sending audio to OpenAI at the microphone first. Your message is unchanged.")));
    assert_eq!(w.uploads(), 0);

    crate::voice_panel::host(&mut w.rt.state).unwrap().consent().unwrap();
    assert_eq!(w.ask("voice:ready", &[DeskValue::Json(serde_json::json!("openai"))]), (true, serde_json::json!(true)));
    assert_eq!(w.ask("voice:transcribe", &desk_voice_recording()), (true, serde_json::json!({ "ok": true, "text": "Words." })));
    assert_eq!(w.uploads(), 1);
    assert!(w.ask("voice:cancel", &[]).0);
    // The key itself never leaves.
    assert!(!format!("{:?}", told_desk(&w.relay, &w.browser, 0)).contains(DESK_VOICE_KEY));
}

// case: says the download is made on the computer, and asks the computer's settings, not this system
// case: says the key is added on the computer
#[test]
fn a_browser_reads_what_is_missing_from_this_computers_settings() {
    let mut w = DeskVoiceWindow::new("desk-voice-fast", "win32", serde_json::json!({ "mode": "fast" }));
    assert_eq!(w.ask("voice:settings-read", &[]).1["mode"], "fast");
    assert_eq!(w.ask("voice:ready", &[DeskValue::Json(serde_json::json!("fast"))]), (true, serde_json::json!(false)));
    drop(w);
    let mut w = DeskVoiceWindow::new("desk-voice-key", "darwin", serde_json::json!({ "mode": "openai" }));
    assert_eq!(w.ask("voice:settings-read", &[]).1, serde_json::json!({ "mode": "openai", "hasKey": false, "openaiConsent": false }));
    assert_eq!(w.uploads(), 0);
}
