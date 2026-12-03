// See LICENSE file for copyright and license details.
//
// The functions that keys and buttons call (see config.rs). Each one acts
// on the window c, most of them on the buffer that c shows.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Sel};
use objc2::{msg_send, sel, DefinedClass, MainThreadOnly, Message};
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString, NSPrintInfo};
use objc2_foundation::{NSCharacterSet, NSString};
use objc2_web_kit::{WKFindConfiguration, WKFindResult};

use crate::buffer::Buffer;
use crate::client::Client;
use crate::store;
use crate::types::*;

#[link(name = "SecurityInterface", kind = "framework")]
unsafe extern "C" {}

fn cur(c: &Client) -> Option<Retained<Buffer>> {
    c.cur()
}

/// Shows a message in the title bar until the next title change.
fn say(b: &Buffer, msg: String) {
    *b.ivars().overtitle.borrow_mut() = Some(msg);
    b.updatetitle();
    *b.ivars().overtitle.borrow_mut() = None;
}

pub fn prompt(c: &Client, a: &Arg) {
    if let Arg::Prompt(p) = *a {
        c.showmenu(p);
    }
}

pub fn reload(c: &Client, a: &Arg) {
    if let Some(b) = cur(c) {
        b.reload(a.i() != 0);
    }
}

pub fn print(c: &Client, _a: &Arg) {
    let Some(b) = cur(c) else { return };
    unsafe {
        let op = b.view().printOperationWithPrintInfo(&NSPrintInfo::sharedPrintInfo());
        // Without a frame, WebKit prints empty pages.
        op.view().expect("print view").setFrame(b.view().bounds());
        op.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
            c.win(), None, None, std::ptr::null_mut());
    }
}

pub fn showcert(c: &Client, _a: &Arg) {
    let Some(b) = cur(c) else { return };
    let Some(trust) = (unsafe { b.view().serverTrust() }) else {
        return;
    };
    let Some(cls) = AnyClass::get(c"SFCertificatePanel") else {
        return;
    };
    unsafe {
        let panel: Retained<AnyObject> = msg_send![cls, sharedCertificatePanel];
        let none: Option<Sel> = None;
        let nodelegate: Option<&AnyObject> = None;
        let _: () = msg_send![&panel,
            beginSheetForWindow: c.win(),
            modalDelegate: nodelegate,
            didEndSelector: none,
            contextInfo: std::ptr::null_mut::<std::ffi::c_void>(),
            trust: &*trust,
            showGroup: Bool::NO];
    }
}

pub fn clipboard(c: &Client, a: &Arg) {
    let Some(b) = cur(c) else { return };
    let pb = NSPasteboard::generalPasteboard();
    unsafe {
        if a.i() != 0 {
            // Load the uri on the clipboard.
            if let Some(s) = pb.stringForType(NSPasteboardTypeString) {
                let s = s.stringByTrimmingCharactersInSet(
                    &NSCharacterSet::whitespaceAndNewlineCharacterSet());
                b.loaduri(&s.to_string());
            }
        } else {
            // Copy the uri.
            pb.clearContents();
            pb.setString_forType(&NSString::from_str(&b.uri().unwrap_or_default()),
                                 NSPasteboardTypeString);
        }
    }
}

pub fn zoom(c: &Client, a: &Arg) {
    let Some(b) = cur(c) else { return };
    let z = unsafe { b.view().pageZoom() };
    let z = match a.i() {
        i if i > 0 => z + 0.1,
        i if i < 0 => z - 0.1,
        _ => 1.0,
    };
    let iv = b.ivars();
    let mut m = iv.modified.get();
    m.zoom_level = Some(z);
    iv.modified.set(m);
    let mut cfg = iv.cfg.get();
    cfg.zoom_level = z;
    iv.cfg.set(cfg);
    b.setparameters();
}

pub fn scrollv(c: &Client, a: &Arg) {
    if let Some(b) = cur(c) {
        b.evalscript(&format!("window.scrollBy(0, {} * (window.innerHeight / 100))", a.i()));
    }
}

pub fn scrollh(c: &Client, a: &Arg) {
    if let Some(b) = cur(c) {
        b.evalscript(&format!("window.scrollBy({} * (window.innerWidth / 100), 0)", a.i()));
    }
}

pub fn navigate(c: &Client, a: &Arg) {
    let Some(b) = cur(c) else { return };
    let v = b.view();
    unsafe {
        if let Some(it) = v.backForwardList().itemAtIndex(a.i() as isize) {
            v.goToBackForwardListItem(&it);
        }
    }
}

/// Stops the page load. It also ends hint mode.
pub fn stop(c: &Client, _a: &Arg) {
    if let Some(b) = cur(c) {
        if b.ivars().hints.get() {
            b.sethints(false);
        }
        unsafe { b.view().stopLoading() };
    }
}

/// Turns hint mode on or off: a label on each link and control. Type a
/// label to click it; Shift on the last letter opens a link in a new buffer.
pub fn hints(c: &Client, _a: &Arg) {
    if let Some(b) = cur(c) {
        b.sethints(!b.ivars().hints.get());
    }
}

pub fn toggle(c: &Client, a: &Arg) {
    let (Arg::Toggle(t), Some(b)) = (*a, cur(c)) else {
        return;
    };
    let iv = b.ivars();
    let v = !t.get(&iv.cfg.get());

    let mut m = iv.modified.get();
    t.set(&mut m, v);
    iv.modified.set(m);
    let mut cfg = iv.cfg.get();
    m.apply(&mut cfg);
    iv.cfg.set(cfg);

    match t {
        Toggle::JavaScript | Toggle::LoadImages | Toggle::Style | Toggle::Block => {
            b.setusercontent(b.uri().as_deref());
            b.reload(false);
        }
        Toggle::StrictTls => b.reload(false),
        Toggle::DarkMode | Toggle::Inspector => b.setparameters(),
    }
    c.updatetitle();
}

pub fn togglefullscreen(c: &Client, _a: &Arg) {
    c.win().toggleFullScreen(None);
}

pub fn toggleinspector(c: &Client, _a: &Arg) {
    let Some(b) = cur(c) else { return };
    let iv = b.ivars();
    let mut m = iv.modified.get();
    m.inspector = Some(true);
    iv.modified.set(m);
    let mut cfg = iv.cfg.get();
    cfg.inspector = true;
    iv.cfg.set(cfg);
    b.setparameters();

    // WebKit has no public call that opens the inspector.
    let v: &AnyObject = b.view();
    unsafe {
        let ok: bool = msg_send![v, respondsToSelector: sel!(_inspector)];
        if !ok {
            return;
        }
        let insp: Option<Retained<AnyObject>> = msg_send![v, _inspector];
        let Some(insp) = insp else {
            return;
        };
        let visible: bool = msg_send![&insp, isVisible];
        if visible {
            let _: () = msg_send![&insp, close];
        } else {
            let _: () = msg_send![&insp, show];
        }
    }
}

pub fn find(c: &Client, a: &Arg) {
    let Some(b) = cur(c) else { return };
    let needle = c.ivars().needle.borrow().clone();
    if needle.is_empty() {
        return;
    }
    let fc = unsafe { WKFindConfiguration::new(c.mtm()) };
    unsafe {
        fc.setBackwards(a.i() < 0);
        fc.setCaseSensitive(false);
        fc.setWraps(true);
    }
    let b2 = b.clone();
    let n2 = needle.clone();
    let cb = RcBlock::new(move |r: std::ptr::NonNull<WKFindResult>| {
        if !unsafe { r.as_ref().matchFound() } {
            say(&b2, format!("not found: {n2}"));
        }
    });
    unsafe {
        b.view().findString_withConfiguration_completionHandler(
            &NSString::from_str(&needle), Some(&fc), &cb);
    }
}

/// Adds the page to the bookmarks file.
pub fn bookmark(c: &Client, _a: &Arg) {
    let Some(b) = cur(c) else { return };
    let Some(uri) = b.uri() else { return };
    let msg = if store::addbookmark(&uri, &b.title().unwrap_or_default()) {
        format!("bookmarked: {uri}")
    } else {
        format!("already a bookmark: {uri}")
    };
    say(&b, msg);
}

/// Removes the page from the bookmarks file.
pub fn unbookmark(c: &Client, _a: &Arg) {
    let Some(b) = cur(c) else { return };
    let Some(uri) = b.uri() else { return };
    let msg = if store::removebookmark(&uri) {
        format!("removed bookmark: {uri}")
    } else {
        format!("not a bookmark: {uri}")
    };
    say(&b, msg);
}

/// Adds the page to the read-later list, or removes it if the list has it,
/// for example when you finished reading it.
pub fn readlater(c: &Client, _a: &Arg) {
    let Some(b) = cur(c) else { return };
    let Some(uri) = b.uri() else { return };
    let msg = if store::removereadlater(&uri) {
        format!("read: removed from read later ({} left)", store::readlater().len())
    } else if store::addreadlater(&uri, &b.title().unwrap_or_default()) {
        format!("read later: added ({} pages)", store::readlater().len())
    } else {
        return;
    };
    c.toast(&msg);
}

/// Shows a page of surf (surfer://later, surfer://bookmarks) in a buffer of
/// its own: the buffer that has it, or else a new buffer.
pub fn page(c: &Client, a: &Arg) {
    let Arg::Page(p) = *a else { return };
    let uri = crate::pages::uri(p);
    let open = c.buffers_mru().into_iter()
        .find(|b| b.uri().is_some_and(|u| u.starts_with(&uri)));
    match open {
        Some(b) => {
            c.show(&b);
            b.reload(false);
        }
        None => c.addbuffer(None, true).loaduri(&uri),
    }
}

/// Opens a private buffer and the go menu for it.
pub fn privatebuffer(c: &Client, _a: &Arg) {
    c.addprivate();
    c.showmenu(Prompt::Go);
}

/// Closes the buffer that the window shows.
pub fn closebuffer(c: &Client, _a: &Arg) {
    if let Some(b) = cur(c) {
        c.closebuffer(&b);
    }
}

/// Closes the window and all its buffers.
pub fn closewindow(c: &Client, _a: &Arg) {
    c.win().close();
}

/// Shows the buffer that the window showed before this one, as Ctrl-^ in vim.
pub fn alternate(c: &Client, _a: &Arg) {
    c.alternate();
}

/// Shows the next (+1) or previous (-1) buffer, as :bn and :bp in vim.
pub fn cyclebuffer(c: &Client, a: &Arg) {
    c.cycle(a.i());
}

/// Changes the opacity of the window: +1 more opaque, -1 less, 0 reset.
pub fn opacity(c: &Client, a: &Arg) {
    c.opacity(a.i() as f64 * 0.1);
}

/// Reads ~/.surfer/config.toml again. The opacity changes at once; the other
/// settings apply to the next page load or the next buffer.
pub fn reloadconfig(c: &Client, _a: &Arg) {
    crate::settings::reload();
    crate::clients().with_borrow(|cs| cs.iter().for_each(|w| w.opacity(0.0)));
    if let Some(b) = cur(c) {
        say(&b, format!("read {}", crate::settings::path()));
    }
}

/// Deletes the history after the user says yes. A check box also deletes
/// the cookies, cache and site data of all web sites.
pub fn wipehistory(c: &Client, _a: &Arg) {
    use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSButton};
    let mtm = c.mtm();
    let n = store::visits();
    let a = NSAlert::new(mtm);
    a.setAlertStyle(NSAlertStyle::Warning);
    a.setMessageText(&NSString::from_str("Delete all history?"));
    a.setInformativeText(&NSString::from_str(&format!(
        "This deletes {n} visits from {}. You cannot undo this.",
        crate::settings::settings().history_file)));
    let check = unsafe {
        NSButton::checkboxWithTitle_target_action(
            &NSString::from_str("Also delete cookies, cache and site data (signs you out)"),
            None, None, mtm)
    };
    a.setAccessoryView(Some(&check));
    a.addButtonWithTitle(&NSString::from_str("Delete"));
    a.addButtonWithTitle(&NSString::from_str("Cancel"));
    let me = c.retain();
    let cb = RcBlock::new(move |r: objc2_app_kit::NSModalResponse| {
        if r != NSAlertFirstButtonReturn {
            return;
        }
        store::wipehistory();
        let data = check.state() == objc2_app_kit::NSControlStateValueOn;
        if data {
            let mtm = me.mtm();
            unsafe {
                let ds = objc2_web_kit::WKWebsiteDataStore::defaultDataStore(mtm);
                let types = objc2_web_kit::WKWebsiteDataStore::allWebsiteDataTypes(mtm);
                let since = objc2_foundation::NSDate::distantPast();
                let done = RcBlock::new(|| {});
                ds.removeDataOfTypes_modifiedSince_completionHandler(&types, &since, &done);
            }
        }
        me.toast(if data { "history, cookies, cache and site data deleted" }
                 else { "history deleted" });
    });
    a.beginSheetModalForWindow_completionHandler(c.win(), Some(&cb));
}

/// Opens the window with the keys and a short guide.
pub fn help(_c: &Client, _a: &Arg) {
    crate::help::show();
}

pub fn clicknavigate(c: &Client, a: &Arg, _uri: Option<&str>) {
    navigate(c, a);
}

/// Opens the link in a new hidden buffer, as :badd in vim.
pub fn clicknewbuffer(c: &Client, _a: &Arg, uri: Option<&str>) {
    if let Some(uri) = uri {
        c.addbuffer(None, false).loaduri(uri);
    }
}

/// Opens the link in a new window.
pub fn clicknewwindow(_c: &Client, _a: &Arg, uri: Option<&str>) {
    if let Some(uri) = uri {
        if let Some(b) = Client::new().cur() {
            b.loaduri(uri);
        }
    }
}
