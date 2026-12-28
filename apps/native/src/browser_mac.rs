//! Main-thread-only WKWebView child host. Headless scenes never call attach or create a view.
use crate::browser::{Command, Profile, Shared};
use crate::file_view_page::PointHint;
#[path = "browser_hint_mac.rs"]
mod floating_hint;
#[path = "page_card_mac.rs"]
mod card;
#[path = "page_dialogs_mac.rs"]
mod dialogs;
use objc2::{
    AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
    rc::Retained, runtime::ProtocolObject, sel,
};
use objc2_app_kit::NSView;
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSHTTPURLResponse, NSObject, NSObjectProtocol, NSPoint, NSProcessInfo,
    NSRect, NSSize, NSString, NSURL, NSURLRequest, NSURLResponse, NSUUID,
};
use locust_core::page_preview::rules;
use objc2_web_kit::*;
use sha2::{Digest, Sha256};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
};

/// A page lies over what Rune draws, and the hint about pointing over the page.
const PAGE_Z: f64 = rune::DRAWN_LAYER_Z + 1.0;
const HINT_Z: f64 = PAGE_Z + 1.0;

/// Puts `view` over the window's drawing. Being the later subview is not enough: with a system material under the window
/// (the sidebar's frost, Liquid glass) Rune's own layer is raised over its siblings, and a web view left at zero runs
/// unseen behind it.
fn over_the_drawing(view: &NSView, z: f64) {
    view.setWantsLayer(true);
    if let Some(layer) = view.layer() { layer.setZPosition(z); }
}

pub struct Ivars {
    host: Shared,
    id: u64,
    preview: bool,
    mount: Option<String>,
    in_card: bool,
    downloads: RefCell<Vec<Coming>>,
}
/// Something a page made, on its way to the file the person chose.
struct Coming {
    download: Retained<WKDownload>,
    waiting: PathBuf,
    chosen: PathBuf,
    /// WebKit holds its delegate weakly, so the one that finishes the save is kept here until it has, though the viewer
    /// closes first. `settle` takes this out again, however the download ends.
    _until_done: Retained<BrowserDelegate>,
}
define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct BrowserDelegate;
    unsafe impl NSObjectProtocol for BrowserDelegate {}
    unsafe impl WKScriptMessageHandler for BrowserDelegate {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        unsafe fn message(&self, _controller: &WKUserContentController, message: &WKScriptMessage) {
            // Messages are page-controlled diagnostic data, never commands or approval evidence.
            let body = unsafe { message.body() };
            if let Some(body) = body.downcast_ref::<NSString>() {
                let body = body.to_string();
                if body.len() > 32768 {
                    return;
                }
                if let Ok(value) = serde_json::from_str::<serde_json::Value>(&body) {
                    let mut host = crate::invariants::lock(&self.ivars().host);
                    if value["kind"] == "scrolled" { host.page_scrolled(self.ivars().id); }
                    if let Some(tab) = host.tabs.iter_mut().find(|t| t.id == self.ivars().id) {
                        if value["kind"] == "console" {
                            crate::browser::bounded_log(&mut tab.console, value);
                        } else if value["kind"] == "network" {
                            crate::browser::bounded_log(&mut tab.network, value);
                        } else if value["kind"] == "wheel" {
                            tab.room = [value["up"] == true, value["down"] == true];
                        }
                    }
                }
            }
        }
    }
    impl BrowserDelegate {
        // Only a page in its turn's card answers for the end of its process. Everywhere else WebKit is told there is no
        // answer, and goes on loading the page again by itself.
        #[unsafe(method(respondsToSelector:))]
        fn responds(&self, selector: objc2::runtime::Sel) -> bool {
            (self.ivars().in_card || selector != sel!(webViewWebContentProcessDidTerminate:))
                && unsafe { msg_send![super(self), respondsToSelector: selector] }
        }
    }
    unsafe impl WKNavigationDelegate for BrowserDelegate {
        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        unsafe fn ended(&self, view: &WKWebView) {
            let again = {
                let mut host = crate::invariants::lock(&self.ivars().host);
                host.mount_matches(self.ivars().id, self.ivars().mount.as_deref()) && host.page_ended(self.ivars().id)
            };
            if again { unsafe { view.reload() }; }
        }
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        unsafe fn policy(
            &self,
            view: &WKWebView,
            action: &WKNavigationAction,
            decision: &block2::DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            let url = unsafe { action.request().URL() }
                .and_then(|u| u.absoluteString())
                .map(|s| s.to_string())
                .unwrap_or_default();
            // Electron guards the page's own navigation with will-navigate / will-redirect, which fire for the main
            // frame only, and lets about:blank through. Frames inside a page (about:blank, srcdoc, blob: workers,
            // embeds) are the site's own business: blocking them broke ordinary sites.
            let target = unsafe { action.targetFrame() };
            let new_window = target.is_none();
            let download = unsafe { action.shouldPerformDownload() };
            let main_frame = target.is_none_or(|f| unsafe { f.isMainFrame() });
            let mut host = crate::invariants::lock(&self.ivars().host);
            if !host.mount_matches(self.ivars().id, self.ivars().mount.as_deref()) {
                drop(host);
                decision.call((WKNavigationActionPolicy::Cancel,));
                return;
            }
            if !crate::browser::navigation_is_checked(main_frame, &url, self.ivars().preview) {
                drop(host);
                decision.call((WKNavigationActionPolicy::Allow,));
                return;
            }
            let parsed = url::Url::parse(&url).ok();
            let tool_allowed = parsed.as_ref().is_some_and(|u| {
                host.tabs
                    .iter()
                    .find(|t| t.id == self.ivars().id)
                    .is_some_and(|t| {
                        !t.tool_control
                            || crate::browser::loopback(u)
                            || t.tool_origins.contains(&crate::browser::origin(u))
                    })
            });
            let go = if !tool_allowed || host.refusal.is_some() {
                rules::Go::Refuse
            } else if self.ivars().preview {
                // A page and its frames stay in the page's own folder (page_preview::rules).
                self.ivars().mount.as_deref()
                    .map_or(rules::Go::Refuse, |mount| rules::navigation(mount, &url, new_window, download))
            } else if parsed.as_ref().is_some_and(|u| matches!(u.scheme(), "https" | "http")) {
                rules::Go::Allow
            } else {
                rules::Go::Refuse
            };
            // An embed refused inside a page that runs is not news about the page: Electron says nothing of it either.
            if go == rules::Go::Refuse && (main_frame || !self.ivars().preview) {
                host.say(if self.ivars().preview {
                    rules::STAYED
                } else {
                    "The browser navigation was refused. Open an allowed address to continue."
                }.into());
            }
            drop(host);
            decision.call((match go {
                // A new window goes on to `new_window` below, which makes none.
                rules::Go::Allow | rules::Go::NewWindow => WKNavigationActionPolicy::Allow,
                rules::Go::Download => WKNavigationActionPolicy::Download,
                rules::Go::Save | rules::Go::Refuse => WKNavigationActionPolicy::Cancel,
            },));
            if go == rules::Go::Save {
                dialogs::save_own(view, &self.ivars().host, self.ivars().id, self.ivars().mount.as_deref().unwrap_or(""), &url);
            }
        }
        /// What WebKit does by itself when nobody answers this: show what it can, drop the rest. A previewed page's own
        /// file that cannot be shown (a .zip) is offered for saving instead, as Electron's frame does.
        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        unsafe fn response_policy(
            &self,
            view: &WKWebView,
            response: &WKNavigationResponse,
            decision: &block2::DynBlock<dyn Fn(WKNavigationResponsePolicy)>,
        ) {
            let url = unsafe { response.response() }
                .URL()
                .and_then(|u| u.absoluteString())
                .map(|s| s.to_string())
                .unwrap_or_default();
            if !crate::invariants::lock(&self.ivars().host).preview_response_allowed(self.ivars().id, self.ivars().mount.as_deref(), &url) {
                decision.call((WKNavigationResponsePolicy::Cancel,));
                return;
            }
            if unsafe { response.canShowMIMEType() } {
                decision.call((WKNavigationResponsePolicy::Allow,));
                return;
            }
            decision.call((WKNavigationResponsePolicy::Cancel,));
            if !self.ivars().preview {
                return;
            }
            let page = self.ivars().mount.as_deref().unwrap_or("");
            if rules::navigation(page, &url, false, true) == rules::Go::Save {
                dialogs::save_own(view, &self.ivars().host, self.ivars().id, self.ivars().mount.as_deref().unwrap_or(""), &url);
            }
        }
        #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
        unsafe fn became_download(
            &self,
            _view: &WKWebView,
            _action: &WKNavigationAction,
            download: &WKDownload,
        ) {
            unsafe { download.setDelegate(Some(ProtocolObject::from_ref(self))) };
        }
    }
    unsafe impl WKDownloadDelegate for BrowserDelegate {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        unsafe fn destination(
            &self,
            download: &WKDownload,
            _response: &NSURLResponse,
            suggested: &NSString,
            reply: &block2::DynBlock<dyn Fn(*mut NSURL)>,
        ) {
            let reply = reply.copy();
            let Some(view) = (unsafe { download.webView() }) else {
                reply.call((std::ptr::null_mut(),));
                return;
            };
            // The viewer may be closed while the panel is up: the panel keeps both until it is answered, and `Coming` after.
            let (this, download) = (self.retain(), download.retain());
            dialogs::choose(&view, &rules::file_name(&suggested.to_string()), move |chosen| {
                let waiting = locust_core::native::uuid_v4().ok().map(|id| std::env::temp_dir().join(format!("locust-download-{id}")));
                let (Some(chosen), Some(waiting)) = (chosen, waiting) else {
                    reply.call((std::ptr::null_mut(),));
                    return;
                };
                let url = NSURL::fileURLWithPath(&NSString::from_str(&waiting.to_string_lossy()));
                this.ivars().downloads.borrow_mut().push(Coming { download, waiting, chosen, _until_done: this.clone() });
                reply.call((Retained::as_ptr(&url).cast_mut(),));
            });
        }
        #[unsafe(method(downloadDidFinish:))]
        unsafe fn download_finished(&self, download: &WKDownload) {
            self.settle(download, true);
        }
        #[unsafe(method(download:didFailWithError:resumeData:))]
        unsafe fn download_failed(
            &self,
            download: &WKDownload,
            _error: &objc2_foundation::NSError,
            _resume: Option<&NSData>,
        ) {
            self.settle(download, false);
        }
    }
    unsafe impl WKUIDelegate for BrowserDelegate {
        /// A link that opens a new window (target=_blank, window.open): Electron's setWindowOpenHandler opens an
        /// allowed address in the same tab and refuses the rest; no second window is ever made.
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        unsafe fn new_window(
            &self,
            view: &WKWebView,
            _config: &WKWebViewConfiguration,
            action: &WKNavigationAction,
            _features: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            // A file's preview opens no other page, not even in its own tab: a web address is put to the person, who may
            // open it in their own browser. This must go on answering None, because the preview's block rules let a new
            // window through to here. `define_class!` methods may not `return` early (it wraps the body's value), so
            // the browser's own handling sits under this check.
            let current = crate::invariants::lock(&self.ivars().host)
                .mount_matches(self.ivars().id, self.ivars().mount.as_deref());
            if current && !self.ivars().preview {
                let url = unsafe { action.request().URL() }
                    .and_then(|u| u.absoluteString())
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                let mut host = crate::invariants::lock(&self.ivars().host);
                let workspace = host.workspace.clone();
                match crate::browser::resolve(&url, workspace.as_deref()) {
                    Ok(allowed) => {
                        if let Some(tab) = host.tabs.iter_mut().find(|t| t.id == self.ivars().id) {
                            tab.commands.push_back(Command::Load(allowed.to_string()));
                        }
                    }
                    Err(message) => host.error = Some(message),
                }
            } else if current && crate::invariants::lock(&self.ivars().host).refusal.is_none() {
                let url = unsafe { action.request().URL() }
                    .and_then(|u| u.absoluteString())
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                dialogs::ask_to_open(view, &url);
            }
            None
        }
        /// A page's `alert()`. In an ordinary tab nothing is shown and the page goes on, as before.
        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        unsafe fn alert(
            &self,
            view: &WKWebView,
            message: &NSString,
            _frame: &WKFrameInfo,
            done: &block2::DynBlock<dyn Fn()>,
        ) {
            if !self.ivars().preview {
                done.call(());
                return;
            }
            let done = done.copy();
            dialogs::show(view, &rules::alert(&message.to_string()), move |_| done.call(()));
        }
        /// A page's `confirm()`. In an ordinary tab the answer is no, as before.
        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        unsafe fn confirm(
            &self,
            view: &WKWebView,
            message: &NSString,
            _frame: &WKFrameInfo,
            done: &block2::DynBlock<dyn Fn(objc2::runtime::Bool)>,
        ) {
            if !self.ivars().preview {
                done.call((objc2::runtime::Bool::NO,));
                return;
            }
            let done = done.copy();
            dialogs::show(view, &rules::confirm(&message.to_string()), move |pressed| {
                done.call((objc2::runtime::Bool::new(pressed == rules::CONFIRMED),));
            });
        }
        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        unsafe fn media(
            &self,
            _v: &WKWebView,
            _o: &WKSecurityOrigin,
            _f: &WKFrameInfo,
            _t: WKMediaCaptureType,
            reply: &block2::DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            reply.call((WKPermissionDecision::Deny,));
        }
        #[unsafe(method(webView:requestDeviceOrientationAndMotionPermissionForOrigin:initiatedByFrame:decisionHandler:))]
        unsafe fn motion(
            &self,
            _v: &WKWebView,
            _o: &WKSecurityOrigin,
            _f: &WKFrameInfo,
            reply: &block2::DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            reply.call((WKPermissionDecision::Deny,));
        }
    }
    unsafe impl WKURLSchemeHandler for BrowserDelegate {
        #[unsafe(method(webView:startURLSchemeTask:))]
        unsafe fn start(&self, _view: &WKWebView, task: &ProtocolObject<dyn WKURLSchemeTask>) {
            // Synchronous task: no callbacks remain after stopURLSchemeTask.
            let Some(url) = (unsafe { task.request().URL() }) else {
                return;
            };
            let response = {
                let mut h = crate::invariants::lock(&self.ivars().host);
                let address = url.absoluteString().map(|s| s.to_string()).unwrap_or_default();
                let mount = self.ivars().mount.as_deref().unwrap_or("");
                h.page_reads(self.ivars().id, mount, &address);
                h.read_preview(self.ivars().id, mount, &address)
            };
            let keys = [
                NSString::from_str("Content-Type"),
                NSString::from_str("Cache-Control"),
                NSString::from_str("Access-Control-Allow-Origin"),
            ];
            let values = [
                NSString::from_str(&response.mime),
                NSString::from_str("no-store"),
                NSString::from_str("*"),
            ];
            let headers = NSDictionary::from_slices(
                &keys.iter().map(|s| &**s).collect::<Vec<_>>(),
                &values.iter().map(|s| &**s).collect::<Vec<_>>(),
            );
            let Some(native) = NSHTTPURLResponse::initWithURL_statusCode_HTTPVersion_headerFields(
                NSHTTPURLResponse::alloc(),
                &url,
                response.status as isize,
                Some(&NSString::from_str("HTTP/1.1")),
                Some(&headers),
            ) else {
                unsafe {
                    task.didFailWithError(
                        &objc2_foundation::NSError::errorWithDomain_code_userInfo(
                            &NSString::from_str("LocustPreview"),
                            1,
                            None,
                        ),
                    );
                }
                return;
            };
            unsafe {
                task.didReceiveResponse(&native);
                task.didReceiveData(&NSData::with_bytes(&response.body));
                task.didFinish();
            }
        }
        #[unsafe(method(webView:stopURLSchemeTask:))]
        unsafe fn stop(&self, _view: &WKWebView, _task: &ProtocolObject<dyn WKURLSchemeTask>) {}
    }
);
impl BrowserDelegate {
    fn new(mtm: MainThreadMarker, host: Shared, id: u64, mount: Option<String>, in_card: bool) -> Retained<Self> {
        let preview = mount.is_some();
        let this = Self::alloc(mtm).set_ivars(Ivars { host, id, preview, mount, in_card, downloads: RefCell::default() });
        unsafe { msg_send![super(this), init] }
    }
    /// A download ended: kept where the person chose, or forgotten.
    fn settle(&self, download: &WKDownload, finished: bool) {
        let coming = {
            let mut all = self.ivars().downloads.borrow_mut();
            let Some(at) = all.iter().position(|one| std::ptr::eq(&*one.download, download)) else { return };
            all.remove(at)
        };
        // Only owned Rust paths and the existing notice mailbox cross this
        // boundary. The WKDownload and its retained delegate stay on AppKit.
        let (waiting, chosen) = (coming.waiting, coming.chosen);
        let host = self.ivars().host.clone();
        std::thread::spawn(move || {
            if !finished {
                let _ = std::fs::remove_file(&waiting);
            } else if let Err(why) = rules::keep_download(&waiting, &chosen) {
                crate::invariants::lock(&host).say(if waiting.exists() {
                    format!("That file was not saved: {why}. The download itself is whole, at {}", waiting.display())
                } else {
                    format!("That file was not saved: {why}")
                });
            }
        });
    }
}
struct Page {
    view: Retained<WKWebView>,
    delegate: Retained<BrowserDelegate>,
    mount: Option<String>,
    ready: Rc<Cell<bool>>,
    layout: crate::browser_panel::NativeFrame,
    /// A page in its turn's card: what it is seen through, and where the page sits in that.
    frame: Option<Retained<NSView>>,
    inside: crate::browser_panel::NativeFrame,
    /// The corners it was last cut to.
    round: Option<crate::browser::Round>,
    /// WebKit's zoom of the page itself, as last set.
    zoom: f64,
}
/// However a page is let go of, what it was seen through goes with it.
impl Drop for Page {
    fn drop(&mut self) {
        if let Some(frame) = &self.frame { frame.removeFromSuperview(); }
    }
}
#[derive(Default)]
struct Native {
    window: Option<rune::WindowHandle>,
    hint: Option<floating_hint::Overlay>,
    pages: HashMap<u64, Page>,
    stores: HashMap<Profile, Retained<WKWebsiteDataStore>>,
    pending: Rc<RefCell<HashMap<Profile, Retained<NSUUID>>>>,
}
thread_local! {
    static NATIVE: RefCell<Native> = RefCell::new(Native::default());
    static FILE_PREVIEW: RefCell<Native> = RefCell::new(Native::default());
    static CARD_PAGES: RefCell<Native> = RefCell::new(Native::default());
}
pub fn is_attached() -> bool {
    NATIVE.with(|n| n.borrow().window.is_some())
}
pub fn attach(window: &rune::WindowHandle) {
    for host in [&NATIVE, &FILE_PREVIEW, &CARD_PAGES] { host.with(|n| {
        let mut n = n.borrow_mut();
        n.pages.clear();
        if let Some(hint) = n.hint.take() { hint.unmount(); }
        n.window = Some(window.clone());
    }); }
}
// A native child view can cover the recovery button even after Rune swaps its tree.
pub(crate) fn hide_for_window_failure() {
    for host in [&NATIVE, &FILE_PREVIEW, &CARD_PAGES] { host.with(|n| {
        if let Ok(n) = n.try_borrow() {
            if let Some(hint) = &n.hint { hint.hide(); }
            for p in n.pages.values() {
                if let Some(frame) = &p.frame { frame.setHidden(true); }
                p.view.setHidden(true);
            }
        }
    }); }
}

pub fn dispose() {
    for host in [&NATIVE, &FILE_PREVIEW, &CARD_PAGES] { host.with(|n| {
        let mut n = n.borrow_mut();
        for p in n.pages.values() {
            unsafe {
                p.view.stopLoading();
                p.view.removeFromSuperview();
            }
        }
        n.pages.clear();
        if let Some(hint) = n.hint.take() { hint.unmount(); }
        n.stores.clear();
        n.window = None;
    }); }
}
pub fn persistent_available() -> bool {
    NSProcessInfo::processInfo()
        .operatingSystemVersion()
        .majorVersion
        >= 14
}
fn profile_uuid(profile: &Profile, namespace: &str) -> Result<Retained<NSUUID>, String> {
    let hash = Sha256::digest(format!(
        "locust-native-browser-v1:{namespace}:{}",
        profile.0.as_deref().unwrap_or("shared")
    ));
    let bytes: [u8; 16] = hash[..16]
        .try_into()
        .map_err(|_| "Invalid profile identifier.")?;
    let hex = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    NSUUID::from_string(&NSString::from_str(&format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )))
    .ok_or_else(|| "Invalid profile identifier.".to_owned())
}
fn store(
    n: &mut Native,
    profile: &Profile,
    namespace: &str,
    mtm: MainThreadMarker,
) -> Result<Retained<WKWebsiteDataStore>, String> {
    if let Some(s) = n.stores.get(profile) {
        return Ok(s.clone());
    }
    let s = unsafe {
        if persistent_available() && !namespace.is_empty() {
            let uuid = profile_uuid(profile, namespace)?;
            WKWebsiteDataStore::dataStoreForIdentifier(&uuid, mtm)
        } else {
            WKWebsiteDataStore::nonPersistentDataStore(mtm)
        }
    };
    n.stores.insert(profile.clone(), s.clone());
    Ok(s)
}
/// Turns off, in a preview's own settings, what `BLOCK_RULES` cannot see, and says whether the page is closed in. The
/// switches are private to WebKit, so each is asked for first; where one is missing the answer is no.
fn close_in(settings: &WKPreferences) -> bool {
    if !WKPreferences::class().metaclass().responds_to(sel!(_features))
        || !settings.respondsToSelector(sel!(_setEnabled:forFeature:))
        || !settings.respondsToSelector(sel!(_isEnabledForFeature:))
    {
        return false;
    }
    let features: Option<Retained<NSArray<NSObject>>> = unsafe { msg_send![WKPreferences::class(), _features] };
    let mut after = Vec::new();
    for feature in features.iter().flat_map(|all| all.iter()) {
        if !feature.respondsToSelector(sel!(key)) { continue; }
        let key: Option<Retained<NSString>> = unsafe { msg_send![&*feature, key] };
        let Some(key) = key.map(|key| key.to_string()).filter(|key| rules::turns_off(key)) else { continue };
        let on: bool = unsafe {
            let _: () = msg_send![settings, _setEnabled: false, forFeature: &*feature];
            msg_send![settings, _isEnabledForFeature: &*feature]
        };
        after.push((key, on));
    }
    rules::isolated(&after)
}
fn page(
    n: &mut Native,
    shared: &Shared,
    id: u64,
    profile: &Profile,
    mount: Option<String>,
    mtm: MainThreadMarker,
) -> Result<Page, String> {
    let preview = mount.is_some();
    let config = unsafe { WKWebViewConfiguration::new(mtm) };
    let in_card = crate::invariants::lock(shared).places.is_some();
    let delegate = BrowserDelegate::new(mtm, shared.clone(), id, mount.clone(), in_card);
    if let Some(tab) = crate::invariants::lock(shared).tabs.iter_mut().find(|t| t.id == id) {
        tab.failed = None;
    }
    unsafe {
        let data_store = if preview {
            WKWebsiteDataStore::nonPersistentDataStore(mtm)
        } else {
            store(n, profile, &crate::invariants::lock(shared).namespace, mtm)?
        };
        config.setWebsiteDataStore(&data_store);
        let controller = config.userContentController();
        controller.addScriptMessageHandler_name(
            ProtocolObject::from_ref(&*delegate),
            &NSString::from_str("locustLog"),
        );
        let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
            WKUserScript::alloc(mtm),
            &NSString::from_str(include_str!("browser_capture.js")),
            WKUserScriptInjectionTime::AtDocumentStart,
            false,
        );
        controller.addUserScript(&script);
        if in_card {
            let world = WKContentWorld::worldWithName(&NSString::from_str("locust-native-wheel"), mtm);
            controller.addScriptMessageHandler_contentWorld_name(
                ProtocolObject::from_ref(&*delegate),
                &world,
                &NSString::from_str("locustLog"),
            );
            let wheel = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                WKUserScript::alloc(mtm),
                &NSString::from_str(include_str!("browser_wheel.js")),
                WKUserScriptInjectionTime::AtDocumentStart,
                true,
                &world,
            );
            controller.addUserScript(&wheel);
        }
        config.setURLSchemeHandler_forURLScheme(
            Some(ProtocolObject::from_ref(&*delegate)),
            &NSString::from_str("locust-page"),
        );
        // Before the view is made: it keeps the settings it was made with. An ordinary tab keeps WebKit's own.
        let closed_in = !preview || close_in(&config.preferences());
        let view = if in_card {
            card::view(mtm, &config, shared, id)
        } else {
            WKWebView::initWithFrame_configuration(
                WKWebView::alloc(mtm),
                NSRect::new(NSPoint::new(0., 0.), NSSize::new(1., 1.)),
                &config,
            )
        };
        view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        view.setUIDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        let ready = Rc::new(Cell::new(!preview));
        if !closed_in {
            // Never `ready`, so nothing is loaded in it. Not an `Err`, which would stop every other tab's sync too.
            crate::invariants::lock(shared).cannot_show(id, rules::NOT_ISOLATED);
            view.setHidden(true);
        } else if preview {
            // Fail closed: block every network resource, including subframes and sockets, but for the libraries,
            // stylesheets and fonts `BLOCK_RULES` names. Never host-only: a page could then send to those hosts.
            let controller = controller.clone();
            let ready2 = ready.clone();
            let host = shared.clone();
            let block = block2::RcBlock::new(
                move |rule: *mut WKContentRuleList, error: *mut objc2_foundation::NSError| {
                    match rule.as_ref() {
                        Some(rule) if error.is_null() => {
                            controller.addContentRuleList(rule);
                            ready2.set(true);
                        }
                        _ => crate::invariants::lock(&host).cannot_show(id, rules::NOT_ISOLATED),
                    }
                },
            );
            match WKContentRuleListStore::defaultStore(mtm) {
                Some(store) => store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
                    Some(&NSString::from_str(rules::BLOCK_RULES_NAME)),
                    Some(&NSString::from_str(rules::BLOCK_RULES)),
                    Some(&block),
                ),
                None => crate::invariants::lock(shared).cannot_show(id, rules::NOT_ISOLATED),
            }
            view.setHidden(true);
        }
        Ok(Page {
            frame: in_card.then(|| card::window_onto(mtm, &view)),
            inside: Default::default(),
            round: None,
            zoom: 1.,
            view,
            delegate,
            mount,
            ready,
            layout: Default::default(),
        })
    }
}
pub fn sync(shared: &Shared) -> Result<bool, String> {
    sync_in(shared, &NATIVE, None, false)
}
/// Only the FileViewer owns this nonpersistent preview surface. The ordinary browser and its tools never see it.
pub fn sync_file_preview(shared: &Shared, hint: Option<&PointHint>) -> Result<bool, String> {
    sync_in(shared, &FILE_PREVIEW, hint, true)
}
/// The pages that run in the open conversation's turns (page_card_ui): each in its own place, none of them the browser's.
pub fn sync_cards(shared: &Shared) -> Result<bool, String> {
    sync_in(shared, &CARD_PAGES, None, true)
}
/// Takes a still picture of the page in card tab `tab`, with WebKit's own `takeSnapshot`, and lands it as number `number`:
/// in memory only. Called with neither the host nor the views borrowed, in case WebKit answers at once.
#[cfg_attr(test, allow(dead_code))] // no web view in a test, so no picture is taken
pub(crate) fn picture_card(tab: u64, number: u64, picture: std::sync::Arc<crate::page_card_ui::Held>, wake: Option<std::sync::Arc<dyn Fn() + Send + Sync>>) {
    let page = CARD_PAGES.with(|n| n.borrow().pages.get(&tab).map(|p| p.view.clone()));
    card::picture(page.as_deref(), move |taken| {
        picture.land(number, taken);
        if let Some(wake) = &wake { wake(); }
    });
}
/// `grows`: the page is part of the window's contents, as Electron's frames in a reply and in the viewer are, so it is
/// drawn larger with them. The Browser panel's page is a view of its own there, and only its place moves.
fn sync_in(shared: &Shared, surface: &'static std::thread::LocalKey<RefCell<Native>>, hint: Option<&PointHint>, grows: bool) -> Result<bool, String> {
    let Some(mtm) = MainThreadMarker::new() else {
        return Err("Browser views require the UI thread.".into());
    };
    surface.with(|native|{
        let mut n=native.borrow_mut();let Some(window)=n.window.clone()else{return Ok(false);};
        let forgotten=std::mem::take(&mut crate::invariants::lock(shared).forgotten);
        for profile in forgotten {
            n.pages.retain(|id,p|{let keep=crate::invariants::lock(shared).tabs.iter().any(|t|t.id==*id);if !keep{unsafe{p.view.stopLoading();p.view.removeFromSuperview();}}keep});
            let store=n.stores.remove(&profile);drop(store);
            let namespace=crate::invariants::lock(shared).namespace.clone();
            if persistent_available()&&!namespace.is_empty(){
                let uuid=profile_uuid(&profile,&namespace)?;
                n.pending.borrow_mut().insert(profile.clone(),uuid.clone());
                let host=shared.clone();let pending=n.pending.clone();
                let callback=block2::RcBlock::new(move|err:*mut objc2_foundation::NSError|{
                    let mut h=crate::invariants::lock(&host);
                    if err.is_null(){h.clearing.remove(&profile);pending.borrow_mut().remove(&profile);}else{h.error=Some("Browser sign-ins could not be cleared. Try forgetting them again.".into());}
                });
                // WebKit starts with its first object. Asked to remove a store before that, it crashes the process (macOS 27.2).
                let _started=unsafe{WKWebsiteDataStore::nonPersistentDataStore(mtm)};
                unsafe {WKWebsiteDataStore::removeDataStoreForIdentifier_completionHandler(&uuid,&callback,mtm);}
            }else{crate::invariants::lock(shared).clearing.remove(&profile);}

        }
        let ids={let host=crate::invariants::lock(shared);host.tabs.iter().map(|t|t.id).collect::<Vec<_>>()};
        n.pages.retain(|id,page|{if ids.contains(id){true}else{unsafe {page.view.stopLoading();page.view.removeFromSuperview();}false}});
        for id in ids {
            let (profile,commands)={let mut h=crate::invariants::lock(shared);let Some(t)=h.tabs.iter_mut().find(|t|t.id==id)else{continue;};{let mut commands=std::mem::take(&mut t.commands);if commands.is_empty()&&!n.pages.contains_key(&id)&&!t.url.is_empty()&&t.failed.is_none(){commands.push_back(Command::Load(t.url.clone()));}(t.profile.clone(),commands)}};
            for command in commands {
                // Every mount has its own delegate, even when both are local previews.
                // Do not let an older queued load or history command use a replacement grant.
                let mount = {
                    let h = crate::invariants::lock(shared);
                    match &command {
                        Command::Load(url) => {
                            if !h.load_matches(id, url) { continue; }
                            h.preview_mount(id).map(str::to_owned)
                        }
                        _ => {
                            let mount = n.pages.get(&id).and_then(|p| p.mount.as_deref());
                            if !h.mount_matches(id, mount) { continue; }
                            mount.map(str::to_owned)
                        }
                    }
                };
                if n.pages.get(&id).is_some_and(|p|p.mount != mount)&& let Some(p)=n.pages.remove(&id){unsafe {p.view.stopLoading();p.view.removeFromSuperview();}}
                // What was asked of a page that could not be shown goes with it: only a new address starts another.
                if !n.pages.contains_key(&id)&&!matches!(command,Command::Load(_))&&crate::invariants::lock(shared).tabs.iter().any(|t|t.id==id&&t.failed.is_some()){continue;}
                if !n.pages.contains_key(&id){let p=page(&mut n,shared,id,&profile,mount,mtm)?;n.pages.insert(id,p);}
                let Some(p)=n.pages.get(&id)else{continue;};
                unsafe {
                    match command {
                        Command::Load(url) => {
                            if !p.ready.get() {
                                // Waits for the isolation; dropped with its view once that has failed, so the window
                                // rests and the next press starts afresh.
                                let waiting = crate::invariants::lock(shared)
                                    .tabs
                                    .iter_mut()
                                    .find(|t| t.id == id && t.failed.is_none())
                                    .map(|t| t.commands.push_back(Command::Load(url)))
                                    .is_some();
                                if !waiting && let Some(p) = n.pages.remove(&id) {
                                    p.view.removeFromSuperview();
                                }
                                continue;
                            }
                            if let Some(t) = crate::invariants::lock(shared)
                                .tabs
                                .iter_mut()
                                .find(|t| t.id == id)
                            {
                                t.url = url.clone();
                            }
                            let u = NSURL::URLWithString(&NSString::from_str(&url))
                                .ok_or("Not an address.")?;
                            p.view
                                .loadRequest(&NSURLRequest::requestWithURL(&u));
                        }
                        Command::Back => {
                            p.view.goBack();
                        }
                        Command::Forward => {
                            p.view.goForward();
                        }
                        Command::Reload => {
                            p.view.reload();
                        }
                        Command::Stop => p.view.stopLoading(),
                        Command::CancelPoint => {
                            p.view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                                &NSString::from_str(locust_core::browser_point::BROWSER_POINT_CANCEL),
                                None,
                                &WKContentWorld::worldWithName(&NSString::from_str(POINT_WORLD), mtm),
                                None,
                            );
                        }
                        Command::Point { reply } => point(&p.view, reply, mtm),
                        Command::Evaluate {
                            script,
                            expected_url,
                            cancel,
                            reply,
                        } => {
                            let current = p
                                .view
                                .URL()
                                .and_then(|u| u.absoluteString())
                                .map(|s| s.to_string())
                                .unwrap_or_default();
                            if current != expected_url
                                || cancel.load(std::sync::atomic::Ordering::Relaxed)
                            {
                                let _ = reply.send(Err(
                                    "The page changed or the turn ended. Nothing was changed."
                                        .into(),
                                ));
                                continue;
                            }
                            let callback = block2::RcBlock::new(
                                move |result: *mut objc2::runtime::AnyObject,
                                      error: *mut objc2_foundation::NSError| {
                                    let answer = if !error.is_null() {
                                        Err(
                                            "The browser action did not complete. Nothing was retried."
                                                .into(),
                                        )
                                    } else {
                                        result
                                            .as_ref()
                                            .and_then(|v| v.downcast_ref::<NSString>())
                                            .ok_or_else(|| {
                                                "The page did not return a browser result."
                                                    .to_owned()
                                            })
                                            .and_then(|s| {
                                                serde_json::from_str(&s.to_string())
                                                    .map_err(|e| e.to_string())
                                            })
                                    };
                                    let _ = reply.send(answer);
                                },
                            );
                            p.view
                                .evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                                    &NSString::from_str(&script),
                                    None,
                                    &WKContentWorld::worldWithName(
                                        &NSString::from_str("locust-native-tools"),
                                        mtm,
                                    ),
                                    Some(&callback),
                                );
                        }
                    }
                }
            }
        }
        let mut changed=false;
        window.with_raw_handle(|handle|{
            let rune::raw_window_handle::RawWindowHandle::AppKit(handle)=handle.as_raw()else{return;};
            // Borrow parent only inside with_raw_handle, as Rune requires.
            let parent=unsafe {&*handle.ns_view.as_ptr().cast::<NSView>()};
            let mut h=crate::invariants::lock(shared);
            let mut overlay_page = None;
            let zoom = h.zoom;
            for (id,p) in &mut n.pages {unsafe {
                if !h.mount_matches(*id, p.mount.as_deref()) {
                    if let Some(frame) = &p.frame { frame.setHidden(true); }
                    p.view.setHidden(true);
                    continue;
                }
                let place=h.places.as_ref().map(|places|places.get(id).map(|place|place.in_window(zoom)));
                let cut=place.map(|place|place.and_then(|place|place.cut()));
                let here=match &place{Some(place)=>place.is_some(),None=>h.active==Some(*id)&&h.rect[2]>0.&&h.rect[3]>0.};
                let visible=p.ready.get()&&!h.occluded&&h.open&&h.refusal.is_none()&&here;
                let outer: &NSView = match &p.frame { Some(frame) => frame, None => &p.view };
                if outer.superview().is_none() { parent.addSubview(outer); over_the_drawing(outer, PAGE_Z); p.layout = Default::default(); }
                let [x,y,w,height]=match cut{Some(cut)=>cut.map_or([0.;4],|(seen,_)|seen),None=>crate::browser::in_window(h.rect, zoom)};
                let larger=if grows{f64::from(zoom)}else{1.};
                if p.zoom!=larger{p.view.setPageZoom(larger);p.zoom=larger;}
                let y=if parent.isFlipped(){y as f64}else{parent.bounds().size.height-y as f64-height as f64};
                p.layout.apply([x as f64,y,w.max(0.) as f64,height.max(0.) as f64], |[x,y,w,height]| {
                    outer.setFrame(NSRect::new(NSPoint::new(x,y),NSSize::new(w,height)));
                });
                if let (Some(frame), Some(Some(place))) = (&p.frame, place) {
                    // A plain NSView counts up from its bottom edge. A page that gives way to its picture keeps its size
                    // behind an empty frame: hidden, WebKit stops running its frames, and may have none ready when it is back.
                    let inside = match place.cut() {
                        // WebKit draws whole points and leaves its own ground in what is over, so the page is a part of a
                        // point larger than its card, which cuts it.
                        Some((seen, [left, top, wide, tall])) => [left, seen[3] - top - tall.ceil(), wide.ceil(), tall.ceil()],
                        None => [0., 0., place.rect[2].ceil(), place.rect[3].ceil()],
                    };
                    p.inside.apply(inside.map(f64::from), |[x,y,w,height]| {
                        p.view.setFrame(NSRect::new(NSPoint::new(x,y),NSSize::new(w,height)));
                    });
                    let corners = place.corners();
                    if p.round != Some(corners) { card::round(frame, corners); p.round = Some(corners); }
                    frame.setHidden(!visible);
                } else if let Some(frame) = &p.frame { frame.setHidden(true); }
                if (!visible||cut==Some(None))&& let Some(window)=parent.window()&& window.firstResponder().and_then(|r|r.downcast::<NSView>().ok()).is_some_and(|v|v.isDescendantOf(&p.view)){window.makeFirstResponder(Some(parent));}
                p.view.setHidden(!visible);
                if visible && hint.is_some() { overlay_page = Some((*id, p.view.clone())); }
                let url=p.view.URL().and_then(|u|u.absoluteString()).map(|s|s.to_string()).unwrap_or_default();
                let loading=p.view.isLoading();
                if !url.is_empty() && (!loading || url != "about:blank") && !h.observed_page_url(*id, p.mount.as_deref(), &url) {
                    if let Some(frame) = &p.frame { frame.setHidden(true); }
                    p.view.setHidden(true);
                    changed = true;
                    continue;
                }
                if let Some(t)=h.tabs.iter_mut().find(|t|t.id==*id){
                    let title=p.view.title().map(|t|t.to_string()).unwrap_or_else(||"New tab".into());
                    let back=p.view.canGoBack();let forward=p.view.canGoForward();
                    if !url.is_empty()&&t.url!=url {t.url=url;changed=true;}
                    if (t.title.as_str(),t.loading,t.back,t.forward)!=(title.as_str(),loading,back,forward){t.title=title;t.loading=loading;t.back=back;t.forward=forward;changed=true;}
                }
                let _keep_delegate_alive=&p.delegate;
            }}
            if let (Some(paint), Some((id, page))) = (hint, overlay_page) {
                n.hint.get_or_insert_with(|| floating_hint::Overlay::new(mtm)).show(parent, &page, id, &paint.in_window(zoom));
            } else if let Some(overlay) = &n.hint { overlay.hide(); }
        })?;
        Ok(changed)
    })
}

/// The content world pointing runs in: the page's DOM, none of its script's own names. A part's source is read from
/// the `data-*` attributes a dev server writes; React's and Vue's expandos live in the page's world and are not seen.
const POINT_WORLD: &str = "locust-native-point";

/// What pointing asks of a page (Electron's `BrowserPointPage`, main/browser-point.ts:196): the live web view, or a
/// made-up page in a test. Each answer comes once, on the main thread.
#[allow(non_snake_case)] // WebKit's own name for the call.
trait PointView: Clone + 'static {
    /// Give the picker the page keyboard before it starts (FileViewer.tsx:127).
    fn take_keyboard(&self);
    /// The page's address; none when the page is gone.
    fn address(&self) -> Option<String>;
    /// Runs `body` as a function body in `POINT_WORLD`: the JSON string it returned, read (none when it said something
    /// else), or `Err` when it failed.
    fn callAsyncJavaScript(&self, body: &str, mtm: MainThreadMarker, done: impl Fn(Result<Option<serde_json::Value>, ()>) + 'static);
    /// A PNG of `rect` alone; none when it could not be taken.
    fn photograph(&self, rect: locust_core::browser_point::Rect, mtm: MainThreadMarker, done: impl Fn(Option<Vec<u8>>) + 'static);
}

impl PointView for Retained<WKWebView> {
    fn take_keyboard(&self) {
        // A hidden/replaced tab must never steal the keyboard from the page now shown.
        let view: &NSView = self;
        if !view.isHidden() && let Some(window) = view.window() {
            window.makeFirstResponder(Some(view));
        }
    }

    fn address(&self) -> Option<String> {
        let url = unsafe { self.URL() }?;
        Some(url.absoluteString().map(|s| s.to_string()).unwrap_or_default())
    }

    fn callAsyncJavaScript(&self, body: &str, mtm: MainThreadMarker, done: impl Fn(Result<Option<serde_json::Value>, ()>) + 'static) {
        let after = block2::RcBlock::new(move |result: *mut objc2::runtime::AnyObject, error: *mut objc2_foundation::NSError| {
            if !error.is_null() {
                return done(Err(()));
            }
            let said = unsafe { result.as_ref() }.and_then(|said| said.downcast_ref::<NSString>()).map(|said| said.to_string());
            done(Ok(said.and_then(|said| serde_json::from_str(&said).ok())));
        });
        unsafe {
            self.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
                &NSString::from_str(body),
                None,
                None,
                &WKContentWorld::worldWithName(&NSString::from_str(POINT_WORLD), mtm),
                Some(&after),
            );
        }
    }

    fn photograph(&self, rect: locust_core::browser_point::Rect, mtm: MainThreadMarker, done: impl Fn(Option<Vec<u8>>) + 'static) {
        let taken = block2::RcBlock::new(move |image: *mut objc2_app_kit::NSImage, _error: *mut objc2_foundation::NSError| {
            let png = unsafe { image.as_ref() }
                .and_then(|image| image.TIFFRepresentation())
                .and_then(|tiff| objc2_app_kit::NSBitmapImageRep::imageRepWithData(&tiff))
                .and_then(|rep| unsafe { rep.representationUsingType_properties(objc2_app_kit::NSBitmapImageFileType::PNG, &NSDictionary::new()) })
                .map(|data| data.to_vec());
            done(png);
        });
        unsafe {
            let config = WKSnapshotConfiguration::new(mtm);
            // The page measures in its own pixels, the picture is cut in the view's points (browser-point.ts:206 `zoomOf`).
            let zoom = self.pageZoom();
            config.setRect(NSRect::new(NSPoint::new(rect.x * zoom, rect.y * zoom), NSSize::new(rect.width * zoom, rect.height * zoom)));
            config.setAfterScreenUpdates(true);
            self.takeSnapshotWithConfiguration_completionHandler(Some(&config), &taken);
        }
    }
}

/// Electron's `pointInBrowser` in this page: Locust's probe, then its picker, each awaited, and never another script;
/// what to answer, and whether a picture may be taken, is `browser_point::point_answer`'s, and the picture is of that
/// rect alone.
fn point(view: &impl PointView, reply: std::sync::mpsc::SyncSender<locust_core::browser_point::PointAnswer>, mtm: MainThreadMarker) {
    use locust_core::browser_point::{BROWSER_PICKER_SCRIPT, BROWSER_POINT_PROBE, PointAnswer, point_answer};
    view.take_keyboard();
    let url = view.address().unwrap_or_default();
    let probe = format!("return JSON.stringify({BROWSER_POINT_PROBE})");
    let picker = format!("return {BROWSER_PICKER_SCRIPT}.then(function (picked) {{ return JSON.stringify(picked === undefined ? null : picked) }})");
    let shown = view.clone();
    view.callAsyncJavaScript(&probe, mtm, move |said| {
        let said = said.ok().flatten();
        if said != Some(serde_json::Value::Bool(true)) {
            let _ = reply.send(point_answer(said.as_ref(), Err(()), false, &url, |_| None));
            return;
        }
        let (reply, url, page) = (reply.clone(), url.clone(), shown.clone());
        shown.callAsyncJavaScript(&picker, mtm, move |picked| {
            let place = Cell::new(None);
            let answer = point_answer(Some(&serde_json::Value::Bool(true)), picked.as_ref().map(Option::as_ref).map_err(|_| ()), page.address().is_none(), &url, |rect| {
                place.set(Some(rect));
                None
            });
            let (PointAnswer::Picked { point, .. }, Some(rect)) = (&answer, place.get()) else {
                let _ = reply.send(answer);
                return;
            };
            let (point, reply) = (point.clone(), reply.clone());
            page.photograph(rect, mtm, move |png| {
                let _ = reply.send(PointAnswer::Picked { point: point.clone(), png });
            });
        });
    });
}

#[cfg(test)]
#[path = "browser_mac_point_tests.rs"]
mod browser_mac_point_tests;
