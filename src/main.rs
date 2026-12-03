// See LICENSE file for copyright and license details.
//
// surf for macOS: the suckless browser on Cocoa and WKWebView.
// To understand surf, start reading main().

mod actions;
mod bench;
mod block;
mod buffer;
mod client;
mod help;
mod menu;
mod pages;
mod settings;
mod store;
mod types;
mod update;

mod config {
    #![allow(dead_code)]
    use crate::actions::*;
    use crate::types::*;
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/config.rs"));
}

use std::cell::RefCell;
use std::ptr::NonNull;
use std::sync::OnceLock;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSEvent,
    NSEventMask, NSMenu, NSMenuItem,
};
use objc2_foundation::{NSArray, NSNotification, NSString, NSURL};
use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore};

use client::Client;
use config::*;
use types::*;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const NOIMAGES_RULE: &str = r#"[{"trigger":{"url-filter":".*","resource-type":["image"]},"action":{"type":"block"}}]"#;

/// Settings from the command line.
pub struct Opts {
    pub cli: Params,
    pub stylefile: Option<String>,
    pub scriptfile: Option<String>,
    pub useragent: Option<String>,
}

static OPTS: OnceLock<Opts> = OnceLock::new();

pub fn opts() -> &'static Opts {
    OPTS.get().expect("options")
}

thread_local! {
    /// True until the first buffer loads the home page or a uri.
    static HOMEPENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static CLIENTS: RefCell<Vec<Retained<Client>>> = const { RefCell::new(Vec::new()) };
    static NOIMAGES: RefCell<Option<Retained<WKContentRuleList>>> = const { RefCell::new(None) };
}

pub fn clients() -> &'static std::thread::LocalKey<RefCell<Vec<Retained<Client>>>> {
    &CLIENTS
}

pub fn noimages() -> &'static std::thread::LocalKey<RefCell<Option<Retained<WKContentRuleList>>>> {
    &NOIMAGES
}

fn die(msg: &str) -> ! {
    eprint!("{msg}");
    std::process::exit(1);
}

fn usage() -> ! {
    die("usage: surfer [-dDfFiIkKmMnNsStTv]\n\
         [-C stylefile] [-r scriptfile] [-u useragent] [-z zoomlevel] [uri]\n");
}

pub fn untilde(path: &str) -> String {
    match path.strip_prefix('~') {
        Some(rest) => format!("{}{rest}", std::env::var("HOME").unwrap_or_default()),
        None => path.to_string(),
    }
}

/// Starts a program and does not wait for it.
pub fn spawn(argv: &[&str]) {
    let Some((cmd, args)) = argv.split_first() else {
        return;
    };
    if let Err(e) = std::process::Command::new(cmd).args(args).spawn() {
        eprintln!("surfer: {cmd}: {e}");
    }
}

fn clientforwindow(w: Option<&objc2_app_kit::NSWindow>) -> Option<Retained<Client>> {
    let w = w?;
    CLIENTS.with_borrow(|cs| cs.iter().find(|c| std::ptr::eq(c.win(), w)).cloned())
}

fn keypress(e: &NSEvent) -> bool {
    let win = e.window(MainThreadMarker::new().unwrap());
    let Some(c) = clientforwindow(win.as_deref()) else {
        // Esc, Cmd-w and Cmd-, close the help window.
        let m = e.modifierFlags().0 & MODMASK;
        let k = e.charactersIgnoringModifiers().map(|s| s.to_string()).unwrap_or_default();
        if (m == 0 && k == "\u{1b}") || (m == CMD && (k == "w" || k == ",")) {
            return win.is_some_and(|w| help::close_if(&w));
        }
        return false;
    };
    // The menu reads its own keys, but Cmd-Enter does not get to it.
    if c.menu_has_focus() {
        let ret = e.keyCode() == 36 || e.keyCode() == 76;
        if ret && e.modifierFlags().0 & MODMASK == CMD {
            c.accept(true);
            return true;
        }
        return false;
    }
    if c.cur().is_some_and(|b| b.cfg().kiosk_mode) {
        return false;
    }
    let Some(k) = e.charactersIgnoringModifiers()
        .and_then(|s| s.to_string().chars().next()) else {
        return false;
    };
    let k = k.to_ascii_lowercase();
    let m = e.modifierFlags().0 & MODMASK;

    for key in KEYS.iter().filter(|key| key.k == k) {
        // Shift makes symbols like '+', so it does not count there.
        let same = key.m == m
            || (k.is_ascii() && !k.is_ascii_alphabetic()
                && key.m & !SHIFT == m & !SHIFT);
        if same {
            (key.f)(&c, &key.a);
            return true;
        }
    }
    false
}

fn buttonpress(e: &NSEvent) -> bool {
    let Some(c) = clientforwindow(e.window(MainThreadMarker::new().unwrap()).as_deref()) else {
        return false;
    };
    if c.cur().is_some_and(|b| b.cfg().kiosk_mode) {
        return false;
    }
    let m = e.modifierFlags().0 & MODMASK;
    let b = e.buttonNumber();
    if let Some(bt) = BUTTONS.iter().find(|bt| bt.t == OnAny && bt.b == b && bt.m == m) {
        (bt.f)(&c, &bt.a, None);
        return true;
    }
    false
}

fn buildmenu(mtm: MainThreadMarker) {
    let item = |title: &str, action: Option<objc2::runtime::Sel>, key: &str| unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm), &NSString::from_str(title), action, &NSString::from_str(key))
    };
    let submenu = |bar: &NSMenu, title: &str, items: &[Retained<NSMenuItem>]| {
        let m = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
        for it in items {
            m.addItem(it);
        }
        let top = item("", None, "");
        top.setSubmenu(Some(&m));
        bar.addItem(&top);
        m
    };

    let bar = NSMenu::new(mtm);
    submenu(&bar, "surfer", &[
        item("Keys and Help", Some(sel!(showHelp:)), ","),
        NSMenuItem::separatorItem(mtm),
        item("Hide surfer", Some(sel!(hide:)), "h"),
        NSMenuItem::separatorItem(mtm),
        item("Quit surfer", Some(sel!(terminate:)), "q"),
    ]);
    submenu(&bar, "Edit", &[
        item("Undo", Some(sel!(undo:)), "z"),
        item("Redo", Some(sel!(redo:)), "Z"),
        NSMenuItem::separatorItem(mtm),
        item("Cut", Some(sel!(cut:)), "x"),
        item("Copy", Some(sel!(copy:)), "c"),
        item("Paste", Some(sel!(paste:)), "v"),
        item("Select All", Some(sel!(selectAll:)), "a"),
    ]);
    let win = submenu(&bar, "Window", &[
        item("Minimize", Some(sel!(performMiniaturize:)), "m"),
        item("Close Window", Some(sel!(performClose:)), "W"),
    ]);

    let app = NSApplication::sharedApplication(mtm);
    app.setWindowsMenu(Some(&win));
    app.setMainMenu(Some(&bar));
}

fn setup(mtm: MainThreadMarker) {
    store::secure();
    store::prunehistory();
    block::start();
    // Programs that surf starts must not become zombies.
    unsafe { libc::signal(libc::SIGCHLD, libc::SIG_IGN) };

    let cb = RcBlock::new(|l: *mut WKContentRuleList, e: *mut objc2_foundation::NSError| {
        if let Some(e) = unsafe { e.as_ref() } {
            eprintln!("surfer: image rule: {}", e.localizedDescription());
        }
        let l = unsafe { Retained::retain(l) };
        NOIMAGES.with_borrow_mut(|n| *n = l);
        let cs = CLIENTS.with_borrow(|cs| cs.clone());
        for b in cs.iter().flat_map(|c| c.buffers_mru()) {
            b.setusercontent(b.uri().as_deref());
        }
    });
    unsafe {
        if let Some(store) = WKContentRuleListStore::defaultStore(mtm) {
            store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
                Some(&NSString::from_str("surf-noimages")),
                Some(&NSString::from_str(NOIMAGES_RULE)),
                Some(&cb));
        }
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SurfAppDelegate"]
    struct AppDelegate;

    unsafe impl NSObjectProtocol for AppDelegate {}

    impl AppDelegate {
        /// The Keys and Help item of the menu bar.
        #[unsafe(method(showHelp:))]
        fn show_help(&self, _sender: Option<&AnyObject>) {
            help::show();
        }
    }

    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _n: &NSNotification) {
            #[allow(deprecated)]
            NSApplication::sharedApplication(self.mtm()).activateIgnoringOtherApps(true);
            update::start();
            // With no uri on the command line, and no link from another
            // program (see open_urls), the first buffer loads the home page.
            if HOMEPENDING.take() {
                let b = CLIENTS.with_borrow(|cs| cs.first().and_then(|c| c.cur()));
                if let Some(b) = b.filter(|b| b.uri().is_none()) {
                    b.loaduri(&settings::settings().homepage);
                }
            }
        }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn terminate_after_last(&self, _a: &NSApplication) -> bool {
            true
        }

        /// Links from other programs, when surf is the default browser.
        /// Each one opens in a new buffer of the front window.
        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _a: &NSApplication, urls: &NSArray<NSURL>) {
            HOMEPENDING.set(false);
            for u in urls.iter() {
                let Some(s) = u.absoluteString() else { continue };
                let key = NSApplication::sharedApplication(self.mtm()).keyWindow();
                let c = CLIENTS.with_borrow(|cs| {
                    key.as_deref()
                        .and_then(|k| cs.iter().find(|c| std::ptr::eq(c.win(), k)))
                        .or(cs.last())
                        .cloned()
                });
                let Some(c) = c else {
                    if let Some(b) = Client::new().cur() {
                        b.loaduri(&s.to_string());
                    }
                    continue;
                };
                // A window with only an empty buffer uses that buffer.
                let b = match c.cur() {
                    Some(b) if c.buffers_mru().len() == 1
                        && b.uri().is_none_or(|u| u == "about:blank") => b,
                    _ => c.addbuffer(None, true),
                };
                b.loaduri(&s.to_string());
            }
        }
    }
);

/// Parses the command line, in the style of arg.h: flags can go together
/// (-sI), and a flag with a value takes the rest of the word or the next word.
fn parseargs() -> (Opts, Option<String>) {
    let mut o = Opts {
        cli: Params::NONE,
        stylefile: None,
        scriptfile: None,
        useragent: None,
    };
    let mut args = std::env::args().skip(1).peekable();
    // Old versions of LaunchServices add a -psn_ argument.
    if args.peek().is_some_and(|a| a.starts_with("-psn_")) {
        args.next();
    }

    while let Some(a) = args.peek().cloned() {
        if a == "--" {
            args.next();
            break;
        }
        if !a.starts_with('-') || a.len() < 2 {
            break;
        }
        args.next();
        let flags: Vec<char> = a[1..].chars().collect();
        let mut i = 0;
        while i < flags.len() {
            let f = flags[i];
            i += 1;
            let mut value = || -> String {
                let rest: String = flags[i..].iter().collect();
                i = flags.len();
                if !rest.is_empty() { rest } else { args.next().unwrap_or_else(|| usage()) }
            };
            let c = &mut o.cli;
            match f {
                'C' => o.stylefile = Some(value()),
                'r' => o.scriptfile = Some(value()),
                'u' => o.useragent = Some(value()),
                'z' => c.zoom_level = Some(value().parse().unwrap_or_else(|_| usage())),
                'd' | 'D' => c.dark_mode = Some(f == 'D'),
                'f' | 'F' => c.run_in_fullscreen = Some(f == 'F'),
                'i' | 'I' => c.load_images = Some(f == 'I'),
                'k' | 'K' => c.kiosk_mode = Some(f == 'K'),
                'm' | 'M' => c.style = Some(f == 'M'),
                'n' | 'N' => c.inspector = Some(f == 'N'),
                's' | 'S' => c.javascript = Some(f == 'S'),
                't' | 'T' => c.strict_tls = Some(f == 'T'),
                'v' => die(&format!("surfer {VERSION}, see LICENSE for © details\n")),
                _ => usage(),
            }
        }
    }
    (o, args.next())
}

fn main() {
    store::migrate();
    let (o, uri) = parseargs();
    let _ = OPTS.set(o);

    let mtm = MainThreadMarker::new().expect("main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    let delegate: Retained<AppDelegate> = unsafe { msg_send![AppDelegate::alloc(mtm), init] };
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    buildmenu(mtm);

    let keys = RcBlock::new(|e: NonNull<NSEvent>| -> *mut NSEvent {
        let ev = unsafe { e.as_ref() };
        // Escape also leaves fullscreen and closes dialogs, so pass it on.
        let esc = ev.charactersIgnoringModifiers()
            .is_some_and(|s| s.to_string() == "\u{1b}");
        if keypress(ev) && !esc { std::ptr::null_mut() } else { e.as_ptr() }
    });
    let buttons = RcBlock::new(|e: NonNull<NSEvent>| -> *mut NSEvent {
        if buttonpress(unsafe { e.as_ref() }) { std::ptr::null_mut() } else { e.as_ptr() }
    });
    unsafe {
        let _k = NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &keys);
        let _b = NSEvent::addLocalMonitorForEventsMatchingMask_handler(
            NSEventMask::OtherMouseDown, &buttons);
    }

    setup(mtm);
    let c = Client::new();
    bench::start();
    match (uri, c.cur()) {
        (Some(uri), Some(b)) => b.loaduri(&uri),
        _ => HOMEPENDING.set(true),
    }

    app.run();
}
