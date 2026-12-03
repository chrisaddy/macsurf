// See LICENSE file for copyright and license details.
//
// The candidates of the go menu: open buffers, read-later, bookmarks and history,
// ranked with the frizbee fuzzy matcher (the matcher of fff) and frecency.

use std::collections::HashMap;

use objc2::rc::Retained;

use crate::buffer::Buffer;
use crate::client::Client;
use crate::settings::{is_address, settings};
use crate::store;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Buf,
    Later,
    Mark,
    Hist,
    Go,
}

#[derive(Clone)]
pub struct Item {
    pub kind: Kind,
    pub title: String,
    pub uri: String,
    pub buf: Option<Retained<Buffer>>,
    frecency: f64,
}

impl Item {
    /// The text of the row.
    pub fn line(&self, current: bool) -> String {
        let mark = match self.kind {
            Kind::Buf if current => '%',
            Kind::Buf => '●',
            Kind::Later => '◆',
            Kind::Mark => '★',
            Kind::Hist => '○',
            Kind::Go => '→',
        };
        let title: String = self.title.chars().take(36).collect();
        format!("{mark} {title:<36}  {}", shorturi(&self.uri))
    }
}

/// The row that the menu selects first: the first row that is not the
/// buffer on the screen, so that Cmd-o Enter shows the alternate buffer.
pub fn firstrow(c: &Client, items: &[Item]) -> usize {
    let cur = c.cur();
    items.iter()
        .position(|it| !it.buf.as_ref().zip(cur.as_ref()).is_some_and(|(a, b)| std::ptr::eq(&**a, &**b)))
        .unwrap_or(0)
}

fn shorturi(uri: &str) -> &str {
    uri.strip_prefix("https://").or_else(|| uri.strip_prefix("http://")).unwrap_or(uri)
}

/// All candidates, in menu order: open buffers (the most recently shown
/// first), then read-later and bookmarks (in file order), then history (by
/// frecency). A uri has one row only, with the first kind in that order.
/// With later, only the read-later list.
fn collect(c: &Client, later: bool) -> Vec<Item> {
    let now = store::now();
    let mut items: Vec<Item> = Vec::new();

    if later {
        for (uri, title) in store::readlater() {
            items.push(Item { kind: Kind::Later, title, uri, buf: None, frecency: 0.0 });
        }
        return items;
    }

    for b in c.buffers_mru() {
        let uri = b.uri().unwrap_or_default();
        let title = b.title().unwrap_or_default();
        items.push(Item { kind: Kind::Buf, title, uri, buf: Some(b), frecency: 0.0 });
    }
    let open: Vec<String> = items.iter().map(|i| i.uri.clone()).collect();

    let mut marks: HashMap<String, usize> = HashMap::new();
    let lists = [(Kind::Later, store::readlater()), (Kind::Mark, store::bookmarks())];
    for (kind, list) in lists {
        for (uri, title) in list {
            if !open.contains(&uri) && !marks.contains_key(&uri) {
                marks.insert(uri.clone(), items.len());
                items.push(Item { kind, title, uri, buf: None, frecency: 0.0 });
            }
        }
    }

    store::with_history(|h| {
        let mut hist: Vec<(&String, &store::Hist)> = h.iter().collect();
        hist.sort_by(|a, b| store::frecency(b.1, now).total_cmp(&store::frecency(a.1, now)));
        for (uri, e) in hist {
            let f = store::frecency(e, now);
            if open.contains(uri) {
                continue;
            }
            if let Some(&i) = marks.get(uri) {
                items[i].frecency = f;
                continue;
            }
            items.push(Item {
                kind: Kind::Hist, title: e.title.clone(), uri: uri.clone(),
                buf: None, frecency: f,
            });
        }
    });
    items
}

/// The rows for query q. The groups keep the order of collect: buffers,
/// read-later, bookmarks, history. With later, the read-later list only. A query filters each group. In a group, buffers stay
/// in order of use; bookmarks and history sort by match score, and history
/// also by frecency. The last row goes to q itself.
/// The candidates of one opening of the menu, with the text that the
/// matcher reads. The menu makes them once when it opens, not on each key.
pub struct Candidates {
    items: Vec<Item>,
    hay: Vec<String>,
    lhay: Vec<String>,
    later: bool,
}

pub fn prepare(c: &Client, later: bool) -> Candidates {
    let items = collect(c, later);
    let hay: Vec<String> = items.iter()
        .map(|i| format!("{} {}", i.title, shorturi(&i.uri)))
        .collect();
    let lhay = hay.iter().map(|h| h.to_lowercase()).collect();
    Candidates { items, hay, lhay, later }
}

pub fn candidates(cands: &Candidates, q: &str) -> Vec<Item> {
    let q = q.trim();
    let (items, hay, later) = (&cands.items, &cands.hay, cands.later);
    let rows = settings().menu_rows;
    let keep = if q.is_empty() || later { rows } else { rows.saturating_sub(1).max(1) };

    let mut out: Vec<Item> = if q.is_empty() {
        items.iter().take(keep).cloned().collect()
    } else {
        let weight = settings().frecency_weight;
        let typos = (q.chars().count() / 4) as u16;
        let cfg = frizbee::Config::default().max_typos(Some(typos));
        let mut m = frizbee::Matcher::from_query(q, &cfg);
        let matches = m.match_list(&hay);
        // Rows that have the query as typed win over fuzzy matches; else a
        // fuzzy match must score at least half of the best one. Then a weak
        // match in an early group does not hide a good one in a later group.
        let lq = q.to_lowercase();
        let literal: Vec<bool> = matches.iter()
            .map(|r| cands.lhay[r.index as usize].contains(&lq))
            .collect();
        let anyliteral = literal.iter().any(|&l| l);
        let best = matches.iter().map(|r| r.score).max().unwrap_or(0) as f64;
        let mut scored: Vec<(usize, f64)> = matches.iter().zip(&literal)
            .filter(|(r, &l)| if anyliteral { l } else { r.score as f64 >= best * 0.5 })
            .map(|(r, _)| {
                let i = r.index as usize;
                let it = &items[i];
                let s = r.score as f64 + (1.0 + it.frecency).ln() * weight;
                (i, s)
            })
            .collect();
        scored.sort_by(|(ia, sa), (ib, sb)| {
            let (ka, kb) = (items[*ia].kind, items[*ib].kind);
            ka.cmp(&kb).then_with(|| match ka {
                Kind::Buf => ia.cmp(ib),
                _ => sb.total_cmp(sa),
            })
        });
        scored.into_iter().take(keep).map(|(i, _)| items[i].clone()).collect()
    };

    if !q.is_empty() && !later {
        let title = if is_address(q) { "go".to_string() } else { format!("search {}", settings().search) };
        let go = Item { kind: Kind::Go, title, uri: q.to_string(), buf: None, frecency: 0.0 };
        // A typed address that no row has goes first, so that a fuzzy
        // match with typos does not take its place.
        let lq = q.to_lowercase();
        // So does a search with an engine name as its first word.
        let set = settings();
        let engine = q.split_once(char::is_whitespace)
            .filter(|(first, _)| set.engines.contains_key(*first));
        let go = match engine {
            Some((name, _)) => Item { title: format!("search {name}"), ..go },
            None => go,
        };
        if engine.is_some()
            || (is_address(q) && !out.iter().any(|i| i.uri.to_lowercase().contains(&lq))) {
            out.insert(0, go);
        } else {
            out.push(go);
        }
    }
    out
}
