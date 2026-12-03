// See LICENSE file for copyright and license details.
//
// The help window: a short guide and the key list. The key list comes from
// KEYS and BUTTONS in config.rs, so it is correct after a change there.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBackingStoreType, NSFont, NSFontWeightRegular, NSScrollView,
    NSTextView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::actions::*;
use crate::client::Client;
use crate::config::{BUTTONS, KEYS};
use crate::settings::{self, settings};
use crate::types::*;

thread_local! {
    static WIN: RefCell<Option<Retained<NSWindow>>> = const { RefCell::new(None) };
}

/// The name of a key with its modifiers, for example "Cmd-Shift-r".
fn keyname(m: Mods, k: char) -> String {
    let mut s = String::new();
    for (bit, name) in [(CTRL, "Ctrl-"), (OPT, "Opt-"), (CMD, "Cmd-"), (SHIFT, "Shift-")] {
        if m & bit != 0 {
            s.push_str(name);
        }
    }
    match k {
        KEY_ESCAPE => s.push_str("Esc"),
        KEY_F11 => s.push_str("F11"),
        KEY_DELETE => s.push_str("Delete"),
        ' ' => s.push_str("Space"),
        c => s.push(c),
    }
    s
}

fn buttonname(m: Mods, b: isize) -> String {
    let name = match b {
        BTN_LEFT => "click",
        BTN_RIGHT => "right-click",
        BTN_MIDDLE => "middle-click",
        BTN_BACK => "back button",
        BTN_FORWARD => "forward button",
        _ => "button",
    };
    format!("{}{name}", keyname(m, '\0').trim_end_matches('\0'))
}

/// The name of the first key in KEYS for function f with an argument that
/// test accepts, for messages such as "Cmd-^ goes back".
pub fn keyfor(f: fn(&Client, &Arg), test: impl Fn(&Arg) -> bool) -> String {
    KEYS.iter()
        .find(|k| is(k.f, f) && test(&k.a))
        .map_or_else(|| "(no key)".to_string(), |k| keyname(k.m, k.k))
}

fn is(f: fn(&Client, &Arg), g: fn(&Client, &Arg)) -> bool {
    std::ptr::fn_addr_eq(f, g)
}

/// A section and a description for the function f with argument a.
fn describe(f: fn(&Client, &Arg), a: &Arg) -> (usize, String) {
    let i = a.i();
    let dir = |pos: &str, neg: &str| if i > 0 { pos.to_string() } else { neg.to_string() };
    match () {
        _ if is(f, prompt) => match a {
            Arg::Prompt(Prompt::Find) => (1, "Find in the page".into()),
            Arg::Prompt(Prompt::Search) => (0, "Search the web".into()),
            Arg::Prompt(Prompt::Later) => (0, "Read-later list".into()),
            _ => (0, "Go menu: buffers, bookmarks, history or a uri".into()),
        },
        _ if is(f, bookmark) => (0, "Bookmark the page".into()),
        _ if is(f, unbookmark) => (0, "Remove the bookmark of the page".into()),
        _ if is(f, readlater) => (0, "Read later: add the page, or remove it".into()),
        _ if is(f, page) => (0, match a {
            Arg::Page(Page::Bookmarks) => "Bookmarks page (j k, Enter, O, d, u, /)",
            _ => "Read-later page (j k, Enter, O, d, u, /)",
        }.into()),
        _ if is(f, closebuffer) => (0, "Close the buffer".into()),
        _ if is(f, privatebuffer) => (0, "New private buffer: no history, no data on disk".into()),
        _ if is(f, closewindow) => (0, "Close the window and its buffers".into()),
        _ if is(f, alternate) => (0, "Alternate buffer (Ctrl-^ in vim)".into()),
        _ if is(f, cyclebuffer) => (0, dir("Next buffer (:bn)", "Previous buffer (:bp)")),
        _ if is(f, navigate) => (1, dir("Forward", "Back")),
        _ if is(f, reload) => (1, if i != 0 { "Reload without the cache" } else { "Reload" }.into()),
        _ if is(f, stop) => (1, "Stop loading, leave hint mode".into()),
        _ if is(f, hints) => (1, "Hint mode: type a label to click (Shift: new buffer)".into()),
        _ if is(f, find) => (1, dir("Next match", "Previous match")),
        _ if is(f, scrollv) => (1, format!("Scroll {} {}%", if i > 0 { "down" } else { "up" }, i.abs())),
        _ if is(f, scrollh) => (1, format!("Scroll {} {}%", if i > 0 { "right" } else { "left" }, i.abs())),
        _ if is(f, clipboard) => (1, if i != 0 { "Go to the uri on the clipboard" } else { "Copy the uri" }.into()),
        _ if is(f, zoom) => (2, match i { 0 => "Zoom to 100%", x if x > 0 => "Zoom in", _ => "Zoom out" }.into()),
        _ if is(f, togglefullscreen) => (2, "Fullscreen".into()),
        _ if is(f, opacity) => (2, match i { 0 => "Reset the opacity", x if x > 0 => "More opaque", _ => "More transparent" }.into()),
        _ if is(f, toggle) => (2, match a {
            Arg::Toggle(Toggle::Block) => "Toggle ad and tracker blocking (A)",
            Arg::Toggle(Toggle::JavaScript) => "Toggle JavaScript (S)",
            Arg::Toggle(Toggle::LoadImages) => "Toggle images (I)",
            Arg::Toggle(Toggle::Style) => "Toggle site styles (M)",
            Arg::Toggle(Toggle::StrictTls) => "Toggle strict TLS (T)",
            Arg::Toggle(Toggle::DarkMode) => "Toggle dark mode (D)",
            Arg::Toggle(Toggle::Inspector) => "Toggle the web inspector",
            _ => "Toggle",
        }.into()),
        _ if is(f, toggleinspector) => (3, "Web inspector".into()),
        _ if is(f, print) => (3, "Print".into()),
        _ if is(f, showcert) => (3, "Show the certificate".into()),
        _ if is(f, help) => (3, "This help".into()),
        _ if is(f, wipehistory) => (3, "Delete the history (asks first)".into()),
        _ if is(f, reloadconfig) => (3, "Read config.toml again".into()),
        _ => (3, "(a function from config.rs)".into()),
    }
}

fn describebutton(f: fn(&Client, &Arg, Option<&str>), a: &Arg) -> String {
    if std::ptr::fn_addr_eq(f, clicknewbuffer as fn(&Client, &Arg, Option<&str>)) {
        "Open the link in a new hidden buffer".into()
    } else if std::ptr::fn_addr_eq(f, clicknewwindow as fn(&Client, &Arg, Option<&str>)) {
        "Open the link in a new window".into()
    } else if std::ptr::fn_addr_eq(f, clicknavigate as fn(&Client, &Arg, Option<&str>)) {
        if a.i() > 0 { "Forward" } else { "Back" }.into()
    } else {
        "(a function from config.rs)".into()
    }
}

fn row(out: &mut String, k: &str, d: &str) {
    out.push_str(&format!("  {k:<20} {d}\n"));
}

fn heading(out: &mut String, h: &str) {
    out.push_str(&format!("\n{h}\n{}\n", "─".repeat(h.chars().count())));
}

/// The text of the help window.
fn text() -> String {
    let mut out = String::new();
    out.push_str(&format!("surfer {}: a keyboard browser for macOS, from suckless surf\n", crate::VERSION));

    // The key of the go menu, from config.rs.
    let go = keyfor(prompt, |a| matches!(a, Arg::Prompt(Prompt::Go)));

    heading(&mut out, "Buffers");
    out.push_str(&format!(
"  A window has buffers in place of tabs, as vim with :set hidden. The
  window shows one page. The other pages stay loaded out of view. The
  status bar shows the buffer number, for example 2/3.

  {go} opens the go menu. Type to find an open buffer, a bookmark, a
  page from the history, or type a new address or words to search for.
  The fuzzy matcher accepts small typos. The rows are in groups: open
  buffers (the most recently shown first), then bookmarks, then history.
  History ranks by how often and how recently you opened a page.\n"));

    heading(&mut out, "In the go menu");
    row(&mut out, "Enter", "Open the selected row in this buffer");
    row(&mut out, "Cmd-Enter", "Open the selected row in a new buffer");
    row(&mut out, "Shift-Enter", "Go to the text as you typed it");
    row(&mut out, "Up, Down, Ctrl-p/n", "Select a row");
    row(&mut out, "Tab", "Put the uri of the selected row in the text");
    row(&mut out, "Esc", "Close the menu");
    out.push_str("\n  Rows: ● buffer  % this buffer  ◆ read later  ★ bookmark  ○ history\n");
    out.push_str("        → address or search\n");
    out.push_str("  The menu selects the first row that is not this buffer, so\n");
    out.push_str(&format!("  {go} Enter shows the alternate buffer.\n"));

    let sections = ["Buffers and the menu", "Pages", "View", "Other"];
    let mut rows: Vec<Vec<(String, String)>> = vec![Vec::new(); sections.len()];
    for k in KEYS {
        let (s, d) = describe(k.f, &k.a);
        rows[s].push((keyname(k.m, k.k), d));
    }
    for (name, rs) in sections.iter().zip(&rows) {
        if rs.is_empty() {
            continue;
        }
        heading(&mut out, &format!("Keys: {name}"));
        for (k, d) in rs {
            row(&mut out, k, d);
        }
    }

    heading(&mut out, "Mouse");
    for b in BUTTONS {
        row(&mut out, &buttonname(b.m, b.b), &describebutton(b.f, &b.a));
    }

    heading(&mut out, "Status bar");
    out.push_str(
"  AISMTd:T 2/3 | title
  A capital letter means that a feature is on: A ad and tracker
  blocking, I images, S JavaScript,
  M site styles, T strict TLS, D dark mode. After the colon: T for a
  trusted HTTPS page, U for an untrusted or mixed page, - for no HTTPS.
  The title also shows the link under the mouse.\n");

    heading(&mut out, "Search");
    let s = settings();
    out.push_str(&format!(
"  Text in the go menu that is not an address searches with {}.
  A first word that is an engine name selects that engine:\n", s.search));
    for (name, uri) in &s.engines {
        row(&mut out, name, uri);
    }

    heading(&mut out, "Files");
    row(&mut out, &settings::path(), "Settings: opacity, search, defaults");
    row(&mut out, &s.bookmark_file, "Bookmarks: uri, a space, the title");
    row(&mut out, &s.readlater_file, "Read later: the same, the oldest first");
    row(&mut out, &s.history_file, "History: one visit on each line");
    row(&mut out, &s.download_dir, "Downloads");
    out.push_str("\n  Change keys in config.rs, then build again.\n");
    out
}

/// Opens the help window, or closes it if it is the key window.
pub fn show() {
    let mtm = MainThreadMarker::new().expect("main thread");
    if let Some(w) = WIN.with_borrow(|w| w.clone()) {
        if w.isKeyWindow() {
            w.orderOut(None);
        } else {
            w.makeKeyAndOrderFront(None);
        }
        return;
    }

    let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(640.0, 680.0));
    let win = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm), rect,
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable
                | NSWindowStyleMask::Resizable,
            NSBackingStoreType::Buffered, false)
    };
    unsafe { win.setReleasedWhenClosed(false) };
    win.setTitle(&NSString::from_str("surfer: keys and help"));

    let content = win.contentView().expect("content view");
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), content.bounds());
    scroll.setHasVerticalScroller(true);
    scroll.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable
        | NSAutoresizingMaskOptions::ViewHeightSizable);

    let tv = NSTextView::initWithFrame(NSTextView::alloc(mtm), content.bounds());
    tv.setEditable(false);
    tv.setSelectable(true);
    tv.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    tv.setTextContainerInset(NSSize::new(12.0, 12.0));
    tv.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(12.0,
        unsafe { NSFontWeightRegular })));
    tv.setString(&NSString::from_str(&text()));
    scroll.setDocumentView(Some(&tv));
    content.addSubview(&scroll);

    win.center();
    win.makeKeyAndOrderFront(None);
    WIN.with_borrow_mut(|w| *w = Some(win));
}

/// Closes the help window if w is the help window. Returns true if it was.
pub fn close_if(w: &NSWindow) -> bool {
    WIN.with_borrow(|h| match h {
        Some(h) if std::ptr::eq(&**h, w) => {
            h.orderOut(None);
            true
        }
        _ => false,
    })
}
