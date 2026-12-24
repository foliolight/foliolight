// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! What differs between two files. Records are matched by the field that names
//! them, and each pair is compared in full, not only in what a table shows.
//!
//! The order of names in an object, and spaces between XML elements, mean
//! nothing and are not compared. Everything else is.

use crate::dataset::{Field, Origin};
use crate::fpath::Path as FPath;
use crate::parsers::node::{Flow, Kind};
use crate::tree::{Tree, is_markup};
use crate::view::humanize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

/// Differences listed for one record, or for the rest of a file.
pub const MOST: usize = 500;
/// Longest text given for one value.
const LONGEST: usize = 4000;
/// Text kept before the first difference when a long text is cut.
const BEFORE: usize = 200;
const DEPTH: usize = 64;

/// Names that tell the items of a list apart, best first.
const NAMING: &[&str] = &[
    "uuid",
    "id",
    "statement-id",
    "control-id",
    "component-uuid",
    "param-id",
    "ref",
    "bom-ref",
    "key",
    "name",
    "title",
];

type Print = [u8; 32];

/// The content of a tree without what means nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Content {
    /// The words, and all of the markup when there is some.
    Value(String, Option<String>),
    /// A number, or true or false, which is not the same as text.
    Plain(String),
    Nothing,
    Group(BTreeMap<String, Content>),
    List(Vec<Content>),
}

/// Whether a name holds a UUID. Some tools make new ones for every file.
fn is_uuid_name(name: &str) -> bool {
    let name = name.trim_start_matches('@').to_lowercase();
    name.ends_with("uuid") || name.ends_with("uuids")
}

/// Whether a field holds a UUID, by its name or by where it is read.
pub fn holds_uuid(field: &Field) -> bool {
    let from = match &field.origin {
        Origin::Path(path) => path.as_str(),
        Origin::Column(name) => name,
    };
    let last = from.rsplit('/').next().unwrap_or_default();
    is_uuid_name(&field.id) || is_uuid_name(last.trim_matches(['"', '\'']))
}

fn markup(tree: &Tree, without_uuids: bool, out: &mut String) {
    match tree.kind {
        Kind::Element => {
            let name = tree.name.as_deref().unwrap_or_default();
            out.push('<');
            out.push_str(name);
            let mut attributes: Vec<_> = tree.children.iter().collect();
            attributes.retain(|c| {
                c.kind == Kind::Attribute
                    && !(without_uuids && is_uuid_name(c.name.as_deref().unwrap_or_default()))
            });
            attributes.sort_by_key(|c| c.name.as_deref());
            for each in attributes {
                let name = each.name.as_deref().unwrap_or_default();
                out.push_str(&format!(" {name}={:?}", each.text));
            }
            out.push('>');
            let inside = tree.children.iter().filter(|c| c.kind != Kind::Attribute);
            inside.for_each(|c| markup(c, without_uuids, out));
            out.push_str("</>");
        }
        _ if tree.text.trim().is_empty() && tree.text.contains('\n') => {}
        _ => out.push_str(&tree.text),
    }
}

fn is_blank(tree: &Tree) -> bool {
    tree.kind == Kind::Text && tree.text.trim().is_empty()
}

fn content(tree: &Tree, without_uuids: bool, depth: usize) -> Content {
    let inner = |child: &Tree| content(child, without_uuids, depth + 1);
    let left_out = |name: &str| without_uuids && is_uuid_name(name);
    match tree.kind {
        Kind::Null => Content::Nothing,
        Kind::Array => Content::List(tree.children.iter().map(inner).collect()),
        Kind::Object => {
            let named = tree.children.iter();
            // The last value of a name used twice counts, as everywhere.
            let named = named.map(|c| (c.name.clone().unwrap_or_default(), c));
            let fields: BTreeMap<String, &Tree> = named.collect();
            let fields = fields.into_iter().filter(|(name, _)| !left_out(name));
            Content::Group(fields.map(|(name, c)| (name, inner(c))).collect())
        }
        Kind::Element => {
            let (attributes, inside): (Vec<_>, Vec<_>) = tree
                .children
                .iter()
                .partition(|c| c.kind == Kind::Attribute);
            let attributes: Vec<_> = attributes
                .into_iter()
                .filter(|a| !left_out(a.name.as_deref().unwrap_or_default()))
                .collect();
            let has_text = inside.iter().any(|c| c.kind == Kind::Text && !is_blank(c));
            let elements = || inside.iter().filter(|c| c.kind == Kind::Element);
            let has_elements = elements().next().is_some();
            let formatted = |c: &&&Tree| is_markup(c.name.as_deref());
            // Text with formatting is one value. A structure that happens to
            // hold a paragraph is not.
            let is_text = !has_elements
                || has_text
                || depth >= DEPTH
                || elements().all(|c| is_markup(c.name.as_deref()));
            let written = |all: &[&Tree]| {
                let mut out = String::new();
                all.iter().for_each(|c| markup(c, without_uuids, &mut out));
                out
            };
            let own = is_text.then(|| {
                let text = tree.scalar().unwrap_or_default();
                Content::Value(text, has_elements.then(|| written(&inside)))
            });
            if attributes.is_empty()
                && let Some(own) = own
            {
                return own;
            }
            let mut group = BTreeMap::new();
            for each in attributes {
                let name = each.name.as_deref().unwrap_or_default();
                group.insert(format!("@{name}"), Content::Value(each.text.clone(), None));
            }
            if let Some(own) = own {
                if own != Content::Value(String::new(), None) {
                    group.insert("#text".into(), own);
                }
                return Content::Group(group);
            }
            // Paragraphs next to other elements keep their order among them.
            let prose: Vec<&Tree> = elements().filter(formatted).copied().collect();
            if !prose.is_empty() {
                let words: Vec<String> = prose.iter().filter_map(|c| c.scalar()).collect();
                let whole = Some(written(&prose));
                group.insert("#text".into(), Content::Value(words.join(" "), whole));
            }
            let mut children: BTreeMap<String, Vec<Content>> = BTreeMap::new();
            for each in elements().filter(|c| !formatted(c)) {
                let name = each.name.clone().unwrap_or_default();
                if !left_out(&name) {
                    children.entry(name).or_default().push(inner(each));
                }
            }
            for (name, mut same) in children {
                let one = if same.len() == 1 { same.pop() } else { None };
                group.insert(name, one.unwrap_or(Content::List(same)));
            }
            Content::Group(group)
        }
        Kind::Number | Kind::Bool => Content::Plain(tree.text.clone()),
        _ => Content::Value(tree.text.clone(), None),
    }
}

fn feed(content: &Content, hash: &mut Sha256) {
    // Every piece says its length, so no two contents are fed alike.
    let mut piece = |tag: u8, text: &str| {
        hash.update([tag]);
        hash.update((text.len() as u64).to_le_bytes());
        hash.update(text);
    };
    match content {
        Content::Nothing => piece(0, ""),
        Content::Value(text, whole) => {
            piece(1, text);
            if let Some(whole) = whole {
                piece(2, whole);
            }
        }
        Content::Group(fields) => {
            piece(3, &fields.len().to_string());
            for (name, value) in fields {
                hash.update((name.len() as u64).to_le_bytes());
                hash.update(name);
                feed(value, hash);
            }
        }
        Content::List(items) => {
            piece(4, &items.len().to_string());
            items.iter().for_each(|i| feed(i, hash));
        }
        Content::Plain(text) => piece(5, text),
    }
}

/// One record: what names it, and a hash of everything in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub key: Option<String>,
    pub print: Print,
}

pub fn print_of(tree: &Tree, without_uuids: bool) -> Print {
    let mut hash = Sha256::new();
    feed(&content(tree, without_uuids, 0), &mut hash);
    hash.finalize().into()
}

/// A hash of every record, in the order of the file. `None` when stopped.
pub fn prints(
    document: &crate::document::Document,
    source: &FPath,
    without_uuids: bool,
    progress: &mut dyn FnMut(usize) -> Flow,
) -> Result<Option<Vec<Print>>, crate::ReadError> {
    let mut found = Vec::new();
    let whole = document.records(source, &mut |record| {
        found.push(print_of(&record, without_uuids));
        progress(found.len())
    })?;
    Ok(whole.then_some(found))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Outcome {
    Different,
    OnlyThis,
    OnlyOther,
}

/// A record that is not the same in both files, by its place in each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pair {
    pub outcome: Outcome,
    pub this: Option<usize>,
    pub other: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Matched {
    /// In the order of this file, then what only the other one has.
    pub pairs: Vec<Pair>,
    pub same: usize,
    /// Records whose name another record in the same file has too. They are
    /// matched in the order they come.
    pub repeated: usize,
    /// Records without a name. They are the same or they are not matched.
    pub unnamed: usize,
}

/// Find the records that belong together.
pub fn match_up(this: &[Record], other: &[Record]) -> Matched {
    let mut result = Matched::default();
    // First what is wholly the same, so one more record with a repeated name
    // does not make all that follow it look different.
    let mut same: HashMap<(&Option<String>, &Print), VecDeque<usize>> = HashMap::new();
    for (i, record) in other.iter().enumerate() {
        let of = (&record.key, &record.print);
        same.entry(of).or_default().push_back(i);
    }
    let mut used = vec![false; other.len()];
    let mut left = Vec::new();
    for (i, record) in this.iter().enumerate() {
        let found = same.get_mut(&(&record.key, &record.print));
        match found.and_then(VecDeque::pop_front) {
            Some(at) => {
                used[at] = true;
                result.same += 1;
            }
            None => left.push(i),
        }
    }
    let mut named: HashMap<&str, VecDeque<usize>> = HashMap::new();
    for (i, record) in other.iter().enumerate().filter(|(i, _)| !used[*i]) {
        if let Some(key) = &record.key {
            named.entry(key).or_default().push_back(i);
        }
    }
    for i in left {
        let key = this[i].key.as_deref();
        let found = key.and_then(|k| named.get_mut(k)?.pop_front());
        if let Some(at) = found {
            used[at] = true;
        }
        result.pairs.push(Pair {
            outcome: found.map_or(Outcome::OnlyThis, |_| Outcome::Different),
            this: Some(i),
            other: found,
        });
    }
    let rest = used.iter().enumerate().filter(|(_, used)| !**used);
    result.pairs.extend(rest.map(|(i, _)| Pair {
        outcome: Outcome::OnlyOther,
        this: None,
        other: Some(i),
    }));
    for side in [this, other] {
        let mut times: HashMap<&str, usize> = HashMap::new();
        for key in side.iter().filter_map(|r| r.key.as_deref()) {
            *times.entry(key).or_default() += 1;
        }
        result.repeated += times.values().filter(|n| **n > 1).sum::<usize>();
        result.unnamed += side.iter().filter(|r| r.key.is_none()).count();
    }
    result
}

/// One value that is not the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    /// Where it is, in words: the names on the way, and what names an item.
    pub place: Vec<String>,
    /// `None` when that file does not state it.
    pub this: Option<String>,
    pub other: Option<String>,
    /// A text was cut. It starts shortly before the first difference.
    pub cut: bool,
    pub how: How,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Value,
    /// The words are the same. How they are written differs, such as
    /// formatting or a link.
    Written,
    /// The same items in another order.
    Order,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Differences {
    pub found: Vec<Difference>,
    /// There are more than are listed.
    pub more: bool,
}

/// Everything that differs between two trees. One that is missing differs in
/// everything the other has.
pub fn differences(this: Option<&Tree>, other: Option<&Tree>, without_uuids: bool) -> Differences {
    let read = |tree: Option<&Tree>| tree.map(|t| content(t, without_uuids, 0));
    let mut result = Differences::default();
    walk(
        read(this).as_ref(),
        read(other).as_ref(),
        &mut Vec::new(),
        &mut result,
    );
    result
}

/// The same for whole documents, leaving out what was compared as records.
pub fn rest_differences(
    mut this: Tree,
    mut other: Tree,
    sources: &[&FPath],
    without_uuids: bool,
) -> Differences {
    for tree in [&mut this, &mut other] {
        let known = sources.iter().flat_map(|s| s.select(tree));
        let known: HashSet<(u64, u64)> = known.map(|t| (t.start, t.end)).collect();
        remove(tree, &known);
    }
    differences(Some(&this), Some(&other), without_uuids)
}

fn remove(tree: &mut Tree, known: &HashSet<(u64, u64)>) {
    if known.is_empty() {
        return;
    }
    tree.children
        .retain(|c| !c.is_container() || !known.contains(&(c.start, c.end)));
    tree.children.iter_mut().for_each(|c| remove(c, known));
}

fn walk(
    this: Option<&Content>,
    other: Option<&Content>,
    place: &mut Vec<String>,
    result: &mut Differences,
) {
    if this == other || result.more {
        return;
    }
    let empty = BTreeMap::new();
    let none = Vec::new();
    match (this, other) {
        (Some(Content::Group(a)), Some(Content::Group(b))) => fields(a, b, place, result),
        (Some(Content::Group(a)), None) if !a.is_empty() => fields(a, &empty, place, result),
        (None, Some(Content::Group(b))) if !b.is_empty() => fields(&empty, b, place, result),
        (Some(Content::List(a)), Some(Content::List(b))) => items(a, b, place, result),
        (Some(Content::List(a)), None) if !a.is_empty() => items(a, &none, place, result),
        (None, Some(Content::List(b))) if !b.is_empty() => items(&none, b, place, result),
        // An element with an attribute in only one of the files.
        (Some(Content::Group(a)), Some(b @ Content::Value(..))) if is_element(a) => {
            fields(a, &just_text(b), place, result);
        }
        (Some(a @ Content::Value(..)), Some(Content::Group(b))) if is_element(b) => {
            fields(&just_text(a), b, place, result);
        }
        // One element in one file and several in the other is still a list.
        (Some(Content::List(a)), Some(b)) if a.len() > 1 => {
            items(a, std::slice::from_ref(b), place, result);
        }
        (Some(a), Some(Content::List(b))) if b.len() > 1 => {
            items(std::slice::from_ref(a), b, place, result);
        }
        _ => {
            // 1 and "1" read alike, so the text is shown in quotes.
            let quoted = matches!(
                (this, other),
                (Some(Content::Plain(_)), Some(Content::Value(..)))
                    | (Some(Content::Value(..)), Some(Content::Plain(_)))
            );
            let shown = |c: &Content| match c {
                Content::Value(text, _) if quoted => format!("\"{text}\""),
                other => words(other),
            };
            let (a, b) = (this.map(shown), other.map(shown));
            let how = if a == b { How::Written } else { How::Value };
            add(a, b, how, place, result);
        }
    }
}

fn is_element(fields: &BTreeMap<String, Content>) -> bool {
    fields.contains_key("#text")
        || (!fields.is_empty() && fields.keys().all(|n| n.starts_with('@')))
}

fn just_text(value: &Content) -> BTreeMap<String, Content> {
    let is_empty = *value == Content::Value(String::new(), None);
    let text = (!is_empty).then(|| ("#text".to_owned(), value.clone()));
    text.into_iter().collect()
}

fn add(
    this: Option<String>,
    other: Option<String>,
    how: How,
    place: &[String],
    result: &mut Differences,
) {
    if result.found.len() == MOST {
        result.more = true;
        return;
    }
    let (this, other, cut) = shorten(this, other);
    result.found.push(Difference {
        place: place.to_vec(),
        this,
        other,
        cut,
        how,
    });
}

fn fields(
    this: &BTreeMap<String, Content>,
    other: &BTreeMap<String, Content>,
    place: &mut Vec<String>,
    result: &mut Differences,
) {
    let names: BTreeSet<&String> = this.keys().chain(other.keys()).collect();
    for name in names {
        let label = if name == "#text" {
            None
        } else {
            Some(humanize(name.trim_start_matches('@')))
        };
        let depth = place.len();
        place.extend(label);
        walk(this.get(name), other.get(name), place, result);
        place.truncate(depth);
    }
}

/// What names an item, by the best name that tells every item apart.
fn naming(this: &[Content], other: &[Content]) -> Option<&'static str> {
    let tells_apart = |items: &[Content], name: &str| {
        let mut seen = HashSet::new();
        items
            .iter()
            .all(|i| own_name(i, name).is_some_and(|n| seen.insert(n)))
    };
    let mut names = NAMING.iter().copied();
    names.find(|name| tells_apart(this, name) && tells_apart(other, name))
}

fn own_name<'c>(item: &'c Content, name: &str) -> Option<&'c str> {
    let Content::Group(fields) = item else {
        return None;
    };
    let found = fields.get(name).or_else(|| fields.get(&format!("@{name}")));
    match found {
        Some(Content::Value(text, _) | Content::Plain(text)) => Some(text),
        _ => None,
    }
}

fn items(this: &[Content], other: &[Content], place: &mut Vec<String>, result: &mut Differences) {
    let depth = place.len();
    let mut step = |label: String, a, b, result: &mut Differences| {
        place.push(label);
        walk(a, b, place, result);
        place.truncate(depth);
    };
    if let Some(name) = naming(this, other) {
        let of = |items: &[Content]| -> Vec<String> {
            let names = items.iter().filter_map(|i| own_name(i, name));
            names.map(str::to_owned).collect()
        };
        let (names, others) = (of(this), of(other));
        let at: HashMap<&str, usize> = others
            .iter()
            .enumerate()
            .map(|(i, n)| (n.as_str(), i))
            .collect();
        let before = result.found.len();
        for (item, name) in this.iter().zip(&names) {
            let found = at.get(name.as_str()).map(|i| &other[*i]);
            step(name.clone(), Some(item), found, result);
        }
        let known: HashSet<&String> = names.iter().collect();
        for (item, name) in other.iter().zip(&others) {
            if !known.contains(name) {
                step(name.clone(), None, Some(item), result);
            }
        }
        if result.found.len() == before && !result.more && names != others {
            let (a, b) = (names.join(", "), others.join(", "));
            add(Some(a), Some(b), How::Order, place, result);
        }
        return;
    }
    // What is the same at both ends stays out of the way of what was added.
    let most = this.len().min(other.len());
    let same = |pairs: &mut dyn Iterator<Item = (&Content, &Content)>| {
        pairs.take_while(|(a, b)| a == b).count()
    };
    let start = same(&mut this.iter().zip(other)).min(most);
    let end = same(&mut this.iter().rev().zip(other.iter().rev())).min(most - start);
    let (a, b) = (
        &this[start..this.len() - end],
        &other[start..other.len() - end],
    );
    for i in 0..a.len().max(b.len()) {
        let label = format!("Item {}", start + i + 1);
        step(label, a.get(i), b.get(i), result);
    }
}

fn words(content: &Content) -> String {
    match content {
        Content::Nothing => "null".into(),
        Content::Value(text, _) | Content::Plain(text) => text.clone(),
        Content::Group(fields) if fields.is_empty() => "{}".into(),
        Content::List(items) if items.is_empty() => "[]".into(),
        // A value in one file and a group in the other.
        Content::Group(fields) => fields.values().map(words).collect::<Vec<_>>().join(", "),
        Content::List(items) => items.iter().map(words).collect::<Vec<_>>().join(", "),
    }
}

/// Cut long texts so that the first difference is still in them.
fn shorten(this: Option<String>, other: Option<String>) -> (Option<String>, Option<String>, bool) {
    let long = |t: &Option<String>| t.as_ref().is_some_and(|t| t.len() > LONGEST);
    if !long(&this) && !long(&other) {
        return (this, other, false);
    }
    let first = match (&this, &other) {
        (Some(a), Some(b)) => a.bytes().zip(b.bytes()).take_while(|(a, b)| a == b).count(),
        _ => 0,
    };
    let cut = |text: String| {
        let from = text.floor_char_boundary(first.saturating_sub(BEFORE));
        let to = text.floor_char_boundary(from.saturating_add(LONGEST));
        text[from..to].to_owned()
    };
    (this.map(cut), other.map(cut), true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Limits;
    use crate::document::{Format, from_text};

    fn tree(text: &str, format: Format) -> Tree {
        let document = from_text(text, format, &Limits::default()).unwrap();
        let root = document.root().unwrap();
        document.tree(root.at).unwrap().unwrap()
    }

    fn json(text: &str) -> Tree {
        tree(text, Format::Json)
    }

    fn told(this: &Tree, other: &Tree) -> Vec<String> {
        let found = differences(Some(this), Some(other), false);
        let same = print_of(this, false) == print_of(other, false);
        assert_eq!(same, found.found.is_empty(), "{found:?}");
        let text = |t: &Option<String>| t.clone().unwrap_or("-".into());
        let each = found.found.iter();
        each.map(|d| {
            let place = d.place.join(" > ");
            format!(
                "{place}: {} | {} {:?}",
                text(&d.this),
                text(&d.other),
                d.how
            )
        })
        .collect()
    }

    #[test]
    fn what_means_nothing_is_not_a_difference() {
        let a = json(r#"{"a": 1, "b": {"c": "x", "d": [1, 2]}}"#);
        let b = json("{\"b\":{\"d\":[1,2],\n\"c\":\"x\"},\"a\":1}");
        assert!(told(&a, &b).is_empty());
        let a = tree("<r a='1' b='2'><c>x</c><d/></r>", Format::Xml);
        let b = tree(
            "<r b=\"2\" a=\"1\">\n  <c>x</c>\n  <d></d>\n</r>",
            Format::Xml,
        );
        assert!(told(&a, &b).is_empty());
        let yaml = tree("b: {c: x, d: [1, 2]}\na: 1\n", Format::Yaml);
        assert!(told(&json(r#"{"a":1,"b":{"c":"x","d":[1,2]}}"#), &yaml).is_empty());
    }

    #[test]
    fn values_that_differ_are_named_with_their_place() {
        let a = json(
            r#"{"status": "open", "props": [{"name": "x", "value": "1"}, {"name": "y", "value": "2"}]}"#,
        );
        let b = json(
            r#"{"status": "closed", "props": [{"name": "y", "value": "3"}, {"name": "x", "value": "1"}], "due": null}"#,
        );
        assert_eq!(
            told(&a, &b),
            [
                "Due: - | null Value",
                "Props > y > Value: 2 | 3 Value",
                "Status: open | closed Value",
            ]
        );
    }

    #[test]
    fn a_missing_value_is_not_an_empty_one() {
        for (a, b) in [
            (r#"{"a": ""}"#, "{}"),
            (r#"{"a": null}"#, "{}"),
            (r#"{"a": []}"#, "{}"),
            (r#"{"a": {}}"#, "{}"),
            (r#"{"a": []}"#, r#"{"a": {}}"#),
            (r#"{"a": {}}"#, r#"{"a": [1]}"#),
            (r#"{"a": "x"}"#, r#"{"a": ["x"]}"#),
            (r#"{"a": ""}"#, r#"{"a": {}}"#),
        ] {
            let found = told(&json(a), &json(b));
            assert_eq!(found.len(), 1, "{a} {b} {found:?}");
        }
    }

    #[test]
    fn an_item_put_first_does_not_move_the_rest() {
        let a = json(r#"{"l": ["new", "a", "b", "c"]}"#);
        let b = json(r#"{"l": ["a", "b", "c"]}"#);
        assert_eq!(told(&a, &b), ["L > Item 1: new | - Value"]);
        let a = json(r#"{"l": [{"id": "a"}, {"id": "b"}]}"#);
        let b = json(r#"{"l": [{"id": "b"}, {"id": "a"}]}"#);
        assert_eq!(told(&a, &b), ["L: a, b | b, a Order"]);
    }

    #[test]
    fn markup_that_reads_the_same_is_still_a_difference() {
        let a = tree("<r><t><p>See <a href='1'>it</a></p></t></r>", Format::Xml);
        let b = tree("<r><t><p>See <a href='2'>it</a></p></t></r>", Format::Xml);
        assert_eq!(told(&a, &b), ["T: See it | See it Written"]);
        let a = tree("<r><t><p>a</p><ul><li>b</li></ul></t></r>", Format::Xml);
        let b = tree("<r><t><ul><li>b</li></ul><p>a</p></t></r>", Format::Xml);
        assert_eq!(told(&a, &b).len(), 1);
    }

    #[test]
    fn uuids_can_be_left_out() {
        let a = json(r#"{"uuid": "1", "party-uuids": ["2"], "t": "x"}"#);
        let b = json(r#"{"uuid": "3", "party-uuids": ["4"], "t": "x"}"#);
        assert_eq!(told(&a, &b).len(), 2);
        assert_eq!(print_of(&a, true), print_of(&b, true));
        assert!(differences(Some(&a), Some(&b), true).found.is_empty());
    }

    #[test]
    fn a_number_is_not_the_text_that_reads_like_it() {
        let a = json(r#"{"a": 1, "b": true, "l": [{"id": 1}]}"#);
        let b = json(r#"{"a": "1", "b": "true", "l": [{"id": 1}]}"#);
        assert_eq!(
            told(&a, &b),
            ["A: 1 | \"1\" Value", "B: true | \"true\" Value"]
        );
        let yaml = tree("a: 1\nb: true\nl: [{id: 1}]\n", Format::Yaml);
        assert!(told(&a, &yaml).is_empty());
    }

    #[test]
    fn xml_left_without_uuids_says_nothing_about_them() {
        for (a, b) in [
            ("<r><t uuid='1'>x</t></r>", "<r><t uuid='2'>x</t></r>"),
            ("<r><t uuid='1'>x</t></r>", "<r><t>x</t></r>"),
            (
                "<r><p>See <a uuid='1'>it</a></p></r>",
                "<r><p>See <a uuid='2'>it</a></p></r>",
            ),
            (
                "<r><l uuid='1'><i id='a' uuid='2'/></l></r>",
                "<r><l uuid='3'><i id='a' uuid='4'/></l></r>",
            ),
        ] {
            let (a, b) = (tree(a, Format::Xml), tree(b, Format::Xml));
            assert_eq!(print_of(&a, true), print_of(&b, true));
            let found = differences(Some(&a), Some(&b), true).found;
            assert!(found.is_empty(), "{found:?}");
        }
    }

    #[test]
    fn a_paragraph_does_not_turn_a_structure_into_text() {
        let a = tree(
            "<r><part><title>T</title><p>a</p><part><p>b</p></part></part></r>",
            Format::Xml,
        );
        let b = tree(
            "<r><part><title>U</title><p>a</p><part><p>c</p></part></part></r>",
            Format::Xml,
        );
        assert_eq!(
            told(&a, &b),
            ["Part > Part: b | c Value", "Part > Title: T | U Value"]
        );
    }

    #[test]
    fn a_long_text_is_cut_around_the_first_difference() {
        let long = "é".repeat(5000);
        let a = json(&format!(r#"{{"t": "{long}x{long}"}}"#));
        let b = json(&format!(r#"{{"t": "{long}y{long}"}}"#));
        let found = differences(Some(&a), Some(&b), false).found;
        assert!(found[0].cut);
        assert!(found[0].this.as_ref().unwrap().contains('x'));
        assert!(found[0].other.as_ref().unwrap().contains('y'));
    }

    #[test]
    fn a_long_list_of_differences_says_there_are_more() {
        let many = |n: usize| {
            let items: Vec<String> = (0..600).map(|i| (i * n).to_string()).collect();
            json(&format!("[{}]", items.join(",")))
        };
        let found = differences(Some(&many(1)), Some(&many(2)), false);
        assert_eq!((found.found.len(), found.more), (MOST, true));
    }

    fn records(all: &[(&str, u8)]) -> Vec<Record> {
        let each = all.iter().map(|(key, print)| Record {
            key: (!key.is_empty()).then(|| (*key).to_owned()),
            print: [*print; 32],
        });
        each.collect()
    }

    #[test]
    fn records_are_matched_by_name_and_then_by_content() {
        let this = records(&[("a", 1), ("b", 2), ("new", 3), ("r", 7), ("r", 8)]);
        let other = records(&[("gone", 4), ("b", 9), ("a", 1), ("r", 8)]);
        let found = match_up(&this, &other);
        assert_eq!((found.same, found.repeated, found.unnamed), (2, 2, 0));
        let pairs: Vec<_> = found
            .pairs
            .iter()
            .map(|p| (p.outcome, p.this, p.other))
            .collect();
        assert_eq!(
            pairs,
            [
                (Outcome::Different, Some(1), Some(1)),
                (Outcome::OnlyThis, Some(2), None),
                (Outcome::OnlyThis, Some(3), None),
                (Outcome::OnlyOther, None, Some(0)),
            ]
        );
        let found = match_up(&records(&[("", 1), ("", 2)]), &records(&[("", 2), ("", 3)]));
        assert_eq!((found.same, found.pairs.len(), found.unnamed), (1, 2, 4));
    }

    #[test]
    fn the_rest_of_a_file_leaves_out_its_records() {
        let a = json(r#"{"title": "one", "items": [{"id": 1}], "more": {"x": 1}}"#);
        let b = json(r#"{"title": "two", "items": [{"id": 2}], "more": {"x": 1}}"#);
        let source = FPath::parse("/items/*").unwrap();
        let found = rest_differences(a, b, &[&source], false).found;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].place, ["Title"]);
    }
}
