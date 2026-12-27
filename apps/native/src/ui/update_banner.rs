//! The one line that says a new version is here (`UpdateBanner` in renderer `components/Screens.tsx`,
//! `an-update-says-it-reopens-by-itself`). It sits above the composer while no turn runs, offers the install, and never
//! installs on its own: the update service refuses while a mission is running, and the refusal is said beside it.
//! A Mac copy that cannot replace itself says a newer one is out and hands over the download instead (`MacUpdateBanner`).
use super::*;
use crate::look::controls::{Look, Tone, button};
use locust_core::updates::{AppUpdateResponse, MacRelease, RESTART_AND_INSTALL, by_hand_line, update_banner_line};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// App.tsx:912-923: asked at launch and every six hours.
const ASK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

type Ask = Arc<dyn Fn() -> Option<MacRelease> + Send + Sync>;

/// The newer release a copy that cannot replace itself is told about. Nothing is asked until `start`.
#[derive(Default)]
pub(super) struct ByHand {
    ask: Option<Ask>,
    asking: Latest<Option<MacRelease>>,
    again: Option<Instant>,
    release: Option<MacRelease>,
}

impl ByHand {
    pub(super) fn start(&mut self, waker: Option<rune::Waker>, ask: impl Fn() -> Option<MacRelease> + Send + Sync + 'static) {
        if let Some(waker) = waker {
            self.asking.set_waker(waker);
        }
        self.ask = Some(Arc::new(ask));
        self.again = None;
    }

    /// Whether what the banner says changed. A list that could not be read takes the line away, as Electron's does.
    fn poll(&mut self, now: Instant, tx: &mut Tx) -> bool {
        let Some(ask) = &self.ask else {
            return false;
        };
        let mut changed = false;
        if let Some(found) = self.asking.take() {
            changed = self.release != found;
            self.release = found;
        }
        if self.again.is_none_or(|at| now >= at) {
            let ask = ask.clone();
            self.asking.request((), move |()| ask());
            self.again = Some(now + ASK_EVERY);
        }
        if let Some(at) = self.again {
            tx.wake_after(at.saturating_duration_since(now));
        }
        changed
    }
}

/// Keeps the window's copy of where the update stands in step with the app's update service (Electron's
/// `onAppUpdateState`), so a version that finished downloading in the background shows here without opening Settings.
pub(super) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    // Another real frame after the quit was requested means the app is
    // still alive; the shell may have declined or cancelled it. Mounted
    // runtimes retain the shell request for their explicit host to consume.
    let cancelled=!cfg!(test) && s.settings_panel.update_installing && !rune::quitting();
    if cancelled {crate::quit_to_install::cancelled(s);}
    let changed = cancelled | poll_install(s,tx) | s.settings_panel.by_hand.poll(Instant::now(), tx)
        | poll_restart_notice(s);
    let Some(svc) = s.settings_panel.update_service.as_ref() else {
        return changed;
    };
    let now = svc.state();
    if now == s.settings_panel.update {
        return changed;
    }
    s.settings_panel.update = now;
    true
}

// Recovery of an existing install outcome is independent of enabling new
// updates. Finder may reopen the app without its original feed environment.
// No update service, lock-file creation or feed is touched by this worker.
#[cfg(any(test,target_os="macos"))]
fn poll_restart_notice(s:&mut State)->bool{
    let p=&mut s.settings_panel;
    #[cfg(target_os="macos")]
    if !p.restart_notice_started && s.send_waker.is_some(){
        p.restart_notice_started=true;
        if !crate::HEADLESS.load(std::sync::atomic::Ordering::Relaxed) && locust_core::update_exchange::packaged_app(){
            if let Some(wake)=&s.send_waker {p.restart_notice_job.set_waker(wake.clone());}
            p.restart_notice_job.request((),|()|locust_core::update_exchange::startup_notice());
        }
    }
    #[cfg(not(target_os="macos"))]
    {let _=p.restart_notice_started;}
    if let Some(Some(notice))=p.restart_notice_job.take(){
        p.restart_notice=Some(notice);
        return true;
    }
    false
}
#[cfg(not(any(test,target_os="macos")))]
fn poll_restart_notice(_: &mut State)->bool{false}

/// Our own interrupted-restore sentence; Electron only reports updater
/// preparation trouble while it is running. Draw once across pages and
/// let the person acknowledge it, like the existing restore notice.
pub(super) fn restart_notice_banner(s:&State,p:&Palette)->Option<El>{
    let notice=s.settings_panel.restart_notice.as_ref()?;
    let l=Look::of(p);
    Some(row().key("update-restart-notice").role("status").live_region(rune::LiveRegion::Polite)
        .w_full().center_y().gap(l.t.px("space-3")).px(l.t.px("space-5")).py(l.t.px("space-2"))
        .child(text(notice.clone()).key("update-restart-notice-words").font(l.ty.body).color(l.c("amber-text")).grow(1.0).shrink().wrap())
        .child(button(&l,"OK",Tone::Neutral,false).key("update-restart-notice-ok").on_press(|s:&mut State|s.settings_panel.restart_notice=None)))
}

pub(super) fn request_install(s:&mut State){
    let p=&mut s.settings_panel;
    if p.install_pending || p.update_installing {return;}
    p.update_refusal=None;
    let Some(service)=p.update_service.clone() else{
        p.update_refusal=Some(locust_core::updates::NOT_READY_MESSAGE.into());
        return;
    };
    p.install_pending=true; // the previous frame's button may still receive another press
    p.install_job.request(service,|service|service.install());
}

pub(super) fn set_waker(s:&State,wake:rune::Waker){s.settings_panel.install_job.set_waker(wake);}

fn poll_install(s:&mut State,tx:&mut Tx)->bool{
    let p=&mut s.settings_panel;
    if !p.install_pending || p.install_job.is_pending(){return false;}
    p.install_pending=false;
    match p.install_job.take(){
        Some(AppUpdateResponse::Ok(next))=>{
            p.update=next;
            p.update_installing=true;
            crate::quit_to_install::accepted(s,tx);
        }
        Some(AppUpdateResponse::Err(err))=>p.update_refusal=Some(err.message),
        None=>p.update_refusal=Some("The install request could not finish. Try again.".into()),
    }
    true
}

#[cfg(test)]
pub(crate) fn finish_install_test(s:&mut State,tx:&mut Tx){
    let deadline=Instant::now()+Duration::from_secs(30);
    while s.settings_panel.install_pending{
        poll_install(s,tx);
        assert!(Instant::now()<deadline,"the install worker did not answer");
        if s.settings_panel.install_job.is_pending(){std::thread::yield_now();}
    }
}

fn install(s:&mut State){ request_install(s); }

pub(super) fn view(s: &State, p: &Palette) -> Option<El> {
    if turn_running(s) {
        return None;
    }
    let l = Look::of(p);
    let installing = s.settings_panel.update_installing;
    let Some(line) = update_banner_line(Some(&s.settings_panel.update), installing) else {
        return s.settings_panel.by_hand.release.as_ref().map(|release| by_hand_view(&l, release));
    };
    let mut words = words(&l, line);
    if let Some(refusal) = &s.settings_panel.update_refusal {
        words = words.child(text(refusal.clone()).key("update-banner-refusal").font(l.ty.body).color(l.c("amber-text")).wrap());
    }
    let press = action(&l, RESTART_AND_INSTALL, installing || s.settings_panel.install_pending)
        .key("update-banner-install")
        .on_press_tx(|s: &mut State, tx| {
            if !s.settings_panel.update_installing && !s.settings_panel.install_pending {
                crate::quit_to_install::press(s, tx, install);
            }
        });
    Some(banner(&l, words, press))
}

fn by_hand_view(l: &Look, release: &MacRelease) -> El {
    let url = release.url.clone();
    let press = action(l, "Download", false).key("update-banner-download").on_press_tx(move |_: &mut State, tx| {
        let _ = tx.open_url(&url);
    });
    banner(l, words(l, by_hand_line(&release.version)), press)
}

fn words(l: &Look, line: String) -> El {
    row()
        .grow(1.0)
        .shrink()
        .gap(4.0)
        .flex_wrap()
        .child(text(line).key("update-banner-line").font(l.ty.body).color(l.c("text-secondary")).wrap())
}

/// `.lc-updatebanner .lc-button` (shell.css:458-468).
fn action(l: &Look, label: &str, disabled: bool) -> El {
    let e = button(l, label, Tone::Active, disabled).role("button");
    if disabled { e } else { e.hover(l.c("lime-tint-strong")).hover_border(l.c("lime-border-strong")) }
}

/// `.lc-updatebanner` (shell.css:439-452).
fn banner(l: &Look, words: El, press: El) -> El {
    row()
        .key("update-banner")
        .role("status")
        .w_full()
        .gap(l.t.px("space-5"))
        .px(l.t.px("space-5"))
        .py(l.t.px("space-4"))
        .radius(l.t.px("radius-card"))
        .fill(l.c("bg-raised"))
        .border(1.0, l.c("border-card"))
        .center_y()
        .child(words)
        .child(press)
}

#[cfg(test)]
#[path = "update_banner_tests.rs"]
mod update_banner_tests;

#[cfg(test)]
#[path = "mac_by_hand_window_tests.rs"]
mod mac_by_hand_window_tests;
