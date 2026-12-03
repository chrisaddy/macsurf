// See LICENSE file for copyright and license details.
//
// The functions that keys and buttons call (see config.rs).

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Sel};
use objc2::{msg_send, sel, DefinedClass, MainThreadOnly, Message};
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString, NSPrintInfo};
use objc2_foundation::{NSCharacterSet, NSString, NSURLRequest};
use objc2_web_kit::{WKFindConfiguration, WKFindResult};

use crate::client::Client;
use crate::types::*;

#[link(name = "SecurityInterface", kind = "framework")]
unsafe extern "C" {}

pub fn prompt(c: &Client, a: &Arg) {
    if let Arg::Prompt(p) = *a {
        c.showbar(p);
    }
}

pub fn reload(c: &Client, a: &Arg) {
    let v = c.view();
    let iv = c.ivars();
    if iv.errorpage.get() {
        if let Some(u) = iv.erroruri.borrow().clone() {
            iv.errorpage.set(false);
            unsafe { v.loadRequest(&NSURLRequest::requestWithURL(&u)) };
            return;
        }
    }
    unsafe {
        if a.i() != 0 {
            v.reloadFromOrigin();
        } else {
            v.reload();
        }
    }
}

pub fn print(c: &Client, _a: &Arg) {
    unsafe {
        let op = c.view().printOperationWithPrintInfo(&NSPrintInfo::sharedPrintInfo());
        // Without a frame, WebKit prints empty pages.
        op.view().expect("print view").setFrame(c.view().bounds());
        op.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
            c.win(), None, None, std::ptr::null_mut());
    }
}

pub fn showcert(c: &Client, _a: &Arg) {
    let Some(trust) = (unsafe { c.view().serverTrust() }) else {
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
    let pb = NSPasteboard::generalPasteboard();
    unsafe {
        if a.i() != 0 {
            // Load the uri on the clipboard.
            if let Some(s) = pb.stringForType(NSPasteboardTypeString) {
                let s = s.stringByTrimmingCharactersInSet(
                    &NSCharacterSet::whitespaceAndNewlineCharacterSet());
                c.loaduri(&s.to_string());
            }
        } else {
            // Copy the uri.
            pb.clearContents();
            pb.setString_forType(&NSString::from_str(&c.uri().unwrap_or_default()),
                                 NSPasteboardTypeString);
        }
    }
}

pub fn zoom(c: &Client, a: &Arg) {
    let cur = unsafe { c.view().pageZoom() };
    let z = match a.i() {
        i if i > 0 => cur + 0.1,
        i if i < 0 => cur - 0.1,
        _ => 1.0,
    };
    let iv = c.ivars();
    let mut m = iv.modified.get();
    m.zoom_level = Some(z);
    iv.modified.set(m);
    let mut cfg = iv.cfg.get();
    cfg.zoom_level = z;
    iv.cfg.set(cfg);
    c.setparameters();
}

pub fn scrollv(c: &Client, a: &Arg) {
    c.evalscript(&format!("window.scrollBy(0, {} * (window.innerHeight / 100))", a.i()));
}

pub fn scrollh(c: &Client, a: &Arg) {
    c.evalscript(&format!("window.scrollBy({} * (window.innerWidth / 100), 0)", a.i()));
}

pub fn navigate(c: &Client, a: &Arg) {
    let v = c.view();
    unsafe {
        if let Some(it) = v.backForwardList().itemAtIndex(a.i() as isize) {
            v.goToBackForwardListItem(&it);
        }
    }
}

pub fn stop(c: &Client, _a: &Arg) {
    unsafe { c.view().stopLoading() };
}

pub fn toggle(c: &Client, a: &Arg) {
    let Arg::Toggle(t) = *a else {
        return;
    };
    let iv = c.ivars();
    let v = !t.get(&iv.cfg.get());

    let mut m = iv.modified.get();
    t.set(&mut m, v);
    iv.modified.set(m);
    let mut cfg = iv.cfg.get();
    m.apply(&mut cfg);
    iv.cfg.set(cfg);

    match t {
        Toggle::JavaScript | Toggle::LoadImages | Toggle::Style => {
            c.setusercontent(c.uri().as_deref());
            reload(c, &Arg::I(0));
        }
        Toggle::StrictTls => reload(c, &Arg::I(0)),
        Toggle::DarkMode | Toggle::Inspector => c.setparameters(),
    }
    c.updatetitle();
}

pub fn togglefullscreen(c: &Client, _a: &Arg) {
    c.win().toggleFullScreen(None);
}

pub fn toggleinspector(c: &Client, _a: &Arg) {
    let iv = c.ivars();
    let mut m = iv.modified.get();
    m.inspector = Some(true);
    iv.modified.set(m);
    let mut cfg = iv.cfg.get();
    cfg.inspector = true;
    iv.cfg.set(cfg);
    c.setparameters();

    // WebKit has no public call that opens the inspector.
    let v: &AnyObject = c.view();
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
    let needle = c.ivars().needle.borrow().clone();
    if needle.is_empty() {
        return;
    }
    let mtm = c.mtm();
    let fc = unsafe { WKFindConfiguration::new(mtm) };
    unsafe {
        fc.setBackwards(a.i() < 0);
        fc.setCaseSensitive(false);
        fc.setWraps(true);
    }
    let me = c.retain();
    let cb = RcBlock::new(move |r: std::ptr::NonNull<WKFindResult>| {
        if !unsafe { r.as_ref().matchFound() } {
            *me.ivars().overtitle.borrow_mut() = Some(format!("not found: {needle}"));
            me.updatetitle();
            *me.ivars().overtitle.borrow_mut() = None;
        }
    });
    unsafe {
        c.view().findString_withConfiguration_completionHandler(
            &NSString::from_str(&c.ivars().needle.borrow()), Some(&fc), &cb);
    }
}

pub fn clicknavigate(c: &Client, a: &Arg, _uri: Option<&str>) {
    navigate(c, a);
}

pub fn clicknewwindow(_c: &Client, _a: &Arg, uri: Option<&str>) {
    if let Some(uri) = uri {
        Client::new(None).loaduri(uri);
    }
}
