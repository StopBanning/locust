//! Settings › Connectors › "GitHub" (Electron `GitHubAccount.tsx`, 0.720 to 0.739): the GitHub CLI's own account,
//! signed in from the card with a one-time code, installed or updated with the computer's own package manager. The
//! words and every program call are `locust_core::github_account`; this file draws the card and runs its calls off
//! the window's thread.

use super::*;
use locust_core::github_account::{
    Account, CliVersions, GITHUB_CLI_PAGE, GithubAccount, InstallResult, RealGh, SignInCode, SignInResult, account_line, cli_is_behind,
};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}};

/// GitHub's mark, drawn as Electron's `GitHubMark` draws it.
pub(super) static GITHUB_MARK: rune::Icon = rune::Icon {
    name: "github-mark",
    view: 16.0,
    body: r#"<path fill="currentColor" d="M8 0c4.42 0 8 3.58 8 8a8.013 8.013 0 0 1-5.45 7.59c-.4.08-.55-.17-.55-.38 0-.27.01-1.13.01-2.2 0-.75-.25-1.23-.54-1.48 1.78-.2 3.65-.88 3.65-3.95 0-.88-.31-1.59-.82-2.15.08-.2.36-1.02-.08-2.12 0 0-.67-.22-2.2.82-.64-.18-1.32-.27-2-.27-.68 0-1.36.09-2 .27-1.53-1.03-2.2-.82-2.2-.82-.44 1.1-.16 1.92-.08 2.12-.51.56-.82 1.28-.82 2.15 0 3.06 1.86 3.75 3.64 3.95-.23.2-.44.55-.51 1.07-.46.21-1.61.55-2.33-.66-.15-.24-.6-.83-1.23-.82-.67.01-.27.38.01.53.34.19.73.9.82 1.13.16.45.68 1.31 2.69.94 0 .67.01 1.3.01 1.49 0 .21-.15.45-.55.38A7.995 7.995 0 0 1 0 8c0-4.42 3.58-8 8-8Z"/>"#,
};

#[derive(Default)]
pub(super) struct Card {
    pub account: Option<GithubAccount>,
    pub versions: Option<CliVersions>,
    pub signing_in: bool,
    pub code: Option<SignInCode>,
    /// The code belongs to the same card as the submitted sign-in, not another open window.
    code_inbox: Arc<Mutex<Option<SignInCode>>>,
    /// Stop, for this one sign-in: it may still be waiting behind a read of the account when it is pressed.
    stop: Arc<AtomicBool>,
    pub copied: bool,
    pub said: Option<String>,
    pub installing: bool,
    pub updating: bool,
    /// Pages the card opened, kept instead of opened while `record_opened` is on (tests).
    pub record_opened: bool,
    pub opened: Vec<String>,
    #[cfg(test)]
    test_account: Option<Arc<Account>>,
    #[cfg(test)]
    test_open_refused: bool,
}

pub(super) enum Answer {
    Read(GithubAccount, CliVersions),
    SignedIn(SignInResult),
    Installed(InstallResult),
    ActionFailed(&'static str),
}

static ACCOUNT: Mutex<Option<Arc<Account>>> = Mutex::new(None);

fn account(_s: &State) -> Arc<Account> {
    #[cfg(test)]
    if let Some(account) = &_s.github.test_account { return account.clone(); }
    ACCOUNT.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(|| Arc::new(Account::new(Arc::new(RealGh)))).clone()
}

/// Tests never run the real gh: without a fake of their own, the card asks nothing.
fn may_ask(_s: &State) -> bool {
    #[cfg(test)]
    if _s.github.test_account.is_some() { return true; }
    !cfg!(test) || ACCOUNT.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// Tests answer for gh, brew and winget themselves.
#[cfg(test)]
pub(super) fn use_gh(gh: Arc<dyn locust_core::github_account::Gh>) {
    *ACCOUNT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(Account::new(gh)));
}

/// Ask the GitHub CLI who is signed in, and which version it is, off the window's thread.
pub(super) fn request(s: &mut State) {
    if s.github_job.is_pending() || !may_ask(s) {
        return;
    }
    let account = account(s);
    s.github_job.request(account, |account| {
        // GitHubAccount.tsx:47–53 asks for versions only if it found gh, and keeps the account
        // even when the version request cannot answer.
        let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| account.read()))
            .unwrap_or_else(|_| GithubAccount::Unknown {
                message: "The GitHub CLI could not be asked. Nothing was changed; Check again asks it once more.".into()
            });
        let versions = if read == GithubAccount::NoCli { CliVersions::default() } else {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| account.versions())).unwrap_or_default()
        };
        Answer::Read(read, versions)
    });
}

pub(super) fn poll(s: &mut State) -> bool {
    let mut changed = false;
    if s.github.signing_in && s.github.code.is_none() {
        let code = s.github.code_inbox.lock().unwrap_or_else(|e| e.into_inner()).take();
        if code.is_some() {
            s.github.code = code;
            changed = true;
        }
    }
    if let Some(answer) = s.github_job.take() {
        changed = true;
        let card = &mut s.github;
        match answer {
            Answer::Read(account, versions) => {
                card.account = Some(account);
                card.versions = Some(versions);
            }
            Answer::SignedIn(result) => {
                card.signing_in = false;
                card.code = None;
                card.copied = false;
                match result {
                    SignInResult::Ok(account) => {
                        card.said = None;
                        card.account = Some(account);
                    }
                    SignInResult::Refused(message) => card.said = Some(message),
                }
            }
            Answer::ActionFailed(words) => {
                card.signing_in = false;
                card.installing = false;
                card.updating = false;
                card.code = None;
                card.copied = false;
                card.said = Some(words.to_owned());
            }
            Answer::Installed(result) => {
                card.installing = false;
                card.updating = false;
                match result {
                    InstallResult::Ok(account) => {
                        card.said = None;
                        card.account = Some(account);
                        card.versions = None;
                        request(s);
                    }
                    InstallResult::Refused { message, .. } => card.said = Some(message),
                }
            }
        }
    }
    changed
}

fn github_action(failed: &'static str, work: impl FnOnce() -> Answer) -> Answer {
    // A host task that cannot answer must still land a receipt. Latest itself settles a panicked
    // task silently; the real UI needs one final answer to clear the busy controls.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or(Answer::ActionFailed(failed))
}

fn needs_sign_in(card: &Card) -> bool {
    matches!(card.account, Some(GithubAccount::SignedOut | GithubAccount::Expired { .. }))
}

fn sign_in(s: &mut State) {
    if !needs_sign_in(&s.github) || s.github_job.is_pending() || s.github.signing_in || s.github.installing || s.github.updating {
        return;
    }
    let code_inbox = Arc::new(Mutex::new(None));
    s.github.code_inbox = code_inbox.clone();
    let stop = Arc::new(AtomicBool::new(false));
    s.github.stop = stop.clone();
    s.github.signing_in = true;
    s.github.code = None;
    s.github.copied = false;
    s.github.said = None;
    let account = account(s);
    // The code comes long before the answer, so it wakes the window itself.
    let wake = s.send_waker.clone();
    s.github_job.request((account, code_inbox, stop, wake), |(account, code_inbox, stop, wake)| {
        github_action("The sign-in could not be started. Nothing was signed in or changed.", || {
            Answer::SignedIn(account.sign_in_unless(&stop, |code| {
                *code_inbox.lock().unwrap_or_else(|e| e.into_inner()) = Some(code);
                if let Some(wake) = &wake { wake(); }
            }))
        })
    });
}

fn install(s: &mut State, update: bool) {
    if update {
        s.github.updating = true;
    } else {
        s.github.installing = true;
    }
    s.github.said = None;
    let account = account(s);
    s.github_job.request((account, update), |(account, update)| {
        let failed = if update {
            "The update could not be started. Nothing was changed."
        } else {
            "The install could not be started. Nothing was installed."
        };
        github_action(failed, || Answer::Installed(if update { account.update() } else { account.install() }))
    });
}

/// Open one of GitHub's own pages in the person's browser: only github.com and cli.github.com.
fn open(s: &mut State, url: &str) {
    if !(url.starts_with("https://github.com/") || url == GITHUB_CLI_PAGE) {
        return;
    }
    #[cfg(test)]
    if s.github.test_open_refused {
        open_browser(s, Err(std::io::ErrorKind::NotFound.into()));
        return;
    }
    if s.github.record_opened || cfg!(test) {
        s.github.opened.push(url.to_owned());
        return;
    }
    let visit = s.page_visit;
    crate::desktop_open_ui::external(s, url.to_owned(), move |s, result| {
        if s.page_visit == visit { open_browser(s, result.map_err(std::io::Error::other)); }
    });
}

// GitHubAccount.tsx:113–120: report a browser launch refusal without changing the account.
fn open_browser(s: &mut State, opened: std::io::Result<()>) {
    if opened.is_err() {
        s.github.said = Some("Your browser could not be opened. Nothing on this machine changed.".to_owned());
    }
}

fn button(l: &crate::look::controls::Look, label: &str, key: &str, primary: bool, icon: bool) -> El {
    // shell.css:686–712 (ordinary button), :11317–11335 (primary button).
    let e = if primary {
        if icon {
            row().h(32.0).px(l.t.px("space-6")).gap(6.0).center_y()
                .radius(l.t.px("radius-button")).fill(l.c("primary-bg"))
                .child(crate::look::controls::glyph(l, &GITHUB_MARK, 14.0, Some(l.c("primary-fg"))))
                .child(text(label.to_owned()).font(rune::TextStyle { weight: 600.0, ..l.ty.control }).color(l.c("primary-fg")))
                .hover(l.c("primary-bg-hover")).press_scale(crate::look::motion::SEGMENT_PRESS_SCALE)
                .role("button").label(label.to_owned()).focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring"))
        } else {
            crate::look::controls::primary_button(l, label, false)
        }
    } else {
        crate::look::controls::button(l, label, crate::look::controls::Tone::Neutral, false)
    };
    let e = if primary { e.border(1.0, rune::Color::TRANSPARENT) } else { e };
    let hover = crate::look::press::ease(crate::look::motion::CONTROL_HOVER_SECONDS);
    let e = e.border_layout().hover_motion(hover, hover).cursor(rune::Cursor::Pointer);
    // Both primary variants use the same CSS transform transition
    // (GitHubAccount.tsx:189–204,243–254; shell.css:11317–11335).
    // An ordinary button transitions only its background and border (shell.css:686–712).
    let press = if primary {
        crate::look::press::ease(crate::look::motion::PRESS_RELEASE_SECONDS)
    } else {
        rune::Curve::Instant
    };
    e.press_transition(press, press).key(key.to_owned())
}

fn rule(l: &crate::look::controls::Look, key: &str) -> El {
    el().w_full().h(1.0).fill(l.c("border-hairline")).key(key.to_owned()).a11y_hidden()
}

fn code_block(l: &crate::look::controls::Look, children: El) -> El {
    // shell.css:8446–8457: a rule, then 8px of inset before the note, which takes its own row.
    col().w_full().gap(l.t.px("space-4")).key("github-code-block")
        .child(rule(l, "github-code-rule"))
        .child(children)
}

pub(super) fn section(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let card = &s.github;
    let signed_in = matches!(card.account, Some(GithubAccount::SignedIn { .. }));
    let busy = card.signing_in || card.installing || card.updating;
    let name = match &card.account {
        Some(GithubAccount::SignedIn { login, .. }) => login.clone(),
        _ => "GitHub".to_owned(),
    };
    let line = if card.signing_in {
        "Waiting for GitHub to say yes.".to_owned()
    } else if card.installing {
        "Installing the GitHub CLI. Your computer may ask you to allow it.".to_owned()
    } else if card.updating {
        "Updating the GitHub CLI. Your computer may ask you to allow it.".to_owned()
    } else {
        card.account.as_ref().map(|account| {
            if locust_core::github_account::status_check_unconfirmed(account) {
                "GitHub could not be reached to confirm your sign-in. Check again.".into()
            } else { account_line(account) }
        }).unwrap_or_else(|| "Asking the GitHub CLI.".to_owned())
    };
    // shell.css:8433–8438: the actions stay at the end, wrapping at the smaller pane widths.
    let mut actions = row().gap(l.t.px("space-2")).center_y().flex_wrap().justify_end().shrink().min_w(0.0).key("github-actions");
    if !busy && card.account == Some(GithubAccount::NoCli) {
        actions = actions
            .child(button(&l, "Install the GitHub CLI", "github-install", true, false).on_press(|s: &mut State| install(s, false)))
            .child(button(&l, "Get it from GitHub", "github-get-it", false, false).on_press(|s: &mut State| open(s, GITHUB_CLI_PAGE)));
    }
    if !busy && needs_sign_in(card) {
        actions = actions.child(button(&l, "Sign in with GitHub", "github-sign-in", true, true).on_press(sign_in));
    }
    if !busy && let Some(GithubAccount::SignedIn { login, .. }) = &card.account {
        let page = format!("https://github.com/{login}");
        actions = actions.child(button(&l, "Open on GitHub", "github-open", false, false).on_press(move |s: &mut State| open(s, &page)));
    }
    if !busy && card.account.is_some() {
        actions = actions.child(button(&l, "Check again", "github-check-again", false, false).on_press(|s: &mut State| {
            if !s.github_job.is_pending() && may_ask(s) {
                s.github.account = None;
                s.github.versions = None;
                s.github.said = None;
                request(s)
            }
        }));
    }
    if card.signing_in {
        actions = actions.child(button(&l, "Stop", "github-stop", false, false).on_press(|s: &mut State| {
            s.github.stop.store(true, Ordering::SeqCst);
            account(s).cancel()
        }));
    }
    let body_font = rune::TextStyle {
        weight: 600.0, ..type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING)
    };
    let head = row().w_full().gap(l.t.px("space-4")).center_y().key("github-head")
        .child(crate::look::controls::glyph(&l, &GITHUB_MARK, 20.0, Some(l.c(if signed_in { "text-primary" } else { "text-secondary" }))).key("github-mark"))
        .child(col().gap(2.0).grow(1.0).shrink().min_w(0.0).key("github-who")
            // shell.css:8419–8431: a one-line semibold name, with the quieter state beneath it.
            .child(text(name).font(body_font).color(l.c("text-primary")).truncate().key("github-name"))
            .child(text(line).font(type_::BODY).color(l.c("text-muted")).wrap().key("github-line")))
        .child(actions);
    // shell.css:8385–8392,13234–13241: the pane overrides the box; only its top and bottom rules remain.
    let mut body = col().w_full().gap(l.t.px("space-4")).py(12.0).key("github-body").child(head);
    let behind = card.account.as_ref().is_some_and(|a| *a != GithubAccount::NoCli) && cli_is_behind(card.versions.as_ref());
    if behind && !busy && let Some(CliVersions { installed: Some(installed), latest: Some(latest) }) = &card.versions {
        body = body.child(code_block(&l, row().w_full().flex_wrap().center_y().gap(l.t.px("space-4"))
            .child(crate::settings_panel::components::setting_lede(&l, "github-update-note",
                format!("GitHub CLI {latest} is out. This computer has {installed}.")).w_full())
            .child(button(&l, "Update the GitHub CLI", "github-update", false, false).self_start().on_press(|s: &mut State| install(s, true)))));
    }
    if card.signing_in {
        let signing = match &card.code {
            None => crate::settings_panel::components::setting_lede(&l, "github-wait-note", "Asking GitHub for a code."),
            Some(code) => {
                let (shown, url) = (code.code.clone(), code.url.clone());
                let size = type_::GITHUB_PAIRING_CODE_PX;
                // shell.css:8459–8464, tokens.css:498: the code is regular, spaced mono and selectable as a unit.
                let digits = rune::TextStyle { size, ..type_::BODY }.mono().lh(size * type_::LEADING).tracking(0.12 * size);
                // CSS gives the note a 100% basis but caps it at 58ch in Settings. At a wide
                // pane the code fits in what remains; the primary button wraps to the next line.
                row().w_full().flex_wrap().center_y().gap(l.t.px("space-4"))
                    .child(crate::settings_panel::components::setting_lede(&l, "github-wait-note",
                        "Enter this code on GitHub’s page, then come back. It lasts fifteen minutes.").w_full())
                    .child(text(code.code.clone()).font(digits).color(l.c("text-primary")).key("github-code")
                        .selectable(true).on_press_tx(|_: &mut State, tx| tx.select_all_text("github-code")))
                    .child(button(&l, if card.copied { "Copied. Open GitHub again" } else { "Copy code and open GitHub" },
                        "github-copy-code", true, false).on_press_tx(move |s: &mut State, tx| {
                        if s.github.signing_in && s.github.code.as_ref().is_some_and(|c| c.code == shown && c.url == url) {
                            let expected = shown.clone();
                            let page = url.clone();
                            tx.copy_with_status(shown.clone(), move |s: &mut State, ok, _| {
                                if !s.github.signing_in || !s.github.code.as_ref().is_some_and(|c| c.code == expected && c.url == page) { return; }
                                s.github.copied = ok;
                                if !ok { s.github.said = Some("The code could not be copied. Select it and copy it yourself.".into()); }
                            });
                            open(s, &url);
                        }
                    }))
            }
        };
        body = body.child(code_block(&l, signing).live_region(rune::LiveRegion::Polite));
    }
    if let Some(said) = &card.said {
        body = body.child(text(said.clone()).font(type_::BODY).color(l.c("amber-text")).wrap().key("github-said"));
    }
    col().w_full().key("github-card").child(rule(&l, "github-card-top")).child(body).child(rule(&l, "github-card-bottom"))
}

#[cfg(test)]
mod tests {
    //! your-github-shows-on-connectors.test.tsx: the card in each state, drawn headless.
    use super::*;

    fn shown(card: Card) -> String {
        let mut s = State::default();
        s.github = card;
        let mut rt = rune::Runtime::new(s, move |s: &State, _cx: &mut rune::Cx<State>| section(s, &Palette::new(true)), (900.0, 400.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join(" | ")
    }

    fn signed_in() -> GithubAccount {
        GithubAccount::SignedIn { login: "octo-cat".into(), scopes: vec![] }
    }

    // case: your-github-shows-on-connectors.test.tsx:31
    #[test]
    fn wears_githubs_mark_and_names_who_it_is_signed_in_as() {
        let text = shown(Card { account: Some(signed_in()), ..Card::default() });
        assert!(text.contains("octo-cat") && text.contains("Signed in to GitHub.") && text.contains("Open on GitHub"), "{text}");
        assert!(!text.contains("Sign in with GitHub"), "{text}");
        assert_eq!(GITHUB_MARK.view, 16.0);
    }

    // case: your-github-shows-on-connectors.test.tsx:40
    #[test]
    fn offers_a_sign_in_when_nobody_is_signed_in_and_the_cli_when_it_is_missing() {
        assert!(shown(Card { account: Some(GithubAccount::SignedOut), ..Card::default() }).contains("Sign in with GitHub"));
        assert!(shown(Card { account: Some(GithubAccount::Expired { login: Some("octo-cat".into()) }), ..Card::default() }).contains("Sign in with GitHub"));
        let missing = shown(Card { account: Some(GithubAccount::NoCli), ..Card::default() });
        assert!(missing.contains("Install the GitHub CLI") && missing.contains("Get it from GitHub") && !missing.contains("Sign in with GitHub"), "{missing}");
        let installing = shown(Card { account: Some(GithubAccount::NoCli), installing: true, ..Card::default() });
        assert!(installing.contains("Installing the GitHub CLI.") && !installing.contains("Check again"), "{installing}");
        assert!(!installing.split(" | ").any(|t| t == "Install the GitHub CLI"), "{installing}");
        assert!(shown(Card::default()).contains("Asking the GitHub CLI."));
    }

    // case: your-github-shows-on-connectors.test.tsx:55
    #[test]
    fn says_when_github_has_a_newer_github_cli_with_the_update_a_press_away() {
        let v = |i: &str, l: Option<&str>| Some(CliVersions { installed: Some(i.into()), latest: l.map(str::to_owned) });
        let behind = shown(Card { account: Some(signed_in()), versions: v("2.96.0", Some("2.102.0")), ..Card::default() });
        assert!(behind.contains("GitHub CLI 2.102.0 is out. This computer has 2.96.0.") && behind.contains("Update the GitHub CLI"), "{behind}");
        assert!(!shown(Card { account: Some(signed_in()), versions: v("2.102.0", Some("2.102.0")), ..Card::default() }).contains("Update the GitHub CLI"));
        assert!(!shown(Card { account: Some(signed_in()), versions: v("2.96.0", None), ..Card::default() }).contains("is out"));
        let updating = shown(Card { account: Some(signed_in()), versions: v("2.96.0", Some("2.102.0")), updating: true, ..Card::default() });
        assert!(updating.contains("Updating the GitHub CLI.") && !updating.split(" | ").any(|t| t == "Update the GitHub CLI"), "{updating}");
    }

    // case: your-github-shows-on-connectors.test.tsx:67
    #[test]
    fn shows_the_one_time_code_while_the_sign_in_waits_with_a_way_to_stop() {
        let asking = shown(Card { account: Some(GithubAccount::SignedOut), signing_in: true, ..Card::default() });
        assert!(asking.contains("Asking GitHub for a code.") && asking.contains("Stop") && !asking.contains("Sign in with GitHub"), "{asking}");
        let code = Some(SignInCode { code: "AB12-CD34".into(), url: "https://github.com/login/device".into() });
        let waiting = shown(Card { account: Some(GithubAccount::SignedOut), signing_in: true, code: code.clone(), ..Card::default() });
        assert!(waiting.contains("AB12-CD34") && waiting.contains("Copy code and open GitHub"), "{waiting}");
        assert!(shown(Card { account: Some(GithubAccount::SignedOut), signing_in: true, copied: true, code, ..Card::default() }).contains("Copied. Open GitHub again"));
    }

    // case: your-github-shows-on-connectors.test.tsx:80
    #[test]
    fn is_found_by_the_words_a_person_types_for_it() {
        let connectors = crate::settings_pages::SETTINGS_PAGES.iter().find(|p| p.id == crate::settings_pages::SettingsPageId::Connectors).unwrap();
        assert_eq!(connectors.headings[0], "GitHub");
        for word in ["github", "gh", "pull request", "source control"] {
            assert!(crate::settings_pages::matched_headings(connectors, word).contains(&"GitHub"), "{word}");
        }
    }

    #[test]
    fn opens_only_githubs_own_pages() {
        let mut s = State::default();
        open(&mut s, "https://github.com/octo-cat");
        open(&mut s, GITHUB_CLI_PAGE);
        open(&mut s, "https://evil.example/login/device");
        assert_eq!(s.github.opened, vec!["https://github.com/octo-cat".to_owned(), GITHUB_CLI_PAGE.to_owned()]);
    }
}

#[cfg(test)]
mod parity_geometry {
    use super::*;
    use rune::{ElementInfo, Env, Runtime};

    // Prepare the real component's text system before asking it to lay anything out.
    fn draw(card: Card, dark: bool, width: f32) -> Runtime<State> {
        let mut s = State::default();
        s.github = card;
        let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        let mut rt = Runtime::with_text(s, |s, cx| section(s, &Palette::new(cx.system_dark())),
            (width, 500.0), Env::new(dark, 1.0), fonts);
        rt.frame(0.0);
        rt
    }

    fn node(rt: &Runtime<State>, key: &str) -> ElementInfo {
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("{key} must be present"))
    }

    fn press(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} must take its press"));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
    }

    fn end(rect: [f32; 4], axis: usize) -> f32 { rect[axis] + rect[axis + 2] }

    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

    // case: shell.css:13235–13241,8385–8392 — no card fill or side borders, only two rules and 12px block inset.
    #[test]
    fn the_settings_github_surface_has_two_rules_not_a_card() {
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        assert!(CSS.contains(".lc-settings__pane .lc-github {\n  padding: 12px 0;"));
        for dark in [true, false] {
            let rt = draw(Card::default(), dark, 590.0);
            let l = crate::look::controls::Look::new(dark);
            let card = node(&rt, "github-card");
            let top = node(&rt, "github-card-top");
            let bottom = node(&rt, "github-card-bottom");
            let head = node(&rt, "github-head");
            assert_eq!((card.radius, card.border_width, card.fill.a), (0.0, 0.0, 0.0));
            for rule in [&top, &bottom] {
                assert_eq!((rule.rect[0], rule.rect[2], rule.rect[3], rule.fill),
                    (card.rect[0], card.rect[2], 1.0, l.c("border-hairline")));
            }
            assert_eq!([head.rect[0] - card.rect[0], head.rect[1] - end(top.rect, 1), bottom.rect[1] - end(head.rect, 1)],
                [0.0, 12.0, 12.0]);
        }
    }

    // case: shell.css:8419–8426 — the user's name is semibold at the body size, elided on one line.
    #[test]
    fn the_github_name_keeps_the_body_size_and_one_line_for_a_long_login() {
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        let login = "github-login-".repeat(8);
        for dark in [true, false] {
            let rt = draw(Card { account: Some(GithubAccount::SignedIn { login: login.clone(), scopes: vec![] }), ..Card::default() },
                dark, 360.0);
            let name = node(&rt, "github-name");
            let who = node(&rt, "github-who");
            assert!((name.rect[3] - 13.5 * 1.55).abs() < 0.05, "one line at the body size: {name:?}");
            assert!(end(name.rect, 0) <= end(who.rect, 0) + 0.05, "the long title stays in its column");
            let style = rune::TextStyle { size: 13.5, weight: 600.0, ..type_::BODY };
            assert!(rune::text::advance(&login, style) > name.rect[2], "the fixture needs an ellipsis");
        }
    }

    // case: shell.css:8428–8431 — the line below the login is muted instead of secondary.
    #[test]
    fn github_keeps_its_sign_in_state_quiet() {
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        for dark in [true, false] {
            let rt = draw(Card { account: Some(GithubAccount::SignedOut), ..Card::default() }, dark, 590.0);
            let line = node(&rt, "github-line");
            assert_eq!(line.text_color, Some(crate::look::controls::Look::new(dark).c("text-muted")));
            // The unconnected-state explanation spans two lines at this width.
            assert!((line.rect[3] - 2.0 * 13.0 * 1.55).abs() < 0.05, "{line:?}");
        }
    }

    // case: GitHubAccount.tsx:172–176, shell.css:8394–8409 — the 20px mark stands 8px before the identity.
    #[test]
    fn the_mark_leaves_space_4_before_the_name_in_both_account_states() {
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        for dark in [true, false] {
            for account in [GithubAccount::SignedOut, GithubAccount::SignedIn { login: "octo-cat".into(), scopes: vec![] }] {
                let rt = draw(Card { account: Some(account), ..Card::default() }, dark, 590.0);
                let mark = node(&rt, "github-mark");
                let who = node(&rt, "github-who");
                assert_eq!([mark.rect[2], mark.rect[3], who.rect[0] - end(mark.rect, 0)], [20.0, 20.0, 8.0]);
            }
        }
    }

    // case: shell.css:686–715,11317–11335 — normal and primary controls, including mid-hover and rest.
    #[test]
    fn github_controls_take_the_right_primary_and_neutral_looks_and_settle() {
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        for dark in [true, false] {
            let mut rt = draw(Card { account: Some(GithubAccount::SignedOut), ..Card::default() }, dark, 590.0);
            let l = crate::look::controls::Look::new(dark);
            let primary = node(&rt, "github-sign-in"); let neutral = node(&rt, "github-check-again");
            assert_eq!((primary.rect[3], primary.radius, primary.fill), (32.0, l.t.px("radius-button"), l.c("primary-bg")));
            assert_eq!((neutral.rect[3], neutral.radius, neutral.fill, neutral.border),
                (30.0, l.t.px("radius-control"), l.c("bg-control"), l.c("border-control")));
            let (x, y) = rt.find("github-sign-in").unwrap();
            assert!(!rt.frame(0.0), "rest before hover");
            rt.pointer_move(x, y);
            rt.frame(0.0);
            assert!(rt.frame(0.04), "primary hover asks for its intermediate frame");
            let amount = node(&rt, "github-sign-in").hover;
            assert!((0.0..1.0).contains(&amount) && amount > 0.0, "hover interpolation: {amount}");
            rt.frame(0.15);
            assert_eq!(node(&rt, "github-sign-in").hover, 1.0);
            assert!(!rt.frame(0.0), "hover at rest");
            check_primary_press_curve(&mut rt, "github-sign-in");
            assert!(!rt.frame(0.0), "no frame once the press and hover settle");
        }
    }

    fn check_primary_press_curve(rt: &mut Runtime<State>, key: &str) {
        fn declaration<'a>(source: &'a str, selector: &str, property: &str) -> &'a str {
            source.split_once(selector).unwrap().1.split_once('{').unwrap().1.split_once('}').unwrap().0
                .split(';').map(str::trim).find_map(|rule| {
                    let (name, value) = rule.split_once(':')?;
                    (name == property).then(|| value.trim())
                }).unwrap()
        }
        assert!(declaration(CSS, "\n.lc-primarybutton ", "transition").contains("transform var(--lc-motion-press) var(--lc-ease)"));
        let active: f32 = declaration(CSS, "\n.lc-primarybutton:active:not(:disabled)", "transform")
            .strip_prefix("scale(").unwrap().strip_suffix(')').unwrap().parse().unwrap();
        let duration: f64 = crate::look::tokens(true).raw("motion-press").trim().strip_suffix("ms").unwrap().parse::<f64>().unwrap() / 1000.0;
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_move(x, y);
        rt.frame(duration * 2.0);
        rt.pointer_down(x, y);
        rt.frame(0.0);
        assert_eq!(node(rt, key).scale, 1.0, "pointer-down starts from the resting scale");
        rt.frame(duration / 2.0);
        let halfway = node(rt, key).scale;
        assert!(halfway > active && halfway < 1.0, "the held button is part-way through the authored CSS motion: {halfway}");
        rt.frame(duration);
        assert!((node(rt, key).scale - active).abs() < 0.001, "after the authored duration it reaches the authored scale");
        // Drag off before release so the test never invokes gh or visits a website.
        rt.pointer_move(x + 1000.0, y + 1000.0);
        rt.pointer_up(x + 1000.0, y + 1000.0);
        rt.frame(0.0);
        rt.frame(duration / 2.0);
        let halfway = node(rt, key).scale;
        assert!(halfway > active && halfway < 1.0, "release is interpolated too: {halfway}");
        rt.frame(duration);
        assert_eq!(node(rt, key).scale, 1.0);
    }

    #[test]
    fn the_neutral_github_action_hovers_but_does_not_tween_its_scale() {
        // case: GitHubAccount.tsx:207–219 and shell.css:686–715 — the ordinary
        // Check again button's transition includes background and border, not transform.
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        let css = CSS.split_once("\n.lc-button:active:not(:disabled) {").unwrap().1.split_once('}').unwrap().0;
        let active: f32 = css.split_once("scale(").unwrap().1.split_once(')').unwrap().0.parse().unwrap();
        let key = "github-check-again";
        let mut rt = draw(Card { account: Some(GithubAccount::SignedOut), ..Card::default() }, true, 590.0);
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_move(x, y);
        rt.frame(0.2);
        rt.pointer_down(x, y);
        rt.frame(0.0);
        assert!((node(&rt, key).scale - active).abs() < 0.001);
        rt.pointer_move(x + 1000.0, y + 1000.0);
        rt.pointer_up(x + 1000.0, y + 1000.0);
        rt.frame(0.0);
        assert_eq!(node(&rt, key).scale, 1.0, "transform releases instantly although the hover still fades");
    }

    #[test]
    fn connectors_mounts_the_github_primary_controls_with_their_authored_press_motion() {
        // case: GitHubAccount.tsx:189–204, shell.css:11317–11335 — both primary shapes
        // transition scale on pointer-down and release in the real Connectors settings pane.
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        for dark in [true, false] {
            for (account, key) in [(GithubAccount::SignedOut, "github-sign-in"), (GithubAccount::NoCli, "github-install")] {
                let mut s = State::default();
                crate::pages::show(&mut s, crate::pages::Page::Settings);
                s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Connectors);
                s.appearance = Some(dark);
                s.github.account = Some(account);
                let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
                let mut rt = Runtime::with_text(s, crate::view, (1219.0, 800.0), Env::new(dark, 1.0), fonts);
                for _ in 0..30 {
                    rt.frame(0.016);
                }
                check_primary_press_curve(&mut rt, key);
            }
        }
    }

    #[test]
    fn connectors_presents_the_github_heading_lede_and_help_before_the_account() {
        // case: Screens.tsx:2626–2644,1395–1400 and shell.css:25606–25623,25714–25764.
        const SCREENS: &str = include_str!("../../../desktop/src/renderer/src/components/Screens.tsx");
        let github = SCREENS.split_once(">GitHub</h2>").unwrap().1;
        let lede_words = github.split_once("lc-settings__lede\">").unwrap().1.split_once("</p>").unwrap().0;
        let css = |selector: &str, property: &str| {
            let needle = format!("\n{selector} {{");
            CSS.split_once(&needle).unwrap().1.split_once('}').unwrap().0.lines()
                .filter_map(|line| line.trim().split_once(':'))
                .find_map(|(key, value)| (key == property).then(|| value.trim().trim_end_matches(';')))
                .unwrap()
        };
        let settings = ".lc-settings__pane .lc-settings__section,\n.lc-settings__pane .lc-settings__section--line";
        let px = |selector, key| css(selector, key).trim_end_matches("px").parse::<f32>().unwrap();
        let close = |a: f32, b: f32| assert!((a - b).abs() < 0.1, "{a} vs {b}");
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        for dark in [true, false] {
            let mut s = State::default();
            crate::pages::show(&mut s, crate::pages::Page::Settings);
            s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Connectors);
            s.appearance = Some(dark);
            s.github.account = Some(GithubAccount::SignedOut);
            let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
            let mut rt = Runtime::with_text(s, crate::view, (1219.0, 800.0), Env::new(dark, 1.0), fonts);
            rt.frame(0.2);
            let box_ = node(&rt, "settings-section-github");
            let heading = node(&rt, "settings-github-heading");
            let lede = node(&rt, "settings-github-lede");
            let more = node(&rt, "how-it-works-github");
            let card = node(&rt, "github-card");
            assert_eq!(lede.text.as_deref(), Some(lede_words));
            let inset_css = CSS.split_once("--lc-settings-box-pad: ").unwrap().1;
            let inset: f32 = inset_css.split_once("px;").unwrap().0.parse().unwrap();
            close(heading.rect[0] - box_.rect[0], inset);
            close(heading.rect[1] - box_.rect[1], css(settings, "padding").split_whitespace().next().unwrap().trim_end_matches("px").parse().unwrap());
            assert!(box_.rect[2] <= px(settings, "max-width") + 0.1);
            close(box_.radius, px(settings, "border-radius"));
            close(heading.rect[3], px(".lc-settings__pane .lc-settings__section > .lc-settings__heading:not(.lc-settings__heading--section)", "font-size") * 1.55);
            close(lede.rect[1] - end(heading.rect, 1), 4.0);
            // The inline-flex summary sits on the inherited details line
            // rather than defining its height (shell.css:12435–12452,25761–25764).
            close(card.rect[1] - end(lede.rect, 1), 10.0 + type_::BODY.line_height);
            assert!(more.rect[1] >= end(lede.rect, 1) + 10.0);
            assert!(end(more.rect, 1) <= card.rect[1], "More belongs above the account");
            let l = crate::look::controls::Look::new(dark);
            let box_mix = CSS.split_once("--lc-settings-box: color-mix(in srgb, var(--lc-text-primary) ").unwrap().1;
            let alpha: f32 = box_mix.split_once('%').unwrap().0.parse().unwrap();
            assert_eq!(rt.painted_fill("settings-section-github"), Some(l.c("text-primary").alpha(alpha / 100.0)));
            assert_eq!(lede.text_color, Some(l.c("text-secondary")));
            assert!(rt.elements().into_iter().all(|n| n.key.as_deref() != Some("how-it-works-github-text")));
            let (x, y) = rt.find("how-it-works-github").unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            // Read the settled stack, as Screens.tsx:2630–2642 places the
            // disclosed notes immediately above the row. A single larger
            // frame advances Rune's presented row only one tick.
            for _ in 0..30 {
                rt.frame(0.016);
            }
            let help = node(&rt, "how-it-works-github-text");
            close(end(help.rect, 1), node(&rt, "github-card").rect[1]);
            const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
            let description: f32 = TOKENS.split_once("--lc-text-description: ").unwrap().1.split_once("px;").unwrap().0.parse().unwrap();
            assert_eq!(css("body", "line-height"), "var(--lc-leading-prose)");
            let leading: f32 = TOKENS.split_once("--lc-leading-prose: ").unwrap().1.split_once(';').unwrap().0.parse().unwrap();
            for paragraph in crate::how_it_works::words("github") {
                let words = rt.elements().into_iter().find(|n| n.text.as_deref() == Some(*paragraph)).unwrap();
                let lines = words.rect[3] / (description * leading);
                close(lines, lines.round());
                assert!(lines >= 1.0);
            }
        }
    }

    #[test]
    fn github_settings_keeps_the_inline_summary_baseline_and_only_the_real_scrollbar_lane() {
        // case: Screens.tsx:2626–2644,2697–2714; shell.css:6029–6036,12435–12469,18077–18085,25729–25764.
        const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
        const SCREENS: &str = include_str!("../../../desktop/src/renderer/src/components/Screens.tsx");
        let css = |selector: &str| CSS.split_once(&format!("\n{selector} {{")).unwrap().1.split_once('}').unwrap().0;
        let token = |name: &str| -> f32 {
            TOKENS.split_once(&format!("--lc-{name}: ")).unwrap().1.split_once(';').unwrap().0.trim_end_matches("px").parse().unwrap()
        };
        let px = |value: &str| -> f32 { value.split_once("px;").unwrap().0.parse().unwrap() };
        let lane = px(css("::-webkit-scrollbar").split_once("width: ").unwrap().1);
        let gutter = css(".lc-settings__pane");
        assert!(gutter.contains("overflow-y: auto") && !gutter.contains("scrollbar-gutter"));
        let summary_parent_line = token("text-description") * token("leading-prose");
        let lede_margin = px(css(".lc-settings__pane .lc-settings__section > .lc-settings__lede").split_once("margin: 0 0 ").unwrap().1);
        let add_words = SCREENS.split_once(">Add a connector</h2>").unwrap().1
            .split_once("lc-settings__lede\">").unwrap().1.split_once("</p>").unwrap().0.replace("&rsquo;", "’");
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        for dark in [true, false] {
            for (height, overflowing) in [(800.0, true), (1100.0, false)] {
                let mut s = State::default();
                crate::pages::show(&mut s, crate::pages::Page::Settings);
                s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Connectors);
                s.appearance = Some(dark);
                s.github.account = Some(GithubAccount::SignedOut);
                let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
                let mut rt = Runtime::with_text(s, crate::view, (1219.0, height), Env::new(dark, 1.0), fonts);
                for _ in 0..16 { rt.frame(0.025); }
                let logical_pane = node(&rt, "settings-pane").rect;
                let section = node(&rt, "settings-section-github").rect;
                let pad = end(logical_pane, 0) - end(section, 0);
                let expected = token("space-6") + if overflowing { lane } else { 0.0 };
                assert!((pad - expected).abs() < 0.1, "real pane end inset at {height}: {pad} vs {expected}");
                let lede = node(&rt, "settings-github-lede").rect;
                let card = node(&rt, "github-card").rect;
                let inline = card[1] - end(lede, 1) - lede_margin;
                assert!((inline - summary_parent_line).abs() < 0.12,
                    "the account follows the anonymous line box, not just the inner inline-flex summary: {inline} vs {summary_parent_line}");
                assert_eq!(node(&rt, "settings-add-connector-lede").text.as_deref(), Some(add_words.as_str()));
            }
        }
    }

    // case: GitHubAccount.tsx:189–221; shell.css:8433–8438 — a compact right-aligned, wrapping action group.
    #[test]
    fn github_actions_stay_four_apart_at_the_end_even_when_the_pane_gets_narrow() {
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        for dark in [true, false] {
            let rt = draw(Card { account: Some(GithubAccount::NoCli), ..Card::default() }, dark, 640.0);
            let get = node(&rt, "github-get-it"); let check = node(&rt, "github-check-again");
            assert!((check.rect[0] - end(get.rect, 0) - 4.0).abs() < 0.05);
            assert!((end(check.rect, 0) - end(node(&rt, "github-head").rect, 0)).abs() < 0.05);
            let narrow = draw(Card { account: Some(GithubAccount::NoCli), ..Card::default() }, dark, 340.0);
            let check = node(&narrow, "github-check-again");
            assert!(check.rect[1] > node(&narrow, "github-install").rect[1], "last action wraps");
            assert!((end(check.rect, 0) - end(node(&narrow, "github-head").rect, 0)).abs() < 0.05);
        }
    }

    // case: GitHubAccount.tsx:223–255; shell.css:8446–8457,25731–25736 — flex notes before controls, after a ruled gap.
    #[test]
    fn update_and_sign_in_steps_mount_the_own_line_notes_below_a_rule() {
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        for dark in [true, false] {
            for signing_in in [true, false] {
                let card = Card {
                    account: Some(GithubAccount::SignedOut), signing_in,
                    versions: Some(CliVersions { installed: Some("2.96.0".into()), latest: Some("2.102.0".into()) }),
                    code: signing_in.then(fixture_code),
                    ..Card::default()
                };
                let rt = draw(card, dark, 590.0);
                let l = crate::look::controls::Look::new(dark);
                let line = node(&rt, "github-code-rule");
                let note = node(&rt, if signing_in { "github-wait-note" } else { "github-update-note" });
                let button = node(&rt, if signing_in { "github-copy-code" } else { "github-update" });
                let head = node(&rt, "github-head");
                assert!((line.rect[1] - end(head.rect, 1) - 8.0).abs() < 0.05);
                let row_top = if signing_in {
                    let code = node(&rt, "github-code");
                    assert!((code.rect[0] - end(note.rect, 0) - 8.0).abs() < 0.05,
                        "58ch note leaves room for digits at 590px");
                    assert!(button.rect[1] >= end(code.rect, 1) + 8.0, "primary action wraps after note and digits");
                    code.rect[1]
                } else {
                    assert!(button.rect[1] >= end(note.rect, 1) + 8.0, "update action wraps after the note");
                    note.rect[1]
                };
                assert!((row_top - end(line.rect, 1) - 8.0).abs() < 0.05);
                assert_eq!(line.fill, l.c("border-hairline"));
                assert_eq!(note.text_color, Some(l.c("text-secondary")));
                assert!((note.rect[3] - 12.0 * 1.42).abs() < 0.05);
            }
        }
    }

    fn fixture_code() -> SignInCode {
        SignInCode { code: "AB12-CD34".into(), url: "https://github.com/login/device".into() }
    }

    // case: GitHubAccount.tsx:243–251; shell.css:8459–8464 — spaced mono, whole code selected, and the Copy press.
    #[test]
    fn the_code_has_its_tracking_and_the_copy_press_opens_its_own_page() {
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        for dark in [true, false] {
            let mut rt = draw(Card { signing_in: true, code: Some(fixture_code()), ..Card::default() }, dark, 590.0);
            let clipboard=rune::clipboard::memory();
            rt.use_clipboard(&clipboard);
            let code = node(&rt, "github-code");
            assert_eq!(code.text.as_deref(), Some("AB12-CD34"));
            // The 590px Electron fixture measures 103.6875px; Rune's glyph advances round to
            // a 104px line. Measuring the full box catches removal of the 0.12em spacing.
            assert!((code.rect[2] - 103.6875).abs() < 0.5, "spaced code: {code:?}");
            // A click in the middle still selects the whole code (CSS user-select: all).
            press(&mut rt, "github-code");
            assert_eq!(node(&rt, "github-code").selected.as_deref(), Some("AB12-CD34"));
            press(&mut rt, "github-copy-code");
            // The fake clipboard's own write receipt can arrive in the frame
            // that asked for it or the next one. Keep the original assertion.
            for _ in 0..3 { if rt.state.github.copied {break;} rt.frame(0.0); }
            assert!(rt.state.github.copied);
            assert_eq!(rt.state.github.opened, ["https://github.com/login/device"]);
        }
    }

    #[test]
    fn job256_s8_a_refused_clipboard_write_never_says_the_code_was_copied() {
        let mut rt = Box::new(draw(Card { signing_in: true, code: Some(fixture_code()), ..Card::default() }, true, 590.0));
        let clipboard = rune::clipboard::memory();
        clipboard.set_text("AB12-CD34"); // The old matching contents are not this write's receipt.
        clipboard.fail_writes(Some("made-up clipboard refusal"));
        rt.use_clipboard(&clipboard);
        press(&mut rt, "github-copy-code");
        rt.frame(0.0);
        assert!(!rt.state.github.copied);
        assert_eq!(node(&rt, "github-copy-code").label.as_deref(), Some("Copy code and open GitHub"));
        assert!(node(&rt, "github-said").text.unwrap().contains("could not be copied"));
        assert_eq!(rt.state.github.opened, ["https://github.com/login/device"]);
    }

    struct BrokenHost;

    impl locust_core::github_account::Gh for BrokenHost {
        fn run_gh(&self, _: &[&str]) -> locust_core::github_account::GhAnswer { panic!("test host read fails") }
        fn start_login(&self, _: &[&str]) -> Box<dyn locust_core::github_account::Login> { panic!("test host login fails") }
        fn run_installer(&self, _: &str, _: &[&str]) -> locust_core::github_account::GhAnswer { panic!("test host installer fails") }
        fn exists(&self, _: &str) -> bool { true }
        fn platform(&self) -> &'static str { "darwin" }
    }

    // case: GitHubAccount.tsx:74–78,92–93,109–110 — a rejected request clears busy and shows its own failure.
    #[test]
    fn github_shows_the_failed_operation_not_a_busy_banner_when_its_host_cannot_answer() {
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        for (action, initial, said) in [
            ("github-sign-in", GithubAccount::SignedOut, "The sign-in could not be started. Nothing was signed in or changed."),
            ("github-install", GithubAccount::NoCli, "The install could not be started. Nothing was installed."),
            ("github-update", GithubAccount::SignedOut, "The update could not be started. Nothing was changed."),
        ] {
            let mut rt = draw(Card { account: Some(initial.clone()),
                versions: Some(CliVersions { installed: Some("2.96.0".into()), latest: Some("2.102.0".into()) }),
                test_account: Some(Arc::new(Account::new(Arc::new(BrokenHost)))), ..Card::default() }, true, 590.0);
            let (send, wake) = std::sync::mpsc::channel();
            rt.state.github_job.set_waker(Arc::new(move || { let _ = send.send(()); }));
            press(&mut rt, action);
            wake.recv_timeout(std::time::Duration::from_secs(60))
                .unwrap_or_else(|_| panic!("{action} did not wake the GitHub card with an answer"));
            rt.update(|s, _| assert!(poll(s), "the normal poll reads the answer"));
            rt.frame(0.0);
            let receipt = node(&rt, "github-said");
            assert_eq!(receipt.text.as_deref(), Some(said));
            assert_eq!(rt.state.github.account.as_ref(), Some(&initial));
            assert!(!rt.state.github.signing_in && !rt.state.github.installing && !rt.state.github.updating);
        }
    }

    // case: GitHubAccount.tsx:47–53,211–214 — Check again reads, and a rejected host says nothing changed.
    #[test]
    fn a_failed_github_check_again_says_github_could_not_be_asked() {
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        let mut rt = draw(Card { account: Some(GithubAccount::SignedOut),
            said: Some("The sign-in could not be started. Nothing was signed in or changed.".into()),
            test_account: Some(Arc::new(Account::new(Arc::new(BrokenHost)))), ..Card::default() }, true, 590.0);
        let (send, wake) = std::sync::mpsc::channel();
        rt.state.github_job.set_waker(Arc::new(move || { let _ = send.send(()); }));
        press(&mut rt, "github-check-again");
        assert!(rt.state.github.said.is_none(), "what an earlier sign-in said goes");
        assert_eq!(node(&rt, "github-line").text.as_deref(), Some("Asking the GitHub CLI."));
        wake.recv_timeout(std::time::Duration::from_secs(60))
            .expect("Check again did not wake the GitHub card with a read answer");
        rt.update(|s, _| assert!(poll(s)));
        rt.frame(0.0);
        assert_eq!(node(&rt, "github-line").text.as_deref(),
            Some("The GitHub CLI could not be asked. Nothing was changed; Check again asks it once more."));
    }

    /// A gh that prints its code and then waits for GitHub until it is stopped.
    struct WaitingHost;
    struct WaitingLogin { said: bool, stopped: bool }
    impl locust_core::github_account::Login for WaitingLogin {
        fn next(&mut self, wait: std::time::Duration) -> locust_core::github_account::LoginEvent {
            use locust_core::github_account::{Exit, LoginEvent};
            if self.stopped { return LoginEvent::Ended(Exit::Code(1)); }
            if !self.said {
                self.said = true;
                return LoginEvent::Text("! One-time code (AB12-CD34) copied to clipboard\nOpen this URL to continue in your web browser: https://github.com/login/device\n".into());
            }
            std::thread::sleep(wait.min(std::time::Duration::from_millis(10)));
            LoginEvent::Nothing
        }
        fn stop(&mut self) { self.stopped = true; }
    }
    impl locust_core::github_account::Gh for WaitingHost {
        fn run_gh(&self, _: &[&str]) -> locust_core::github_account::GhAnswer { locust_core::github_account::GhAnswer::code(0, r#"{"hosts":{}}"#) }
        fn start_login(&self, _: &[&str]) -> Box<dyn locust_core::github_account::Login> { Box::new(WaitingLogin { said: false, stopped: false }) }
        fn run_installer(&self, _: &str, _: &[&str]) -> locust_core::github_account::GhAnswer { panic!("no installer runs in this test") }
        fn exists(&self, _: &str) -> bool { true }
        fn platform(&self) -> &'static str { "darwin" }
    }

    #[test]
    fn the_sign_in_code_wakes_the_window_while_the_sign_in_waits() {
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        let mut rt = draw(Card { account: Some(GithubAccount::SignedOut),
            test_account: Some(Arc::new(Account::new(Arc::new(WaitingHost)))), ..Card::default() }, true, 590.0);
        let (send, wake) = std::sync::mpsc::channel();
        rt.state.send_waker = Some(Arc::new(move || { let _ = send.send(()); }));
        press(&mut rt, "github-sign-in");
        wake.recv_timeout(std::time::Duration::from_secs(60)).expect("the code did not wake the window");
        rt.update(|s, _| assert!(poll(s)));
        rt.frame(0.0);
        assert_eq!(node(&rt, "github-code").text.as_deref(), Some("AB12-CD34"));
        assert!(rt.state.github.signing_in, "GitHub has not said yes");
        press(&mut rt, "github-stop");
    }

    // case: GitHubAccount.tsx:113–120,207–209 — the visible receipt for a browser that could not open.
    #[test]
    fn failing_to_open_github_does_not_change_the_account() {
        let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        let signed_in = GithubAccount::SignedIn { login: "octo-cat".into(), scopes: vec![] };
        let mut rt = draw(Card { account: Some(signed_in.clone()), test_open_refused: true, ..Card::default() }, true, 590.0);
        press(&mut rt, "github-open");
        assert_eq!(rt.state.github.account.as_ref(), Some(&signed_in));
        assert!(rt.state.github.opened.is_empty());
        assert_eq!(node(&rt, "github-said").text.as_deref(), Some("Your browser could not be opened. Nothing on this machine changed."));
    }

    #[test]
    fn job253_a_waiting_github_code_wakes_the_card_before_login_ends() {
        use std::sync::mpsc::{self, Receiver, Sender};
        use std::time::Duration;
        use locust_core::github_account::{Exit, Gh, GhAnswer, Login, LoginEvent};
        struct HeldLogin {
            printed: bool,
            waiting: Option<Sender<()>>,
            finish: Receiver<()>,
        }
        impl Login for HeldLogin {
            fn next(&mut self, _: Duration) -> LoginEvent {
                if !self.printed {
                    self.printed = true;
                    return LoginEvent::Text("! First copy your one-time code: AB12-CD34\nhttps://github.com/login/device\n".into());
                }
                if let Some(waiting) = self.waiting.take() { let _ = waiting.send(()); }
                let _ = self.finish.recv_timeout(Duration::from_secs(10));
                LoginEvent::Ended(Exit::Code(1))
            }
            fn stop(&mut self) {}
        }
        struct Host(Mutex<Option<HeldLogin>>);
        impl Gh for Host {
            fn run_gh(&self, _: &[&str]) -> GhAnswer { GhAnswer::missing() }
            fn start_login(&self, _: &[&str]) -> Box<dyn Login> {
                Box::new(self.0.lock().unwrap().take().unwrap())
            }
            fn run_installer(&self, _: &str, _: &[&str]) -> GhAnswer { panic!("no installer") }
            fn exists(&self, _: &str) -> bool { true }
            fn platform(&self) -> &'static str { "darwin" }
        }
        let (waiting, ready) = mpsc::channel();
        let (finish, held) = mpsc::channel();
        let host = Host(Mutex::new(Some(HeldLogin { printed: false, waiting: Some(waiting), finish: held })));
        let mut rt = draw(Card { account: Some(GithubAccount::SignedOut),
            test_account: Some(Arc::new(Account::new(Arc::new(host)))), ..Card::default() }, true, 590.0);
        let (signal, wake) = mpsc::channel();
        let waker: Waker = Arc::new(move || { let _ = signal.send(()); });
        rt.state.send_waker = Some(waker.clone());
        rt.state.github_job.set_waker(waker);
        press(&mut rt, "github-sign-in");
        ready.recv_timeout(Duration::from_secs(10)).expect("the fake login printed its code");
        let woke = wake.recv_timeout(Duration::from_secs(2)).is_ok();
        if woke {
            rt.update(|s, _| { poll(s); });
            rt.frame(0.0);
        }
        let shown = rt.find("github-code").is_some();
        let _ = finish.send(());
        assert!(woke && shown, "the code must wake and appear before the login completes");
    }
    struct OfflineHost;
    impl locust_core::github_account::Gh for OfflineHost {
        fn run_gh(&self, args: &[&str]) -> locust_core::github_account::GhAnswer {
            if args.starts_with(&["auth","status"]) {
                return locust_core::github_account::GhAnswer::code(0, r#"{"hosts":{"github.com":[{"state":"timeout","active":true,"login":"fixture"}]}}"#);
            }
            locust_core::github_account::GhAnswer::code(1, "")
        }
        fn start_login(&self, _: &[&str]) -> Box<dyn locust_core::github_account::Login> { panic!("a refused status is not a new sign-in") }
        fn run_installer(&self, _: &str, _: &[&str]) -> locust_core::github_account::GhAnswer { panic!("no installer") }
        fn exists(&self, _: &str) -> bool { false }
        fn platform(&self) -> &'static str { "darwin" }
    }

    #[test]
    fn job256_f1110_offline_check_again_never_offers_a_new_sign_in() {
        let mut rt = Box::new(draw(Card { account: Some(GithubAccount::SignedOut),
            test_account: Some(Arc::new(Account::new(Arc::new(OfflineHost)))), ..Card::default() }, true, 590.0));
        let (send, wake) = std::sync::mpsc::channel();
        rt.state.github_job.set_waker(Arc::new(move || { let _ = send.send(()); }));
        press(&mut rt, "github-check-again");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while rt.state.github_job.is_pending() {
            rt.update(|s,_| { poll(s); });
            if !rt.state.github_job.is_pending() { break; }
            wake.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())).expect("the fake status answers");
        }
        rt.update(|s,_| { poll(s); }); rt.frame(0.0);
        assert_eq!(node(&rt, "github-line").text.as_deref(), Some("GitHub could not be reached to confirm your sign-in. Check again."));
        assert!(rt.find("github-sign-in").is_none(), "not a confirmed expired sign-in");
        assert!(rt.find("github-check-again").is_some());
        rt.update(|s,_| s.github.account = Some(GithubAccount::Expired { login: Some("fixture".into()) }));
        rt.frame(0.0);
        assert_eq!(node(&rt,"github-line").text.as_deref(), Some("The sign-in for fixture no longer works. Sign in again."));
        assert!(rt.find("github-sign-in").is_some(), "a confirmed refusal retains the sign-in action");
    }

    #[test]
    fn job256_f1110_an_old_sign_in_press_cannot_start_after_the_account_becomes_unknown() {
        let mut rt = Box::new(draw(Card { account: Some(GithubAccount::SignedOut),
            test_account: Some(Arc::new(Account::new(Arc::new(OfflineHost)))), ..Card::default() }, true, 590.0));
        let (x,y) = rt.find("github-sign-in").unwrap();
        rt.pointer_down(x,y);
        rt.state.github.account = Some(locust_core::github_account::account_of(
            r#"{"hosts":{"github.com":[{"state":"timeout","active":true,"login":"fixture"}]}}"#));
        rt.pointer_up(x,y); rt.frame(0.0);
        assert!(!rt.state.github.signing_in && !rt.state.github_job.is_pending());
        assert!(rt.find("github-sign-in").is_none());
    }

}
