// See LICENSE file for copyright and license details.
//
// A Client is one browser window. It shows one buffer at a time; the other
// buffers stay loaded and hidden, as with :set hidden in vim. At the top of
// the window is the menu: a text field and the rows of the go menu.

use std::cell::{Cell, OnceCell, RefCell};
use std::ptr::{self, NonNull};

use block2::RcBlock;

use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, Bool, ProtocolObject, Sel};
use objc2::{define_class, msg_send, sel, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSApplication, NSBackgroundColorAttributeName,
    NSFontAttributeName, NSFontWeightBold, NSForegroundColorAttributeName, NSAutoresizingMaskOptions, NSFontWeightMedium,
    NSTextAlignment, NSBackingStoreType, NSColor, NSControl,
    NSControlTextEditingDelegate, NSEventModifierFlags, NSFocusRingType, NSFont,
    NSFontWeightRegular, NSLineBreakMode, NSStandardKeyBindingResponding, NSTextField, NSTextFieldDelegate, NSTextView,
    NSWindow, NSWindowCollectionBehavior, NSWindowDelegate, NSWindowOrderingMode,
    NSScreen, NSWindowButton, NSWindowStyleMask, NSWindowTabbingMode, NSWindowTitleVisibility,
};
use objc2_foundation::{
    NSMutableAttributedString, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRange,
    NSRect, NSSize, NSTimer,
};
use objc2_web_kit::WKWebViewConfiguration;

use crate::actions::{alternate, find, prompt};
use crate::help::keyfor;
use crate::buffer::{ns, tick, Buffer};
use crate::clients;
use crate::menu::{self, Item, Kind};
use crate::settings::{searchuri, settings};
use crate::types::*;

const BARHEIGHT: f64 = 22.0;
const ROWHEIGHT: f64 = 20.0;
const STATUSHEIGHT: f64 = 18.0;


pub struct Ivars {
    win: OnceCell<Retained<NSWindow>>,
    bar: OnceCell<Retained<NSTextField>>,
    rows: OnceCell<Vec<Retained<NSTextField>>>,
    status: OnceCell<Retained<NSTextField>>,
    /// The buffer list at the right end of the status bar, as the
    /// workspaces of the i3 bar.
    bufbar: OnceCell<Retained<NSTextField>>,
    toast: OnceCell<Retained<NSTextField>>,
    toastgen: Cell<u64>,
    bufs: RefCell<Vec<Retained<Buffer>>>,
    cur: RefCell<Option<Retained<Buffer>>>,
    alt: RefCell<Option<Weak<Buffer>>>,
    pub needle: RefCell<String>,
    promptmode: Cell<Prompt>,
    items: RefCell<Vec<Item>>,
    /// The candidates of the open menu; see menu::prepare.
    cands: RefCell<Option<menu::Candidates>>,
    sel: Cell<usize>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SurfClient"]
    #[ivars = Ivars]
    pub struct Client;

    unsafe impl NSObjectProtocol for Client {}

    unsafe impl NSWindowDelegate for Client {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _n: &NSNotification) {
            let bufs: Vec<_> = self.ivars().bufs.borrow_mut().drain(..).collect();
            for b in bufs {
                b.close();
            }
            *self.ivars().cur.borrow_mut() = None;
            self.ivars().items.borrow_mut().clear();
            self.win().setDelegate(None);
            clients().with_borrow_mut(|cs| cs.retain(|c| !ptr::eq(&**c, self)));
        }
    }

    unsafe impl NSControlTextEditingDelegate for Client {
        #[unsafe(method(controlTextDidChange:))]
        fn text_did_change(&self, _n: &NSNotification) {
            if matches!(self.ivars().promptmode.get(), Prompt::Go | Prompt::Later) {
                self.refreshmenu(true);
            }
        }

        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn do_command(&self, _ctl: &NSControl, _tv: &NSTextView, s: Sel) -> Bool {
            Bool::new(self.menucommand(s))
        }
    }

    unsafe impl NSTextFieldDelegate for Client {}
);

impl Client {
    /// Makes a window with one buffer.
    pub fn new() -> Retained<Client> {
        let mtm = MainThreadMarker::new().expect("main thread");
        let this = Client::alloc(mtm).set_ivars(Ivars {
            win: OnceCell::new(),
            bar: OnceCell::new(),
            rows: OnceCell::new(),
            status: OnceCell::new(),
            bufbar: OnceCell::new(),
            toast: OnceCell::new(),
            toastgen: Cell::new(0),
            bufs: RefCell::new(Vec::new()),
            cur: RefCell::new(None),
            alt: RefCell::new(None),
            needle: RefCell::new(String::new()),
            promptmode: Cell::new(Prompt::Go),
            items: RefCell::new(Vec::new()),
            cands: RefCell::new(None),
            sel: Cell::new(0),
        });
        let c: Retained<Client> = unsafe { msg_send![super(this), init] };

        let set = settings();
        let rect = NSRect::new(NSPoint::new(0.0, 0.0),
                               NSSize::new(set.window_size.0, set.window_size.1));
        let mut style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable | NSWindowStyleMask::Resizable;
        if set.borderless {
            // The page goes under the title bar.
            style |= NSWindowStyleMask::FullSizeContentView;
        }
        let win = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm), rect, style, NSBackingStoreType::Buffered, false)
        };
        unsafe { win.setReleasedWhenClosed(false) };
        if set.borderless {
            // No title bar and no buttons, but the rounded corners, the edge
            // and the shadow of a macOS window stay.
            win.setTitlebarAppearsTransparent(true);
            win.setTitleVisibility(NSWindowTitleVisibility::Hidden);
            for b in [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton,
                      NSWindowButton::ZoomButton] {
                if let Some(b) = win.standardWindowButton(b) {
                    b.setHidden(true);
                }
            }
        }
        win.setHasShadow(true);
        win.setAlphaValue(set.opacity.clamp(set.min_opacity, 1.0));
        win.setDelegate(Some(ProtocolObject::from_ref(&*c)));
        win.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenPrimary);
        win.setTabbingMode(NSWindowTabbingMode::Disallowed);
        let content = win.contentView().expect("content view");
        let bounds = content.bounds();
        let font = NSFont::monospacedSystemFontOfSize_weight(13.0, unsafe { NSFontWeightRegular });
        let top = bounds.size.height;
        let pinned = NSAutoresizingMaskOptions::ViewWidthSizable
            | NSAutoresizingMaskOptions::ViewMinYMargin;

        let bar = NSTextField::textFieldWithString(&ns(""), mtm);
        bar.setFrame(NSRect::new(NSPoint::new(0.0, top - BARHEIGHT),
                                 NSSize::new(bounds.size.width, BARHEIGHT)));
        bar.setAutoresizingMask(pinned);
        bar.setFont(Some(&font));
        bar.setBezeled(false);
        bar.setFocusRingType(NSFocusRingType::None);
        unsafe { bar.setDelegate(Some(ProtocolObject::from_ref(&*c))) };
        bar.setHidden(true);
        content.addSubview(&bar);

        let rows: Vec<_> = (0..set.menu_rows + 1).map(|i| {
            let r = NSTextField::labelWithString(&ns(""), mtm);
            let y = top - BARHEIGHT - ROWHEIGHT * (i as f64 + 1.0);
            r.setFrame(NSRect::new(NSPoint::new(0.0, y),
                                   NSSize::new(bounds.size.width, ROWHEIGHT)));
            r.setAutoresizingMask(pinned);
            r.setFont(Some(&font));
            r.setDrawsBackground(true);
            r.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            r.setHidden(true);
            content.addSubview(&r);
            r
        }).collect();

        let status = NSTextField::labelWithString(&ns(""), mtm);
        status.setFrame(NSRect::new(NSPoint::new(0.0, 0.0),
                                    NSSize::new(bounds.size.width, STATUSHEIGHT)));
        status.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable
            | NSAutoresizingMaskOptions::ViewMaxYMargin);
        status.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(11.0,
            unsafe { NSFontWeightRegular })));
        status.setDrawsBackground(true);
        status.setBackgroundColor(Some(&NSColor::windowBackgroundColor()));
        status.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        status.setHidden(!set.statusbar);
        content.addSubview(&status);
        let _ = c.ivars().status.set(status);

        let bufbar = NSTextField::labelWithString(&ns(""), mtm);
        bufbar.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin
            | NSAutoresizingMaskOptions::ViewMaxYMargin);
        bufbar.setDrawsBackground(true);
        bufbar.setBackgroundColor(Some(&NSColor::windowBackgroundColor()));
        bufbar.setHidden(!set.statusbar);
        content.addSubview(&bufbar);
        let _ = c.ivars().bufbar.set(bufbar);

        // A short message at the top of the window, for example when a link
        // opens a new buffer. See toast().
        let toast = NSTextField::labelWithString(&ns(""), mtm);
        toast.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(13.0,
            unsafe { NSFontWeightMedium })));
        toast.setTextColor(Some(&NSColor::whiteColor()));
        toast.setDrawsBackground(true);
        toast.setBackgroundColor(Some(&NSColor::controlAccentColor()));
        toast.setAlignment(NSTextAlignment::Center);
        toast.setWantsLayer(true);
        unsafe {
            let layer: Option<Retained<AnyObject>> = msg_send![&*toast, layer];
            if let Some(l) = layer {
                let _: () = msg_send![&*l, setCornerRadius: 6.0f64];
                let _: () = msg_send![&*l, setMasksToBounds: true];
            }
        }
        toast.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin
            | NSAutoresizingMaskOptions::ViewMaxXMargin
            | NSAutoresizingMaskOptions::ViewMinYMargin);
        toast.setHidden(true);
        content.addSubview(&toast);
        let _ = c.ivars().toast.set(toast);

        let _ = c.ivars().win.set(win.clone());
        let _ = c.ivars().bar.set(bar);
        let _ = c.ivars().rows.set(rows);

        let prev = clients().with_borrow(|cs| cs.last().map(|p| p.win().frame()));
        clients().with_borrow_mut(|cs| cs.push(c.clone()));

        c.addbuffer(None, true);

        let cfg = c.cur().expect("buffer").cfg();
        let mode = set.window_mode.as_str();
        match (mode, prev) {
            ("maximized" | "fullscreen", _) => {
                // The screen, less the menu bar and the Dock.
                let screen = win.screen().or_else(|| NSScreen::mainScreen(mtm));
                if let Some(s) = screen {
                    win.setFrame_display(s.visibleFrame(), true);
                }
            }
            (_, Some(r)) => win.setFrameTopLeftPoint(NSPoint::new(
                r.origin.x + 24.0, r.origin.y + r.size.height - 24.0)),
            (_, None) => win.center(),
        }
        win.makeKeyAndOrderFront(None);

        if mode == "fullscreen" || cfg.run_in_fullscreen || cfg.kiosk_mode {
            win.toggleFullScreen(None);
        }
        c
    }

    pub fn win(&self) -> &NSWindow {
        self.ivars().win.get().expect("window")
    }

    fn bar(&self) -> &NSTextField {
        self.ivars().bar.get().expect("bar")
    }

    fn rows(&self) -> &[Retained<NSTextField>] {
        self.ivars().rows.get().expect("rows")
    }

    /// The buffer that the window shows.
    pub fn cur(&self) -> Option<Retained<Buffer>> {
        self.ivars().cur.borrow().clone()
    }

    /// The buffers, the most recently used first.
    pub fn buffers_mru(&self) -> Vec<Retained<Buffer>> {
        let mut b = self.ivars().bufs.borrow().clone();
        b.sort_by_key(|b| std::cmp::Reverse(b.ivars().used.get()));
        b
    }

    /// Adds a buffer. It becomes the current buffer if show is true.
    pub fn addbuffer(&self, conf: Option<&WKWebViewConfiguration>, show: bool) -> Retained<Buffer> {
        self.addbufferwith(conf, show, false)
    }

    /// Adds a private buffer: no history, and cookies, cache and storage in
    /// memory only.
    pub fn addprivate(&self) -> Retained<Buffer> {
        self.addbufferwith(None, true, true)
    }

    fn addbufferwith(&self, conf: Option<&WKWebViewConfiguration>, show: bool,
                     private: bool) -> Retained<Buffer> {
        let me = self.retain();
        let t0 = std::time::Instant::now();
        let b = Buffer::new(&me, conf, private);
        if std::env::var_os("SURFER_TIMING").is_some() {
            eprintln!("timing: new buffer {:?}", t0.elapsed());
        }
        b.ivars().used.set(tick());
        let mut bufs = self.ivars().bufs.borrow_mut();
        // A new buffer goes after the current buffer, as in a tab bar.
        let at = self.cur()
            .and_then(|c| bufs.iter().position(|x| ptr::eq(&**x, &*c)))
            .map_or(bufs.len(), |i| i + 1);
        bufs.insert(at, b.clone());
        let n = bufs.len();
        drop(bufs);
        if show {
            self.show(&b);
        } else {
            self.updatetitle();
        }
        // The first buffer of a window needs no message.
        if n > 1 {
            let i = at + 1;
            self.toast(&if private {
                format!("private buffer {i}/{n}: no history, no data on disk")
            } else if show {
                format!("new buffer {i}/{n} · {} goes back", keyfor(alternate, |_| true))
            } else {
                format!("buffer {i}/{n} opened in the background · {} finds it",
                        keyfor(prompt, |a| matches!(a, Arg::Prompt(Prompt::Go))))
            });
        }
        b
    }

    /// Shows text at the top of the window for a short time.
    pub fn toast(&self, text: &str) {
        let Some(t) = self.ivars().toast.get() else { return };
        let Some(content) = self.win().contentView() else { return };
        t.setStringValue(&ns(&format!("  {text}  ")));
        t.sizeToFit();
        let b = content.bounds();
        let s = t.frame().size;
        let (w, h) = ((s.width + 8.0).min(b.size.width), s.height + 6.0);
        t.setFrame(NSRect::new(
            NSPoint::new(((b.size.width - w) / 2.0).max(0.0), b.size.height - h - 36.0),
            NSSize::new(w, h)));
        t.setAlphaValue(1.0);
        t.setHidden(false);

        // A later message cancels the fade of an earlier one.
        let gen = self.ivars().toastgen.get() + 1;
        self.ivars().toastgen.set(gen);
        let me = self.retain();
        let fade = RcBlock::new(move |_t: NonNull<NSTimer>| {
            if me.ivars().toastgen.get() == gen {
                if let Some(t) = me.ivars().toast.get() {
                    t.animator().setAlphaValue(0.0);
                }
            }
        });
        unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(2.5, false, &fade) };
    }

    /// Makes b the buffer that the window shows.
    pub fn show(&self, b: &Retained<Buffer>) {
        let old = self.cur();
        if old.as_ref().is_some_and(|o| ptr::eq(&**o, &**b)) {
            return;
        }
        let content = self.win().contentView().expect("content view");
        if let Some(old) = &old {
            old.view().removeFromSuperview();
            *self.ivars().alt.borrow_mut() = Some(Weak::from_retained(old));
        }
        let v = b.view();
        v.setFrame(self.viewframe());
        // Below the menu, so that the menu stays on top.
        content.addSubview_positioned_relativeTo(v, NSWindowOrderingMode::Below, Some(self.bar()));
        b.ivars().used.set(tick());
        *self.ivars().cur.borrow_mut() = Some(b.clone());
        if self.bar().isHidden() {
            self.win().makeFirstResponder(Some(&**v));
        }
        self.updatetitle();
    }

    /// Shows the buffer before (-1) or after (+1) the current buffer.
    pub fn cycle(&self, dir: i32) {
        let bufs = self.ivars().bufs.borrow().clone();
        let Some(cur) = self.cur() else { return };
        let Some(i) = bufs.iter().position(|b| ptr::eq(&**b, &*cur)) else { return };
        let n = bufs.len() as i32;
        let j = (i as i32 + dir).rem_euclid(n) as usize;
        self.show(&bufs[j]);
    }

    /// Shows the buffer that the window showed before this one.
    pub fn alternate(&self) {
        let alt = self.ivars().alt.borrow().as_ref().and_then(|w| w.load());
        if let Some(b) = alt.filter(|a| self.has(a)) {
            self.show(&b);
        }
    }

    fn has(&self, b: &Buffer) -> bool {
        self.ivars().bufs.borrow().iter().any(|x| ptr::eq(&**x, b))
    }

    /// Closes buffer b. The window shows the alternate buffer, or the most
    /// recently used one. The window closes with its last buffer.
    pub fn closebuffer(&self, b: &Buffer) {
        if !self.has(b) {
            return;
        }
        self.ivars().bufs.borrow_mut().retain(|x| !ptr::eq(&**x, b));
        b.close();
        let wascur = self.cur().is_some_and(|c| ptr::eq(&*c, b));
        if !wascur {
            self.updatetitle();
            return;
        }
        *self.ivars().cur.borrow_mut() = None;
        let alt = self.ivars().alt.borrow().as_ref().and_then(|w| w.load())
            .filter(|a| self.has(a));
        let next = alt.or_else(|| self.buffers_mru().into_iter().next());
        match next {
            Some(n) => self.show(&n),
            None => self.win().close(),
        }
    }

    /// The frame of a web view: the window, less the status bar.
    pub fn viewframe(&self) -> NSRect {
        let mut r = self.win().contentView().expect("content view").bounds();
        if settings().statusbar {
            r.origin.y += STATUSHEIGHT;
            r.size.height -= STATUSHEIGHT;
        }
        r
    }

    /// Sets the window title and the status bar.
    pub fn updatetitle(&self) {
        let Some(b) = self.cur() else { return };
        let name = b.name();
        let text = if b.cfg().show_indicators {
            let bufs = self.ivars().bufs.borrow();
            let n = bufs.len();
            let i = bufs.iter().position(|x| ptr::eq(&**x, &*b)).map_or(0, |i| i + 1);
            let count = if n > 1 { format!(" {i}/{n}") } else { String::new() };
            format!("{}{count} | {name}", b.indicators())
        } else {
            name
        };
        let text = ns(&text);
        self.win().setTitle(&text);
        if let Some(s) = self.ivars().status.get() {
            s.setStringValue(&text);
        }
        self.updatebufbar();
    }

    /// Draws the buffer list: a box with the number of each buffer, and
    /// the buffer on the screen in the accent color.
    fn updatebufbar(&self) {
        let (Some(bar), Some(status)) = (self.ivars().bufbar.get(), self.ivars().status.get())
        else { return };
        let Some(content) = self.win().contentView() else { return };
        let cur = self.cur();
        let bufs = self.ivars().bufs.borrow();

        let mut text = String::new();
        let mut boxes = Vec::new();
        for (i, b) in bufs.iter().enumerate() {
            if i > 0 {
                text.push(' ');
            }
            let label = format!(" {} ", i + 1);
            let on = cur.as_ref().is_some_and(|c| ptr::eq(&**c, &**b));
            boxes.push((text.len(), label.len(), on));
            text.push_str(&label);
        }
        text.push(' ');

        let s = NSMutableAttributedString::initWithString(
            NSMutableAttributedString::alloc(), &ns(&text));
        let all = NSRange::new(0, text.len());
        let regular = NSFont::monospacedSystemFontOfSize_weight(11.0, unsafe { NSFontWeightRegular });
        let bold = NSFont::monospacedSystemFontOfSize_weight(11.0, unsafe { NSFontWeightBold });
        let (accent, idle) = (NSColor::controlAccentColor(),
                              NSColor::unemphasizedSelectedContentBackgroundColor());
        let (white, label) = (NSColor::whiteColor(), NSColor::labelColor());
        unsafe {
            s.addAttribute_value_range(NSFontAttributeName, &regular, all);
            for (at, len, on) in boxes {
                let r = NSRange::new(at, len);
                s.addAttribute_value_range(NSBackgroundColorAttributeName,
                                           if on { &*accent } else { &*idle }, r);
                s.addAttribute_value_range(NSForegroundColorAttributeName,
                                           if on { &*white } else { &*label }, r);
                if on {
                    s.addAttribute_value_range(NSFontAttributeName, &bold, r);
                }
            }
        }
        bar.setAttributedStringValue(&s);
        bar.sizeToFit();

        // At the right end of the status bar; the status text stops before it.
        let w = content.bounds().size.width;
        let bw = bar.frame().size.width.min(w);
        bar.setFrame(NSRect::new(NSPoint::new(w - bw, 0.0), NSSize::new(bw, STATUSHEIGHT)));
        status.setFrame(NSRect::new(NSPoint::new(0.0, 0.0),
                                    NSSize::new((w - bw).max(0.0), STATUSHEIGHT)));
    }

    /// Changes the opacity of the window by d, or sets it to the opacity of
    /// the settings if d is 0.
    pub fn opacity(&self, d: f64) {
        let s = settings();
        let w = self.win();
        let a = if d == 0.0 { s.opacity } else { w.alphaValue() + d };
        w.setAlphaValue(a.clamp(s.min_opacity, 1.0));
    }

    /// Opens the menu: the go menu with rows, or the find prompt.
    pub fn showmenu(&self, mode: Prompt) {
        let bar = self.bar();
        self.ivars().promptmode.set(mode);
        let engine = settings().search.clone();
        bar.setPlaceholderString(Some(&ns(&match mode {
            Prompt::Go => "go: buffer, bookmark, history, uri or search".to_string(),
            Prompt::Find => "find:".to_string(),
            Prompt::Search => format!("search {engine}: (or start with an engine name)"),
            Prompt::Later => {
                let n = crate::store::readlater().len();
                format!("read later: {n} pages, the oldest first")
            }
        })));
        let text = match mode {
            Prompt::Find => self.ivars().needle.borrow().clone(),
            _ => String::new(),
        };
        bar.setStringValue(&ns(&text));
        bar.setHidden(false);
        self.win().makeFirstResponder(Some(bar));
        unsafe { bar.selectText(None) };
        *self.ivars().cands.borrow_mut() = None;
        self.refreshmenu(true);
    }

    pub fn hidemenu(&self) {
        *self.ivars().cands.borrow_mut() = None;
        self.bar().setHidden(true);
        for r in self.rows() {
            r.setHidden(true);
        }
        self.ivars().items.borrow_mut().clear();
        if let Some(b) = self.cur() {
            self.win().makeFirstResponder(Some(&**b.view()));
        }
    }

    /// True when the menu has the keyboard focus.
    pub fn menu_has_focus(&self) -> bool {
        let bar = self.bar();
        if bar.isHidden() {
            return false;
        }
        match (self.win().firstResponder(), bar.currentEditor()) {
            (Some(fr), Some(ed)) => ptr::eq(Retained::as_ptr(&fr).cast::<u8>(),
                                            Retained::as_ptr(&ed).cast::<u8>()),
            _ => false,
        }
    }

    /// Finds the rows for the text in the menu and draws them. With reset,
    /// the selection goes to the first row (see menu::firstrow).
    fn refreshmenu(&self, reset: bool) {
        let t0 = std::time::Instant::now();
        self.refreshmenu1(reset);
        if std::env::var_os("SURFER_TIMING").is_some() {
            eprintln!("timing: menu {:?}", t0.elapsed());
        }
    }

    fn refreshmenu1(&self, reset: bool) {
        let text = self.bar().stringValue().to_string();
        let mode = self.ivars().promptmode.get();
        let items = if matches!(mode, Prompt::Go | Prompt::Later) {
            let mut cands = self.ivars().cands.borrow_mut();
            let c = cands.get_or_insert_with(|| menu::prepare(self, mode == Prompt::Later));
            menu::candidates(c, &text)
        } else {
            Vec::new()
        };
        let sel = if reset { menu::firstrow(self, &items) } else { self.ivars().sel.get() };
        let sel = sel.min(items.len().saturating_sub(1));
        self.ivars().sel.set(sel);
        let cur = self.cur();
        let (selbg, selfg) = (NSColor::selectedContentBackgroundColor(),
                              NSColor::alternateSelectedControlTextColor());
        let (bg, fg) = (NSColor::windowBackgroundColor(), NSColor::labelColor());

        for (i, r) in self.rows().iter().enumerate() {
            match items.get(i) {
                Some(it) => {
                    let iscur = it.buf.as_ref().zip(cur.as_ref())
                        .is_some_and(|(a, b)| ptr::eq(&**a, &**b));
                    r.setStringValue(&ns(&it.line(iscur)));
                    let s = i == sel;
                    r.setBackgroundColor(Some(if s { &selbg } else { &bg }));
                    r.setTextColor(Some(if s { &selfg } else { &fg }));
                    r.setHidden(false);
                }
                None => r.setHidden(true),
            }
        }
        *self.ivars().items.borrow_mut() = items;
    }

    /// The keys of the menu. Returns true if the menu used the command.
    fn menucommand(&self, s: Sel) -> bool {
        let iv = self.ivars();
        let n = iv.items.borrow().len();
        if s == sel!(cancelOperation:) {
            self.hidemenu();
        } else if s == sel!(moveDown:) || s == sel!(moveUp:) {
            if n > 0 {
                let d = if s == sel!(moveDown:) { 1 } else { n - 1 };
                iv.sel.set((iv.sel.get() + d) % n);
                self.refreshmenu(false);
            }
        } else if s == sel!(insertTab:) {
            // Complete the text with the uri of the selected row.
            let uri = iv.items.borrow().get(iv.sel.get()).map(|it| it.uri.clone());
            if let Some(uri) = uri {
                self.bar().setStringValue(&ns(&uri));
                if let Some(ed) = self.bar().currentEditor() {
                    unsafe { ed.moveToEndOfDocument(None) };
                }
                self.refreshmenu(false);
            }
        } else if s == sel!(insertNewline:) {
            self.accept(false);
        } else {
            return false;
        }
        true
    }

    /// Enter: use the selected row. With Shift, go to the text as typed.
    /// With newbuf (Cmd-Enter), open the page in a new buffer.
    pub fn accept(&self, newbuf: bool) {
        let text = self.bar().stringValue().to_string();
        let shift = NSApplication::sharedApplication(self.mtm()).currentEvent()
            .is_some_and(|e| e.modifierFlags().contains(NSEventModifierFlags::Shift));
        let item = self.ivars().items.borrow().get(self.ivars().sel.get()).cloned();
        let mode = self.ivars().promptmode.get();
        self.hidemenu();
        let Some(cur) = self.cur() else { return };

        if mode == Prompt::Find {
            *self.ivars().needle.borrow_mut() = text;
            find(self, &Arg::I(1));
            return;
        }
        if mode == Prompt::Search {
            if text.trim().is_empty() {
                return;
            }
            let b = if newbuf { self.addbuffer(None, true) } else { cur };
            b.loaduri(&searchuri(&text));
            return;
        }
        if mode == Prompt::Later && item.is_none() {
            return;
        }
        let uri = match item {
            _ if shift && mode == Prompt::Go => text.trim().to_string(),
            Some(Item { kind: Kind::Buf, buf: Some(nb), .. }) => return self.show(&nb),
            Some(it) => it.uri,
            None => text.trim().to_string(),
        };
        let b = if newbuf { self.addbuffer(None, true) } else { cur };
        b.loaduri(&uri);
    }
}
