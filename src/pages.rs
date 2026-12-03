// See LICENSE file for copyright and license details.
//
// Pages that surf makes itself, at surfer:// uris:
//
//   surfer://later       the read-later list
//   surfer://bookmarks   the bookmarks
//
// Both are the same list page, with keys to move through the list, filter
// it, open a page and take it off the list. A WKURLSchemeHandler serves
// them. A page sends commands (remove, add, open) with the "surfcmd"
// message handler; surf takes them from surfer:// pages only, so that a web
// site cannot change the lists.

use std::cell::OnceCell;

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, AnyThread, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSData, NSDictionary, NSString, NSURLResponse};
use objc2_web_kit::{
    WKScriptMessage, WKURLSchemeHandler, WKURLSchemeTask, WKWebView, WKWebViewConfiguration,
};

use crate::buffer::{jsstring, ns, Buffer};
use crate::settings::settings;
use crate::store;
use crate::types::Page;

pub const SCHEME: &str = "surfer";

/// A list that a surfer:// page shows.
struct List {
    page: Page,
    host: &'static str,
    title: &'static str,
    /// What d does to a page, for the hint line and the message.
    done: &'static str,
    empty: &'static str,
    file: fn() -> String,
    entries: fn() -> Vec<(String, String)>,
    remove: fn(&str) -> bool,
}

const LISTS: &[List] = &[
    List {
        page: Page::Later,
        host: "later",
        title: "Read later",
        done: "done",
        empty: "The list is empty. Cmd-Shift-l adds the page that you look at.",
        file: || settings().readlater_file.clone(),
        entries: store::readlater,
        remove: store::removereadlater,
    },
    List {
        page: Page::Bookmarks,
        host: "bookmarks",
        title: "Bookmarks",
        done: "remove",
        empty: "There are no bookmarks. Cmd-d adds the page that you look at.",
        file: || settings().bookmark_file.clone(),
        entries: store::bookmarks,
        remove: store::removebookmark,
    },
];

fn list(host: &str) -> Option<&'static List> {
    LISTS.iter().find(|l| l.host == host)
}

/// The uri of a page, for example surfer://later.
pub fn uri(p: Page) -> String {
    let l = LISTS.iter().find(|l| l.page == p).expect("page");
    format!("{SCHEME}://{}", l.host)
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SurfPages"]
    struct Pages;

    unsafe impl NSObjectProtocol for Pages {}

    unsafe impl WKURLSchemeHandler for Pages {
        #[unsafe(method(webView:startURLSchemeTask:))]
        fn start(&self, _v: &WKWebView, task: &ProtocolObject<dyn WKURLSchemeTask>) {
            let req = unsafe { task.request() };
            let Some(url) = req.URL() else { return };
            let host = url.host().map(|h| h.to_string()).unwrap_or_default();
            let html = match list(&host) {
                Some(l) => listpage(l),
                None => format!("<p>surfer: no page {}</p>",
                                url.absoluteString().map(|s| s.to_string()).unwrap_or_default()),
            };
            let body = html.into_bytes();
            let resp = NSURLResponse::initWithURL_MIMEType_expectedContentLength_textEncodingName(
                NSURLResponse::alloc(), &url, Some(&ns("text/html")), body.len() as isize,
                Some(&ns("utf-8")));
            unsafe {
                task.didReceiveResponse(&resp);
                task.didReceiveData(&NSData::with_bytes(&body));
                task.didFinish();
            }
        }

        #[unsafe(method(webView:stopURLSchemeTask:))]
        fn stop(&self, _v: &WKWebView, _task: &ProtocolObject<dyn WKURLSchemeTask>) {}
    }
);

thread_local! {
    static PAGES: OnceCell<Retained<Pages>> = const { OnceCell::new() };
}

/// Lets conf load surfer:// pages.
pub fn register(conf: &WKWebViewConfiguration) {
    let mtm = MainThreadMarker::new().expect("main thread");
    let h = PAGES.with(|p| p.get_or_init(|| unsafe { msg_send![Pages::alloc(mtm), init] }).clone());
    unsafe {
        conf.setURLSchemeHandler_forURLScheme(Some(ProtocolObject::from_ref(&*h)), &ns(SCHEME));
    }
}

/// A list page. The list is in a script, so that the keys can move through
/// it and filter it with no new load.
fn listpage(l: &List) -> String {
    let items: Vec<String> = (l.entries)().iter()
        .map(|(u, t)| format!("{{uri:{},title:{}}}", jsstring(u), jsstring(t)))
        .collect();
    format!(r#"<!doctype html>
<html><head><meta charset="utf-8"><title>{title}</title>
<meta name="color-scheme" content="light dark">
<style>
body {{ font: 15px -apple-system, system-ui, sans-serif; max-width: 760px;
        margin: 48px auto; padding: 0 20px; }}
h1 {{ font-size: 22px; font-weight: 600; margin: 0 0 4px; }}
.hint {{ color: GrayText; font-size: 12px; margin-bottom: 14px; }}
kbd {{ font: 11px ui-monospace, monospace; border: 1px solid GrayText;
       border-radius: 4px; padding: 0 4px; }}
#f {{ display: none; width: 100%; box-sizing: border-box; font: 14px ui-monospace, monospace;
      padding: 6px 10px; margin-bottom: 10px; border: 1px solid GrayText; border-radius: 6px;
      background: Canvas; color: CanvasText; outline: none; }}
#f.on {{ display: block; }}
ol {{ list-style: none; padding: 0; margin: 0; }}
li {{ padding: 10px 12px; border-radius: 8px; cursor: pointer; }}
li .t {{ font-weight: 500; }}
li .u {{ font-size: 12px; opacity: .65; margin-top: 2px; }}
li.sel {{ background: AccentColor; color: AccentColorText; }}
li.sel .u {{ opacity: .85; }}
.empty, #msg {{ color: GrayText; }}
#msg {{ font-size: 12px; min-height: 16px; margin-top: 12px; }}
</style></head><body>
<h1>{title} <span id="n"></span></h1>
<div class="hint"><kbd>j</kbd> <kbd>k</kbd> move &middot; <kbd>Enter</kbd> open &middot;
<kbd>O</kbd> open in a background buffer &middot; <kbd>d</kbd> {done} &middot;
<kbd>u</kbd> undo &middot; <kbd>/</kbd> filter &middot; <kbd>g</kbd> <kbd>G</kbd> first, last</div>
<input id="f" placeholder="filter" autocomplete="off" spellcheck="false">
<ol id="l"></ol>
<div id="msg"></div>
<script>
var LIST = {list}, EMPTY = {empty};
var items = [{items}];
var sel = 0, undo = [], q = '';
var f = document.getElementById('f');
function post(m) {{ m.list = LIST; window.webkit.messageHandlers.surfcmd.postMessage(m); }}
function host(u) {{ try {{ var x = new URL(u); return x.host + x.pathname; }} catch (e) {{ return u; }} }}
function say(s) {{ document.getElementById('msg').textContent = s; }}
// The items that the filter shows, as indexes into items.
function shown() {{
  var r = [], w = q.toLowerCase().split(/\s+/).filter(Boolean);
  items.forEach(function (it, i) {{
    var s = (it.title + ' ' + it.uri).toLowerCase();
    if (w.every(function (x) {{ return s.indexOf(x) >= 0; }})) r.push(i);
  }});
  return r;
}}
function draw() {{
  var l = document.getElementById('l'), v = shown();
  document.getElementById('n').textContent = items.length ?
    '(' + (q ? v.length + ' of ' : '') + items.length + ')' : '';
  l.textContent = '';
  if (!v.length) {{
    var e = document.createElement('li'); e.className = 'empty';
    e.textContent = items.length ? 'Nothing matches the filter.' : EMPTY;
    l.appendChild(e); return;
  }}
  if (sel >= v.length) sel = v.length - 1;
  if (sel < 0) sel = 0;
  v.forEach(function (idx, i) {{
    var it = items[idx];
    var e = document.createElement('li'); if (i === sel) e.className = 'sel';
    var t = document.createElement('div'); t.className = 't'; t.textContent = it.title || it.uri;
    var u = document.createElement('div'); u.className = 'u'; u.textContent = host(it.uri);
    e.appendChild(t); e.appendChild(u);
    e.onclick = function () {{ sel = i; open(false); }};
    l.appendChild(e);
  }});
  var s = l.children[sel]; if (s) s.scrollIntoView({{ block: 'nearest' }});
}}
function cur() {{ var v = shown(); return v.length ? v[sel] : -1; }}
function open(bg) {{
  var i = cur(); if (i < 0) return; var it = items[i];
  if (bg) {{ post({{ cmd: 'open', uri: it.uri }}); say('opened in a background buffer: ' + (it.title || it.uri)); }}
  else location.href = it.uri;
}}
function done() {{
  var i = cur(); if (i < 0) return; var it = items[i];
  post({{ cmd: 'remove', uri: it.uri }});
  undo.push({{ it: it, at: i }}); items.splice(i, 1);
  say('{done}: ' + (it.title || it.uri) + ' (u: undo)'); draw();
}}
function unremove() {{
  var x = undo.pop(); if (!x) return;
  post({{ cmd: 'add', uri: x.it.uri, title: x.it.title, at: String(x.at) }});
  items.splice(x.at, 0, x.it); say('back: ' + (x.it.title || x.it.uri)); draw();
}}
f.addEventListener('input', function () {{ q = f.value; sel = 0; draw(); }});
f.addEventListener('keydown', function (e) {{
  if (e.key === 'Escape') {{ q = ''; f.value = ''; f.classList.remove('on'); f.blur(); sel = 0; draw(); }}
  else if (e.key === 'Enter' || e.key === 'ArrowDown') {{ f.blur(); }}
  else return;
  e.preventDefault();
}});
document.addEventListener('keydown', function (e) {{
  if (e.target === f || e.metaKey || e.ctrlKey || e.altKey) return;
  var k = e.key, n = shown().length;
  if (k === 'j' || k === 'ArrowDown') sel = Math.min(sel + 1, n - 1);
  else if (k === 'k' || k === 'ArrowUp') sel = Math.max(sel - 1, 0);
  else if (k === 'g') sel = 0;
  else if (k === 'G') sel = n - 1;
  else if (k === 'Enter' || k === 'o') return open(false);
  else if (k === 'O') return open(true);
  else if (k === 'd' || k === 'x') return done();
  else if (k === 'u') return unremove();
  else if (k === '/') {{ f.classList.add('on'); f.focus(); f.select(); }}
  else if (k === 'Escape' && q) {{ q = ''; f.value = ''; f.classList.remove('on'); sel = 0; }}
  else return;
  e.preventDefault(); draw();
}});
// Back from a page: read the list again, as it can have changed.
addEventListener('pageshow', function (e) {{ if (e.persisted) location.reload(); }});
draw();
</script></body></html>"#,
        title = l.title, done = l.done,
        list = jsstring(l.host), empty = jsstring(l.empty),
        items = items.join(","))
}

/// A command from a surfer:// page: remove, add or open.
pub fn command(b: &Buffer, m: &WKScriptMessage) {
    let from = unsafe { m.frameInfo().request() };
    let scheme = from.URL().and_then(|u| u.scheme()).map(|s| s.to_string());
    if scheme.as_deref() != Some(SCHEME) {
        eprintln!("surfer: a command from a page that is not a surfer:// page; ignored");
        return;
    }
    let body = unsafe { m.body() };
    let Ok(d) = body.downcast::<NSDictionary>() else { return };
    let get = |k: &str| -> String {
        d.objectForKey(&ns(k))
            .and_then(|o| o.downcast::<NSString>().ok())
            .map(|s| s.to_string())
            .unwrap_or_default()
    };
    let (cmd, uri) = (get("cmd"), get("uri"));
    let Some(l) = list(&get("list")) else {
        eprintln!("surfer: a page command for no list");
        return;
    };
    match cmd.as_str() {
        "remove" => { (l.remove)(&uri); }
        "add" => {
            let at = get("at").parse().unwrap_or(usize::MAX);
            store::insertintolist(&(l.file)(), at, &uri, &get("title"));
        }
        "open" => {
            if let Some(c) = b.client() {
                c.addbuffer(None, false).loaduri(&uri);
            }
        }
        _ => eprintln!("surfer: unknown page command {cmd}"),
    }
}
