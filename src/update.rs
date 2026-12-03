// See LICENSE file for copyright and license details.
//
// The update check. When surfer starts from an installed surfer.app, at
// most once a day, it asks GitHub for the newest release, with curl in the
// background. If that release is newer, a dialog asks to install it: surfer
// quits, install.sh puts the new app in its place, and the new app opens.
// update_check = false in config.toml turns this off.

use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSApplication};
use objc2_foundation::{NSBundle, NSString, NSTimer};

use crate::settings::settings;
use crate::untilde;

const REPO: &str = "chrisaddy/surfer";
const DAY: u64 = 86400;

thread_local! {
    static CHECK: RefCell<Option<(Child, PathBuf)>> = const { RefCell::new(None) };
    static TIMER: RefCell<Option<Retained<NSTimer>>> = const { RefCell::new(None) };
}

fn statefile(name: &str) -> PathBuf {
    PathBuf::from(untilde(&format!("~/.surfer/{name}")))
}

/// The folder of the running surfer.app, or None if surfer does not run
/// from an app bundle (for example a build in the source folder).
fn appbundle() -> Option<PathBuf> {
    let p = PathBuf::from(NSBundle::mainBundle().bundlePath().to_string());
    (p.extension().is_some_and(|e| e == "app")).then_some(p)
}

/// The numbers of a version such as "v1.2.3", for a comparison.
fn parse(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches('v').split(['.', '-'])
        .map_while(|n| n.parse().ok()).collect()
}

/// Starts the check if it is due.
pub fn start() {
    // A test hook: SURFER_UPDATE_TEST=v9.9.9 shows the dialog for that
    // version, and prints the answer; it does not download or install.
    if let Ok(tag) = std::env::var("SURFER_UPDATE_TEST") {
        let b = RcBlock::new(move |_t: NonNull<NSTimer>| ask(&tag));
        unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(2.0, false, &b) };
        return;
    }
    if !settings().update_check || appbundle().is_none() {
        return;
    }
    let stamp = statefile("update-check");
    let last = fs::read_to_string(&stamp).ok()
        .and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(0);
    let now = crate::store::now();
    if now.saturating_sub(last) < DAY {
        return;
    }
    let _ = fs::write(&stamp, now.to_string());

    let out = statefile("update-check.json");
    let child = Command::new("/usr/bin/curl")
        .args(["-fsSL", "--max-time", "20", "-H", "Accept: application/vnd.github+json", "-o"])
        .arg(&out)
        .arg(format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn();
    let Ok(child) = child else { return };
    CHECK.with_borrow_mut(|c| *c = Some((child, out)));
    let tick = RcBlock::new(|_t: NonNull<NSTimer>| poll());
    let t = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.0, true, &tick) };
    TIMER.with_borrow_mut(|cur| *cur = Some(t));
}

fn poll() {
    // surfer ignores SIGCHLD, so try_wait can fail when curl is done.
    let done = CHECK.with_borrow_mut(|c| match c.as_mut().map(|(ch, _)| ch.try_wait()) {
        Some(Ok(None)) => None,
        _ => c.take().map(|(_, out)| out),
    });
    let Some(out) = done else { return };
    if let Some(t) = TIMER.with_borrow_mut(|t| t.take()) {
        t.invalidate();
    }
    let json = fs::read_to_string(&out).unwrap_or_default();
    let _ = fs::remove_file(&out);
    // The "tag_name" of the release; the response is small and simple.
    let Some(tag) = json.split("\"tag_name\"").nth(1)
        .and_then(|r| r.split('"').nth(1)).map(String::from) else { return };
    if parse(&tag) <= parse(crate::VERSION) {
        return;
    }
    let skipped = fs::read_to_string(statefile("update-skip")).unwrap_or_default();
    if skipped.trim() == tag {
        return;
    }
    ask(&tag);
}

fn ask(tag: &str) {
    let mtm = MainThreadMarker::new().expect("main thread");
    let a = NSAlert::new(mtm);
    a.setMessageText(&NSString::from_str(&format!("surfer {} is available", tag.trim_start_matches('v'))));
    a.setInformativeText(&NSString::from_str(&format!(
        "You have surfer {}. surfer quits, installs the new version and opens again. \
         Your buffers close; your bookmarks, history and settings stay.\n\n\
         What is new: https://github.com/{REPO}/releases/tag/{tag}",
        crate::VERSION)));
    a.addButtonWithTitle(&NSString::from_str("Install and restart"));
    // Esc means Later.
    a.addButtonWithTitle(&NSString::from_str("Later"))
        .setKeyEquivalent(&NSString::from_str("\u{1b}"));
    a.addButtonWithTitle(&NSString::from_str("Skip this version"));
    let r = a.runModal();
    if std::env::var_os("SURFER_UPDATE_TEST").is_some() {
        println!("update: answer {r}");
        return;
    }
    if r == NSAlertFirstButtonReturn {
        install(tag);
    } else if r != NSAlertSecondButtonReturn {
        let _ = fs::write(statefile("update-skip"), tag);
    }
}

/// Starts the install in a shell that waits for surfer to quit, then quits.
fn install(tag: &str) {
    let Some(app) = appbundle() else { return };
    let dir = app.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let bundled = app.join("Contents/Resources/install.sh");
    let log = statefile("update.log");
    // The newest install.sh, or the one in this app if the download fails.
    let script = format!(
        "while kill -0 {pid} 2>/dev/null; do sleep 0.2; done\n\
         s=$(mktemp)\n\
         if curl -fsSL -o \"$s\" https://raw.githubusercontent.com/{REPO}/main/install.sh; then :; \
         else cp \"$1\" \"$s\"; fi\n\
         sh \"$s\" --update --open --dir \"$2\" --version \"$3\"\n\
         rm -f \"$s\"\n",
        pid = std::process::id());
    let logf = fs::File::create(&log).ok();
    let mut cmd = Command::new("/bin/sh");
    cmd.arg("-c").arg(script).arg("surfer-update").arg(&bundled).arg(&dir).arg(tag)
        .stdin(Stdio::null());
    if let Some(f) = logf {
        if let Ok(f2) = f.try_clone() {
            cmd.stdout(f).stderr(f2);
        }
    }
    match cmd.spawn() {
        Ok(_) => {
            let mtm = MainThreadMarker::new().expect("main thread");
            NSApplication::sharedApplication(mtm).terminate(None);
        }
        Err(e) => eprintln!("surfer: update: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn versions() {
        assert!(parse("v1.0.1") > parse("1.0.0"));
        assert!(parse("v1.10.0") > parse("v1.9.9"));
        assert!(parse("v1.0.0") <= parse("1.0.0"));
        assert!(parse("v2.0.0-beta") > parse("1.9"));
    }
}
