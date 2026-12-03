// See LICENSE file for copyright and license details.
//
// A Client is one browser window: an NSWindow with a WKWebView and a
// prompt bar. It is also the delegate for all of them.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::{self, NonNull};

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, ProtocolObject, Sel};
use objc2::{
    define_class, msg_send, sel, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message,
};
use objc2_security::SecTrust;
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua,
    NSAppearanceNameDarkAqua, NSAutoresizingMaskOptions, NSBackingStoreType, NSControl,
    NSControlTextEditingDelegate, NSFocusRingType, NSFont, NSFontWeightRegular,
    NSModalResponse, NSModalResponseOK, NSOpenPanel, NSTextField, NSTextFieldDelegate,
    NSTextView, NSWindow, NSWindowCollectionBehavior, NSWindowDelegate, NSWindowStyleMask,
    NSWindowTabbingMode,
};
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSError, NSKeyValueObservingOptions,
    NSNotification, NSObject, NSObjectNSKeyValueObserverRegistration, NSObjectProtocol,
    NSPoint, NSRect, NSSize, NSString, NSURLAuthenticationChallenge,
    NSURLAuthenticationMethodServerTrust, NSURLCredential, NSURLErrorFailingURLErrorKey,
    NSURLRequest, NSURLResponse, NSURLSessionAuthChallengeDisposition, NSURL,
};
use objc2_web_kit::{
    WKAudiovisualMediaTypes, WKDownload, WKDownloadDelegate, WKFrameInfo, WKMediaCaptureType,
    WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate,
    WKNavigationResponse, WKNavigationResponsePolicy, WKNavigationType, WKOpenPanelParameters,
    WKPermissionDecision, WKScriptMessage, WKScriptMessageHandler, WKSecurityOrigin,
    WKUIDelegate, WKUserContentController, WKUserScript, WKUserScriptInjectionTime, WKWebView,
    WKWebViewConfiguration, WKWebpagePreferences, WKWebsiteDataStore, WKWindowFeatures,
};

use crate::actions::{find, reload};
use crate::config::*;
use crate::types::*;
use crate::{clients, noimages, opts, spawn, untilde};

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

const OBSERVED: &[&str] = &["title", "estimatedProgress", "URL", "loading", "hasOnlySecureContent"];

pub struct Ivars {
    pub cfg: Cell<Config>,
    /// Parameters that a toggle key changed; uri parameters keep away.
    pub modified: Cell<Params>,
    win: OnceCell<Retained<NSWindow>>,
    view: OnceCell<Retained<WKWebView>>,
    bar: OnceCell<Retained<NSTextField>>,
    pub overtitle: RefCell<Option<String>>,
    pub needle: RefCell<String>,
    pub erroruri: RefCell<Option<Retained<NSURL>>>,
    pub promptmode: Cell<Prompt>,
    pub tlserr: Cell<bool>,
    pub errorpage: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SurfClient"]
    #[ivars = Ivars]
    pub struct Client;

    impl Client {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe(&self, _k: Option<&NSString>, _o: Option<&AnyObject>,
                   _c: Option<&NSDictionary>, _ctx: *mut c_void) {
            self.updatetitle();
        }
    }

    unsafe impl NSObjectProtocol for Client {}

    unsafe impl WKScriptMessageHandler for Client {
        /// The link under the mouse.
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn did_receive_message(&self, _uc: &WKUserContentController, m: &WKScriptMessage) {
            let body = unsafe { m.body() };
            if let Ok(s) = body.downcast::<NSString>() {
                *self.ivars().overtitle.borrow_mut() = Some(s.to_string());
                self.updatetitle();
            }
        }
    }

    unsafe impl NSWindowDelegate for Client {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _n: &NSNotification) {
            let v = self.view();
            unsafe {
                for k in OBSERVED {
                    v.removeObserver_forKeyPath(self, &NSString::from_str(k));
                }
                v.configuration().userContentController()
                    .removeScriptMessageHandlerForName(&NSString::from_str("surf"));
                v.stopLoading();
                v.setNavigationDelegate(None);
                v.setUIDelegate(None);
                v.removeFromSuperview();
                self.win().setDelegate(None);
            }
            clients().with_borrow_mut(|cs| cs.retain(|c| !ptr::eq(&**c, self)));
        }
    }

    unsafe impl NSControlTextEditingDelegate for Client {
        /// The go and find prompt.
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn do_command(&self, _ctl: &NSControl, _tv: &NSTextView, s: Sel) -> Bool {
            let bar = self.bar();
            if s == sel!(insertNewline:) {
                let text = bar.stringValue().to_string();
                self.hidebar();
                match self.ivars().promptmode.get() {
                    Prompt::Go => self.loaduri(&text),
                    Prompt::Find => {
                        *self.ivars().needle.borrow_mut() = text;
                        find(self, &Arg::I(1));
                    }
                }
                return Bool::YES;
            }
            if s == sel!(cancelOperation:) {
                self.hidebar();
                return Bool::YES;
            }
            Bool::NO
        }
    }

    unsafe impl NSTextFieldDelegate for Client {}

    unsafe impl WKNavigationDelegate for Client {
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
                if !["http", "https", "file", "about", "data", "blob", "javascript"]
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
                if let Some(bt) = BUTTONS.iter().find(|bt| bt.t == OnLink && bt.b == b && bt.m == m) {
                    (bt.f)(self, &bt.a, uri.as_deref());
                    return cancel();
                }
            }

            let main = unsafe { na.targetFrame() }.is_some_and(|f| unsafe { f.isMainFrame() });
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
            if !self.ivars().errorpage.get() {
                self.ivars().tlserr.set(false);
            }
            *self.ivars().overtitle.borrow_mut() = None;
            self.updatetitle();
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn did_commit(&self, v: &WKWebView, _n: Option<&WKNavigation>) {
            // A later page load is no longer the error page.
            let uri = unsafe { v.URL() }.and_then(|u| u.absoluteString());
            if self.ivars().errorpage.get()
                && uri.is_some_and(|u| u.to_string() != "about:blank") {
                self.ivars().errorpage.set(false);
            }
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn did_finish(&self, _v: &WKWebView, _n: Option<&WKNavigation>) {
            self.updatetitle();
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn did_fail(&self, _v: &WKWebView, _n: Option<&WKNavigation>, e: &NSError) {
            let domain = e.domain().to_string();
            // Cancelled, or the load turned into a download.
            if (domain == "NSURLErrorDomain" && e.code() == -999)
                || domain == "WebKitErrorDomain" {
                self.updatetitle();
                return;
            }
            let uri = unsafe { e.userInfo().objectForKey(NSURLErrorFailingURLErrorKey) }
                .and_then(|o| o.downcast::<NSURL>().ok());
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

    unsafe impl WKDownloadDelegate for Client {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        fn download_destination(&self, _d: &WKDownload, _r: &NSURLResponse, name: &NSString,
                                done: &DynBlock<dyn Fn(*mut NSURL)>) {
            let dir = untilde(DOWNLOADDIR);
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

            eprintln!("surf: download {}", path.display());
            let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
            done.call((Retained::as_ptr(&url) as *mut _,));
        }

        #[unsafe(method(downloadDidFinish:))]
        fn download_finished(&self, _d: &WKDownload) {
            eprintln!("surf: download finished");
        }

        #[unsafe(method(download:didFailWithError:resumeData:))]
        fn download_failed(&self, _d: &WKDownload, e: &NSError, _rd: Option<&NSData>) {
            eprintln!("surf: download failed: {}", e.localizedDescription());
        }
    }

    unsafe impl WKUIDelegate for Client {
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn create_view(&self, _v: &WKWebView, conf: &WKWebViewConfiguration,
                       _na: &WKNavigationAction, _wf: &WKWindowFeatures)
            -> Option<Retained<WKWebView>> {
            Some(Client::new(Some(conf)).view().clone())
        }

        #[unsafe(method(webViewDidClose:))]
        fn did_close(&self, _v: &WKWebView) {
            self.win().close();
        }

        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn alert(&self, _v: &WKWebView, msg: &NSString, _f: &WKFrameInfo,
                 done: &DynBlock<dyn Fn()>) {
            let done = done.copy();
            let a = NSAlert::new(self.mtm());
            a.setMessageText(msg);
            let cb = RcBlock::new(move |_r: NSModalResponse| done.call(()));
            a.beginSheetModalForWindow_completionHandler(self.win(), Some(&cb));
        }

        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn confirm(&self, _v: &WKWebView, msg: &NSString, _f: &WKFrameInfo,
                   done: &DynBlock<dyn Fn(objc2::runtime::Bool)>) {
            let done = done.copy();
            let a = NSAlert::new(self.mtm());
            a.setMessageText(msg);
            a.addButtonWithTitle(&NSString::from_str("OK"));
            a.addButtonWithTitle(&NSString::from_str("Cancel"));
            let cb = RcBlock::new(move |r: NSModalResponse| {
                done.call((objc2::runtime::Bool::new(r == NSAlertFirstButtonReturn),))
            });
            a.beginSheetModalForWindow_completionHandler(self.win(), Some(&cb));
        }

        #[unsafe(method(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:))]
        fn text_input(&self, _v: &WKWebView, msg: &NSString, def: Option<&NSString>,
                      _f: &WKFrameInfo, done: &DynBlock<dyn Fn(*mut NSString)>) {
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
            a.beginSheetModalForWindow_completionHandler(self.win(), Some(&cb));
        }

        #[unsafe(method(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:))]
        fn open_panel(&self, _v: &WKWebView, p: &WKOpenPanelParameters, _f: &WKFrameInfo,
                      done: &DynBlock<dyn Fn(*mut NSArray<NSURL>)>) {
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
            o.beginSheetModalForWindow_completionHandler(self.win(), &cb);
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

fn ns(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;")
}

/// s as a JavaScript string literal.
fn jsstring(s: &str) -> String {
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

/// The uri for what the user typed: a uri, a file or a host name.
fn makeuri(s: &str) -> Option<Retained<NSURL>> {
    for p in ["http://", "https://", "file://", "about:", "data:"] {
        if s.starts_with(p) {
            return NSURL::URLWithString(&ns(s));
        }
    }
    match std::fs::canonicalize(untilde(s)) {
        Ok(path) => Some(NSURL::fileURLWithPath(&ns(&path.to_string_lossy()))),
        Err(_) => NSURL::URLWithString(&ns(&format!("https://{s}"))),
    }
}

impl Client {
    pub fn new(conf: Option<&WKWebViewConfiguration>) -> Retained<Client> {
        let mtm = MainThreadMarker::new().expect("main thread");
        let mut cfg = DEFCONFIG;
        opts().cli.apply(&mut cfg);

        let this = Client::alloc(mtm).set_ivars(Ivars {
            cfg: Cell::new(cfg),
            modified: Cell::new(Params::NONE),
            win: OnceCell::new(),
            view: OnceCell::new(),
            bar: OnceCell::new(),
            overtitle: RefCell::new(None),
            needle: RefCell::new(String::new()),
            erroruri: RefCell::new(None),
            promptmode: Cell::new(Prompt::Go),
            tlserr: Cell::new(false),
            errorpage: Cell::new(false),
        });
        let c: Retained<Client> = unsafe { msg_send![super(this), init] };

        let conf = match conf {
            Some(conf) => Message::retain(conf),
            None => unsafe {
                let conf = WKWebViewConfiguration::new(mtm);
                conf.setWebsiteDataStore(&*if cfg.ephemeral {
                    WKWebsiteDataStore::nonPersistentDataStore(mtm)
                } else {
                    WKWebsiteDataStore::defaultDataStore(mtm)
                });
                let appname = if SURF_USERAGENT {
                    format!("{UA_APPNAME} Surf/{}", crate::VERSION)
                } else {
                    UA_APPNAME.to_string()
                };
                conf.setApplicationNameForUserAgent(Some(&ns(&appname)));
                conf.setMediaTypesRequiringUserActionForPlayback(if cfg.media_manual_play {
                    WKAudiovisualMediaTypes::All
                } else {
                    WKAudiovisualMediaTypes::None
                });
                conf.preferences().setElementFullscreenEnabled(true);
                conf
            },
        };
        unsafe {
            // Each window has its own scripts and styles.
            let uc = WKUserContentController::new(mtm);
            uc.addScriptMessageHandler_name(ProtocolObject::from_ref(&*c), &ns("surf"));
            conf.setUserContentController(&uc);
        }

        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WINSIZE.0, WINSIZE.1));
        let win = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm), rect,
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Miniaturizable | NSWindowStyleMask::Resizable,
                NSBackingStoreType::Buffered, false)
        };
        unsafe { win.setReleasedWhenClosed(false) };
        win.setDelegate(Some(ProtocolObject::from_ref(&*c)));
        win.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenPrimary);
        win.setTabbingMode(NSWindowTabbingMode::Disallowed);
        let content = win.contentView().expect("content view");
        let bounds = content.bounds();

        let view = unsafe {
            WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), bounds, &conf)
        };
        view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable
            | NSAutoresizingMaskOptions::ViewHeightSizable);
        unsafe {
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*c)));
            view.setUIDelegate(Some(ProtocolObject::from_ref(&*c)));
            view.setAllowsBackForwardNavigationGestures(true);
            view.setAllowsMagnification(true);
            if !FULL_USERAGENT.is_empty() {
                view.setCustomUserAgent(Some(&ns(FULL_USERAGENT)));
            } else if let Some(ua) = &opts().useragent {
                view.setCustomUserAgent(Some(&ns(ua)));
            }
        }
        content.addSubview(&view);

        let bar = NSTextField::textFieldWithString(&NSString::new(), mtm);
        bar.setFrame(NSRect::new(NSPoint::new(0.0, bounds.size.height - 22.0),
                                 NSSize::new(bounds.size.width, 22.0)));
        bar.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable
            | NSAutoresizingMaskOptions::ViewMinYMargin);
        bar.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(13.0,
            unsafe { NSFontWeightRegular })));
        bar.setBezeled(false);
        bar.setFocusRingType(NSFocusRingType::None);
        unsafe { bar.setDelegate(Some(ProtocolObject::from_ref(&*c))) };
        bar.setHidden(true);
        content.addSubview(&bar);

        for k in OBSERVED {
            unsafe {
                view.addObserver_forKeyPath_options_context(
                    &c, &ns(k), NSKeyValueObservingOptions::empty(), ptr::null_mut());
            }
        }

        let _ = c.ivars().win.set(win.clone());
        let _ = c.ivars().view.set(view.clone());
        let _ = c.ivars().bar.set(bar);

        let prev = clients().with_borrow(|cs| cs.last().map(|p| p.win().frame()));
        clients().with_borrow_mut(|cs| cs.push(c.clone()));

        c.setparameters();
        c.setusercontent(None);

        match prev {
            Some(r) => {
                win.setFrameTopLeftPoint(NSPoint::new(r.origin.x + 24.0,
                                                      r.origin.y + r.size.height - 24.0));
            }
            None => win.center(),
        }
        win.makeKeyAndOrderFront(None);
        win.makeFirstResponder(Some(&view));

        if cfg.run_in_fullscreen || cfg.kiosk_mode {
            win.toggleFullScreen(None);
        }
        c
    }

    pub fn win(&self) -> &NSWindow {
        self.ivars().win.get().expect("window")
    }

    pub fn view(&self) -> &Retained<WKWebView> {
        self.ivars().view.get().expect("view")
    }

    pub fn bar(&self) -> &NSTextField {
        self.ivars().bar.get().expect("bar")
    }

    pub fn cfg(&self) -> Config {
        self.ivars().cfg.get()
    }

    pub fn uri(&self) -> Option<String> {
        unsafe { self.view().URL() }
            .and_then(|u| u.absoluteString())
            .map(|s| s.to_string())
    }

    fn hidebar(&self) {
        self.bar().setHidden(true);
        self.win().makeFirstResponder(Some(&**self.view()));
    }

    pub fn showbar(&self, mode: Prompt) {
        let bar = self.bar();
        self.ivars().promptmode.set(mode);
        bar.setPlaceholderString(Some(&ns(match mode {
            Prompt::Go => "Go:",
            Prompt::Find => "Find:",
        })));
        let text = match mode {
            Prompt::Go => self.uri().unwrap_or_default(),
            Prompt::Find => self.ivars().needle.borrow().clone(),
        };
        bar.setStringValue(&ns(&text));
        bar.setHidden(false);
        self.win().makeFirstResponder(Some(bar));
        unsafe { bar.selectText(None) };
    }

    /// True when the prompt bar has the keyboard focus.
    pub fn bar_has_focus(&self) -> bool {
        let bar = self.bar();
        if bar.isHidden() {
            return false;
        }
        let fr = self.win().firstResponder();
        let ed = bar.currentEditor();
        match (fr, ed) {
            (Some(fr), Some(ed)) => ptr::eq(Retained::as_ptr(&fr) as *const AnyObject,
                                            Retained::as_ptr(&ed) as *const AnyObject),
            _ => false,
        }
    }

    pub fn loaduri(&self, s: &str) {
        if s.is_empty() {
            return;
        }
        let Some(u) = makeuri(s) else {
            eprintln!("surf: invalid uri: {s}");
            return;
        };
        let v = self.view();
        self.ivars().errorpage.set(false);
        unsafe {
            if v.URL().is_some_and(|cur| cur.isEqual(Some(&u))) {
                reload(self, &Arg::I(0));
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

    pub fn updatetitle(&self) {
        let v = self.view();
        let iv = self.ivars();
        let over = iv.overtitle.borrow().clone().filter(|s| !s.is_empty());
        let title = unsafe { v.title() }.map(|s| s.to_string()).filter(|s| !s.is_empty());
        let erroruri = if iv.errorpage.get() {
            iv.erroruri.borrow().as_ref()
                .and_then(|u| u.absoluteString()).map(|s| s.to_string())
        } else {
            None
        };
        let name = over.or(erroruri).or(title).or_else(|| self.uri()).unwrap_or_default();
        let c = self.cfg();

        if !c.show_indicators {
            self.win().setTitle(&ns(&name));
            return;
        }

        let flag = |on: bool, ch: char| if on { ch.to_ascii_uppercase() } else { ch };
        let t: String = [
            flag(c.load_images, 'i'),
            flag(c.javascript, 's'),
            flag(c.style, 'm'),
            flag(c.strict_tls, 't'),
            flag(c.dark_mode, 'd'),
        ].iter().collect();

        let https = unsafe { v.URL() }
            .and_then(|u| u.scheme())
            .is_some_and(|s| s.to_string() == "https");
        let p = if !https {
            '-'
        } else if iv.tlserr.get() || !unsafe { v.hasOnlySecureContent() } {
            'U'
        } else {
            'T'
        };

        let progress = (unsafe { v.estimatedProgress() } * 100.0) as i32;
        let s = if unsafe { v.isLoading() } && progress != 100 {
            format!("[{progress}%] {t}:{p} | {name}")
        } else {
            format!("{t}:{p} | {name}")
        };
        self.win().setTitle(&ns(&s));
    }

    /// Sets the parameters for a page load of uri. Precedence, low to high:
    /// DEFCONFIG, URIPARAMS, the command line, toggle keys.
    pub fn seturiparameters(&self, uri: Option<&str>) {
        let mut cfg = DEFCONFIG;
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
            .and_then(|(_, file)| std::fs::read_to_string(untilde(&format!("{STYLEDIR}{file}"))).ok())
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

            if let Ok(js) = std::fs::read_to_string(untilde(&opts().scriptfile)) {
                uc.addUserScript(&script(&js, WKUserScriptInjectionTime::AtDocumentEnd, true));
            }

            if !c.load_images {
                if let Some(rules) = noimages().with_borrow(|n| n.clone()) {
                    uc.addContentRuleList(&rules);
                }
            }
        }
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
