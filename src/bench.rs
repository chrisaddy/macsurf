// See LICENSE file for copyright and license details.
//
// Bench mode, for a comparison with other browsers: with SURFER_BENCH=file,
// surf loads each uri of the file in turn (one on each line) and prints the
// timing of the page from the page's own Performance API:
//
//   BENCH <tab> uri <tab> {"load":ms,"dcl":ms,"fcp":ms,"req":n,"kb":n}
//
// The same script runs in the other browser, so the numbers compare. When
// the list is done, surf quits.

use std::cell::RefCell;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use objc2_foundation::{NSError, NSString, NSTimer};

use crate::buffer::{ns, Buffer};

/// The metrics of the page, as JSON. Also in bench/chrome.mjs.
pub const METRICS: &str = "(function(){var n=performance.getEntriesByType('navigation')[0]||{};\
var r=performance.getEntriesByType('resource');\
var b=r.reduce(function(a,e){return a+(e.transferSize||0)},0)+(n.transferSize||0);\
var p=performance.getEntriesByName('first-contentful-paint')[0];\
return JSON.stringify({load:Math.round(n.loadEventEnd||0),dcl:Math.round(n.domContentLoadedEventEnd||0),\
fcp:Math.round(p?p.startTime:0),\
req:r.length+1,kb:Math.round(b/1024)})})()";

struct State {
    uris: Vec<String>,
    next: usize,
    /// The uri that loads now, and a number for its timeout.
    cur: Option<(String, u64)>,
    serial: u64,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// With SURFER_BENCH_DEBUG, prints a navigation event of buffer b.
pub fn event(what: &str, b: &Buffer) {
    if std::env::var_os("SURFER_BENCH_DEBUG").is_some() {
        eprintln!("event {what} {}", b.uri().unwrap_or_default());
    }
}

pub fn active() -> bool {
    STATE.with_borrow(|s| s.is_some())
}

fn after(secs: f64, f: impl Fn() + 'static) {
    let b = RcBlock::new(move |_t: NonNull<NSTimer>| f());
    unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(secs, false, &b) };
}

/// Starts bench mode if SURFER_BENCH names a file of uris.
pub fn start() {
    let Some(file) = std::env::var_os("SURFER_BENCH") else { return };
    let Ok(text) = std::fs::read_to_string(&file) else {
        eprintln!("surfer: SURFER_BENCH: cannot read {}", file.to_string_lossy());
        return;
    };
    let uris = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(String::from).collect();
    STATE.with_borrow_mut(|s| *s = Some(State { uris, next: 0, cur: None, serial: 0 }));
    waitforblock(0);
}

/// Waits up to 60 s for the block list, if blocking is on, so that it
/// applies from the first page.
fn waitforblock(n: u32) {
    let blocking = crate::settings::defconfig().block && !crate::settings::settings().blocklists.is_empty();
    if !blocking || crate::block::rules().is_some() || n >= 120 {
        if blocking && crate::block::rules().is_none() {
            eprintln!("BENCH\twarning\tno block list");
        }
        return after(0.5, next);
    }
    after(0.5, move || waitforblock(n + 1));
}

fn buffer() -> Option<Retained<Buffer>> {
    crate::clients().with_borrow(|cs| cs.first().and_then(|c| c.cur()))
}

fn next() {
    let item = STATE.with_borrow_mut(|s| {
        let s = s.as_mut()?;
        let uri = s.uris.get(s.next)?.clone();
        s.next += 1;
        s.serial += 1;
        s.cur = Some((uri.clone(), s.serial));
        Some((uri, s.serial))
    });
    let Some((uri, serial)) = item else {
        println!("BENCH\tdone");
        let mtm = MainThreadMarker::new().expect("main thread");
        NSApplication::sharedApplication(mtm).terminate(None);
        return;
    };
    if let Some(b) = buffer() {
        b.loaduri(&uri);
    }
    // A page that does not finish in 45 s counts as a timeout.
    after(45.0, move || {
        let late = STATE.with_borrow(|s| {
            s.as_ref().and_then(|s| s.cur.as_ref()).is_some_and(|(_, g)| *g == serial)
        });
        if late {
            println!("BENCH\t{uri}\t{{\"timeout\":true}}");
            STATE.with_borrow_mut(|s| if let Some(s) = s { s.cur = None });
            next();
        }
    });
}

/// The main frame of b finished: wait a second for late work, then read
/// the metrics and go to the next uri.
pub fn finished(b: &Buffer) {
    let cur = STATE.with_borrow(|s| s.as_ref().and_then(|s| s.cur.clone()));
    let Some((uri, serial)) = cur else { return };
    let b = objc2::Message::retain(b);
    after(1.0, move || {
        let still = STATE.with_borrow(|s| {
            s.as_ref().and_then(|s| s.cur.as_ref()).is_some_and(|(_, g)| *g == serial)
        });
        if !still {
            return;
        }
        STATE.with_borrow_mut(|s| if let Some(s) = s { s.cur = None });
        let uri = uri.clone();
        let done = RcBlock::new(move |r: *mut AnyObject, _e: *mut NSError| {
            let json = unsafe { r.as_ref() }
                .and_then(|o| o.downcast_ref::<NSString>().map(|s| s.to_string()))
                .unwrap_or_else(|| "{\"error\":true}".into());
            println!("BENCH\t{uri}\t{json}");
            next();
        });
        // SURFER_BENCH_JS replaces the metrics script, to look into a page.
        let js = std::env::var("SURFER_BENCH_JS").unwrap_or_else(|_| METRICS.to_string());
        unsafe { b.view().evaluateJavaScript_completionHandler(&ns(&js), Some(&done)) };
    });
}
