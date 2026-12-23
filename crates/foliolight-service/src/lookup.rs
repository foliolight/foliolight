// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! What an identifier in a document stands for: the item that gives itself
//! that identifier, found by searching and then reading around each hit.

use crate::failure::Answer;
use foliolight_core::document::{Document, Hit, Node};
use foliolight_core::parsers::node::{Flow, Kind};
use serde_json::{Value, json};
use std::time::Duration;

/// Names under which an item states its own identifier.
const OWN: [&str; 2] = ["uuid", "id"];
const TITLES: [&str; 4] = ["title", "name", "short-name", "label"];
/// Places to look at before giving up on an identifier used very often.
const MAX_PLACES: usize = 50;
const MAX_ID: usize = 200;
const TIME: Duration = Duration::from_millis(500);
/// Each search reads the whole file, so larger files are searched on request.
const SEARCH_UNASKED: u64 = 20 * 1024 * 1024;

/// Whether the text before a hit reads like an item naming itself, as in
/// `"uuid": "`, `id="` or `uuid: `. A reference reads `"party-uuid": "`.
fn defines(hit: &Hit) -> bool {
    let before: String = hit.context.chars().take(hit.from).collect();
    let before = before.trim_end_matches(['"', '\'', '>', ' ']);
    let before = before.strip_suffix([':', '=']).unwrap_or(before);
    let before = before.trim_end_matches(['"', '\'', ' ']);
    OWN.iter().any(|name| {
        before.strip_suffix(name).is_some_and(|rest| {
            !rest.ends_with(|c: char| c.is_alphanumeric() || c == '-' || c == '_')
        })
    })
}

/// The way to the item at a hit, if that item really has this identifier.
fn owner(document: &Document, hit: &Hit, id: &str) -> Answer<Option<Vec<Node>>> {
    let way = document.locate(hit.offset, hit.line)?;
    let mut way: Vec<Node> = way.into_iter().map(|(_, node)| node).collect();
    let Some(last) = way.last() else {
        return Ok(None);
    };
    let own = |name: &str| {
        let local = name.rsplit(':').next().unwrap_or(name);
        OWN.contains(&local)
    };
    if last.kind == Kind::Element && last.attributes.iter().any(|(n, v)| own(n) && v == id) {
        return Ok(Some(way));
    }
    if last.name.as_deref().is_some_and(own) && last.preview.as_deref() == Some(id) {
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

/// The item with this identifier: its title, if it has one, and its address.
pub fn lookup(document: &Document, id: &str, asked: bool) -> Answer<Value> {
    if id.is_empty() || id.len() > MAX_ID {
        return Ok(json!({"found": false, "title": null, "address": null}));
    }
    if !asked && document.len() > SEARCH_UNASKED {
        return Ok(json!({"found": null, "title": null, "address": null}));
    }
    let mut hits = Vec::new();
    let mut each = |hit: Hit| {
        // The search ignores case, and identifiers may not.
        if defines(&hit) {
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
        if let Some(way) = owner(document, &hit, id)?
            && let Some(item) = way.last()
        {
            let steps = way.iter().filter(|n| !n.step.is_empty());
            let address: String = steps.map(|n| format!("/{}", n.step)).collect();
            return Ok(json!({
                "found": true,
                "title": title(document, item)?,
                "address": address,
            }));
        }
    }
    Ok(json!({"found": false, "title": null, "address": null}))
}
