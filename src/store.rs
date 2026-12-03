// See LICENSE file for copyright and license details.
//
// Bookmarks, read-later and history, in plain text files.
//
//   BOOKMARKFILE: one bookmark on each line: uri, a space, the title.
//   READLATERFILE: the same format, the oldest first.
//   HISTORYFILE:  one visit on each line: unix time, uri and title,
//                 with a tab between them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::settings::settings;
use crate::untilde;

pub struct Hist {
    pub title: String,
    pub visits: u32,
    pub last: u64,
}

thread_local! {
    static HISTORY: RefCell<Option<HashMap<String, Hist>>> = const { RefCell::new(None) };
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Removes the characters that the file formats use as separators.
fn clean(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().into()
}

/// Makes the folder of path, for the owner only (0700).
fn mkdir(path: &str) {
    if let Some(dir) = Path::new(path).parent() {
        if !dir.exists() && fs::create_dir_all(dir).is_ok() {
            let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
        }
    }
}

fn append(file: &str, line: &str) {
    let path = untilde(file);
    mkdir(&path);
    // History and lists are for the owner only.
    let r = OpenOptions::new().create(true).append(true).mode(0o600).open(&path)
        .and_then(|mut f| writeln!(f, "{line}"));
    if let Err(e) = r {
        eprintln!("surfer: {path}: {e}");
    }
}

/// Writes a file that only the owner can read (0600).
fn writeprivate(path: &str, data: &str) -> std::io::Result<()> {
    mkdir(path);
    let mut f = OpenOptions::new().create(true).write(true).truncate(true).mode(0o600)
        .open(path)?;
    f.write_all(data.as_bytes())?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

/// The WebCrypto master key of surfer: 16 random bytes in
/// ~/.surfer/webcrypto.key (0600), made the first time.
pub fn webcryptokey() -> Vec<u8> {
    let path = untilde("~/.surfer/webcrypto.key");
    if let Ok(k) = fs::read(&path) {
        if k.len() == 16 {
            return k;
        }
    }
    let mut k = vec![0u8; 16];
    unsafe { libc::arc4random_buf(k.as_mut_ptr().cast(), k.len()) };
    mkdir(&path);
    let r = OpenOptions::new().create(true).write(true).truncate(true).mode(0o600)
        .open(&path).and_then(|mut f| f.write_all(&k));
    if let Err(e) = r {
        eprintln!("surfer: {path}: {e}");
    }
    k
}

/// Copies the files of surf (~/.surf) to ~/.surfer the first time that
/// surfer starts. The old files stay, for the old program.
pub fn migrate() {
    let home = untilde("~");
    let (old, new) = (Path::new(&home).join(".surf"), Path::new(&home).join(".surfer"));
    if new.exists() || !old.is_dir() {
        return;
    }
    fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
        if from.is_dir() {
            fs::create_dir_all(to)?;
            for e in fs::read_dir(from)? {
                let e = e?;
                copy(&e.path(), &to.join(e.file_name()))?;
            }
        } else {
            fs::copy(from, to)?;
        }
        Ok(())
    }
    match copy(&old, &new) {
        Ok(()) => {
            let _ = fs::set_permissions(&new, fs::Permissions::from_mode(0o700));
            eprintln!("surfer: copied {} to {}", old.display(), new.display());
        }
        Err(e) => eprintln!("surfer: could not copy {}: {e}", old.display()),
    }
}

/// Makes the files of surf private: the folder ~/.surf 0700 and the files
/// in it 0600. Older versions of surf made them readable for all users.
pub fn secure() {
    let s = settings();
    let files = [&s.history_file, &s.bookmark_file, &s.readlater_file];
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    for f in files.iter().map(|f| untilde(f)).chain([crate::settings::path()]) {
        if let Ok(m) = fs::metadata(&f) {
            if m.permissions().mode() & 0o077 != 0 {
                let _ = fs::set_permissions(&f, fs::Permissions::from_mode(0o600));
            }
        }
        if let Some(d) = Path::new(&f).parent() {
            dirs.push(d.to_path_buf());
        }
    }
    for d in dirs {
        if d.ends_with(".surfer") {
            if let Ok(m) = fs::metadata(&d) {
                if m.permissions().mode() & 0o077 != 0 {
                    let _ = fs::set_permissions(&d, fs::Permissions::from_mode(0o700));
                }
            }
        }
    }
}

fn loadhistory() -> HashMap<String, Hist> {
    let mut m: HashMap<String, Hist> = HashMap::new();
    let Ok(s) = fs::read_to_string(untilde(&settings().history_file)) else {
        return m;
    };
    for line in s.lines() {
        let mut f = line.splitn(3, '\t');
        let (Some(t), Some(uri)) = (f.next(), f.next()) else {
            continue;
        };
        let Ok(t) = t.parse::<u64>() else {
            continue;
        };
        if t < oldest() {
            continue;
        }
        let title = f.next().unwrap_or("");
        let h = m.entry(uri.to_string())
            .or_insert(Hist { title: String::new(), visits: 0, last: 0 });
        h.visits += 1;
        if t >= h.last {
            h.last = t;
            if !title.is_empty() {
                h.title = title.to_string();
            }
        }
    }
    m
}

/// The time of the oldest visit that history keeps (history_lookback).
fn oldest() -> u64 {
    match settings().history_lookback {
        0 => 0,
        days => now().saturating_sub(days * 86400),
    }
}

/// Removes the visits that are older than history_lookback from the file.
pub fn prunehistory() {
    if settings().history_lookback == 0 {
        return;
    }
    let path = untilde(&settings().history_file);
    let Ok(s) = fs::read_to_string(&path) else { return };
    let min = oldest();
    let keep = |l: &&str| l.split('\t').next()
        .and_then(|t| t.parse::<u64>().ok())
        .is_some_and(|t| t >= min);
    let kept: Vec<&str> = s.lines().filter(keep).collect();
    if kept.len() == s.lines().count() {
        return;
    }
    let mut out = kept.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    if let Err(e) = writeprivate(&path, &out) {
        eprintln!("surfer: {path}: {e}");
    }
}

/// The number of visits in the history.
pub fn visits() -> u32 {
    with_history(|h| h.values().map(|e| e.visits).sum())
}

/// Deletes all the history: the file and the copy in memory.
pub fn wipehistory() {
    let path = untilde(&settings().history_file);
    if let Err(e) = writeprivate(&path, "") {
        eprintln!("surfer: {path}: {e}");
    }
    HISTORY.with_borrow_mut(|h| *h = Some(HashMap::new()));
}

/// Calls f with the history, which it reads from the file the first time.
pub fn with_history<R>(f: impl FnOnce(&HashMap<String, Hist>) -> R) -> R {
    HISTORY.with_borrow_mut(|h| f(h.get_or_insert_with(loadhistory)))
}

/// How often and how recently the user opened a page, as in zoxide and fff.
pub fn frecency(h: &Hist, now: u64) -> f64 {
    let age = now.saturating_sub(h.last);
    let weight = match age {
        a if a < 3600 => 4.0,
        a if a < 86400 => 2.0,
        a if a < 7 * 86400 => 0.5,
        _ => 0.25,
    };
    h.visits as f64 * weight
}

pub fn visit(uri: &str, title: &str) {
    let (uri, title) = (clean(uri), clean(title));
    let t = now();
    with_history(|_| ());
    HISTORY.with_borrow_mut(|h| {
        let h = h.as_mut().expect("history");
        let e = h.entry(uri.clone()).or_insert(Hist { title: String::new(), visits: 0, last: 0 });
        e.visits += 1;
        e.last = t;
        if !title.is_empty() {
            e.title = title.clone();
        }
    });
    append(&settings().history_file, &format!("{t}\t{uri}\t{title}"));
}

/// The entries of a list file (bookmarks or read-later), as (uri, title),
/// in file order. The file is read each time, so that changes made by hand
/// apply at once.
fn readlist(file: &str) -> Vec<(String, String)> {
    let Ok(s) = fs::read_to_string(untilde(file)) else {
        return Vec::new();
    };
    s.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| match l.split_once(char::is_whitespace) {
            Some((u, t)) => (u.to_string(), t.trim().to_string()),
            None => (l.to_string(), String::new()),
        })
        .collect()
}

/// Adds uri to a list file. Returns false if the list has it already.
fn addtolist(file: &str, uri: &str, title: &str) -> bool {
    let uri = clean(uri);
    if uri.is_empty() || readlist(file).iter().any(|(u, _)| *u == uri) {
        return false;
    }
    append(file, &format!("{uri} {}", clean(title)));
    true
}

/// Removes uri from a list file. Comments and other lines stay. Returns
/// false if the list does not have uri.
fn removefromlist(file: &str, uri: &str) -> bool {
    let uri = clean(uri);
    let path = untilde(file);
    let Ok(s) = fs::read_to_string(&path) else {
        return false;
    };
    let isthis = |l: &str| {
        let l = l.trim();
        !l.starts_with('#') && l.split(char::is_whitespace).next() == Some(uri.as_str())
    };
    if !s.lines().any(isthis) {
        return false;
    }
    let mut out: String = s.lines().filter(|l| !isthis(l)).collect::<Vec<_>>().join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    if let Err(e) = writeprivate(&path, &out) {
        eprintln!("surfer: {path}: {e}");
        return false;
    }
    true
}

pub fn bookmarks() -> Vec<(String, String)> {
    readlist(&settings().bookmark_file)
}

pub fn addbookmark(uri: &str, title: &str) -> bool {
    addtolist(&settings().bookmark_file, uri, title)
}

pub fn removebookmark(uri: &str) -> bool {
    removefromlist(&settings().bookmark_file, uri)
}

/// The read-later list, the oldest first.
pub fn readlater() -> Vec<(String, String)> {
    readlist(&settings().readlater_file)
}

pub fn addreadlater(uri: &str, title: &str) -> bool {
    addtolist(&settings().readlater_file, uri, title)
}

/// Puts uri back on a list file as entry number at (0 is the first), for
/// the undo of the list pages.
pub fn insertintolist(file: &str, at: usize, uri: &str, title: &str) {
    let uri = clean(uri);
    if uri.is_empty() || readlist(file).iter().any(|(u, _)| *u == uri) {
        return;
    }
    let path = untilde(file);
    let s = fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = s.lines().map(String::from).collect();
    // The line of entry number at; comments and empty lines do not count.
    let pos = lines.iter().enumerate()
        .filter(|(_, l)| { let l = l.trim(); !l.is_empty() && !l.starts_with('#') })
        .nth(at)
        .map_or(lines.len(), |(i, _)| i);
    lines.insert(pos, format!("{uri} {}", clean(title)));
    let mut out = lines.join("\n");
    out.push('\n');
    if let Err(e) = writeprivate(&path, &out) {
        eprintln!("surfer: {path}: {e}");
    }
}

pub fn removereadlater(uri: &str) -> bool {
    removefromlist(&settings().readlater_file, uri)
}
