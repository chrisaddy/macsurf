// See LICENSE file for copyright and license details.
//
// A Buffer is one page: a WKWebView and its state, as a buffer in vim.
// A window (Client) shows one buffer; the others stay loaded and hidden.
// The Buffer is the delegate of its web view.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::{self, NonNull};

use block2::{DynBlock, RcBlock};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, Bool, ProtocolObject, Sel};
use objc2::{define_class, msg_send, sel, ClassType, DefinedClass, MainThreadOnly, Message};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAppearance, NSAppearanceCustomization,
    NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSAutoresizingMaskOptions,
    NSModalResponse, NSModalResponseOK, NSOpenPanel, NSTextField,
};
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSError, NSKeyValueObservingOptions, NSObject,
    NSObjectNSKeyValueObserverRegistration, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
    NSURLAuthenticationChallenge, NSURLAuthenticationMethodServerTrust, NSURLCredential,
    NSURLErrorFailingURLErrorKey, NSURLRequest, NSURLResponse,
    NSURLSessionAuthChallengeDisposition, NSURL,
};
use objc2_security::SecTrust;
use objc2_web_kit::{
    WKAudiovisualMediaTypes, WKDownload, WKDownloadDelegate, WKFrameInfo, WKMediaCaptureType,
    WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate,
    WKNavigationResponse, WKNavigationResponsePolicy, WKNavigationType, WKOpenPanelParameters,
    WKPermissionDecision, WKScriptMessage, WKScriptMessageHandler, WKSecurityOrigin,
    WKContentWorld, WKUIDelegate, WKUserContentController, WKUserScript, WKUserScriptInjectionTime, WKWebView,
    WKWebViewConfiguration, WKWebpagePreferences, WKWebsiteDataStore, WKWindowFeatures,
};

use crate::client::Client;
use crate::config::*;
use crate::types::*;
use crate::settings::{defconfig, is_address, searchuri, settings};
use crate::{noimages, opts, spawn, store, untilde};

/// Reports the link under the mouse, for the title bar.
const HOVERJS: &str = "(function(){var l=null;\
    document.addEventListener('mouseover',function(e){\
    var a=e.target.closest&&e.target.closest('a[href]');\
    var h=a?a.href:'';if(h!==l){l=h;\
    window.webkit.messageHandlers.surf.postMessage(h);}},true);\
    document.addEventListener('mouseout',function(e){\
    if(!e.relatedTarget&&l){l='';\
    window.webkit.messageHandlers.surf.postMessage('');}},true);\
    })();";

/// Hint mode (see hints.js). It runs in the client content world.
const HINTSJS: &str = include_str!("hints.js");

const OBSERVED: &[&str] = &["title", "estimatedProgress", "URL", "loading", "hasOnlySecureContent"];

thread_local! {
    /// Hosts where the https upgrade failed in this session.
    static HTTPONLY: RefCell<std::collections::HashSet<String>> =
        RefCell::new(std::collections::HashSet::new());
    static TICK: Cell<u64> = const { Cell::new(0) };
}

/// A counter that orders the buffers by last use.
pub fn tick() -> u64 {
    TICK.with(|t| {
        t.set(t.get() + 1);
        t.get()
    })
}

pub struct Ivars {
    pub cfg: Cell<Config>,
    /// Parameters that a toggle key changed; uri parameters keep away.
    pub modified: Cell<Params>,
    view: OnceCell<Retained<WKWebView>>,
    client: OnceCell<Weak<Client>>,
    pub overtitle: RefCell<Option<String>>,
    pub erroruri: RefCell<Option<Retained<NSURL>>>,
    pub tlserr: Cell<bool>,
    pub errorpage: Cell<bool>,
    /// When the window last showed this buffer (see tick).
    pub used: Cell<u64>,
    /// The files of the downloads of this buffer, by WKDownload, for the
    /// quarantine flag when they finish.
    downloads: RefCell<HashMap<usize, std::path::PathBuf>>,
    /// The http uri of a load that surf changed to https, until the load
    /// commits or fails.
    upgraded: RefCell<Option<String>>,
    /// Hint mode is on. It stays on across page loads.
    pub hints: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SurfBuffer"]
    #[ivars = Ivars]
    pub struct Buffer;

    impl Buffer {
        /// The master key that protects the WebCrypto keys that pages keep
        /// (WebKit private API). With no answer here, WebKit uses the
        /// keychain, which can wait for a password prompt and block the page.
        #[unsafe(method_id(_webCryptoMasterKeyForWebView:))]
        fn webcryptokey(&self, _v: &WKWebView) -> Option<Retained<NSData>> {
            Some(NSData::with_bytes(&store::webcryptokey()))
        }

        #[unsafe(method(_webCryptoMasterKeyForWebView:completionHandler:))]
        fn webcryptokey_async(&self, _v: &WKWebView, done: &DynBlock<dyn Fn(*mut NSData)>) {
            let key = NSData::with_bytes(&store::webcryptokey());
            done.call((Retained::as_ptr(&key) as *mut _,));
        }

        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe(&self, _k: Option<&NSString>, _o: Option<&AnyObject>,
                   _c: Option<&NSDictionary>, _ctx: *mut c_void) {
            self.updatetitle();
        }
    }

    unsafe impl NSObjectProtocol for Buffer {}

    unsafe impl WKScriptMessageHandler for Buffer {
        /// "surf": the link under the mouse. "surfcmd": a command from a
        /// surfer:// page (pages.rs). "surfhints": "off" when hint
        /// mode stops itself, or "open:<uri>" for a new buffer.
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn did_receive_message(&self, _uc: &WKUserContentController, m: &WKScriptMessage) {
            let name = unsafe { m.name() }.to_string();
            if name == "surfcmd" {
                // A command from a surfer:// page; see pages.rs.
                return crate::pages::command(self, m);
            }
            let body = unsafe { m.body() };
            let Ok(s) = body.downcast::<NSString>() else { return };
            let s = s.to_string();
            if name == "surfhints" {
                if s == "off" {
                    self.ivars().hints.set(false);
                    self.updatetitle();
                } else if let Some(uri) = s.strip_prefix("open:") {
                    if let Some(c) = self.client() {
                        c.addbuffer(None, false).loaduri(uri);
                    }
                }
                return;
            }
            *self.ivars().overtitle.borrow_mut() = Some(s);
            self.updatetitle();
        }
    }

    unsafe impl WKNavigationDelegate for Buffer {
        #[unsafe(method(webView:decidePolicyForNavigationAction:preferences:decisionHandler:))]
        fn decide_action(&self, _v: &WKWebView, na: &WKNavigationAction,
                         prefs: &WKWebpagePreferences,
                         dh: &DynBlock<dyn Fn(WKNavigationActionPolicy,
                                              NonNull<WKWebpagePreferences>)>) {
            let cancel = || dh.call((WKNavigationActionPolicy::Cancel, NonNull::from(prefs)));
            let url = unsafe { na.request().URL() };
            let uri = url.as_ref().and_then(|u| u.absoluteString()).map(|s| s.to_string());
            let scheme = url.as_ref().and_then(|u| u.scheme())
                .map(|s| s.to_string().to_lowercase());

            if let (Some(scheme), Some(uri)) = (&scheme, &uri) {
                if !["http", "https", "file", "about", "data", "blob", "javascript", "surfer"]
                    .contains(&scheme.as_str()) {
                    let mut argv: Vec<&str> = PLUMB.to_vec();
                    argv.push(uri);
                    spawn(&argv);
                    return cancel();
                }
            }

            if unsafe { na.navigationType() } == WKNavigationType::LinkActivated {
                let m = unsafe { na.modifierFlags() }.0 & MODMASK;
                // WebKit gives the button as an index or as a mask.
                let b = match unsafe { na.buttonNumber() } {
                    2 | 4 => BTN_MIDDLE,
                    _ => BTN_LEFT,
                };
                let bt = BUTTONS.iter().find(|bt| bt.t == OnLink && bt.b == b && bt.m == m);
                if let (Some(bt), Some(c)) = (bt, self.client()) {
                    (bt.f)(&c, &bt.a, uri.as_deref());
                    return cancel();
                }
            }

            let main = unsafe { na.targetFrame() }.is_some_and(|f| unsafe { f.isMainFrame() });
            // A cleaner uri for the same page: no tracking parameters, and
            // https in place of http. The view loads it in place of this one.
            if let (true, Some(u)) = (main, uri.as_deref()) {
                if let Some(better) = self.betteruri(u) {
                    dh.call((WKNavigationActionPolicy::Cancel, NonNull::from(prefs)));
                    if let Some(nu) = NSURL::URLWithString(&ns(&better)) {
                        unsafe { self.view().loadRequest(&NSURLRequest::requestWithURL(&nu)) };
                    }
                    return;
                }
            }
            if main && !self.ivars().errorpage.get() {
                self.seturiparameters(uri.as_deref());
                unsafe { prefs.setAllowsContentJavaScript(self.cfg().javascript) };
            }
            dh.call((WKNavigationActionPolicy::Allow, NonNull::from(prefs)));
        }

        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn decide_response(&self, _v: &WKWebView, nr: &WKNavigationResponse,
                           dh: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>) {
            let download = unsafe { nr.isForMainFrame() && !nr.canShowMIMEType() };
            dh.call((if download {
                WKNavigationResponsePolicy::Download
            } else {
                WKNavigationResponsePolicy::Allow
            },));
        }

        #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
        fn action_download(&self, _v: &WKWebView, _na: &WKNavigationAction, d: &WKDownload) {
            unsafe { d.setDelegate(Some(ProtocolObject::from_ref(self))) };
        }

        #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
        fn response_download(&self, _v: &WKWebView, _nr: &WKNavigationResponse, d: &WKDownload) {
            unsafe { d.setDelegate(Some(ProtocolObject::from_ref(self))) };
        }

        #[unsafe(method(webView:didStartProvisionalNavigation:))]
        fn did_start(&self, _v: &WKWebView, _n: Option<&WKNavigation>) {
            crate::bench::event("start", self);
            if !self.ivars().errorpage.get() {
                self.ivars().tlserr.set(false);
            }
            *self.ivars().overtitle.borrow_mut() = None;
            self.updatetitle();
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn did_commit(&self, v: &WKWebView, _n: Option<&WKNavigation>) {
            crate::bench::event("commit", self);
            self.ivars().upgraded.take();
            // A later page load is no longer the error page.
            let uri = unsafe { v.URL() }.and_then(|u| u.absoluteString());
            if self.ivars().errorpage.get()
                && uri.is_some_and(|u| u.to_string() != "about:blank") {
                self.ivars().errorpage.set(false);
            }
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn did_finish(&self, _v: &WKWebView, _n: Option<&WKNavigation>) {
            crate::bench::event("finish", self);
            if crate::bench::active() {
                crate::bench::finished(self);
            }
            if !self.ivars().errorpage.get() && !self.isprivate() {
                if let Some(uri) = self.uri().filter(|u| {
                    ["http://", "https://", "file://"].iter().any(|p| u.starts_with(p))
                }) {
                    store::visit(&uri, &self.title().unwrap_or_default());
                }
            }
            // A new page has no labels yet.
            if self.ivars().hints.get() {
                self.sethints(true);
            }
            self.updatetitle();
        }

        /// A load that failed after the page started to show.
        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn did_fail_late(&self, _v: &WKWebView, _n: Option<&WKNavigation>, e: &NSError) {
            crate::bench::event(&format!("fail {} {}", e.domain(), e.code()), self);
            if crate::bench::active() {
                crate::bench::finished(self);
            }
            self.updatetitle();
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn did_fail(&self, _v: &WKWebView, _n: Option<&WKNavigation>, e: &NSError) {
            crate::bench::event(&format!("failprov {} {}", e.domain(), e.code()), self);
            let domain = e.domain().to_string();
            // Cancelled, or the load turned into a download.
            if (domain == "NSURLErrorDomain" && e.code() == -999)
                || domain == "WebKitErrorDomain" {
                self.updatetitle();
                return;
            }
            let uri = unsafe { e.userInfo().objectForKey(NSURLErrorFailingURLErrorKey) }
                .and_then(|o| o.downcast::<NSURL>().ok());
            // An https upgrade that failed: load the http page once, and
            // do not upgrade that host again in this session.
            if let Some(http) = self.ivars().upgraded.take() {
                let host = http.split("://").nth(1).and_then(|r| r.split(['/', ':']).next())
                    .unwrap_or("").to_string();
                HTTPONLY.with_borrow_mut(|h| h.insert(host));
                if let Some(nu) = NSURL::URLWithString(&ns(&http)) {
                    unsafe { self.view().loadRequest(&NSURLRequest::requestWithURL(&nu)) };
                    return;
                }
            }
            self.showerror(uri, e);
        }

        #[unsafe(method(webView:didReceiveAuthenticationChallenge:completionHandler:))]
        fn challenge(&self, _v: &WKWebView, ch: &NSURLAuthenticationChallenge,
                     done: &DynBlock<dyn Fn(NSURLSessionAuthChallengeDisposition,
                                           *mut NSURLCredential)>) {
            // WebKit gives proxy objects that forward these methods, so
            // the method checks of debug builds do not find them.
            let ch: &AnyObject = ch;
            let space = unsafe { rawsend(ch, sel!(protectionSpace)) };
            let method = unsafe { rawsend(space, sel!(authenticationMethod)) }
                as *const NSString;
            let trust = unsafe { rawsend(space, sel!(serverTrust)) } as *const SecTrust;
            let servertrust = unsafe { method.as_ref() }
                .is_some_and(|m| m == unsafe { NSURLAuthenticationMethodServerTrust });

            if let (true, Some(trust)) = (servertrust, unsafe { trust.as_ref() }) {
                if !unsafe { trust.evaluate_with_error(ptr::null_mut()) } {
                    self.ivars().tlserr.set(true);
                    if !self.cfg().strict_tls {
                        let cred: Retained<NSURLCredential> = unsafe {
                            msg_send![NSURLCredential::class(), credentialForTrust: trust]
                        };
                        done.call((NSURLSessionAuthChallengeDisposition::UseCredential,
                                   Retained::as_ptr(&cred) as *mut _));
                        return;
                    }
                }
            }
            done.call((NSURLSessionAuthChallengeDisposition::PerformDefaultHandling,
                       ptr::null_mut()));
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn terminated(&self, v: &WKWebView) {
            eprintln!("web process terminated");
            unsafe { v.reload() };
        }
    }

    unsafe impl WKDownloadDelegate for Buffer {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        fn download_destination(&self, d: &WKDownload, _r: &NSURLResponse, name: &NSString,
                                done: &DynBlock<dyn Fn(*mut NSURL)>) {
            let dir = untilde(&settings().download_dir);
            let _ = std::fs::create_dir_all(&dir);
            let name = name.to_string();
            let name = std::path::Path::new(&name).file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| "download".into());
            let p = std::path::Path::new(&name);
            let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let ext = p.extension().map(|s| s.to_string_lossy().into_owned());

            let mut path = std::path::Path::new(&dir).join(&name);
            let mut i = 1;
            while path.exists() {
                let n = match &ext {
                    Some(e) => format!("{stem}-{i}.{e}"),
                    None => format!("{stem}-{i}"),
                };
                path = std::path::Path::new(&dir).join(n);
                i += 1;
            }

            eprintln!("surfer: download {}", path.display());
            self.ivars().downloads.borrow_mut().insert(d as *const _ as usize, path.clone());
            let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
            done.call((Retained::as_ptr(&url) as *mut _,));
        }

        #[unsafe(method(downloadDidFinish:))]
        fn download_finished(&self, d: &WKDownload) {
            let path = self.ivars().downloads.borrow_mut().remove(&(d as *const _ as usize));
            if let Some(path) = path {
                quarantine(&path);
                eprintln!("surfer: download finished: {}", path.display());
            }
        }

        #[unsafe(method(download:didFailWithError:resumeData:))]
        fn download_failed(&self, d: &WKDownload, e: &NSError, _rd: Option<&NSData>) {
            self.ivars().downloads.borrow_mut().remove(&(d as *const _ as usize));
            eprintln!("surfer: download failed: {}", e.localizedDescription());
        }
    }

    unsafe impl WKUIDelegate for Buffer {
        /// A link with a target (target="_blank") opens in a new buffer, on
        /// the screen or in the background (target_blank in config.toml).
        /// A window that a script opens, for example a login popup, is
        /// always shown at once.
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn create_view(&self, _v: &WKWebView, conf: &WKWebViewConfiguration,
                       na: &WKNavigationAction, _wf: &WKWindowFeatures)
            -> Option<Retained<WKWebView>> {
            // No early return: the macro wraps the body of this method.
            let link = unsafe { na.navigationType() } == WKNavigationType::LinkActivated;
            let show = !link || settings().target_blank != "background";
            self.client().map(|c| c.addbuffer(Some(conf), show).view().clone())
        }

        #[unsafe(method(webViewDidClose:))]
        fn did_close(&self, _v: &WKWebView) {
            if let Some(c) = self.client() {
                c.closebuffer(self);
            }
        }

        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn alert(&self, _v: &WKWebView, msg: &NSString, _f: &WKFrameInfo,
                 done: &DynBlock<dyn Fn()>) {
            let Some(c) = self.client() else { return done.call(()) };
            let done = done.copy();
            let a = NSAlert::new(self.mtm());
            a.setMessageText(msg);
            let cb = RcBlock::new(move |_r: NSModalResponse| done.call(()));
            a.beginSheetModalForWindow_completionHandler(c.win(), Some(&cb));
        }

        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn confirm(&self, _v: &WKWebView, msg: &NSString, _f: &WKFrameInfo,
                   done: &DynBlock<dyn Fn(Bool)>) {
            let Some(c) = self.client() else { return done.call((Bool::NO,)) };
            let done = done.copy();
            let a = NSAlert::new(self.mtm());
            a.setMessageText(msg);
            a.addButtonWithTitle(&NSString::from_str("OK"));
            a.addButtonWithTitle(&NSString::from_str("Cancel"));
            let cb = RcBlock::new(move |r: NSModalResponse| {
                done.call((Bool::new(r == NSAlertFirstButtonReturn),))
            });
            a.beginSheetModalForWindow_completionHandler(c.win(), Some(&cb));
        }

        #[unsafe(method(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:))]
        fn text_input(&self, _v: &WKWebView, msg: &NSString, def: Option<&NSString>,
                      _f: &WKFrameInfo, done: &DynBlock<dyn Fn(*mut NSString)>) {
            let Some(c) = self.client() else { return done.call((ptr::null_mut(),)) };
            let mtm = self.mtm();
            let done = done.copy();
            let a = NSAlert::new(mtm);
            let empty = NSString::new();
            let t = NSTextField::textFieldWithString(def.unwrap_or(&empty), mtm);
            t.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(300.0, 24.0)));
            a.setMessageText(msg);
            a.setAccessoryView(Some(&t));
            a.addButtonWithTitle(&NSString::from_str("OK"));
            a.addButtonWithTitle(&NSString::from_str("Cancel"));
            let cb = RcBlock::new(move |r: NSModalResponse| {
                if r == NSAlertFirstButtonReturn {
                    let s = t.stringValue();
                    done.call((Retained::as_ptr(&s) as *mut _,));
                } else {
                    done.call((ptr::null_mut(),));
                }
            });
            a.beginSheetModalForWindow_completionHandler(c.win(), Some(&cb));
        }

        #[unsafe(method(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:))]
        fn open_panel(&self, _v: &WKWebView, p: &WKOpenPanelParameters, _f: &WKFrameInfo,
                      done: &DynBlock<dyn Fn(*mut NSArray<NSURL>)>) {
            let Some(c) = self.client() else { return done.call((ptr::null_mut(),)) };
            let done = done.copy();
            let o = NSOpenPanel::openPanel(self.mtm());
            unsafe {
                o.setAllowsMultipleSelection(p.allowsMultipleSelection());
                o.setCanChooseDirectories(p.allowsDirectories());
            }
            let o2 = o.clone();
            let cb = RcBlock::new(move |r: NSModalResponse| {
                if r == NSModalResponseOK {
                    let urls = o2.URLs();
                    done.call((Retained::as_ptr(&urls) as *mut _,));
                } else {
                    done.call((ptr::null_mut(),));
                }
            });
            o.beginSheetModalForWindow_completionHandler(c.win(), &cb);
        }

        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn media_capture(&self, _v: &WKWebView, _o: &WKSecurityOrigin, _f: &WKFrameInfo,
                         t: WKMediaCaptureType, dh: &DynBlock<dyn Fn(WKPermissionDecision)>) {
            let c = self.cfg();
            let ok = match t {
                WKMediaCaptureType::Camera => c.access_webcam,
                WKMediaCaptureType::Microphone => c.access_microphone,
                _ => c.access_webcam && c.access_microphone,
            };
            dh.call((if ok { WKPermissionDecision::Grant } else { WKPermissionDecision::Deny },));
        }
    }
);

/// Sets the quarantine flag on a downloaded file, as Safari does, so that
/// Gatekeeper checks an app or script from the web before it runs.
fn quarantine(path: &std::path::Path) {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let Ok(p) = CString::new(path.as_os_str().as_bytes()) else { return };
    // Flags 0081: downloaded, not yet opened; the time; the program.
    let value = format!("0081;{:08x};surfer;", store::now());
    let r = unsafe {
        libc::setxattr(p.as_ptr(), c"com.apple.quarantine".as_ptr(),
                       value.as_ptr().cast(), value.len(), 0, 0)
    };
    if r != 0 {
        eprintln!("surfer: {}: no quarantine flag: {}", path.display(),
                  std::io::Error::last_os_error());
    }
}

/// Sends a message that takes no arguments and returns an object, with no
/// method checks. The result is not retained.
unsafe fn rawsend(o: *const AnyObject, s: Sel) -> *const AnyObject {
    if o.is_null() {
        return ptr::null();
    }
    let f: unsafe extern "C-unwind" fn(*const AnyObject, Sel) -> *const AnyObject =
        unsafe { std::mem::transmute(objc2::ffi::objc_msgSend as unsafe extern "C-unwind" fn()) };
    unsafe { f(o, s) }
}

pub fn ns(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;")
}

/// s as a JavaScript string literal.
pub fn jsstring(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for ch in s.chars() {
        match ch {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\u{2028}' => o.push_str("\\u2028"),
            '\u{2029}' => o.push_str("\\u2029"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

thread_local! {
    static REGEXES: RefCell<HashMap<&'static str, Option<regex::Regex>>> =
        RefCell::new(HashMap::new());
}

/// Compiles each regex in config.rs once.
fn matches(re: &'static str, s: &str) -> bool {
    REGEXES.with_borrow_mut(|m| {
        m.entry(re)
            .or_insert_with(|| match regex::Regex::new(re) {
                Ok(r) => Some(r),
                Err(e) => {
                    eprintln!("Could not compile regex: {re}: {e}");
                    None
                }
            })
            .as_ref()
            .is_some_and(|r| r.is_match(s))
    })
}

/// The uri for what the user typed: a uri, a file, a host name, or else
/// words to search for.
fn makeuri(s: &str) -> Option<Retained<NSURL>> {
    let s = s.trim();
    for p in ["http://", "https://", "file://", "about:", "data:", "surfer:"] {
        if s.starts_with(p) {
            return NSURL::URLWithString(&ns(s));
        }
    }
    if let Ok(path) = std::fs::canonicalize(untilde(s)) {
        return Some(NSURL::fileURLWithPath(&ns(&path.to_string_lossy())));
    }
    if is_address(s) {
        let s = if s.contains("://") { s.to_string() } else { format!("https://{s}") };
        if let Some(u) = NSURL::URLWithString(&ns(&s)) {
            return Some(u);
        }
    }
    NSURL::URLWithString(&ns(&searchuri(s)))
}

impl Buffer {
    /// Makes a buffer for window c. conf is the configuration that WebKit
    /// gives for a window that a page opens.
    /// With private, the buffer keeps its cookies, cache and storage in
    /// memory only, and writes no history.
    pub fn new(c: &Retained<Client>, conf: Option<&WKWebViewConfiguration>,
               private: bool) -> Retained<Buffer> {
        let mtm = c.mtm();
        let mut cfg = defconfig();
        opts().cli.apply(&mut cfg);

        let this = Buffer::alloc(mtm).set_ivars(Ivars {
            cfg: Cell::new(cfg),
            modified: Cell::new(Params::NONE),
            view: OnceCell::new(),
            client: OnceCell::new(),
            overtitle: RefCell::new(None),
            erroruri: RefCell::new(None),
            tlserr: Cell::new(false),
            errorpage: Cell::new(false),
            used: Cell::new(0),
            downloads: RefCell::new(HashMap::new()),
            upgraded: RefCell::new(None),
            hints: Cell::new(false),
        });
        let b: Retained<Buffer> = unsafe { msg_send![super(this), init] };
        let _ = b.ivars().client.set(Weak::from_retained(c));

        let conf = match conf {
            Some(conf) => Message::retain(conf),
            None => unsafe {
                let conf = WKWebViewConfiguration::new(mtm);
                conf.setWebsiteDataStore(&*if cfg.ephemeral || private {
                    WKWebsiteDataStore::nonPersistentDataStore(mtm)
                } else {
                    WKWebsiteDataStore::defaultDataStore(mtm)
                });
                let set = settings();
                let appname = if set.surfer_useragent {
                    format!("{} surfer/{}", set.ua_appname, crate::VERSION)
                } else {
                    set.ua_appname.clone()
                };
                conf.setApplicationNameForUserAgent(Some(&ns(&appname)));
                conf.setMediaTypesRequiringUserActionForPlayback(if cfg.media_manual_play {
                    WKAudiovisualMediaTypes::All
                } else {
                    WKAudiovisualMediaTypes::None
                });
                conf.preferences().setElementFullscreenEnabled(true);
                // In bench mode, pages run in a window in the background;
                // WebKit must not suspend them there.
                if std::env::var_os("SURFER_BENCH").is_some() {
                    conf.preferences().setInactiveSchedulingPolicy(
                        objc2_web_kit::WKInactiveSchedulingPolicy::None);
                }
                // WebKit's list of hosts that are known to have https.
                conf.setUpgradeKnownHostsToHTTPS(true);
                crate::pages::register(&conf);
                conf
            },
        };
        unsafe {
            // Each buffer has its own scripts and styles.
            let uc = WKUserContentController::new(mtm);
            uc.addScriptMessageHandler_name(ProtocolObject::from_ref(&*b), &ns("surf"));
            uc.addScriptMessageHandler_name(ProtocolObject::from_ref(&*b), &ns("surfcmd"));
            uc.addScriptMessageHandler_contentWorld_name(ProtocolObject::from_ref(&*b),
                &WKContentWorld::defaultClientWorld(mtm), &ns("surfhints"));
            conf.setUserContentController(&uc);
        }

        let frame = c.viewframe();
        let view = unsafe {
            WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), frame, &conf)
        };
        view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable
            | NSAutoresizingMaskOptions::ViewHeightSizable);
        unsafe {
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*b)));
            view.setUIDelegate(Some(ProtocolObject::from_ref(&*b)));
            view.setAllowsBackForwardNavigationGestures(true);
            view.setAllowsMagnification(true);
            if let Some(ua) = &opts().useragent {
                view.setCustomUserAgent(Some(&ns(ua)));
            } else if !settings().user_agent.is_empty() {
                view.setCustomUserAgent(Some(&ns(&settings().user_agent)));
            }
            for k in OBSERVED {
                view.addObserver_forKeyPath_options_context(
                    &b, &ns(k), NSKeyValueObservingOptions::empty(), ptr::null_mut());
            }
        }
        let _ = b.ivars().view.set(view);

        b.setparameters();
        b.setusercontent(None);
        b
    }

    /// Stops the page and frees the web view.
    pub fn close(&self) {
        let v = self.view();
        unsafe {
            for k in OBSERVED {
                v.removeObserver_forKeyPath(self, &ns(k));
            }
            v.configuration().userContentController()
                .removeScriptMessageHandlerForName(&ns("surf"));
            v.configuration().userContentController()
                .removeScriptMessageHandlerForName(&ns("surfcmd"));
            v.configuration().userContentController()
                .removeScriptMessageHandlerForName_contentWorld(&ns("surfhints"),
                    &WKContentWorld::defaultClientWorld(self.mtm()));
            v.stopLoading();
            v.setNavigationDelegate(None);
            v.setUIDelegate(None);
        }
        v.removeFromSuperview();
    }

    pub fn client(&self) -> Option<Retained<Client>> {
        self.ivars().client.get().and_then(|w| w.load())
    }

    pub fn view(&self) -> &Retained<WKWebView> {
        self.ivars().view.get().expect("view")
    }

    pub fn cfg(&self) -> Config {
        self.ivars().cfg.get()
    }

    pub fn uri(&self) -> Option<String> {
        unsafe { self.view().URL() }
            .and_then(|u| u.absoluteString())
            .map(|s| s.to_string())
    }

    pub fn title(&self) -> Option<String> {
        unsafe { self.view().title() }.map(|s| s.to_string()).filter(|s| !s.is_empty())
    }

    /// Updates the window title, if the window shows this buffer.
    pub fn updatetitle(&self) {
        if let Some(c) = self.client() {
            if c.cur().is_some_and(|b| ptr::eq(&*b, self)) {
                c.updatetitle();
            }
        }
    }

    pub fn loaduri(&self, s: &str) {
        if s.is_empty() {
            return;
        }
        let Some(u) = makeuri(s) else {
            eprintln!("surfer: invalid uri: {s}");
            return;
        };
        let v = self.view();
        self.ivars().errorpage.set(false);
        unsafe {
            // A new address replaces a load that is not complete.
            if v.isLoading() {
                v.stopLoading();
            }
            if v.URL().is_some_and(|cur| cur.isEqual(Some(&u))) {
                self.reload(false);
            } else if u.isFileURL() {
                // Let the page read its own directory.
                let isdir = u.path().is_some_and(|p| {
                    std::path::Path::new(&p.to_string()).is_dir()
                });
                let dir = if isdir { Some(u.clone()) } else { u.URLByDeletingLastPathComponent() };
                v.loadFileURL_allowingReadAccessToURL(&u, dir.as_deref().unwrap_or(&u));
            } else {
                v.loadRequest(&NSURLRequest::requestWithURL(&u));
            }
        }
        self.updatetitle();
    }

    /// The text for the window title: the hovered link, the failed uri,
    /// the page title or the uri.
    pub fn name(&self) -> String {
        let iv = self.ivars();
        let over = iv.overtitle.borrow().clone().filter(|s| !s.is_empty());
        let erroruri = if iv.errorpage.get() {
            iv.erroruri.borrow().as_ref()
                .and_then(|u| u.absoluteString()).map(|s| s.to_string())
        } else {
            None
        };
        over.or(erroruri).or_else(|| self.title()).or_else(|| self.uri()).unwrap_or_default()
    }

    /// The indicators: capital letters for features that are on, then the
    /// TLS state of the page.
    /// True if the buffer keeps no data on disk: a private buffer, the
    /// ephemeral setting, or a popup of a private buffer.
    pub fn isprivate(&self) -> bool {
        unsafe { !self.view().configuration().websiteDataStore().isPersistent() }
    }

    pub fn indicators(&self) -> String {
        let v = self.view();
        let c = self.cfg();
        let flag = |on: bool, ch: char| if on { ch.to_ascii_uppercase() } else { ch };
        let t: String = [
            flag(c.block, 'a'),
            flag(c.load_images, 'i'),
            flag(c.javascript, 's'),
            flag(c.style, 'm'),
            flag(c.strict_tls, 't'),
            flag(c.dark_mode, 'd'),
        ].iter().collect();
        let t = if self.ivars().hints.get() { format!("NAV {t}") } else { t };
        let t = if self.isprivate() { format!("PRIVATE {t}") } else { t };

        let https = unsafe { v.URL() }
            .and_then(|u| u.scheme())
            .is_some_and(|s| s.to_string() == "https");
        let p = if !https {
            '-'
        } else if self.ivars().tlserr.get() || !unsafe { v.hasOnlySecureContent() } {
            'U'
        } else {
            'T'
        };

        let progress = (unsafe { v.estimatedProgress() } * 100.0) as i32;
        if unsafe { v.isLoading() } && progress != 100 {
            format!("[{progress}%] {t}:{p}")
        } else {
            format!("{t}:{p}")
        }
    }

    /// Sets the parameters for a page load of uri. Precedence, low to high:
    /// DEFCONFIG, config.toml, URIPARAMS, the command line, toggle keys.
    pub fn seturiparameters(&self, uri: Option<&str>) {
        let mut cfg = defconfig();
        if let Some(uri) = uri {
            if let Some(p) = URIPARAMS.iter().find(|p| matches(p.uri, uri)) {
                p.set.apply(&mut cfg);
            }
        }
        opts().cli.apply(&mut cfg);
        self.ivars().modified.get().apply(&mut cfg);
        self.ivars().cfg.set(cfg);

        self.setparameters();
        self.setusercontent(uri);
    }

    /// Applies the parameters that change the view at once.
    pub fn setparameters(&self) {
        let v = self.view();
        let c = self.cfg();
        unsafe {
            let name = if c.dark_mode { NSAppearanceNameDarkAqua } else { NSAppearanceNameAqua };
            v.setAppearance(NSAppearance::appearanceNamed(name).as_deref());
            v.setInspectable(c.inspector);
            v.setPageZoom(c.zoom_level);
        }
        self.updatetitle();
    }

    fn getstyle(uri: Option<&str>) -> Option<String> {
        if let Some(f) = &opts().stylefile {
            return std::fs::read_to_string(untilde(f)).ok();
        }
        let uri = uri.unwrap_or("");
        STYLES.iter()
            .find(|(re, _)| matches(re, uri))
            .and_then(|(_, file)| {
                let dir = untilde(&settings().style_dir);
                std::fs::read_to_string(std::path::Path::new(&dir).join(file)).ok()
            })
    }

    /// User scripts and content rules apply from the next page load.
    pub fn setusercontent(&self, uri: Option<&str>) {
        let mtm = self.mtm();
        let c = self.cfg();
        let script = |src: &str, t: WKUserScriptInjectionTime, main: bool| unsafe {
            WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
                WKUserScript::alloc(mtm), &ns(src), t, main)
        };
        unsafe {
            let uc = self.view().configuration().userContentController();
            uc.removeAllUserScripts();
            uc.removeAllContentRuleLists();

            uc.addUserScript(&script(HOVERJS, WKUserScriptInjectionTime::AtDocumentEnd, true));

            if c.style {
                if let Some(css) = Self::getstyle(uri) {
                    let js = format!(
                        "(function(){{var s=document.createElement('style');\
                         s.id='surf-style';s.textContent={};\
                         var a=function(){{(document.head||document.documentElement)\
                         .appendChild(s);}};\
                         if(document.documentElement)a();\
                         else document.addEventListener('readystatechange',a,\
                         {{once:true}});}})();", jsstring(&css));
                    uc.addUserScript(&script(&js, WKUserScriptInjectionTime::AtDocumentStart, false));
                }
            }

            let file = opts().scriptfile.clone().unwrap_or_else(|| settings().script_file.clone());
            if let Ok(js) = std::fs::read_to_string(untilde(&file)) {
                uc.addUserScript(&script(&js, WKUserScriptInjectionTime::AtDocumentEnd, true));
            }

            if c.block {
                if let Some(rules) = crate::block::rules() {
                    uc.addContentRuleList(&rules);
                }
            }

            if !c.load_images {
                if let Some(rules) = noimages().with_borrow(|n| n.clone()) {
                    uc.addContentRuleList(&rules);
                }
            }
        }
    }

    /// A better uri for a page load of u, or None: u with no tracking
    /// parameters (strip_params), and with https for http (https_upgrade),
    /// except for local hosts and hosts where https failed.
    fn betteruri(&self, u: &str) -> Option<String> {
        let set = settings();
        let mut out = u.to_string();
        if let Some((base, rest)) = u.split_once('?') {
            let (query, frag) = match rest.split_once('#') {
                Some((q, f)) => (q, Some(f)),
                None => (rest, None),
            };
            let strip = |k: &str| set.strip_params.iter().any(|p| match p.strip_suffix('*') {
                Some(prefix) => k.starts_with(prefix),
                None => k == p,
            });
            let kept: Vec<&str> = query.split('&')
                .filter(|kv| !kv.is_empty() && !strip(kv.split('=').next().unwrap_or("")))
                .collect();
            if kept.len() != query.split('&').filter(|kv| !kv.is_empty()).count() {
                out = base.to_string();
                if !kept.is_empty() {
                    out.push('?');
                    out.push_str(&kept.join("&"));
                }
                if let Some(f) = frag {
                    out.push('#');
                    out.push_str(f);
                }
            }
        }
        if set.https_upgrade {
            if let Some(rest) = out.strip_prefix("http://") {
                let host = rest.split(['/', ':', '?', '#']).next().unwrap_or("").to_lowercase();
                let local = host == "localhost" || host.ends_with(".local")
                    || host.ends_with(".localhost") || host.parse::<std::net::IpAddr>().is_ok()
                    || !host.contains('.');
                let failed = HTTPONLY.with_borrow(|h| h.contains(&host));
                if !local && !failed {
                    *self.ivars().upgraded.borrow_mut() = Some(out.clone());
                    out = format!("https://{rest}");
                }
            }
        }
        (out != u).then_some(out)
    }

    /// Reloads the page, or loads the failed uri again on an error page.
    pub fn reload(&self, fromorigin: bool) {
        let v = self.view();
        let iv = self.ivars();
        if iv.errorpage.get() {
            if let Some(u) = iv.erroruri.borrow().clone() {
                iv.errorpage.set(false);
                unsafe { v.loadRequest(&NSURLRequest::requestWithURL(&u)) };
                return;
            }
        }
        unsafe {
            if fromorigin {
                v.reloadFromOrigin();
            } else {
                v.reload();
            }
        }
    }

    /// Turns hint mode on or off. On, it labels the page again.
    pub fn sethints(&self, on: bool) {
        self.ivars().hints.set(on);
        let js = format!("{HINTSJS}\nwindow.__surfHints.set({on}, {});", jsstring(HINTCHARS));
        unsafe {
            self.view().evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                &ns(&js), None, &WKContentWorld::defaultClientWorld(self.mtm()), None);
        }
        self.updatetitle();
    }

    pub fn evalscript(&self, js: &str) {
        unsafe { self.view().evaluateJavaScript_completionHandler(&ns(js), None) };
    }

    fn showerror(&self, uri: Option<Retained<NSURL>>, e: &NSError) {
        let code = e.code();
        let hint = if self.cfg().strict_tls
            && e.domain().to_string() == "NSURLErrorDomain"
            && (-1206..=-1200).contains(&code) {
            "<p>The certificate is not trusted. Press Cmd-Shift-t to turn off strict TLS.</p>"
        } else {
            ""
        };
        let u = uri.as_ref().and_then(|u| u.absoluteString())
            .map(|s| s.to_string()).unwrap_or_default();
        let html = format!("<html><body><p>Could not load {}:</p><p>{}</p>{}</body></html>",
                           html_escape(&u), html_escape(&e.localizedDescription().to_string()),
                           hint);
        *self.ivars().erroruri.borrow_mut() = uri;
        unsafe { self.view().loadHTMLString_baseURL(&ns(&html), None) };
        self.ivars().errorpage.set(true);
    }
}
