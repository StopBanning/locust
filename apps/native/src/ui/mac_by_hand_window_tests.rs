//! `MacUpdateBanner` (Screens.tsx:3844-3862, App.tsx:905-925 and 10815-10817) in the window: the line a Mac copy that
//! cannot replace itself shows above the composer, and its Download. The answer is given to it here; nothing is fetched.
use super::*;
use locust_core::updates::{AppUpdatePhase, AppUpdateState};
use rune::{Env, Runtime};
use std::sync::atomic::{AtomicUsize, Ordering};

const SCREENS: &str = include_str!("../../../desktop/src/renderer/src/components/Screens.tsx");
const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const APP: &str = include_str!("../../../desktop/src/renderer/src/App.tsx");
const URL: &str = "https://dl.locust.lol/Locust-0.406.0-mac-arm64.dmg";

fn release() -> MacRelease {
    MacRelease {
        version: "0.406.0".into(),
        url: URL.into(),
        size: None,
        sha256: None,
        name: None,
        signature: None,
        app: Some("rust".into()),
    }
}

/// The conversation window with Codec on the team, and `ask` as what the copy asks.
fn window(ask: impl Fn() -> Option<MacRelease> + Send + Sync + 'static) -> Runtime<State> {
    let mut s = State::default();
    apply_team(
        &mut s,
        vec![Teammate {
            id: "tm_codec".into(),
            name: "Codec".into(),
            role: "Code & Migrations".into(),
            runtime: Some("codex".into()),
            model: Some("synthetic-model".into()),
            account: None,
            busy: false,
            runs_in: "ask".into(),
            folder: None,
        }],
    );
    s.settings_panel.by_hand.start(None, ask);
    let mut rt = Runtime::new(s, crate::view, (1100.0, 780.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn draw(rt: &mut Runtime<State>) {
    for _ in 0..10 {
        rt.frame(0.05);
    }
}

/// Polls as the window does until what it asked has been answered and taken.
fn answered(rt: &mut Runtime<State>) {
    rt.update(|s, tx| {
        crate::update_banner::poll(s, tx);
    });
    let until = Instant::now() + Duration::from_secs(10);
    while rt.state.settings_panel.by_hand.asking.is_pending() {
        assert!(Instant::now() < until, "the ask never came back");
        std::thread::sleep(Duration::from_millis(2));
    }
    rt.update(|s, tx| {
        crate::update_banner::poll(s, tx);
    });
    draw(rt);
}

fn line(rt: &Runtime<State>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some("update-banner-line") && !e.exiting).and_then(|e| e.text)
}

#[test]
fn says_a_newer_locust_is_out_in_electrons_words_and_download_opens_it() {
    let mut rt = window(|| Some(release()));
    assert_eq!(line(&rt), None, "nothing before the answer");
    answered(&mut rt);
    let said = line(&rt).expect("the line");
    let banner = &SCREENS[SCREENS.find("export function MacUpdateBanner").expect("Electron's banner")..];
    let banner = &banner[..banner.find("\n}\n").expect("its end")];
    let electron = banner.split_whitespace().collect::<Vec<_>>().join(" ");
    let after = said.strip_prefix("Locust 0.406.0 ").expect("which version");
    assert!(electron.contains(after), "{after:?} is not in {electron}");
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Download")));
    assert!(electron.contains("Download"));

    let (_, banner_y) = rt.find("update-banner").unwrap();
    let (_, composer_y) = rt.find("composer").unwrap();
    assert!(banner_y < composer_y, "above the composer");

    let (x, y) = rt.find("update-banner-download").expect("Download");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    draw(&mut rt);
    assert_eq!(rt.take_url_requests(), [URL]);
    assert!(line(&rt).is_some(), "the line stays: nothing was installed");
}

#[test]
fn a_copy_that_was_told_nothing_says_nothing() {
    let mut rt = window(|| None);
    answered(&mut rt);
    assert!(rt.find("composer").is_some());
    assert!(rt.find("update-banner").is_none());
}

#[test]
fn is_not_drawn_while_a_turn_runs() {
    let mut rt = window(|| Some(release()));
    answered(&mut rt);
    let flight = || Flight { teammate_id: "tm_codec".into(), conversation_id: None, header: None, after_tip: None, message: None };
    rt.update(|s, _| s.flight = Some(flight()));
    draw(&mut rt);
    assert_eq!(line(&rt), None);
    rt.update(|s, _| s.flight = None);
    draw(&mut rt);
    assert!(line(&rt).is_some(), "and is back once it ends");
}

#[test]
fn a_version_already_downloaded_is_what_is_said() {
    let mut rt = window(|| Some(release()));
    answered(&mut rt);
    rt.update(|s, _| {
        s.settings_panel.update = AppUpdateState {
            phase: AppUpdatePhase::Ready,
            available_version: Some("0.407.0".into()),
            ..AppUpdateState::default()
        };
    });
    draw(&mut rt);
    assert!(line(&rt).unwrap().starts_with("Locust 0.407.0 is downloaded and ready."));
    assert!(rt.find("update-banner-download").is_none());
}

/// App.tsx:912-923, by the clock it is given: at launch, then six hours after, and a failed read takes the line away.
#[test]
fn asks_at_launch_and_every_six_hours() {
    let app: String = APP.split_whitespace().collect();
    assert!(app.contains("6*60*60*1000") || app.contains("6*60*60_000") || app.contains("6*3_600_000"), "Electron's six hours");
    assert_eq!(ASK_EVERY, Duration::from_secs(21_600));
    let asks = Arc::new(AtomicUsize::new(0));
    let count = asks.clone();
    let mut by_hand = ByHand::default();
    let mut tx = Tx::default();
    let start = Instant::now();
    assert!(!by_hand.poll(start, &mut tx), "a copy that never started one asks nothing");
    by_hand.start(None, move || (count.fetch_add(1, Ordering::SeqCst) == 0).then(release));
    let settle = |by_hand: &ByHand| {
        let until = Instant::now() + Duration::from_secs(10);
        while by_hand.asking.is_pending() {
            assert!(Instant::now() < until, "the ask never came back");
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    assert!(!by_hand.poll(start, &mut tx));
    settle(&by_hand);
    assert!(by_hand.poll(start, &mut tx), "the answer changes what is said");
    assert_eq!(by_hand.release, Some(release()));
    by_hand.poll(start + ASK_EVERY - Duration::from_secs(1), &mut tx);
    settle(&by_hand);
    assert_eq!(asks.load(Ordering::SeqCst), 1, "not before six hours");
    by_hand.poll(start + ASK_EVERY, &mut tx);
    settle(&by_hand);
    assert_eq!(asks.load(Ordering::SeqCst), 2);
    assert!(by_hand.poll(start + ASK_EVERY, &mut tx));
    assert_eq!(by_hand.release, None);
}

/// shell.css:439-468, read from the file.
#[test]
fn is_drawn_with_electrons_sizes_and_colours() {
    let rule = |name: &str| {
        let at = SHELL.find(&format!("\n{name} {{")).unwrap_or_else(|| panic!("{name}"));
        SHELL[at..].split('}').next().unwrap().to_owned()
    };
    let banner = rule(".lc-updatebanner");
    for said in ["padding: var(--lc-space-4) var(--lc-space-5)", "var(--lc-border-card)", "var(--lc-radius-card)", "var(--lc-bg-raised)", "var(--lc-text-secondary)"] {
        assert!(banner.contains(said), "{said}: {banner}");
    }
    let press = rule(".lc-updatebanner .lc-button");
    for said in ["var(--lc-lime-border)", "var(--lc-lime-tint)", "var(--lc-lime-text)"] {
        assert!(press.contains(said), "{said}: {press}");
    }
    let mut rt = window(|| Some(release()));
    answered(&mut rt);
    let l = Look::new(true);
    let all = rt.elements();
    let of = |key: &str| all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}"));
    assert_eq!((of("update-banner").fill, of("update-banner").border), (l.c("bg-raised"), l.c("border-card")));
    assert_eq!((of("update-banner-download").fill, of("update-banner-download").border), (l.c("lime-tint"), l.c("lime-border")));
    assert_eq!(of("update-banner-line").text_color, Some(l.c("text-secondary")));
}

/// Only a copy with a feed asks at all, and never a scripted run or a picture. Read from the source: the switch and the
/// feed are the process's own.
#[test]
fn only_a_copy_with_a_feed_starts_asking() {
    let source = include_str!("settings_panel.rs");
    let body = &source[source.find("\nfn build_update_service(").expect("the service")..];
    let body = &body[..body.find("\n}\n").expect("its end")];
    let started = body.find("by_hand.start(").expect("the ask is started");
    let guarded = body.find("if let Some(feed) = feed.clone() {").expect("with a feed only");
    let headless = body.find("if headless { None }").expect("and never headless");
    assert!(headless < guarded && guarded < started, "{body}");
    assert_eq!(source.matches("by_hand.start(").count(), 1);
}
