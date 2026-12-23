// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! What an identifier in a document stands for: the item that gives itself
//! that identifier, found by searching and then reading around each hit.

use crate::failure::Answer;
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
    let before: String = hit.context.chars().take(hit.from).collect();
    let before = before.trim_end_matches(['"', '\'', '>', ' ']);
    let before = before.strip_suffix([':', '=']).unwrap_or(before);
    let before = before.trim_end_matches(['"', '\'', ' ']);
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
    let Some(way) = item(document, id, OWN, &|text| text == id)? else {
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

/// The way to the first item that says it is this one, under one of the names
/// in `own`.
pub fn item(
    document: &Document,
    id: &str,
    own: &[&str],
    same: &dyn Fn(&str) -> bool,
) -> Answer<Option<Vec<Node>>> {
    let mut hits = Vec::new();
    let mut each = |hit: Hit| {
        // In `AC-20` there is no `AC-2`.
        let after = hit.context.chars().nth(hit.from + hit.length);
        let ends = !after.is_some_and(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'));
        // The search ignores case, and identifiers may not.
        if ends && defines(&hit, own) {
            hits.push(hit);
        }
        if hits.len() < MAX_PLACES {
            Flow::Continue
        } else {
            Flow::Stop
        }
    };
    document.search(id, &mut each, &mut |_| Flow::Continue)?;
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
