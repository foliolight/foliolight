// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! What a comment is attached to, and where that is in a document.

use super::fingerprint::{excerpt, fingerprint};
use crate::ReadError;
use crate::document::{Document, Format, Node};
use crate::fpath::Path as FPath;
use crate::parsers::node::{self, Flow};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::time::Duration;

const LOOK: usize = 50;
/// Nodes looked at to find where items of one sort are. A large plan has some
/// hundred other elements before its first control.
const LEAD: usize = 100_000;
const TIME: Duration = Duration::from_millis(500);
/// Neighbours looked at when an item without an identity has moved.
const NEAR: usize = 2000;
/// Items remembered by key. More than any real document has.
const MAX_KEYS: usize = 1_000_000;
/// Sorts of items looked for in one document. A comments file from someone
/// else could otherwise ask for a new pass through the document each time.
const MAX_INDEXES: usize = 100;
const MAX_LABEL: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    OscalControlId,
    OscalUuid,
    /// A value a view uses to tell records apart.
    SchemaKey,
    /// A position in JSON, YAML or CSV.
    JsonPointer,
    /// A position in XML, as `/name[index]` for each element on the way.
    XmlPath,
    /// The document as a whole.
    File,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Anchor {
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    /// Where items of this sort are. For OSCAL these are the names on the way,
    /// the same for every format. For a view it is the path of its records.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// The field that holds `value`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    /// The way from the item to the exact place.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub inside: String,
    /// What the item is called, for people. A UUID says nothing to them.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// The position at the time, for when the identity is gone.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fallback: String,
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

impl Anchor {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            value: String::new(),
            source: String::new(),
            key: String::new(),
            inside: String::new(),
            label: String::new(),
            fallback: String::new(),
            more: Map::new(),
        }
    }

    pub fn file() -> Self {
        Self::new(Kind::File)
    }
}

/// Records of a view that have a key.
#[derive(Debug, Clone, Copy)]
pub struct Keyed<'a> {
    pub source: &'a FPath,
    pub key: &'a FPath,
}

/// What is needed to attach a comment to a place.
#[derive(Debug, Clone, PartialEq)]
pub struct Made {
    pub anchor: Anchor,
    pub fingerprint: Option<String>,
    pub excerpt: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Attached,
    /// The same content at another position.
    Relocated,
    /// Found, and it says something else now.
    Changed,
    Orphaned,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            Self::Attached => "attached",
            Self::Relocated => "relocated",
            Self::Changed => "changed",
            Self::Orphaned => "orphaned",
        }
    }
}

type Way = Vec<(u64, Node)>;

#[derive(Debug, Clone)]
pub struct Resolved {
    pub state: State,
    /// The nodes on the way to the place. Empty for the whole document, and
    /// when the place was not found.
    pub way: Way,
    /// What the place says now, if that is not what it said.
    pub now: Option<String>,
}

/// An XML name without its prefix.
fn local(node: &Node) -> &str {
    let name = node.name.as_deref().unwrap_or_default();
    if node.kind == node::Kind::Element {
        name.rsplit(':').next().unwrap_or(name)
    } else {
        name
    }
}

/// OSCAL names lists in JSON with the plural of the name in XML.
fn singular(name: &str) -> String {
    match name.strip_suffix("ies") {
        Some(stem) => format!("{stem}y"),
        None => name.strip_suffix('s').unwrap_or(name).to_owned(),
    }
}

/// The names on the way to an OSCAL item, the same in every format.
fn names(way: &[(u64, Node)]) -> String {
    let mut out = String::new();
    for (i, (_, node)) in way.iter().enumerate() {
        let name = local(node);
        if name.is_empty() {
            continue;
        }
        let in_list = node.kind == node::Kind::Array && i + 1 < way.len();
        out.push('/');
        out.push_str(&if in_list {
            singular(name)
        } else {
            name.to_owned()
        });
    }
    out
}

/// The path of these items in this document, or `None` if it has none.
fn concrete(document: &Document, source: &str) -> Result<Option<String>, ReadError> {
    let names: Vec<&str> = source.split('/').skip(1).collect();
    let root = document.root()?;
    let mut path = String::new();
    let mut left = LEAD;
    let found = if document.format == Format::Xml {
        if names.first() != Some(&local(&root)) {
            return Ok(None);
        }
        path = format!("/{}", root.name.as_deref().unwrap_or_default());
        lead(document, &root, &names[1..], &mut path, &mut left)?
    } else {
        lead(document, &root, &names, &mut path, &mut left)?
    };
    Ok(found.then_some(path))
}

fn lead(
    document: &Document,
    node: &Node,
    names: &[&str],
    path: &mut String,
    left: &mut usize,
) -> Result<bool, ReadError> {
    let Some((first, rest)) = names.split_first() else {
        return Ok(true);
    };
    let length = path.len();
    let mut seen = 0;
    while *left > 0 {
        let page = document.children(node.at, seen, LOOK * 4, TIME)?;
        if page.items.is_empty() {
            break;
        }
        seen += page.items.len() as u64;
        *left = left.saturating_sub(page.items.len());
        for child in page.items {
            // The items of a list have no names, and any of them may lead on.
            if node.kind == node::Kind::Array {
                if child.kind != node::Kind::Array && lead(document, &child, names, path, left)? {
                    return Ok(true);
                }
                continue;
            }
            let name = child.name.as_deref().unwrap_or_default();
            let list = child.kind == node::Kind::Array && singular(name) == *first;
            if !list && local(&child) != *first {
                continue;
            }
            path.push('/');
            path.push_str(name);
            let found = if list && !rest.is_empty() {
                path.push_str("/*");
                lead(document, &child, rest, path, left)?
            } else if list {
                path.push_str("/*");
                !document.children(child.at, 0, 1, TIME)?.items.is_empty()
            } else {
                lead(document, &child, rest, path, left)?
            };
            if found {
                return Ok(true);
            }
            path.truncate(length);
        }
    }
    Ok(false)
}

/// The value of a field directly in a node.
fn field(document: &Document, node: &Node, name: &str) -> Result<Option<String>, ReadError> {
    if let Some((_, value)) = node.attributes.iter().find(|(n, _)| n == name) {
        return Ok(Some(value.clone()));
    }
    if !matches!(node.kind, node::Kind::Object | node::Kind::Element) {
        return Ok(None);
    }
    let page = document.children(node.at, 0, LOOK, TIME)?;
    let found = page.items.into_iter().find(|n| local(n) == name);
    Ok(found.filter(|n| !n.shortened).and_then(|n| n.preview))
}

/// What an item is called, if it says so.
fn label(document: &Document, node: &Node) -> Result<String, ReadError> {
    for name in ["title", "name"] {
        let found = field(document, node, name)?;
        let found = found.map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "));
        if let Some(text) = found.filter(|t| !t.is_empty()) {
            return Ok(text.chars().take(MAX_LABEL).collect());
        }
    }
    Ok(String::new())
}

/// Which field says who an OSCAL item is.
fn oscal_key(
    document: &Document,
    way: &[(u64, Node)],
) -> Result<Option<(Kind, &'static str, String)>, ReadError> {
    let Some((_, node)) = way.last() else {
        return Ok(None);
    };
    if let Some(id) = field(document, node, "control-id")? {
        return Ok(Some((Kind::OscalControlId, "control-id", id)));
    }
    let list = |n: &Node| n.kind == node::Kind::Array && local(n) == "controls";
    let above = way.len().checked_sub(2).and_then(|i| way.get(i));
    if (local(node) == "control" || above.is_some_and(|(_, n)| list(n)))
        && let Some(id) = field(document, node, "id")?
    {
        return Ok(Some((Kind::OscalControlId, "id", id)));
    }
    let uuid = field(document, node, "uuid")?;
    Ok(uuid.map(|id| (Kind::OscalUuid, "uuid", id)))
}

/// The address of the last node on the way. Steps are escaped already.
pub fn pointer(way: &[(u64, Node)]) -> String {
    let steps = way.iter().filter(|(_, n)| !n.step.is_empty());
    steps.map(|(_, n)| format!("/{}", n.step)).collect()
}

/// Attach a comment to the place at `address`, by the best identity there is.
/// `None` when there is no such place.
///
/// # Errors
/// When the file cannot be read, or the part is too large to compare later.
pub fn make(
    finder: &mut Finder<'_>,
    oscal: bool,
    keyed: &[Keyed<'_>],
    address: &str,
) -> Result<Option<Made>, ReadError> {
    let document = finder.document;
    let way = document.find_way(address)?;
    let Some((_, node)) = way.last() else {
        return Ok(None);
    };
    let Some(tree) = document.tree(node.at)? else {
        return Ok(None);
    };
    let xml = document.format == Format::Xml;
    let place = pointer(&way);
    let mut anchor = Anchor::new(if xml {
        Kind::XmlPath
    } else {
        Kind::JsonPointer
    });
    anchor.value.clone_from(&place);
    // From the place outwards. The document's own uuid is new in each
    // version, so the outermost items do not count.
    let outermost = if xml { 1 } else { 2 };
    for end in (outermost + 1..=way.len()).rev() {
        let found = if oscal {
            oscal_key(document, &way[..end])?
                .map(|(kind, key, value)| (kind, names(&way[..end]), key.to_owned(), value))
        } else {
            None
        };
        let Some((kind, source, key, value)) = found else {
            continue;
        };
        let label = if kind == Kind::OscalUuid {
            label(document, &way[end - 1].1)?
        } else {
            String::new()
        };
        let candidate = Anchor {
            value,
            source,
            key,
            inside: pointer(&way[end..]),
            label,
            fallback: place.clone(),
            ..Anchor::new(kind)
        };
        // One that is used twice does not say which one is meant. In a damaged
        // file that cannot be known, and it is still the best there is.
        if finder.items(&candidate).map_or(true, |all| all.len() == 1) {
            anchor = candidate;
            break;
        }
    }
    if anchor.source.is_empty() {
        let mut nearest = 0;
        for records in keyed {
            let (source, key) = (records.source.as_str(), records.key.as_str());
            // Damage further on does not stop a comment on what can be read.
            let Ok(known) = finder.index(source, key) else {
                continue;
            };
            let hit = known.iter().find_map(|(value, places)| {
                let is_one = |n: &Node| places.iter().any(|p| starts(document, n, p.0, p.1));
                let end = way.iter().position(|(_, n)| is_one(n))?;
                // A key that is used twice does not say which one is meant.
                (places.len() == 1).then(|| (value.clone(), end + 1))
            });
            if let Some((value, end)) = hit
                && end > nearest
            {
                nearest = end;
                anchor = Anchor {
                    value,
                    source: source.to_owned(),
                    key: key.to_owned(),
                    inside: pointer(&way[end..]),
                    fallback: place.clone(),
                    ..Anchor::new(Kind::SchemaKey)
                };
            }
        }
    }
    Ok(Some(Made {
        anchor,
        fingerprint: Some(fingerprint(&tree)),
        excerpt: Some(excerpt(&tree)).filter(|t| !t.is_empty()),
    }))
}

/// Whether a record read from this place is this node.
fn starts(document: &Document, node: &Node, start: u64, line: u64) -> bool {
    if document.format == Format::Csv {
        // Rows are known by their line. The first two nodes are not rows.
        return node.at.id > 1 && node.at.line == line;
    }
    node.start == start && node.at.line == line
}

/// Where each key is: the start and the line of its records.
type Index = HashMap<String, Vec<(u64, u64)>>;

/// Finds places in one document. What was read is kept for the next comment.
pub struct Finder<'d> {
    document: &'d Document,
    indexes: HashMap<(String, String), Index>,
    stop: Option<&'d dyn Fn() -> bool>,
}

impl<'d> Finder<'d> {
    pub fn new(document: &'d Document) -> Self {
        Self {
            document,
            indexes: HashMap::new(),
            stop: None,
        }
    }

    /// One that finds nothing more once `stop` says so.
    pub fn until(document: &'d Document, stop: &'d dyn Fn() -> bool) -> Self {
        Self {
            stop: Some(stop),
            ..Self::new(document)
        }
    }

    fn index(&mut self, source: &str, key: &str) -> Result<&Index, ReadError> {
        let name = (source.to_owned(), key.to_owned());
        if !self.indexes.contains_key(&name) {
            let mut index = Index::new();
            // A path this version cannot read finds nothing.
            if self.indexes.len() < MAX_INDEXES
                && let (Ok(from), Ok(field)) = (FPath::parse(source), FPath::parse(key))
            {
                let mut count = 0;
                let stop = self.stop;
                self.document.records(&from, &mut |tree| {
                    let value = field.select(&tree).first().and_then(|t| t.scalar());
                    if let Some(value) = value.filter(|v| !v.is_empty() && v.len() <= 1000) {
                        index
                            .entry(value)
                            .or_default()
                            .push((tree.start, tree.line));
                    }
                    count += 1;
                    if count < MAX_KEYS && !stop.is_some_and(|stop| stop()) {
                        Flow::Continue
                    } else {
                        Flow::Stop
                    }
                })?;
            }
            self.indexes.insert(name.clone(), index);
        }
        Ok(self.indexes.entry(name).or_default())
    }

    /// Every item with this identity, or nothing.
    fn items(&mut self, anchor: &Anchor) -> Result<Vec<Way>, ReadError> {
        let (source, key) = match anchor.kind {
            Kind::SchemaKey => (Some(anchor.source.clone()), anchor.key.clone()),
            Kind::OscalControlId | Kind::OscalUuid => {
                let xml = self.document.format == Format::Xml;
                let sign = if xml { "@" } else { "" };
                let source = concrete(self.document, &anchor.source)?;
                (source, format!("{sign}{}", anchor.key))
            }
            _ => (None, String::new()),
        };
        let Some(source) = source else {
            return Ok(Vec::new());
        };
        let places = self.index(&source, &key)?.get(&anchor.value).cloned();
        let mut found = Vec::new();
        for (start, line) in places.unwrap_or_default().into_iter().take(LOOK) {
            let mut way = self.document.locate(start, line)?;
            // The way may go on into the item, whose start it can share.
            let item = way
                .iter()
                .position(|(_, n)| starts(self.document, n, start, line));
            if let Some(end) = item {
                way.truncate(end + 1);
                found.push(way);
            }
        }
        Ok(found)
    }

    fn print(&self, way: &[(u64, Node)]) -> Result<Option<(String, String)>, ReadError> {
        let Some((_, node)) = way.last() else {
            return Ok(None);
        };
        let tree = self.document.tree(node.at)?;
        Ok(tree.map(|t| (fingerprint(&t), excerpt(&t))))
    }

    /// Where a comment belongs in this document.
    ///
    /// # Errors
    /// When the file cannot be read as far as is needed to say.
    pub fn resolve(
        &mut self,
        anchor: &Anchor,
        expected: Option<&str>,
    ) -> Result<Resolved, ReadError> {
        let done = |state, way, now| Resolved { state, way, now };
        if anchor.kind == Kind::File {
            return Ok(done(State::Attached, Vec::new(), None));
        }
        let positional = matches!(anchor.kind, Kind::JsonPointer | Kind::XmlPath);
        let mut changed = None;
        let candidates = if positional {
            vec![self.document.find_way(&anchor.value)?]
        } else {
            self.items(anchor)?
        };
        for item in candidates {
            if item.is_empty() {
                continue;
            }
            let place = if anchor.inside.is_empty() {
                item
            } else {
                let exact = pointer(&item) + &anchor.inside;
                let exact = self.document.find_way(&exact)?;
                // The item is there and the part of it is not.
                if exact.is_empty() { item } else { exact }
            };
            // With nothing to compare, the content need not be read.
            let Some(expected) = expected else {
                return Ok(done(State::Attached, place, None));
            };
            let Some((print, now)) = self.print(&place)? else {
                continue;
            };
            if expected == print {
                return Ok(done(State::Attached, place, None));
            }
            changed.get_or_insert((place, now));
        }
        // An item that was found is the one, whatever is at its old position.
        if let (false, Some((way, now))) = (positional, &changed) {
            return Ok(done(State::Changed, way.clone(), Some(now.clone())));
        }
        // By content: at the old position, or near it.
        let old = if positional {
            &anchor.value
        } else {
            &anchor.fallback
        };
        if let Some(expected) = expected
            && let Some(way) = self.moved(old, expected, positional)?
        {
            return Ok(done(State::Relocated, way, None));
        }
        Ok(match changed {
            Some((way, now)) => done(State::Changed, way, Some(now)),
            None => done(State::Orphaned, Vec::new(), None),
        })
    }

    fn moved(&self, old: &str, expected: &str, near: bool) -> Result<Option<Way>, ReadError> {
        if old.is_empty() {
            return Ok(None);
        }
        let same = |way: &Way| -> Result<bool, ReadError> {
            Ok(self.print(way)?.is_some_and(|(print, _)| print == expected))
        };
        let way = self.document.find_way(old)?;
        if !way.is_empty() && same(&way)? {
            return Ok(Some(way));
        }
        if !near {
            return Ok(None);
        }
        // An item was put in or taken out before it.
        let parent = self
            .document
            .find_way(old.rsplit_once('/').map_or("", |(p, _)| p))?;
        let Some((_, list)) = parent.last() else {
            return Ok(None);
        };
        if !matches!(list.kind, node::Kind::Array | node::Kind::Element) {
            return Ok(None);
        }
        // Look on both sides of where it was. An old position that is gone
        // was near the end of what is there now, or its number says where.
        let number = |step: &str| -> Option<u64> {
            let digits = step.rsplit_once('[').map_or(step, |(_, d)| d);
            digits.trim_end_matches(']').parse().ok()
        };
        let was = way.last().map(|(index, _)| *index);
        let was = was.or_else(|| number(old.rsplit('/').next().unwrap_or_default()));
        let first = was.unwrap_or(0).saturating_sub(NEAR as u64 / 2);
        let page = self.document.children(list.at, first, NEAR, TIME)?;
        for (index, child) in (first..).zip(page.items) {
            let mut way = parent.clone();
            way.push((index, child));
            // One that is too large to read is not the one.
            if same(&way).unwrap_or(false) {
                return Ok(Some(way));
            }
        }
        Ok(None)
    }
}
