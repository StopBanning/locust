//! Electron's `pull-request-news-is-said.test.tsx`, case by case with its values and words, on
//! `pull_request_chip.rs`'s `news_banner_view`, `pull_request_ask` and `watch_toggle`, drawn headless.
//! Electron's `is-plain` class and `aria-pressed` are read as what Rust draws for them: the banner's plain fill
//! (transparent, where news to fix is `amber-tint`) and the toggle's "Watching" with its green stroke over the ordinary control fill.
use super::*;
use rune::{Env, Runtime};

struct Harness {
    state: State,
    build: Box<dyn Fn(&State) -> El>,
}
fn view(h: &Harness, _: &mut Cx<Harness>) -> El {
    col().w_full().h_full().child((h.build)(&h.state))
}
fn drawn(build: impl Fn(&State) -> El + 'static) -> Runtime<Harness> {
    let mut rt = Runtime::new(Harness { state: State::default(), build: Box::new(build) }, view, (800.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}
fn words(rt: &Runtime<Harness>) -> String {
    rt.elements().into_iter().flat_map(|n| [n.text, n.label]).flatten().collect::<Vec<_>>().join("\n")
}
fn fill_of(rt: &Runtime<Harness>, key: &str) -> rune::Color {
    rt.elements().into_iter().find(|n| n.key.as_deref() == Some(key)).expect("drawn").fill
}
fn news() -> PullRequestNews {
    PullRequestNews { number: 12, url: "https://github.com/acme/shop/pull/12".into(), said: "1 of 3 checks did not pass".into(), needs_work: true }
}

// case: says what changed and offers the teammate the fix, as words in the box
#[test]
fn says_what_changed_and_offers_the_teammate_the_fix_as_words_in_the_box() {
    let shown = news();
    let rt = drawn(move |_| news_banner_view(&shown, Some("Wren"), None, &Palette::new(true)));
    let said = words(&rt);
    assert!(said.contains("Pull request #12: 1 of 3 checks did not pass."), "{said}");
    assert!(said.contains("Ask Wren to fix it"));
    assert!(said.contains("Open on GitHub"));
    assert_eq!(
        pull_request_ask(&news()),
        "Pull request #12 (https://github.com/acme/shop/pull/12): 1 of 3 checks did not pass. Look at what is wrong, fix it on this branch, and push the fix."
    );
}

// case: offers no fix for news with nothing to fix
#[test]
fn offers_no_fix_for_news_with_nothing_to_fix() {
    let approved = PullRequestNews { said: "It was approved".into(), needs_work: false, ..news() };
    let rt = drawn(move |_| news_banner_view(&approved, Some("Wren"), None, &Palette::new(true)));
    assert!(!words(&rt).contains("to fix it"));
    let look = crate::look::controls::Look::new(true);
    // Electron shell.css:8662–8666 says the is-plain fill is transparent, not raised.
    assert_eq!(fill_of(&rt, "pr-news-banner"), rune::Color::TRANSPARENT);
    let needs = news();
    let to_fix = drawn(move |_| news_banner_view(&needs, Some("Wren"), None, &Palette::new(true)));
    // Preserve the distinction and pin the work fill exactly (Electron shell.css:8214–8218).
    assert_eq!(fill_of(&to_fix, "pr-news-banner"), look.c("amber-tint"));
}

// case: has a Watch toggle that says which it is
#[test]
fn has_a_watch_toggle_that_says_which_it_is() {
    let off = drawn(|_| watch_toggle(false, &Palette::new(true)));
    assert!(words(&off).lines().any(|w| w == "Watch"));
    let on = drawn(|_| watch_toggle(true, &Palette::new(true)));
    assert!(words(&on).lines().any(|w| w == "Watching"));
    let look = crate::look::controls::Look::new(true);
    // Electron shell.css:686–699,8229–8232: is-on changes the border and ink, never the control fill.
    assert_eq!(fill_of(&on, "pr-watch-toggle"), look.c("bg-control"));
    let elements = on.elements();
    let button = elements.iter().find(|e| e.key.as_deref() == Some("pr-watch-toggle")).unwrap();
    assert_eq!(button.border, look.c("green-border"));
    assert!(elements.iter().any(|e| e.text.as_deref() == Some("Watching")
        && e.text_color == Some(look.c("green-text"))));
    assert_ne!(fill_of(&off, "pr-watch-toggle"), look.c("lime-tint"));
}

// Unlike the two markup cases above, these presses run the banner mounted by the app.
// State changes between pointer-down and pointer-up without giving Rune another frame.
fn mounted(item: PullRequestNews, width: f32) -> Runtime<State> {
    let mut s = State::default();
    s.pr.news = Some(item);
    s.pr.record_opened_urls = true;
    s.teammates.push(Teammate {
        id: "wren".into(),
        name: "Wren".into(),
        role: String::new(),
        runtime: None,
        model: None,
        account: None,
        busy: false,
        runs_in: String::new(),
        folder: None,
    });
    s.conversations.insert("wren".into(), Conversation { conversation_id: Some("one".into()), ..Default::default() });
    let mut rt = Runtime::new(s, |s, _| {
        col().w_full().h_full().children(news_banner(s, &Palette::new(true)))
    }, (width, 240.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("not drawn: {key}"))
}

fn press_after(rt: &mut Runtime<State>, key: &str, change: impl FnOnce(&mut State)) {
    let [left, top, w, h] = element(rt, key).rect;
    let (x, y) = (left + w / 2.0, top + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    change(&mut rt.state);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

#[test]
fn the_news_is_centred_and_announced_as_polite_status() {
    // No Electron case measures this. PullRequestNewsBanner.tsx:24; shell.css:8208–8227,8640–8651,11272–11287
    // and tokens.css:545,574–584,679, at 3f8b2e0b2.
    let rt = mounted(news(), 1600.0);
    let banner = element(&rt, "pr-news-banner");
    let said = element(&rt, "pr-news-said");
    let ask = element(&rt, "pr-news-ask");
    let open = element(&rt, "pr-news-open");
    let dismiss = element(&rt, "pr-news-dismiss");
    assert_eq!(banner.role, "status");
    assert!(rt.accessibility_json().to_string().contains("\"live-polite\""));
    assert_eq!((banner.rect[0], banner.rect[2]), (380.0, 840.0));
    assert_eq!(banner.radius, 8.0);
    assert_eq!(banner.border_width, 1.0);
    assert_eq!(banner.fill, crate::look::tokens(true).color("amber-tint"));
    assert_eq!(banner.border, crate::look::tokens(true).color("amber-border"));
    assert_eq!(said.text_color, Some(crate::look::tokens(true).color("amber-text")));
    assert_eq!(said.rect[0] - banner.rect[0], 13.0); // 12 padding plus border.
    assert_eq!(open.rect[0] - (ask.rect[0] + ask.rect[2]), 4.0);
    assert_eq!(dismiss.rect[0] - (open.rect[0] + open.rect[2]), 4.0);
    assert_eq!(dismiss.rect[3], 32.0);
    assert_eq!(open.rect[1], dismiss.rect[1]);
    assert_eq!(banner.rect[3], 50.0);

    let approved = PullRequestNews { needs_work: false, ..news() };
    let plain = mounted(approved, 800.0);
    assert_eq!(element(&plain, "pr-news-banner").border, crate::look::tokens(true).color("border-card"));
    assert_eq!(element(&plain, "pr-news-said").text_color, Some(crate::look::tokens(true).color("text-muted")));
    assert_eq!(dismiss.fill, rune::Color::TRANSPARENT);
    assert_eq!(dismiss.border, crate::look::tokens(true).color("border-strong"));
}

#[test]
fn opening_news_uses_the_shown_github_link_not_a_replacement() {
    // PullRequestNewsBanner.tsx:34–35: the displayed URL is the one opened.
    let mut rt = mounted(news(), 800.0);
    press_after(&mut rt, "pr-news-open", |s| {
        s.pr.news.as_mut().unwrap().url = "https://github.com/acme/shop/pull/13".into();
    });
    assert!(rt.state.pr.opened_urls.is_empty(), "a stale Open must not go to either request");

    let mut rt = mounted(news(), 800.0);
    press_after(&mut rt, "pr-news-open", |_| {});
    assert_eq!(rt.state.pr.opened_urls, vec!["https://github.com/acme/shop/pull/12"]);
    assert_eq!(rt.state.pr.news.as_ref(), Some(&news()));
}

#[test]
fn ask_fills_the_box_without_sending_or_touching_a_switched_conversation() {
    // PullRequestNewsBanner.tsx:30–32,45–47 and App.tsx:10822–10825 put words into the draft.
    let mut rt = mounted(news(), 800.0);
    press_after(&mut rt, "pr-news-ask", |s| {
        s.conversations.get_mut("wren").unwrap().conversation_id = Some("two".into());
        s.draft.replace_text("A new conversation's words");
    });
    assert_eq!(rt.state.draft.text, "A new conversation's words");

    let mut rt = mounted(news(), 800.0);
    press_after(&mut rt, "pr-news-ask", |s| {
        s.pr.news.as_mut().unwrap().needs_work = false;
        s.draft.replace_text("Keep my draft");
    });
    assert_eq!(rt.state.draft.text, "Keep my draft");

    let mut rt = mounted(news(), 800.0);
    press_after(&mut rt, "pr-news-ask", |_| {});
    assert_eq!(
        rt.state.draft.text,
        "Pull request #12 (https://github.com/acme/shop/pull/12): 1 of 3 checks did not pass. Look at what is wrong, fix it on this branch, and push the fix."
    );
    assert!(rt.state.draft.focused);
    assert!(rt.state.flight.is_none());
    assert!(rt.state.pr.opened_urls.is_empty());
}

#[test]
fn dismiss_clears_the_shown_news_but_never_an_update_arriving_under_an_old_press() {
    // PullRequestNewsBanner.tsx:37–39 and App.tsx:10827: dismiss the shown news.
    let mut rt = mounted(news(), 800.0);
    press_after(&mut rt, "pr-news-dismiss", |s| {
        s.pr.news.as_mut().unwrap().said = "A new result".into();
    });
    assert_eq!(rt.state.pr.news.as_ref().unwrap().said, "A new result");

    let mut rt = mounted(news(), 800.0);
    press_after(&mut rt, "pr-news-dismiss", |_| {});
    assert!(rt.state.pr.news.is_none());
    assert!(rt.state.pr.opened_urls.is_empty());
}

// case: App.tsx:10805–10808 and Composer.tsx:1362–1367 — Ask hands back only the exact words, focuses the draft, and dismisses its news.
#[test]
fn ask_to_fix_replaces_the_draft_clears_only_its_files_and_dismisses_the_banner() {
    let mut rt = mounted(news(), 800.0);
    rt.update(|s, _| {
        s.draft.replace_text("Unrelated words");
        s.draft.focused = false;
        s.attached = vec!["/work/existing.pdf".to_owned()];
    });
    rt.frame(0.016);
    press_after(&mut rt, "pr-news-ask", |_| {});
    assert_eq!(rt.state.draft.text, "Pull request #12 (https://github.com/acme/shop/pull/12): 1 of 3 checks did not pass. Look at what is wrong, fix it on this branch, and push the fix.");
    assert!(rt.state.attached.is_empty(), "the handed-back draft must not send a previously attached file");
    assert!(rt.state.draft.focused, "the focused editor receives the new draft");
    assert!(rt.state.pr.news.is_none(), "the clicked report is dismissed");
    assert!(rt.find("pr-news-banner").is_none());
    assert!(rt.state.flight.is_none());
}

// case: PullRequestNewsBanner.tsx:29–32 and App.tsx:10805–10808 — a refusal or replacement must not consume the person's files.
#[test]
fn a_replaced_pr_news_press_keeps_the_new_draft_and_its_files() {
    let mut rt = mounted(news(), 800.0);
    press_after(&mut rt, "pr-news-ask", |s| {
        s.conversations.get_mut("wren").unwrap().conversation_id = Some("next".into());
        s.draft.replace_text("These are new words");
        s.attached = vec!["/work/keep.pdf".to_owned()];
    });
    assert_eq!(rt.state.draft.text, "These are new words");
    assert_eq!(rt.state.attached, ["/work/keep.pdf"]);
    assert_eq!(rt.state.pr.news.as_ref(), Some(&news()));
}

#[test]
fn job229_pr_news_uses_the_real_watch_poll_and_the_finish_burst_only_once() {
    let folder = std::env::temp_dir();
    let folder = folder.canonicalize().unwrap();
    let mut s = Box::new(State::default());
    s.engine = Some(Kind::Native);
    s.pr.watched_loaded = true;
    let shown = Arc::new(Mutex::new(Vec::new()));
    let receipt = shown.clone();
    crate::attention_watch::capture_desktop_test(&mut s, Arc::new(move |title, body, mission| {
        receipt.lock().unwrap().push((title.to_owned(),body.to_owned(),mission.map(str::to_owned)));
    }));
    let (send, receive) = channel();
    s.pr.watch_said = receive;
    s.pr.watch_epochs.insert(news().url, 7);
    s.pr.watch_target.lock().unwrap().folders.insert(news().url, folder);
    s.window_focused = false;
    send.send(WatchSaid::News(6, news())).unwrap(); // obsolete watch must not alert
    poll(&mut s, &mut Tx::default());
    assert!(s.finishes.is_empty());
    send.send(WatchSaid::News(7, news())).unwrap();
    poll(&mut s, &mut Tx::default());
    assert_eq!(s.pr.news.as_ref(), Some(&news()));
    assert!(shown.lock().unwrap().is_empty());
    let due = s.finishes_due.expect("PR news enters the existing finish burst");
    crate::attention_watch::say_finishes(&mut s, due, true, &mut |t,b,m| {
        shown.lock().unwrap().push((t.to_owned(),b.to_owned(),m.map(str::to_owned)));
    });
    assert_eq!(&*shown.lock().unwrap(), &[("Pull request #12".into(),"1 of 3 checks did not pass.".into(),None)]);
    crate::attention_watch::say_finishes(&mut s, due, true, &mut |_,_,_| panic!("same burst told twice"));
    send.send(WatchSaid::News(7, news())).unwrap();
    poll(&mut s, &mut Tx::default());
    s.finishes_due = Some(std::time::Instant::now());
    s.window_focused = true;
    s.engine_presentation_poll = true; // this look has no engine answer; attention still flushes PR news
    crate::attention_watch::poll(&mut s);
    assert_eq!(shown.lock().unwrap().len(), 1, "focused window does not receive desktop PR news");
}

#[test]
fn job229_pr_news_asks_for_a_wake_on_the_existing_attention_deadline() {
    let mut rt = Box::new(Runtime::new(State::default(), |_, _| col(), (80.0,80.0), Env::new(true,1.0)));
    rt.frame(0.0);
    assert_eq!(rt.wake_deadline(), None);
    rt.update(|s, tx| {
        crate::attention_watch::pull_request_news(s, &news());
        crate::attention_watch::wake_finish(s, tx);
    });
    // The transaction asks for the deadline; the next frame schedules it.
    rt.frame(0.0);
    let next = rt.wake_deadline().expect("resting window must wake to say PR news");
    assert!(next > 3.0 && next <= 4.1, "four second finish burst, got {next}");
}
