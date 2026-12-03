// See LICENSE file for copyright and license details.
//
// Ad and tracker blocking. surf downloads filter lists in the Adblock Plus
// format (EasyList, EasyPrivacy) with curl into ~/.surfer/blocklists/, turns
// their network rules into WebKit content rules, and has WebKit compile
// them. WebKit then blocks the requests before they go out: no request, no
// tracker, and less to load.
//
// Only rules that WebKit can do exactly are used: "||host^" rules with the
// options third-party, script, image, stylesheet, font, media,
// xmlhttprequest, subdocument, ping, websocket and popup, and "@@||host^"
// exceptions. Element hiding rules (##) and other rules are not used.

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::ptr::NonNull;
use std::time::{Duration, SystemTime};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_foundation::{NSArray, NSError, NSString, NSTimer};
use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore};

use crate::settings::settings;
use crate::untilde;

const PREFIX: &str = "surf-block-";

thread_local! {
    static RULES: RefCell<Option<Retained<WKContentRuleList>>> = const { RefCell::new(None) };
    static FETCHES: RefCell<Vec<(Child, PathBuf, PathBuf)>> = const { RefCell::new(Vec::new()) };
    static TIMER: RefCell<Option<Retained<NSTimer>>> = const { RefCell::new(None) };
}

/// The compiled rules, when they are ready.
pub fn rules() -> Option<Retained<WKContentRuleList>> {
    RULES.with_borrow(|r| r.clone())
}

fn dir() -> PathBuf {
    PathBuf::from(untilde("~/.surfer/blocklists"))
}

/// The file of the list at uri: the last part of the uri.
fn file(uri: &str) -> PathBuf {
    let name: String = uri.rsplit('/').next().unwrap_or("list")
        .chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' })
        .collect();
    dir().join(if name.is_empty() { "list.txt".into() } else { name })
}

fn stale(p: &Path, days: u64) -> bool {
    fs::metadata(p).and_then(|m| m.modified()).map_or(true, |t| {
        SystemTime::now().duration_since(t).unwrap_or_default() > Duration::from_secs(days * 86400)
    })
}

/// Starts blocking: compiles the lists on disk, and downloads the lists
/// that are missing or old. After a download, surf compiles again.
pub fn start() {
    let s = settings();
    if s.blocklists.is_empty() {
        return;
    }
    let _ = fs::create_dir_all(dir());
    build();

    for uri in &s.blocklists {
        let dest = file(uri);
        if !stale(&dest, s.blocklist_days) {
            continue;
        }
        let tmp = dest.with_extension("part");
        let child = Command::new("/usr/bin/curl")
            .args(["-fsSL", "--max-time", "120", "-o"])
            .arg(&tmp)
            .arg(uri)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match child {
            Ok(c) => FETCHES.with_borrow_mut(|f| f.push((c, tmp, dest))),
            Err(e) => eprintln!("surfer: curl: {e}"),
        }
    }
    if FETCHES.with_borrow(|f| f.is_empty()) {
        return;
    }
    // Look at the downloads twice a second, on the main thread.
    let tick = RcBlock::new(|_t: NonNull<NSTimer>| poll());
    let t = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.5, true, &tick) };
    TIMER.with_borrow_mut(|cur| *cur = Some(t));
}

/// True if p is a filter list: not empty, with a list header or comment
/// first.
fn islist(p: &Path) -> bool {
    use std::io::{BufRead, BufReader};
    let Ok(f) = fs::File::open(p) else { return false };
    let mut first = String::new();
    BufReader::new(f).read_line(&mut first).is_ok()
        && (first.starts_with("[Adblock") || first.starts_with('!'))
}

fn poll() {
    let mut got = false;
    FETCHES.with_borrow_mut(|f| {
        // surf ignores SIGCHLD (see setup), so the system reaps curl and
        // try_wait can give an error and no exit status. The file itself
        // tells if the download is good.
        f.retain_mut(|(child, tmp, dest)| match child.try_wait() {
            Ok(None) => true,
            _ => {
                if islist(tmp) && fs::rename(&*tmp, &*dest).is_ok() {
                    got = true;
                } else {
                    let _ = fs::remove_file(&*tmp);
                    eprintln!("surfer: could not download a block list to {}", dest.display());
                }
                false
            }
        });
    });
    if FETCHES.with_borrow(|f| f.is_empty()) {
        if let Some(t) = TIMER.with_borrow_mut(|t| t.take()) {
            t.invalidate();
        }
    }
    if got {
        build();
    }
}

/// Turns the lists on disk into rules and has WebKit compile them. A
/// compiled list with the same content is used again.
fn build() {
    let s = settings();
    let mut text = String::new();
    for uri in &s.blocklists {
        if let Ok(t) = fs::read_to_string(file(uri)) {
            text.push_str(&t);
            text.push('\n');
        }
    }
    if text.trim().is_empty() {
        return;
    }
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    let id = format!("{PREFIX}{:016x}", h.finish());

    let mtm = MainThreadMarker::new().expect("main thread");
    let Some(store) = (unsafe { WKContentRuleListStore::defaultStore(mtm) }) else { return };
    let ids = NSString::from_str(&id);

    let store2 = store.clone();
    let id2 = id.clone();
    let found = RcBlock::new(move |l: *mut WKContentRuleList, _e: *mut NSError| {
        if let Some(l) = unsafe { Retained::retain(l) } {
            ready(l, &id2, &store2);
            return;
        }
        // Not compiled yet: convert and compile. Conversion takes some
        // milliseconds; WebKit compiles on its own thread.
        let (json, n, skipped) = convert(&text);
        eprintln!("surfer: block list: {n} rules ({skipped} rules not used), compiling");
        let store3 = store2.clone();
        let id3 = id2.clone();
        let done = RcBlock::new(move |l: *mut WKContentRuleList, e: *mut NSError| {
            if let Some(e) = unsafe { e.as_ref() } {
                eprintln!("surfer: block list: {}", e.localizedDescription());
            }
            if let Some(l) = unsafe { Retained::retain(l) } {
                ready(l, &id3, &store3);
            }
        });
        unsafe {
            store2.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
                Some(&NSString::from_str(&id2)), Some(&NSString::from_str(&json)), Some(&done));
        }
    });
    unsafe { store.lookUpContentRuleListForIdentifier_completionHandler(Some(&ids), Some(&found)) };
}

/// The rules are ready: use them in all buffers, and remove older compiled
/// lists from WebKit's store.
fn ready(l: Retained<WKContentRuleList>, id: &str, store: &WKContentRuleListStore) {
    RULES.with_borrow_mut(|r| *r = Some(l));
    crate::clients().with_borrow(|cs| {
        for b in cs.iter().flat_map(|c| c.buffers_mru()) {
            b.setusercontent(b.uri().as_deref());
        }
    });
    let id = id.to_string();
    let store2 = objc2::Message::retain(store);
    let old = RcBlock::new(move |ids: *mut NSArray<NSString>| {
        let Some(ids) = (unsafe { ids.as_ref() }) else { return };
        for i in ids.iter() {
            let s = i.to_string();
            if s.starts_with(PREFIX) && s != id {
                let none = RcBlock::new(|_e: *mut NSError| {});
                unsafe { store2.removeContentRuleListForIdentifier_completionHandler(Some(&i), Some(&none)) };
            }
        }
    });
    unsafe { store.getAvailableContentRuleListIdentifiers(Some(&old)) };
}

fn jsonstr(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// One rule from a line of the list, or None if WebKit cannot do it exactly.
fn rule(line: &str) -> Option<(bool, String)> {
    let line = line.trim();
    let (allow, rest) = match line.strip_prefix("@@") {
        Some(r) => (true, r),
        None => (false, line),
    };
    let rest = rest.strip_prefix("||")?;
    let (pat, opts) = match rest.split_once('$') {
        Some((p, o)) => (p, o),
        None => (rest, ""),
    };
    let host = pat.strip_suffix('^').unwrap_or(pat);
    if host.is_empty() || host.len() < 3 || !host.contains('.')
        || !host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        || (!pat.ends_with('^') && !pat.ends_with('/') && pat != host) {
        return None;
    }
    if pat.ends_with('/') {
        return None;
    }

    let mut types: Vec<&str> = Vec::new();
    let mut load: Option<&str> = None;
    let mut child = false;
    for o in opts.split(',').filter(|o| !o.is_empty()) {
        match o {
            "third-party" | "3p" => load = Some("third-party"),
            "~third-party" | "1p" | "first-party" => load = Some("first-party"),
            "script" => types.push("script"),
            "image" => types.push("image"),
            "stylesheet" | "css" => types.push("style-sheet"),
            "font" => types.push("font"),
            "media" => types.push("media"),
            "xmlhttprequest" | "xhr" | "other" => types.push("raw"),
            "ping" => types.push("ping"),
            "websocket" => types.push("websocket"),
            "popup" => types.push("popup"),
            "subdocument" | "frame" => child = true,
            "important" | "all" => {}
            _ => return None,
        }
    }
    if child && !types.is_empty() {
        return None;
    }

    let esc = host.replace('.', "\\\\.");
    let mut trig = format!("\"url-filter\":\"^[^:]+://+([^:/]+\\\\.)?{esc}[:/]\"");
    if child {
        trig.push_str(",\"resource-type\":[\"document\"],\"load-context\":[\"child-frame\"]");
    } else if !types.is_empty() {
        let t: Vec<String> = types.iter().map(|t| jsonstr(t)).collect();
        trig.push_str(&format!(",\"resource-type\":[{}]", t.join(",")));
    }
    if let Some(l) = load {
        trig.push_str(&format!(",\"load-type\":[{}]", jsonstr(l)));
    }
    let action = if allow { "ignore-previous-rules" } else { "block" };
    Some((allow, format!("{{\"trigger\":{{{trig}}},\"action\":{{\"type\":\"{action}\"}}}}")))
}

/// The WebKit rules for the text of the lists, the number of rules, and the
/// number of lines that are rules but not used. Exceptions go last, as
/// "ignore-previous-rules" applies to the rules before it.
pub fn convert(text: &str) -> (String, usize, usize) {
    let mut block = Vec::new();
    let mut allow = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut skipped = 0;
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('!') || l.starts_with('[') {
            continue;
        }
        match rule(l) {
            Some((a, r)) => {
                if seen.insert(r.clone()) {
                    if a { allow.push(r) } else { block.push(r) }
                }
            }
            None => skipped += 1,
        }
    }
    // WebKit takes up to 150000 rules in one list.
    block.truncate(150_000 - allow.len().min(150_000));
    let n = block.len() + allow.len();
    block.extend(allow);
    (format!("[{}]", block.join(",")), n, skipped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules() {
        assert!(rule("||ads.example.com^").unwrap().1.contains("example\\\\.com[:/]"));
        assert!(rule("||t.co^$third-party,script").unwrap().1.contains("third-party"));
        assert!(rule("@@||ok.example.com^").unwrap().0);
        assert!(rule("||x.com^$domain=a.com").is_none());
        assert!(rule("##.ad").is_none());
        assert!(rule("||x.com/ads/").is_none());
        let (json, n, _) = convert("! c\n||a.com^\n||b.com^$3p\n@@||c.com^\n");
        assert_eq!(n, 3);
        assert!(json.ends_with("\"ignore-previous-rules\"}}]"));
    }
}
