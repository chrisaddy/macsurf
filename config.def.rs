// See LICENSE file for copyright and license details.
//
// The first build copies this file to config.rs. Edit config.rs and build
// again to change the configuration.

/// Append the surf version to the user agent.
pub const SURFER_USERAGENT: bool = true;
/// Or override the whole user agent string, if it is not empty.
pub const FULL_USERAGENT: &str = "";
/// WebKit leaves out the browser token, and many sites need one.
pub const UA_APPNAME: &str = "Version/26.0 Safari/605.1.15";
/// Settings that you can change with no new build: opacity, search engines,
/// page defaults and more. Each value that it does not set comes from this
/// file. See config.example.toml.
pub const CONFIGFILE: &str = "~/.surfer/config.toml";
pub const SCRIPTFILE: &str = "~/.surfer/script.js";
pub const STYLEDIR: &str = "~/.surfer/styles/";
pub const DOWNLOADDIR: &str = "~/Downloads/";
/// One bookmark on each line: uri, a space, the title.
pub const BOOKMARKFILE: &str = "~/.surfer/bookmarks";
/// The read-later list: the same format, the oldest first.
pub const READLATERFILE: &str = "~/.surfer/readlater";
/// One visit on each line. The go menu ranks history by it.
pub const HISTORYFILE: &str = "~/.surfer/history";

/// The go menu: the number of rows, and the weight of frecency against the
/// fuzzy match score for history rows: score + ln(1 + frecency) * weight.
/// The rows are in groups: open buffers, then bookmarks, then history.
pub const MENUROWS: usize = 12;
pub const MENU_FRECENCY_WEIGHT: f64 = 8.0;

/// The letters of the hint mode labels, the easiest to type first.
pub const HINTCHARS: &str = "sadfjklewcmpgh";

/// Default parameters. Per-uri parameters (URIPARAMS) override them, the
/// command line overrides both, and a toggle key overrides all of them.
pub const DEFCONFIG: Config = Config {
    access_microphone: false,
    access_webcam: false,
    dark_mode: false,
    ephemeral: false,
    inspector: false,
    javascript: true,
    kiosk_mode: false,
    load_images: true,
    media_manual_play: true,
    run_in_fullscreen: false,
    show_indicators: true,
    strict_tls: true,
    style: true,
    zoom_level: 1.0,
    block: true,
};

/// The first entry whose regex matches the uri applies.
pub const URIPARAMS: &[UriParams] = &[
    UriParams {
        uri: r"(://|\.)suckless\.org(/|$)",
        set: Params { javascript: Some(false), ..Params::NONE },
    },
];

/// How a new window opens: "maximized" (the screen, less the menu bar and
/// the Dock), "fullscreen" (macOS fullscreen) or "window" (WINSIZE).
pub const WINDOWMODE: &str = "maximized";
/// Privacy. Load https in place of http; if https fails for a host, surf
/// loads http and does not try that host again until it starts again.
pub const HTTPS_UPGRADE: bool = true;
/// Query parameters that surf removes from each uri before it loads it.
/// A name that ends in * is a prefix.
pub const STRIP_PARAMS: &[&str] = &[
    "utm_*", "fbclid", "gclid", "gclsrc", "dclid", "gbraid", "wbraid", "msclkid",
    "yclid", "twclid", "ttclid", "li_fat_id", "mc_cid", "mc_eid", "igshid",
    "_hsenc", "_hsmi", "mkt_tok", "oly_anon_id", "oly_enc_id", "vero_id",
    "__s", "ref_src", "s_cid", "ncid",
];
/// Once a day, at start, look for a new release of surfer and offer to
/// install it.
pub const UPDATE_CHECK: bool = true;
/// History keeps the visits of this many days; 0 keeps all. surf removes
/// older visits from HISTORYFILE when it starts.
pub const HISTORY_LOOKBACK: u64 = 90;
/// Ad and tracker blocking: filter lists in the Adblock Plus format. surf
/// downloads them to ~/.surfer/blocklists/ and again after BLOCKLIST_DAYS.
/// The block parameter of DEFCONFIG turns blocking on or off.
pub const BLOCKLISTS: &[&str] = &[
    "https://easylist.to/easylist/easylist.txt",
    "https://easylist.to/easylist/easyprivacy.txt",
];
pub const BLOCKLIST_DAYS: u64 = 7;
/// The page that surf loads when it starts with no uri.
pub const HOMEPAGE: &str = "about:blank";
/// Where a link that a page opens in a new tab (target="_blank") goes: a new
/// buffer on the screen ("show") or in the background ("background"). A
/// message at the top of the window tells you that it is a new buffer.
pub const TARGET_BLANK: &str = "show";
/// The window size for WINDOWMODE "window": width, height.
pub const WINSIZE: (f64, f64) = (800.0, 600.0);
/// No title bar and no buttons. The window keeps the rounded corners and
/// the shadow of macOS. Resize it from its edges.
pub const BORDERLESS: bool = true;
/// A status line at the bottom of the window, with the text of the title:
/// indicators, buffer number, link under the mouse, title.
pub const STATUSBAR: bool = true;
/// The opacity of the window, from MINOPACITY to 1.0.
pub const OPACITY: f64 = 1.0;
pub const MINOPACITY: f64 = 0.2;

/// Search engines: name, uri with %s for the query. In the go menu and the
/// search prompt, a first word that is an engine name selects that engine:
/// "gh surf" searches GitHub. Other text that is not an address searches
/// with DEFAULT_SEARCH.
pub const SEARCHENGINES: &[(&str, &str)] = &[
    ("google", "https://www.google.com/search?q=%s"),
    ("ddg", "https://duckduckgo.com/?q=%s"),
    ("gh", "https://github.com/search?q=%s"),
    ("wiki", "https://en.wikipedia.org/w/index.php?search=%s"),
];
pub const DEFAULT_SEARCH: &str = "google";

/// The command that opens a uri that surf does not show itself, for
/// example mailto: links. surf adds the uri as the last argument.
pub const PLUMB: &[&str] = &["/usr/bin/open"];

/// Site styles: (regex, file in STYLEDIR). The first match applies.
pub const STYLES: &[(&str, &str)] = &[
    (".*", "default.css"),
];

pub const MODKEY: Mods = CMD;

/// Hotkeys. A key is the character that the key types without modifiers,
/// in lower case. Cmd-c, Cmd-v, Cmd-x, Cmd-a, Cmd-z, Cmd-m and Cmd-q are in
/// the menu bar and keep their usual macOS meaning.
pub const KEYS: &[Key] = &[
    //    modifier          key        function          argument
    // the go menu: buffers, bookmarks, history or a uri
    Key { m: MODKEY,         k: 'o',    f: prompt,        a: Arg::Prompt(Prompt::Go) },
    Key { m: MODKEY,         k: 'd',    f: bookmark,      a: Arg::None },
    Key { m: MODKEY | SHIFT, k: 'd',    f: unbookmark,    a: Arg::None },
    Key { m: MODKEY | SHIFT, k: 'l',    f: readlater,     a: Arg::None },
    Key { m: MODKEY | OPT,   k: 'l',    f: prompt,        a: Arg::Prompt(Prompt::Later) },
    Key { m: MODKEY,         k: 'e',    f: page,          a: Arg::Page(Page::Later) },
    Key { m: MODKEY,         k: 's',    f: page,          a: Arg::Page(Page::Bookmarks) },
    Key { m: MODKEY,         k: ',',    f: help,          a: Arg::None },
    Key { m: MODKEY | SHIFT, k: '<',    f: reloadconfig,  a: Arg::None },
    Key { m: MODKEY | SHIFT, k: KEY_DELETE, f: wipehistory, a: Arg::None },

    // buffers, as in vim
    Key { m: MODKEY,         k: 'w',    f: closebuffer,   a: Arg::None },
    Key { m: MODKEY | SHIFT, k: 'e',    f: privatebuffer, a: Arg::None },
    Key { m: MODKEY | SHIFT, k: 'w',    f: closewindow,   a: Arg::None },
    Key { m: MODKEY,         k: '^',    f: alternate,     a: Arg::None },
    Key { m: MODKEY,         k: '6',    f: alternate,     a: Arg::None },
    Key { m: MODKEY,         k: ']',    f: cyclebuffer,   a: Arg::I(1) },
    Key { m: MODKEY,         k: '[',    f: cyclebuffer,   a: Arg::I(-1) },

    Key { m: MODKEY,         k: 'f',    f: prompt,        a: Arg::Prompt(Prompt::Find) },
    Key { m: MODKEY,         k: '/',    f: prompt,        a: Arg::Prompt(Prompt::Search) },

    Key { m: 0,              k: KEY_ESCAPE, f: stop,      a: Arg::None },
    Key { m: MODKEY,         k: '.',    f: stop,          a: Arg::None },

    Key { m: MODKEY | SHIFT, k: 'r',    f: reload,        a: Arg::I(1) },
    Key { m: MODKEY,         k: 'r',    f: reload,        a: Arg::I(0) },

    Key { m: MODKEY,         k: 'l',    f: navigate,      a: Arg::I(1) },
    Key { m: MODKEY,         k: 'h',    f: navigate,      a: Arg::I(-1) },

    // vertical and horizontal scrolling, in viewport percentage
    Key { m: MODKEY,         k: 'j',    f: scrollv,       a: Arg::I(10) },
    Key { m: MODKEY,         k: 'k',    f: scrollv,       a: Arg::I(-10) },
    Key { m: MODKEY,         k: ' ',    f: scrollv,       a: Arg::I(50) },
    Key { m: MODKEY,         k: 'b',    f: scrollv,       a: Arg::I(-50) },
    Key { m: MODKEY,         k: 'i',    f: scrollh,       a: Arg::I(10) },
    Key { m: MODKEY,         k: 'u',    f: scrollh,       a: Arg::I(-10) },

    Key { m: MODKEY | SHIFT, k: 'j',    f: zoom,          a: Arg::I(-1) },
    Key { m: MODKEY | SHIFT, k: 'k',    f: zoom,          a: Arg::I(1) },
    Key { m: MODKEY | SHIFT, k: 'q',    f: zoom,          a: Arg::I(0) },
    Key { m: MODKEY,         k: '-',    f: zoom,          a: Arg::I(-1) },
    Key { m: MODKEY,         k: '+',    f: zoom,          a: Arg::I(1) },
    Key { m: MODKEY,         k: '=',    f: zoom,          a: Arg::I(1) },
    Key { m: MODKEY,         k: '0',    f: zoom,          a: Arg::I(0) },

    Key { m: MODKEY,         k: 'p',    f: clipboard,     a: Arg::I(1) },
    Key { m: MODKEY,         k: 'y',    f: clipboard,     a: Arg::I(0) },

    Key { m: MODKEY,         k: 'g',    f: find,          a: Arg::I(1) },
    Key { m: MODKEY | SHIFT, k: 'g',    f: find,          a: Arg::I(-1) },

    // hint mode: a label on each link; type it to click. The same key leaves.
    Key { m: MODKEY,         k: 'n',    f: hints,         a: Arg::None },

    Key { m: MODKEY | SHIFT, k: 'p',    f: print,         a: Arg::None },
    Key { m: MODKEY,         k: 't',    f: showcert,      a: Arg::None },

    Key { m: MODKEY | OPT,   k: '=',    f: opacity,       a: Arg::I(1) },
    Key { m: MODKEY | OPT,   k: '-',    f: opacity,       a: Arg::I(-1) },
    Key { m: MODKEY | OPT,   k: '0',    f: opacity,       a: Arg::I(0) },
    Key { m: 0,              k: KEY_F11, f: togglefullscreen, a: Arg::None },
    Key { m: MODKEY | CTRL,  k: 'f',    f: togglefullscreen, a: Arg::None },
    Key { m: MODKEY | SHIFT, k: 'o',    f: toggleinspector,  a: Arg::None },

    Key { m: MODKEY | SHIFT, k: 's',    f: toggle,        a: Arg::Toggle(Toggle::JavaScript) },
    Key { m: MODKEY | SHIFT, k: 'a',    f: toggle,        a: Arg::Toggle(Toggle::Block) },
    Key { m: MODKEY | SHIFT, k: 'i',    f: toggle,        a: Arg::Toggle(Toggle::LoadImages) },
    Key { m: MODKEY | SHIFT, k: 't',    f: toggle,        a: Arg::Toggle(Toggle::StrictTls) },
    Key { m: MODKEY | SHIFT, k: 'm',    f: toggle,        a: Arg::Toggle(Toggle::Style) },
    Key { m: MODKEY | SHIFT, k: 'b',    f: toggle,        a: Arg::Toggle(Toggle::DarkMode) },
];

/// Mouse buttons. OnLink is a click that follows a link.
pub const BUTTONS: &[Button] = &[
    //       target     mask            button       function         argument
    Button { t: OnLink, m: 0,              b: BTN_MIDDLE,  f: clicknewbuffer, a: Arg::None },
    Button { t: OnLink, m: MODKEY,         b: BTN_MIDDLE,  f: clicknewbuffer, a: Arg::None },
    Button { t: OnLink, m: MODKEY,         b: BTN_LEFT,    f: clicknewbuffer, a: Arg::None },
    Button { t: OnLink, m: MODKEY | SHIFT, b: BTN_LEFT,    f: clicknewwindow, a: Arg::None },
    Button { t: OnAny,  m: 0,      b: BTN_BACK,    f: clicknavigate,  a: Arg::I(-1) },
    Button { t: OnAny,  m: 0,      b: BTN_FORWARD, f: clicknavigate,  a: Arg::I(1) },
];
