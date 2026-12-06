//! Screen-content and geometry cases: the Electron component names only the stay-awake case.
use super::*;
use crate::settings_pages::{SettingsPageId, page_by_id};
use rune::{ElementInfo, Env, FontSmoothing, Runtime};

fn window(mut state: State, dark: bool, smoothing: FontSmoothing) -> Runtime<State> {
    crate::pages::show(&mut state, crate::pages::Page::Settings);
    state.settings_panel.page = Some(SettingsPageId::App);
    let _family = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(state, |s, cx| crate::settings_panel::view(s, &Palette::new(cx.system_dark())),
        (1215.0, 4000.0), Env::new(dark, 1.0), fonts);
    rt.set_font_smoothing(smoothing);
    rt.frame(0.0);
    rt
}

fn keyed(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

fn words(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

#[test]
fn general_shows_startups_macos_and_windows_words_and_notes() {
    // Screens.tsx:23–28,3563–3585,3622–3631. No platform-specific developer build is registered.
    for dark in [true, false] {
        for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
            for (platform, supported, label, lede, note) in [
                ("darwin", true, "Start Locust when you log in to this Mac.",
                    "Routines run while Locust is open. Logging in can open it.", "macOS is waiting for you to allow Locust in System Settings, under General, then Login Items."),
                ("win32", false, "Start Locust when you sign in to Windows.",
                    "Routines run while Locust is open. Signing in can open it in the tray, with no window, until you ask for one.",
                    "Only the installed app can sign in with Windows. A development copy would register Electron."),
                ("linux", false, "Start Locust when you sign in to Windows.",
                    "Routines run while Locust is open. Signing in can open it in the tray, with no window, until you ask for one.",
                    "Windows and Mac only for now."),
            ] {
                let mut s = State::default();
                s.settings_panel.voice.platform = Some(platform);
                s.settings_panel.login_item.available = supported;
                s.settings_panel.login_item.approval = supported;
                s.settings_panel.login_item.why = (!supported).then_some(if platform == "linux" { LoginItemWhy::Platform } else { LoginItemWhy::Development });
                let rt = window(s, dark, smoothing);
                let login = keyed(&rt, "settings-login-item");
                assert_eq!(login.label.as_deref(), Some(label));
                assert_eq!(login.help.as_deref(), (!supported).then_some(note));
                assert_eq!(login.focusable, supported);
                assert_eq!(keyed(&rt, "settings-startup-lede").text.as_deref(), Some(lede));
                assert!(words(&rt).iter().any(|w| w == note));
            }
        }
    }
}

#[test]
fn general_startup_shows_three_controls_in_order_in_one_box() {
    // Screens.tsx:3562–3615 and shell.css:25628–25637,25788–25812.
    for dark in [true, false] {
        for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
            let rt = window(State::default(), dark, smoothing);
            let card = keyed(&rt, "settings-startup-box");
            let list = keyed(&rt, "settings-startup-rows");
            assert_eq!(card.rect[2], 680.0);
            assert_eq!(card.radius, 12.0);
            assert_eq!(list.rect[0] - card.rect[0], 16.0);
            assert_eq!(list.fill.a, 0.0);
            let mut by_y = Vec::new();
            for (row_, key, label) in [
                ("settings-startup-login-row", "settings-login-item", if cfg!(target_os = "macos") { "Start Locust when you log in to this Mac." } else { "Start Locust when you sign in to Windows." }),
                ("settings-startup-background-row", "settings-keep-running", "Keep Locust running in the background when the window is closed."),
                ("settings-startup-awake-row", "settings-stay-awake", "Keep this computer awake while it is plugged in, so routines and Scout run on time."),
            ] {
                let row_ = keyed(&rt, row_);
                let control = keyed(&rt, key);
                assert_eq!(control.label.as_deref(), Some(label));
                assert_eq!(control.role, "switch");
                // At the reference crop's pane width all three source labels fit on one line.
                assert_eq!(row_.rect[3], 44.0, "{row_:?}");
                assert_eq!(control.rect[0] + control.rect[2], list.rect[0] + list.rect[2]);
                by_y.push(control.rect[1]);
            }
            assert!(by_y.windows(2).all(|ys| ys[0] < ys[1]), "{by_y:?}");
        }
    }
}

#[test]
fn general_orders_startup_and_problem_report_as_electrons_page_index_does() {
    // settingsPages.ts:90: the index covers every General section, including the deferred lanes.
    assert_eq!(page_by_id(SettingsPageId::App).headings, [
        "Managed by your organization", "Let your other AI apps use Locust", "Your account", "Your phone", "Chat apps",
        "Voice typing", "Talk from any app", "Scout keeps watch", "Startup", "Updates", "Report a problem", "Help",
    ]);
    let rt = window(State::default(), true, FontSmoothing::Off);
    let sections = ["settings-section-startup", "settings-section-updates", "settings-section-report-a-problem", "settings-section-help"];
    let ys = sections.map(|key| keyed(&rt, key).rect[1]);
    assert!(ys.windows(2).all(|ys| ys[0] < ys[1]), "{ys:?}");
}

#[test]
fn an_enabled_login_press_reads_the_host_and_an_old_press_cannot_write_an_unavailable_item() {
    // Screens.tsx:3577–3583 + main/login-item.ts; the test host accepts a toggle without changing the OS.
    fn set(open: bool) -> locust_core::login_item::LoginItemState {
        locust_core::login_item::LoginItemState { available: true, open_at_login: open, ..Default::default() }
    }
    let mut s = State::default();
    s.settings_panel.login_item.available = true;
    s.settings_panel.set_login_item_for_test = Some(set);
    let mut rt = window(s, true, FontSmoothing::Off);
    press(&mut rt, "settings-login-item");
    assert!(rt.state.settings_panel.login_item.open_at_login);
    // Keep the on-screen switch from the previous frame. The changed authority must be checked in its handler.
    rt.state.settings_panel.login_item.available = false;
    press(&mut rt, "settings-login-item");
    assert!(!rt.state.settings_panel.login_item.available);
    assert!(rt.state.settings_panel.login_item.open_at_login);
}

#[test]
fn startup_switches_keep_their_own_existing_preference_files() {
    // Screens.tsx:3588–3610. Each press has its own persisted value, not a window-only toggle.
    let dir = crate::tests::TempDir::new();
    let store = crate::store::Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    let background = store.root().join(keep_awake::BACKGROUND_FILE);
    let awake = store.root().join(keep_awake::AWAKE_FILE);
    let mut s = State::default();
    s.data = Some(store);
    let mut rt = window(s, true, FontSmoothing::Off);
    press(&mut rt, "settings-keep-running");
    assert!(keep_awake::read_keep_running(&background));
    assert!(!keep_awake::read_stay_awake(&awake));
    press(&mut rt, "settings-stay-awake");
    assert!(keep_awake::read_stay_awake(&awake));
    assert!(keep_awake::read_keep_running(&background));
    assert!(words(&rt).iter().any(|w| w == "Only the sleep that comes when nobody uses it is held off, while Locust is open. The screen still turns off, and Sleep and closing the lid work as they always do. On battery it sleeps as usual."));
    press(&mut rt, "settings-keep-running");
    press(&mut rt, "settings-stay-awake");
    assert!(!keep_awake::read_keep_running(&background));
    assert!(!keep_awake::read_stay_awake(&awake));
}
