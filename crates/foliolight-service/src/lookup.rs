// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! What an identifier in a document stands for: the item that gives itself
//! that identifier, found by searching and then reading around each hit.

use crate::failure::{Answer, Failure};
use foliolight_core::ReadError;
use foliolight_core::document::{Document, Hit, Node};
use foliolight_core::parsers::node::{Flow, Kind};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// Names under which an item states its own identifier.
const OWN: &[&str] = &["uuid", "id"];
const TITLES: [&str; 4] = ["title", "name", "short-name", "label"];
/// Places to look at before giving up on an identifier used very often.
const MAX_PLACES: usize = 50;
const MAX_ID: usize = 200;
const TIME: Duration = Duration::from_millis(500);
/// Each search reads the whole file, so larger files are searched on request.
const SEARCH_UNASKED: u64 = 20 * 1024 * 1024;
/// A page can show hundreds of identifiers. Past this much reading for one
/// open file, the rest are searched on request.
const UNASKED_BUDGET: u64 = 200 * 1024 * 1024;

/// What has been searched for in one open file.
#[derive(Default)]
pub struct Lookups {
    found: HashMap<String, Value>,
    read_unasked: u64,
}

/// Whether the text before a hit reads like an item naming itself, as in
/// `"uuid": "`, `id="` or `uuid: `. A reference reads `"party-uuid": "`.
fn defines(hit: &Hit, own: &[&str]) -> bool {
    // The value can be on the line after its name.
    let space = |c: char| c.is_whitespace() || matches!(c, '"' | '\'');
    let before = hit.before.trim_end_matches(|c| space(c) || c == '>');
    let before = before.strip_suffix([':', '=']).unwrap_or(before);
    let before = before.trim_end_matches(space);
    own.iter().any(|name| {
        before.strip_suffix(name).is_some_and(|rest| {
            !rest.ends_with(|c: char| c.is_alphanumeric() || c == '-' || c == '_')
        })
    })
}

/// The way to the item at a hit, if that item really has this identifier.
fn owner(
    document: &Document,
    hit: &Hit,
    own: &[&str],
    same: &dyn Fn(&str) -> bool,
) -> Answer<Option<Vec<Node>>> {
    let names = own;
    let way = document.locate(hit.offset, hit.line)?;
    let mut way: Vec<Node> = way.into_iter().map(|(_, node)| node).collect();
    let Some(last) = way.last() else {
        return Ok(None);
    };
    let own = |name: &str| {
        let local = name.rsplit(':').next().unwrap_or(name);
        names.contains(&local)
    };
    if last.kind == Kind::Element && last.attributes.iter().any(|(n, v)| own(n) && same(v)) {
        return Ok(Some(way));
    }
    if last.name.as_deref().is_some_and(own) && last.preview.as_deref().is_some_and(same) {
        way.pop();
        return Ok(Some(way));
    }
    Ok(None)
}

fn title(document: &Document, item: &Node) -> Answer<Option<String>> {
    let page = document.children(item.at, 0, 50, TIME)?;
    let found = TITLES.iter().find_map(|wanted| {
        let child = page
            .items
            .iter()
            .find(|c| c.name.as_deref() == Some(wanted));
        let attribute = item.attributes.iter().find(|(n, _)| n == wanted);
        child
            .and_then(|c| c.preview.clone())
            .or_else(|| attribute.map(|a| a.1.clone()))
            .filter(|text| !text.trim().is_empty())
    });
    Ok(found)
}

/// As [`lookup`], answering each identifier once and keeping the searches
/// nobody asked for within a budget.
pub fn remembered(
    lookups: &Mutex<Lookups>,
    document: &Document,
    id: &str,
    asked: bool,
) -> Answer<Value> {
    let lock = || lookups.lock().unwrap_or_else(PoisonError::into_inner);
    {
        let mut kept = lock();
        if let Some(found) = kept.found.get(id) {
            return Ok(found.clone());
        }
        if !asked && id.len() <= MAX_ID && document.len() <= SEARCH_UNASKED {
            if kept.read_unasked + document.len() > UNASKED_BUDGET {
                return Ok(json!({"found": null, "title": null, "address": null}));
            }
            kept.read_unasked += document.len();
        }
    }
    let found = lookup(document, id, asked)?;
    if !found["found"].is_null() && id.len() <= MAX_ID {
        lock().found.insert(id.to_owned(), found.clone());
    }
    Ok(found)
}

/// The item with this identifier: its title, if it has one, and its address.
pub fn lookup(document: &Document, id: &str, asked: bool) -> Answer<Value> {
    if id.is_empty() || id.len() > MAX_ID {
        return Ok(json!({"found": false, "title": null, "address": null}));
    }
    if !asked && document.len() > SEARCH_UNASKED {
        return Ok(json!({"found": null, "title": null, "address": null}));
    }
    let Some(way) = item(document, id, OWN, &|text| text == id, &|| false)? else {
        return Ok(json!({"found": false, "title": null, "address": null}));
    };
    let title = match way.last() {
        Some(item) => title(document, item)?,
        None => None,
    };
    Ok(json!({"found": true, "title": title, "address": address(&way)}))
}

pub fn address(way: &[Node]) -> String {
    let steps = way.iter().filter(|n| !n.step.is_empty());
    steps.map(|n| format!("/{}", n.step)).collect()
}

/// Whether an identifier is over where a hit ends. In `AC-20` and `AC-2 (1)`
/// there is no `AC-2`.
fn ends(hit: &Hit) -> bool {
    let after: String = hit.context.chars().skip(hit.from + hit.length).collect();
    let goes_on = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.');
    !after.starts_with(goes_on) && !after.trim_start().starts_with('(')
}

/// Searches until told to stop, and then says so.
fn search(
    stop: &dyn Fn() -> bool,
    run: impl FnOnce(&mut dyn FnMut(u64) -> Flow) -> Result<bool, ReadError>,
) -> Answer<()> {
    run(&mut |_| if stop() { Flow::Stop } else { Flow::Continue })?;
    if stop() {
        return Err(Failure::new("cancelled"));
    }
    Ok(())
}

/// The way to the item about a control, whose ID can be written in other
/// ways. One that says which control it is about comes before a control, and
/// nothing else that has an `id` counts.
pub fn control(
    document: &Document,
    wanted: &str,
    same: &dyn Fn(&str) -> bool,
    stop: &dyn Fn() -> bool,
) -> Answer<Option<Vec<Node>>> {
    let (mut about, mut own) = (Vec::new(), Vec::new());
    let mut each = |hit: Hit| {
        if ends(&hit) {
            let list = match () {
                () if defines(&hit, &["control-id"]) => &mut about,
                () if defines(&hit, &["id"]) => &mut own,
                () => return Flow::Continue,
            };
            if list.len() < MAX_PLACES {
                list.push(hit);
            }
        }
        if about.len() < MAX_PLACES {
            Flow::Continue
        } else {
            Flow::Stop
        }
    };
    let pattern = control_pattern(wanted);
    let longest = wanted.len() * 12 + 16;
    search(stop, |go| {
        document.search_pattern(&pattern, longest, &mut each, go)
    })?;
    for hit in about {
        let way = owner(document, &hit, &["control-id"], same)?;
        if way.as_ref().is_some_and(|w| !w.is_empty()) {
            return Ok(way);
        }
    }
    for hit in own {
        let way = owner(document, &hit, &["id"], same)?;
        let named = |n: &Node, name: &str| {
            let full = n.name.as_deref().unwrap_or_default();
            full.rsplit(':').next() == Some(name)
        };
        let is_control = |way: &[Node]| match way {
            [.., list, item] => named(item, "control") || named(list, "controls"),
            [item] => named(item, "control"),
            [] => false,
        };
        if way.as_deref().is_some_and(is_control) {
            return Ok(way);
        }
    }
    Ok(None)
}

/// Every way to write a control ID that is in the form OSCAL uses.
fn control_pattern(wanted: &str) -> String {
    let mut out = String::new();
    let mut last = ' ';
    let mut in_part = false;
    for c in wanted.chars() {
        if in_part && !c.is_ascii_digit() {
            out.push_str(r"(?: ?\))?");
            in_part = false;
        }
        if c == '.' {
            out.push_str(r"(?:\.| ?\( ?)");
            in_part = true;
        } else {
            if c.is_ascii_digit() && !last.is_ascii_digit() {
                out.push_str("0{0,3}");
            }
            out.push_str(&regex_escape(c));
        }
        last = c;
    }
    if in_part {
        out.push_str(r"(?: ?\))?");
    }
    out
}

fn regex_escape(c: char) -> String {
    if c.is_alphanumeric() || !c.is_ascii() {
        c.to_string()
    } else {
        format!(r"\x{:02x}", u32::from(c))
    }
}

/// The way to the first item that says it is this one, under one of the names
/// in `own`.
pub fn item(
    document: &Document,
    id: &str,
    own: &[&str],
    same: &dyn Fn(&str) -> bool,
    stop: &dyn Fn() -> bool,
) -> Answer<Option<Vec<Node>>> {
    let mut hits = Vec::new();
    let mut each = |hit: Hit| {
        // The search ignores case, and identifiers may not.
        if ends(&hit) && defines(&hit, own) {
            hits.push(hit);
        }
        if hits.len() < MAX_PLACES {
            Flow::Continue
        } else {
            Flow::Stop
        }
    };
    search(stop, |go| document.search(id, &mut each, go))?;
    for hit in hits {
        let way = owner(document, &hit, own, same)?;
        if way.as_ref().is_some_and(|w| !w.is_empty()) {
            return Ok(way);
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use foliolight_core::Limits;
    use foliolight_core::document::{Format, from_text};

    #[test]
    fn searches_nobody_asked_for_stay_within_a_budget() {
        let text = r#"{"a": [{"uuid": "one", "title": "First"}]}"#;
        let document = from_text(text, Format::Json, &Limits::default()).unwrap();
        let lookups = Mutex::new(Lookups::default());
        let found = remembered(&lookups, &document, "one", false).unwrap();
        assert_eq!(found["title"], "First");
        lookups.lock().unwrap().read_unasked = UNASKED_BUDGET;
        // What was found before still answers, and new ones wait to be asked.
        let again = remembered(&lookups, &document, "one", false).unwrap();
        assert_eq!(again, found);
        let other = remembered(&lookups, &document, "two", false).unwrap();
        assert_eq!(other["found"], Value::Null);
        let asked = remembered(&lookups, &document, "two", true).unwrap();
        assert_eq!(asked["found"], false);
    }
}
