// See LICENSE file for copyright and license details.
//
// Settings from ~/.surfer/config.toml, read at startup and again with the
// reloadconfig key. Each value that the file does not set comes from
// config.rs. Keys and buttons are only in config.rs.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use serde::Deserialize;

use crate::config::*;
use crate::types::*;
use crate::untilde;

/// The file, as it is written. All fields are optional.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct File {
    opacity: Option<f64>,
    min_opacity: Option<f64>,
    borderless: Option<bool>,
    statusbar: Option<bool>,
    window_size: Option<(f64, f64)>,
    window_mode: Option<String>,
    homepage: Option<String>,
    target_blank: Option<String>,
    https_upgrade: Option<bool>,
    history_lookback: Option<u64>,
    update_check: Option<bool>,
    blocklists: Option<Vec<String>>,
    blocklist_days: Option<u64>,
    strip_params: Option<Vec<String>>,
    menu_rows: Option<usize>,
    frecency_weight: Option<f64>,
    download_dir: Option<String>,
    script_file: Option<String>,
    style_dir: Option<String>,
    bookmark_file: Option<String>,
    readlater_file: Option<String>,
    history_file: Option<String>,
    user_agent: Option<String>,
    ua_appname: Option<String>,
    surfer_useragent: Option<bool>,
    search: SearchFile,
    defaults: Params,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct SearchFile {
    default: Option<String>,
    engines: BTreeMap<String, String>,
}

/// The settings that surf uses.
pub struct Settings {
    pub opacity: f64,
    pub min_opacity: f64,
    pub borderless: bool,
    pub statusbar: bool,
    pub window_size: (f64, f64),
    /// "maximized", "fullscreen" or "window" (window_size).
    pub window_mode: String,
    /// The page that surf loads when it starts with no uri.
    pub homepage: String,
    /// Where a link with target="_blank" opens: "show" or "background".
    pub target_blank: String,
    /// Load https in place of http (see Buffer::betteruri).
    pub https_upgrade: bool,
    /// History keeps the visits of this many days; 0 keeps all.
    pub history_lookback: u64,
    /// Look for a new release once a day (see update.rs).
    pub update_check: bool,
    /// Ad and tracker filter lists (see block.rs).
    pub blocklists: Vec<String>,
    pub blocklist_days: u64,
    /// Query parameters that surf removes from uris; "utm_*" is a prefix.
    pub strip_params: Vec<String>,
    pub menu_rows: usize,
    pub frecency_weight: f64,
    pub download_dir: String,
    pub script_file: String,
    pub style_dir: String,
    pub bookmark_file: String,
    pub readlater_file: String,
    pub history_file: String,
    pub user_agent: String,
    pub ua_appname: String,
    pub surfer_useragent: bool,
    /// The default search engine: its name.
    pub search: String,
    /// Search engines: name, uri with %s for the query.
    pub engines: BTreeMap<String, String>,
    /// Page parameters that override DEFCONFIG.
    pub defaults: Params,
}

thread_local! {
    static SETTINGS: RefCell<Option<Rc<Settings>>> = const { RefCell::new(None) };
}

pub fn path() -> String {
    untilde(CONFIGFILE)
}

fn read() -> File {
    let path = path();
    let Ok(s) = std::fs::read_to_string(&path) else {
        return File::default();
    };
    match toml::from_str(&s) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("surfer: {path}: {e}");
            File::default()
        }
    }
}

fn load() -> Settings {
    let f = read();
    let mut engines: BTreeMap<String, String> = SEARCHENGINES.iter()
        .map(|(n, u)| (n.to_string(), u.to_string()))
        .collect();
    engines.extend(f.search.engines);
    let search = f.search.default.unwrap_or_else(|| DEFAULT_SEARCH.into());
    if !engines.contains_key(&search) {
        eprintln!("surfer: {}: no search engine with the name {search}", path());
    }
    Settings {
        opacity: f.opacity.unwrap_or(OPACITY),
        min_opacity: f.min_opacity.unwrap_or(MINOPACITY),
        borderless: f.borderless.unwrap_or(BORDERLESS),
        statusbar: f.statusbar.unwrap_or(STATUSBAR),
        window_size: f.window_size.unwrap_or(WINSIZE),
        window_mode: {
            let m = f.window_mode.unwrap_or_else(|| WINDOWMODE.into());
            if !["maximized", "fullscreen", "window"].contains(&m.as_str()) {
                eprintln!("surfer: {}: window_mode must be maximized, fullscreen or window", path());
            }
            m
        },
        homepage: f.homepage.unwrap_or_else(|| HOMEPAGE.into()),
        target_blank: {
            let t = f.target_blank.unwrap_or_else(|| TARGET_BLANK.into());
            if t != "show" && t != "background" {
                eprintln!("surfer: {}: target_blank must be show or background", path());
            }
            t
        },
        https_upgrade: f.https_upgrade.unwrap_or(HTTPS_UPGRADE),
        history_lookback: f.history_lookback.unwrap_or(HISTORY_LOOKBACK),
        update_check: f.update_check.unwrap_or(UPDATE_CHECK),
        blocklists: f.blocklists
            .unwrap_or_else(|| BLOCKLISTS.iter().map(|s| s.to_string()).collect()),
        blocklist_days: f.blocklist_days.unwrap_or(BLOCKLIST_DAYS),
        strip_params: f.strip_params
            .unwrap_or_else(|| STRIP_PARAMS.iter().map(|s| s.to_string()).collect()),
        menu_rows: f.menu_rows.unwrap_or(MENUROWS).max(1),
        frecency_weight: f.frecency_weight.unwrap_or(MENU_FRECENCY_WEIGHT),
        download_dir: f.download_dir.unwrap_or_else(|| DOWNLOADDIR.into()),
        script_file: f.script_file.unwrap_or_else(|| SCRIPTFILE.into()),
        style_dir: f.style_dir.unwrap_or_else(|| STYLEDIR.into()),
        bookmark_file: f.bookmark_file.unwrap_or_else(|| BOOKMARKFILE.into()),
        readlater_file: f.readlater_file.unwrap_or_else(|| READLATERFILE.into()),
        history_file: f.history_file.unwrap_or_else(|| HISTORYFILE.into()),
        user_agent: f.user_agent.unwrap_or_else(|| FULL_USERAGENT.into()),
        ua_appname: f.ua_appname.unwrap_or_else(|| UA_APPNAME.into()),
        surfer_useragent: f.surfer_useragent.unwrap_or(SURFER_USERAGENT),
        search,
        engines,
        defaults: f.defaults,
    }
}

/// The settings. The file is read the first time.
pub fn settings() -> Rc<Settings> {
    SETTINGS.with_borrow_mut(|s| s.get_or_insert_with(|| Rc::new(load())).clone())
}

/// Reads the file again.
pub fn reload() -> Rc<Settings> {
    let s = Rc::new(load());
    SETTINGS.with_borrow_mut(|cur| *cur = Some(s.clone()));
    s
}

/// The page parameters for a new page: DEFCONFIG with the [defaults] of
/// the file.
pub fn defconfig() -> Config {
    let mut c = DEFCONFIG;
    settings().defaults.apply(&mut c);
    c
}

/// True if text is an address (a uri, a file or a host name) and not words
/// to search for.
pub fn is_address(text: &str) -> bool {
    let t = text.trim();
    if t.contains(char::is_whitespace) {
        return false;
    }
    t.contains("://")
        || ["about:", "data:", "file:", "/", "~", "./", "../"].iter().any(|p| t.starts_with(p))
        || t.starts_with("localhost")
        || (t.contains('.') && !t.starts_with('.') && !t.ends_with('.'))
        || t.contains(':') && t.split(':').nth(1).is_some_and(|p| p.chars().all(|c| c.is_ascii_digit() || c == '/'))
}

/// The search uri for text. A first word that is the name of an engine
/// selects that engine: "gh surf" searches GitHub.
pub fn searchuri(text: &str) -> String {
    let s = settings();
    let text = text.trim();
    let (engine, q) = match text.split_once(char::is_whitespace) {
        Some((first, rest)) if s.engines.contains_key(first) => (first, rest.trim()),
        _ => (s.search.as_str(), text),
    };
    let tmpl = s.engines.get(engine)
        .or_else(|| s.engines.values().next())
        .cloned()
        .unwrap_or_else(|| "https://www.google.com/search?q=%s".into());
    tmpl.replace("%s", &urlencode(q))
}

fn urlencode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            b' ' => o.push('+'),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}
