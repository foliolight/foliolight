// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! A first draft of a view, worked out from one sample file. It only looks at
//! the shape of the file and never at what a program's fields mean.

use super::{API_VERSION, humanize};
use crate::document::{Document, Format, Node};
use crate::parsers::node::{Flow, Kind};
use crate::parsers::root_scan::Budget;
use crate::tree::{Tree, is_markup};
use crate::view::View;
use crate::{ReadError, Reason, dates};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::Duration;

/// Records of one list looked at.
const RECORDS: usize = 500;
/// Values looked at over the whole file.
const NODES: usize = 50_000;
/// Children of one place looked at.
const CHILDREN: usize = 500;
const SECTIONS: usize = 40;
const DEPTH: usize = 8;
const COLUMNS: usize = 8;
const FIELDS: usize = 100;
/// Fields kept while looking. More than are shown, because those inside lists
/// drop out at the end.
const DIFFERENT_FIELDS: usize = 1000;
/// Text longer than this does not fit a column.
const LONG: usize = 160;
/// A field in fewer records than this does not get a column.
const SHARE: f64 = 0.3;

pub struct Draft {
    /// The view, as it would be written to a file.
    pub view: Value,
    /// Why something was chosen, by its place in `view`.
    pub notes: BTreeMap<String, String>,
    /// The file has more parts than the draft shows.
    pub partial: bool,
}

/// A name as one step of a path.
fn step(name: &str) -> String {
    let plain = !name.is_empty()
        && !name.starts_with('#')
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '$'));
    if plain {
        name.to_owned()
    } else {
        format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

/// Attributes that say something about the record. One whose name XML does not
/// allow cannot be named in a path. The outline still shows it.
fn is_shown(attribute: &str) -> bool {
    !attribute.starts_with("xmlns") && step(attribute) == attribute && is_usable(attribute)
}

/// Whether a view can name this place and what is in it. Names can be so long
/// that a path to them is not allowed. A list and a field in it are joined to
/// one path, so each may take half.
fn is_usable(path: &str) -> bool {
    path.len() <= 500 && super::FPath::parse(path).is_ok()
}

/// A name that says the value identifies something. Lower is better.
fn id_rank(name: &str) -> Option<usize> {
    let small = name.trim_start_matches('@').to_lowercase();
    match small.as_str() {
        "id" => Some(0),
        "uuid" => Some(2),
        _ if small.ends_with("uuid") => None,
        _ if small.ends_with("-id")
            || small.ends_with("_id")
            || small.ends_with(" id")
            || name.ends_with("Id")
            || name.ends_with("ID") =>
        {
            Some(1)
        }
        _ => None,
    }
}

/// What the values of one field look like.
#[derive(Debug, Default)]
struct Values {
    /// Values with something in them.
    stated: usize,
    numbers: usize,
    booleans: usize,
    words: usize,
    dates: usize,
    days: usize,
    links: usize,
    uuids: usize,
    pictures: usize,
    /// Dates written with slashes that can only be month first, or day first.
    slashed: usize,
    month_first: usize,
    day_first: usize,
    longest: usize,
    /// Up to a limit, to see whether the values repeat.
    different: BTreeSet<String>,
}

fn is_uuid(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// Digits that are a quantity and not a code such as 007.
fn is_number(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let whole = digits.split('.').next().unwrap_or_default();
    digits.starts_with(|c: char| c.is_ascii_digit())
        && digits.ends_with(|c: char| c.is_ascii_digit())
        && digits.chars().all(|c| c.is_ascii_digit() || c == '.')
        && digits.matches('.').count() <= 1
        && (whole.len() == 1 || !whole.starts_with('0'))
}

/// The two first numbers of a date such as 10/31/2026.
fn slashed(text: &str) -> Option<(u32, u32)> {
    let mut parts = text.split('/');
    let first = parts.next()?;
    let second = parts.next()?;
    let year = parts.next()?;
    if parts.next().is_some() || first.len() != 2 || second.len() != 2 || year.len() != 4 {
        return None;
    }
    year.parse::<u32>().ok()?;
    Some((first.parse().ok()?, second.parse().ok()?))
}

impl Values {
    const DIFFERENT: usize = 600;

    fn add(&mut self, text: &str, kind: Kind) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        self.stated += 1;
        self.longest = self.longest.max(text.chars().count());
        // Only formats without types of their own have numbers as text.
        let loose = matches!(kind, Kind::Element | Kind::Attribute | Kind::Text);
        if kind == Kind::Number || loose && is_number(text) {
            self.numbers += 1;
        }
        if kind == Kind::Bool || loose && matches!(text, "true" | "false") {
            self.booleans += 1;
        }
        if matches!(text.to_lowercase().as_str(), "yes" | "no" | "y" | "n") {
            self.words += 1;
        }
        if kind != Kind::Number && dates::parse_iso(text).is_some() {
            self.dates += 1;
            self.days += usize::from(text.len() == 10);
        }
        if let Some((first, second)) = slashed(text) {
            self.slashed += 1;
            self.month_first += usize::from(second > 12);
            self.day_first += usize::from(first > 12);
        }
        let web = text.starts_with("https://") || text.starts_with("http://");
        self.links += usize::from(web && !text.contains(char::is_whitespace));
        self.uuids += usize::from(is_uuid(text));
        let picture = ["iVBORw0KGgo", "/9j/", "R0lGOD"];
        self.pictures +=
            usize::from(text.len() > 100 && picture.iter().any(|p| text.starts_with(p)));
        if self.different.len() < Self::DIFFERENT {
            self.different.insert(text.chars().take(LONG).collect());
        }
    }

    fn all(&self, of: usize) -> bool {
        self.stated > 0 && of == self.stated
    }

    /// How to show the values, for a name that may identify something.
    fn format(&self, identifies: bool) -> Option<&'static str> {
        if self.all(self.booleans) {
            Some("boolean")
        } else if self.all(self.numbers) && !identifies {
            Some("number")
        } else if self.all(self.dates) {
            Some(if self.days == self.stated {
                "date"
            } else {
                "datetime"
            })
        } else if self.all(self.links) {
            Some("url")
        } else if self.all(self.uuids) {
            Some("code")
        } else if self.all(self.pictures) {
            Some("image")
        } else if self.longest > LONG {
            Some("markdown")
        } else {
            None
        }
    }

    fn repeats(&self) -> bool {
        let different = self.different.len();
        (2..=12).contains(&different) && self.stated >= different * 2
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Holds {
    Value,
    /// Several simple values.
    List,
    /// Several groups of fields, which can only be counted in a row.
    Groups,
}

/// One field of the records of a list.
#[derive(Debug)]
struct Found {
    /// The path inside the record, up to the field.
    path: String,
    name: String,
    holds: Holds,
    records: usize,
    values: Values,
}

#[derive(Default)]
struct Profile {
    fields: Vec<Found>,
    places: BTreeMap<String, usize>,
    records: usize,
}

fn is_leaf(tree: &Tree) -> bool {
    match tree.kind {
        Kind::Object | Kind::Array => false,
        Kind::Element => tree
            .children
            .iter()
            .filter(|c| c.kind == Kind::Element)
            .all(|c| is_markup(c.name.as_deref())),
        _ => true,
    }
}

impl Profile {
    /// The field at a path. A record with more names than anyone could choose
    /// from has none after the first many.
    fn field(&mut self, path: &str, name: &str, holds: Holds) -> Option<&mut Found> {
        let is_new = !self.places.contains_key(path);
        if is_new && (self.fields.len() >= DIFFERENT_FIELDS || !is_usable(path)) {
            return None;
        }
        let at = *self.places.entry(path.to_owned()).or_insert_with(|| {
            self.fields.push(Found {
                path: path.to_owned(),
                name: name.to_owned(),
                holds,
                records: 0,
                values: Values::default(),
            });
            self.fields.len() - 1
        });
        let found = &mut self.fields[at];
        // Whatever was seen to hold the most decides.
        if holds == Holds::Groups || found.holds == Holds::Value {
            found.holds = holds;
        }
        Some(found)
    }

    fn value(&mut self, path: &str, name: &str, text: &str, kind: Kind) {
        if let Some(found) = self.field(path, name, Holds::Value) {
            found.records += 1;
            found.values.add(text, kind);
        }
    }

    /// Look at one record, or at a group of fields inside it.
    fn look(&mut self, tree: &Tree, before: &str, depth: usize) {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut elements: HashMap<&str, Vec<&Tree>> = HashMap::new();
        for child in tree.children.iter().filter(|c| c.kind == Kind::Element) {
            let name = child.name.as_deref().unwrap_or_default();
            elements.entry(name).or_default().push(child);
        }
        // A key used twice counts once, as its last value.
        let keys = tree.children.iter().enumerate();
        let last: HashMap<&str, usize> = keys
            .filter_map(|(i, c)| Some((c.name.as_deref()?, i)))
            .collect();
        for (i, child) in tree.children.iter().enumerate() {
            let Some(name) = child.name.as_deref() else {
                continue;
            };
            let is_attribute = child.kind == Kind::Attribute;
            if is_attribute {
                if is_shown(name) {
                    self.value(&format!("{before}@{name}"), name, &child.text, child.kind);
                }
                continue;
            }
            let is_element = child.kind == Kind::Element;
            if (!is_element && last.get(name) != Some(&i)) || !seen.insert(name) {
                continue;
            }
            let path = format!("{before}{}", step(name));
            let items: Option<Vec<&Tree>> = match child.kind {
                Kind::Array => Some(child.children.iter().collect()),
                Kind::Element => elements.remove(name).filter(|same| same.len() > 1),
                _ => None,
            };
            if let Some(items) = items {
                let simple = items.iter().all(|i| is_leaf(i));
                let holds = if simple { Holds::List } else { Holds::Groups };
                let Some(found) = self.field(&path, name, holds) else {
                    continue;
                };
                found.records += 1;
                for item in items.iter().take(20).filter(|_| simple) {
                    found
                        .values
                        .add(&item.scalar().unwrap_or_default(), item.kind);
                }
            } else if is_leaf(child) {
                let text = child.scalar().unwrap_or_default();
                let has_attributes = child.children.iter().any(|c| c.kind == Kind::Attribute);
                let has_markup = child.children.iter().any(|c| c.kind == Kind::Element);
                // An element may carry everything in its attributes.
                if !has_attributes || has_markup || !text.trim().is_empty() {
                    self.value(&path, name, &text, child.kind);
                }
                if has_attributes {
                    self.attributes(child, &path);
                }
            } else if depth < DEPTH {
                self.look(child, &format!("{path}/"), depth + 1);
            }
        }
    }

    fn attributes(&mut self, element: &Tree, path: &str) {
        for child in &element.children {
            let name = child.name.as_deref().unwrap_or_default();
            if child.kind == Kind::Attribute && is_shown(name) {
                self.value(&format!("{path}/@{name}"), name, &child.text, child.kind);
            }
        }
    }

    /// A group seen once in one record and several times in another is a list.
    fn tidy(&mut self) {
        let lists = self.fields.iter().filter(|f| f.holds != Holds::Value);
        let lists: HashSet<String> = lists.map(|f| f.path.clone()).collect();
        self.fields.retain(|f| {
            let mut above = f.path.match_indices('/').map(|(at, _)| &f.path[..at]);
            !above.any(|path| lists.contains(path))
        });
    }
}

fn count(tree: &Tree) -> usize {
    1 + tree.children.iter().map(count).sum::<usize>()
}

/// Letters, digits and dashes, not used before.
fn unique(name: &str, used: &mut HashSet<String>) -> String {
    let words = humanize(name).to_lowercase();
    let base: String = words
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let base = match base.trim_matches('-') {
        "" => "part",
        base => base,
    };
    let mut id = base.to_owned();
    let mut number = 1;
    while !used.insert(id.clone()) {
        number += 1;
        id = format!("{base}-{number}");
    }
    id
}

/// Which list matters most, and what a file must have.
struct Main {
    records: usize,
    source: String,
    key: Option<String>,
}

struct Drafting<'d> {
    document: &'d Document,
    datasets: Vec<Value>,
    sections: Vec<Value>,
    notes: BTreeMap<String, String>,
    ids: HashSet<String>,
    labels: HashSet<String>,
    expected: Vec<Value>,
    main: Option<Main>,
    nodes: usize,
    partial: bool,
}

impl Drafting<'_> {
    fn is_xml(&self) -> bool {
        self.document.format == Format::Xml
    }

    fn children(&mut self, node: &Node, count: usize) -> Result<Vec<Node>, ReadError> {
        let budget = Duration::from_secs(5);
        let page = self.document.children(node.at, 0, count, budget)?;
        let page = page.undamaged()?;
        self.nodes += page.items.len();
        self.partial |= page.partial;
        Ok(page.items)
    }

    /// Whether an element holds text and not fields of its own.
    fn holds_text(&mut self, node: &Node) -> Result<bool, ReadError> {
        let inner = self.children(node, 20)?;
        let mut elements = inner.iter().filter(|c| c.kind == Kind::Element);
        Ok(elements.all(|c| is_markup(c.name.as_deref())))
    }

    /// Two parts with one name are told apart by where they are.
    fn label(&mut self, name: &str, parent: &str) -> String {
        let label = humanize(name);
        let longer = if self.labels.contains(&label) && !parent.is_empty() {
            format!("{parent}: {}", label.to_lowercase())
        } else {
            label
        };
        self.labels.insert(longer.clone());
        longer
    }

    fn has_room(&mut self) -> bool {
        let room = self.sections.len() < SECTIONS && self.nodes < NODES;
        self.partial |= !room;
        room
    }

    /// A part whose shape fits nothing better.
    fn as_tree(&mut self, path: &str, name: &str, label: &str, why: &str) {
        let id = unique(name, &mut self.ids);
        let at = format!("/sections/{}", self.sections.len());
        self.notes.insert(at, why.to_owned());
        self.sections
            .push(json!({"id": id, "label": label, "source": path, "layout": "tree"}));
    }

    fn simple(&self, path: String, name: &str, node: &Node) -> Value {
        let mut values = Values::default();
        if let Some(text) = &node.preview {
            values.add(text, node.kind);
        }
        let format = if node.shortened {
            Some("markdown")
        } else {
            values.format(id_rank(name).is_some())
        };
        shown(path, name, format)
    }

    /// Fields of one place, then a section for each part inside it.
    fn place(
        &mut self,
        node: &Node,
        path: &str,
        label: &str,
        depth: usize,
    ) -> Result<(), ReadError> {
        if !self.has_room() {
            return Ok(());
        }
        if !is_usable(path) {
            self.partial = true;
            return Ok(());
        }
        let at = self.sections.len();
        let children = self.children(node, CHILDREN)?;
        self.partial |= children.len() == CHILDREN;
        let base = path.trim_end_matches('/');
        let mut fields = Vec::new();
        for (name, value) in &node.attributes {
            if is_shown(name) {
                let mut values = Values::default();
                values.add(value, Kind::Attribute);
                let format = values.format(id_rank(name).is_some());
                fields.push(shown(format!("@{name}"), name, format));
            }
        }
        // Lists and groups, which come after the simple fields.
        let mut parts: Vec<(&Node, String, bool)> = Vec::new();
        let mut seen = HashSet::new();
        let mut times: HashMap<&str, usize> = HashMap::new();
        for name in children.iter().filter_map(|c| c.name.as_deref()) {
            *times.entry(name).or_default() += 1;
        }
        for (i, child) in children.iter().enumerate() {
            let Some(name) = child.name.as_deref() else {
                continue;
            };
            // A key used twice counts once, as its last value.
            let same = |c: &Node| c.name.as_deref() == Some(name);
            let is_hidden = !self.is_xml() && times[name] > 1 && children[i + 1..].iter().any(same);
            if is_hidden || !seen.insert(name) {
                continue;
            }
            let whole = format!("{base}/{}", step(name));
            if !is_usable(&whole) {
                self.partial = true;
                continue;
            }
            match child.kind {
                Kind::Object => parts.push((child, whole, false)),
                Kind::Array => {
                    let items = self.children(child, 20)?;
                    let groups = items.iter().filter(|i| i.kind == Kind::Object).count();
                    if groups > 0 && groups == items.len() {
                        parts.push((child, whole, true));
                    } else if items
                        .iter()
                        .any(|i| matches!(i.kind, Kind::Object | Kind::Array))
                    {
                        parts.push((child, whole, false));
                    } else {
                        fields.push(shown(step(name), name, Some("list")));
                    }
                }
                Kind::Element => {
                    let same = times.get(name).copied().unwrap_or_default();
                    let text = self.holds_text(child)?;
                    if text && same > 1 {
                        fields.push(shown(step(name), name, Some("list")));
                    } else if text {
                        let has_text = child.preview.as_ref().is_some_and(|p| !p.trim().is_empty());
                        if has_text
                            || child.children.is_some_and(|n| n > 0)
                            || child.attributes.is_empty()
                        {
                            fields.push(self.simple(step(name), name, child));
                        }
                        for (attribute, _) in &child.attributes {
                            if is_shown(attribute) {
                                let both = format!("{name} {attribute}");
                                let path = format!("{}/@{attribute}", step(name));
                                fields.push(shown(path, &both, None));
                            }
                        }
                    } else {
                        parts.push((child, whole, same > 1));
                    }
                }
                Kind::Text | Kind::Attribute => {}
                _ => fields.push(self.simple(step(name), name, child)),
            }
        }
        fields.truncate(FIELDS);
        if !fields.is_empty() {
            let name = if path == "/" { "about" } else { label };
            let id = unique(name, &mut self.ids);
            let source = if path.is_empty() { "/" } else { path };
            self.sections.push(json!({
                "id": id, "label": label, "source": source, "layout": "fields", "fields": fields,
            }));
            self.notes
                .insert(format!("/sections/{at}"), "The simple values here.".into());
        }
        for (child, whole, is_list) in parts {
            if !self.has_room() {
                break;
            }
            let name = child.name.as_deref().unwrap_or_default();
            // The parent of a top-level part is the whole file.
            let parent = if depth == 0 { "" } else { label };
            let label = self.label(name, parent);
            if is_list {
                let source = if self.is_xml() {
                    whole
                } else {
                    format!("{whole}/*")
                };
                self.list(&source, name, &label)?;
            } else if child.kind == Kind::Array {
                self.as_tree(&whole, name, &label, "The items here are not all alike.");
            } else if depth + 1 < DEPTH {
                self.place(child, &whole, &label, depth + 1)?;
            } else {
                self.as_tree(
                    &whole,
                    name,
                    &label,
                    "This part is deep, so it is an outline.",
                );
            }
        }
        Ok(())
    }

    /// A list of records becomes a table.
    fn list(&mut self, source: &str, name: &str, label: &str) -> Result<(), ReadError> {
        let mut profile = Profile::default();
        let columns = self.document.table().map(|t| t.columns.clone());
        let Ok(path) = super::FPath::parse(source) else {
            return Ok(());
        };
        let mut nodes = 0;
        let left = NODES.saturating_sub(self.nodes);
        let read = self.document.records(&path, &mut |record| {
            if profile.records == 0 {
                // Every column of a table, also one without a value so far.
                for name in columns.iter().flatten() {
                    profile.field(&step(name), name, Holds::Value);
                }
            }
            profile.records += 1;
            nodes += count(&record);
            profile.look(&record, "", 0);
            if profile.records < RECORDS && nodes < left {
                Flow::Continue
            } else {
                Flow::Stop
            }
        });
        self.nodes += nodes;
        match read {
            Ok(_) => {}
            Err(e) if e.reason == Reason::TooLarge => {
                self.as_tree(
                    source,
                    name,
                    label,
                    "A record here is too large for a table.",
                );
                return Ok(());
            }
            Err(e) => return Err(e),
        }
        profile.tidy();
        self.partial |= profile.fields.len() > FIELDS;
        profile.fields.truncate(FIELDS);
        if profile.fields.is_empty() {
            self.as_tree(
                source,
                name,
                label,
                "The records here have no named fields.",
            );
            return Ok(());
        }
        self.table(source, name, label, &profile, columns.is_some());
        Ok(())
    }

    fn table(&mut self, source: &str, name: &str, label: &str, profile: &Profile, csv: bool) {
        let id = unique(name, &mut self.ids);
        let at = self.datasets.len();
        let key = key_of(profile);
        let mut used = HashSet::new();
        let mut fields = Map::new();
        let mut names = Vec::new();
        for (i, found) in profile.fields.iter().enumerate() {
            let own = unique(&found.name, &mut used);
            fields.insert(own.clone(), field(found, csv));
            if key == Some(i) {
                let why = "The values here are all different, so they name each record.";
                self.notes.insert(format!("/datasets/{at}/key"), why.into());
            }
            names.push(own);
        }
        let columns = columns_of(profile, key);
        let column = |&i: &usize| {
            let found = &profile.fields[i];
            let mut column = Map::new();
            column.insert("field".into(), json!(names[i]));
            if let Some(format) = format_of(found) {
                column.insert("format".into(), json!(format));
            }
            let narrow = found.values.longest <= 12 && found.holds != Holds::List;
            if narrow {
                column.insert("width".into(), json!("narrow"));
            } else if found.values.longest > 60 {
                column.insert("width".into(), json!("wide"));
            }
            Value::Object(column)
        };
        let filters = columns.iter().filter(|i| {
            let values = &profile.fields[**i].values;
            profile.fields[**i].holds == Holds::Value
                && (values.repeats() || values.all(values.booleans))
        });
        let filters: Vec<Value> = filters.map(|i| json!({"field": names[*i]})).collect();
        let detail = profile.fields.iter().map(|f| {
            let format = match f.holds {
                Holds::List => Some("list"),
                _ => format_of(f),
            };
            let path = match f.holds {
                Holds::Groups if !self.is_xml() => format!("{}/*", f.path),
                _ => f.path.clone(),
            };
            shown(path, &label_of(f, profile), format)
        });
        let detail: Vec<Value> = detail.collect();
        let left_out = profile.fields.len() - columns.len();
        let mut dataset = json!({"id": id, "label": label, "source": source});
        if let Some(key) = key {
            dataset["key"] = json!(names[key]);
        }
        dataset["fields"] = Value::Object(fields);
        let mut section = json!({
            "id": format!("{id}-table"), "label": label, "layout": "table", "dataset": id,
            "columns": columns.iter().map(column).collect::<Vec<_>>(),
        });
        self.ids.insert(format!("{id}-table"));
        if !filters.is_empty() {
            section["filters"] = json!(filters);
        }
        section["detail"] = json!({"fields": detail});
        let looked = match profile.records {
            1 => "1 record".to_owned(),
            n => format!("{n} records"),
        };
        let mut why = format!("A table, from {looked} of the sample.");
        if left_out > 0 {
            why.push_str(" Fields that are long or often absent are in the details of a row.");
        }
        self.notes
            .insert(format!("/sections/{}", self.sections.len()), why);

        let base = source.trim_end_matches('/');
        if !csv {
            for found in &profile.fields {
                if found.records * 2 >= profile.records {
                    self.expected.push(json!(format!("{base}/{}", found.path)));
                }
            }
        }
        if self
            .main
            .as_ref()
            .is_none_or(|m| profile.records > m.records)
        {
            self.main = Some(Main {
                records: profile.records,
                source: source.to_owned(),
                key: key.map(|k| profile.fields[k].path.clone()),
            });
        }
        self.datasets.push(dataset);
        self.sections.push(section);
    }
}

/// A field of a section, by its path.
fn shown(path: String, name: &str, format: Option<&str>) -> Value {
    let mut field = Map::new();
    field.insert("path".into(), json!(path));
    field.insert("label".into(), json!(humanize(name)));
    if let Some(format) = format {
        field.insert("format".into(), json!(format));
    }
    Value::Object(field)
}

/// The name of a field, with its group when another field has the same name.
fn label_of(found: &Found, profile: &Profile) -> String {
    let same = profile.fields.iter().filter(|f| f.name == found.name);
    let mut steps = found.path.rsplit('/').skip(1);
    match steps.next() {
        Some(group) if same.count() > 1 => format!("{} {}", group.trim_matches('"'), found.name),
        _ => found.name.clone(),
    }
}

fn format_of(found: &Found) -> Option<&'static str> {
    match found.holds {
        Holds::Groups => Some("count"),
        Holds::List => None,
        Holds::Value => found.values.format(id_rank(&found.name).is_some()),
    }
}

/// Whether a path leads to an attribute. A name such as `@id` in JSON is in
/// quotes.
fn is_attribute(path: &str) -> bool {
    let last = path.rsplit('/').next().unwrap_or_default();
    last.starts_with('@') && !last.ends_with('"')
}

/// How a dataset reads the field.
fn field(found: &Found, csv: bool) -> Value {
    let values = &found.values;
    let mut field = Map::new();
    if csv {
        field.insert("column".into(), json!(found.name));
    } else {
        // In XML the elements repeat. Elsewhere the items are inside a list.
        let inside = found.holds != Holds::Value && !is_attribute(&found.path);
        field.insert("path".into(), json!(found.path));
        if inside {
            field.insert("inside".into(), json!(true));
        }
    }
    field.insert("label".into(), json!(humanize(&found.name)));
    let kind = match found.holds {
        Holds::Groups => Some("count"),
        Holds::List => Some("distinct"),
        Holds::Value => match format_of(found) {
            Some(kind @ ("boolean" | "number" | "date" | "datetime")) => Some(kind),
            _ => None,
        },
    };
    if let Some(kind) = kind {
        field.insert("type".into(), json!(kind));
    }
    if csv && found.holds == Holds::Value && kind.is_none() {
        // A date such as 03/04/2026 can be read two ways. Only when some value
        // settles it is the field a date.
        let order = match (values.month_first > 0, values.day_first > 0) {
            (true, false) => Some("MM/DD/YYYY"),
            (false, true) => Some("DD/MM/YYYY"),
            _ => None,
        };
        if let Some(order) = order.filter(|_| values.all(values.slashed)) {
            field.insert("type".into(), json!("date"));
            field.insert("formats".into(), json!([order]));
        } else if values.all(values.words) {
            field.insert("type".into(), json!("boolean"));
            field.insert("true".into(), json!(["Yes", "Y"]));
            field.insert("false".into(), json!(["No", "N"]));
        }
    }
    Value::Object(field)
}

/// The field that names each record, if one has a different value in each.
fn key_of(profile: &Profile) -> Option<usize> {
    let fields = profile.fields.iter().enumerate();
    fields
        .filter(|(_, f)| {
            f.holds == Holds::Value
                && f.records == profile.records
                && f.values.different.len() == profile.records
        })
        .filter_map(|(i, f)| Some((id_rank(&f.name)?, f.path.matches('/').count(), i)))
        .min()
        .map(|(_, _, i)| i)
}

fn columns_of(profile: &Profile, key: Option<usize>) -> Vec<usize> {
    let least = SHARE * profile.records as f64;
    let fits = |f: &Found| {
        f.records as f64 >= least
            && f.values.longest <= LONG
            && !(f.holds == Holds::Value && f.values.all(f.values.uuids))
    };
    let fields = profile.fields.iter().enumerate();
    let mut chosen: Vec<usize> = fields.filter(|(_, f)| fits(f)).map(|(i, _)| i).collect();
    // The key first, then simple values, then what most records have. The
    // order of the file settles the rest.
    chosen.sort_by_key(|&i| {
        let f = &profile.fields[i];
        let rest = profile.records - f.records.min(profile.records);
        (key != Some(i), f.holds != Holds::Value, rest)
    });
    chosen.truncate(COLUMNS);
    if chosen.is_empty() {
        chosen.push(key.unwrap_or(0));
    }
    chosen
}

/// A table of every column of a CSV file, or of every sheet of a workbook, for
/// one that has no view. `None` when it has no records to put in a table.
pub fn plain_table(document: &Document, id: &str) -> Result<Option<View>, ReadError> {
    if document.format != Format::Csv && !document.is_workbook() {
        return Ok(None);
    }
    let mut value = infer(document, "local/table", "Plain table")?.view;
    let datasets = value["datasets"].as_array_mut();
    let mut datasets: Vec<Value> = datasets.map(std::mem::take).unwrap_or_default();
    for dataset in &mut datasets {
        if document.is_workbook() {
            // The name of the sheet, not reworded.
            let list = dataset["source"].as_str().unwrap_or_default();
            let sheet = list.trim_start_matches('/').trim_end_matches("/*");
            dataset["label"] = json!(name_of(sheet));
        }
        let sections = value["sections"].as_array_mut().into_iter().flatten();
        let Some(section) = sections.into_iter().find(|s| s["dataset"] == dataset["id"]) else {
            continue;
        };
        section["label"] = dataset["label"].clone();
        as_written(dataset, section);
    }
    if datasets.is_empty() {
        return Ok(None);
    }
    value["datasets"] = json!(datasets);
    if let Some(sections) = value["sections"].as_array_mut().filter(|s| s.len() > 1) {
        // A page for each sheet. Sheets without a table share the last one.
        let (mut tables, mut rest): (Vec<_>, Vec<_>) = std::mem::take(sections)
            .into_iter()
            .partition(|s| s["layout"] == "table");
        // A view has at most 20 pages.
        let more = tables.split_off(tables.len().min(19));
        let page = |s: Value| json!({"id": s["dataset"], "label": s["label"], "sections": [s]});
        let mut pages: Vec<Value> = tables.into_iter().map(page).collect();
        if let [only] = rest.as_mut_slice() {
            only["label"] = json!("Other sheets");
        }
        rest.splice(0..0, more);
        if !rest.is_empty() {
            pages.push(json!({"id": "other", "label": "Other sheets", "sections": rest}));
        }
        value["pages"] = json!(pages);
        value.as_object_mut().map(|v| v.remove("sections"));
    }
    let (view, _) = super::parse(&value);
    Ok(view.map(|view| View {
        id: id.to_owned(),
        ..view
    }))
}

/// The name that a step was made from. The opposite of [`step`].
fn name_of(step: &str) -> String {
    let quoted = step.strip_prefix('"').and_then(|s| s.strip_suffix('"'));
    let Some(quoted) = quoted else {
        return step.to_owned();
    };
    let mut name = String::new();
    let mut chars = quoted.chars();
    while let Some(c) = chars.next() {
        name.extend(if c == '\\' { chars.next() } else { Some(c) });
    }
    name
}

/// Every column under its own heading, in the order of the file.
fn as_written(dataset: &mut Value, section: &mut Value) {
    let mut names = Vec::new();
    let fields = dataset["fields"].as_object_mut();
    for (name, field) in fields.into_iter().flatten() {
        // The headings of the file, not reworded.
        let heading = match field["path"].as_str() {
            Some(path) => json!(name_of(path)),
            None => field["column"].clone(),
        };
        field["label"] = heading;
        // And the words of the file: "No" is not shown as "false".
        if field["type"] == "boolean" {
            let kept = ["column", "path", "label"].map(|k| (k.to_owned(), field[k].clone()));
            let kept = kept.into_iter().filter(|(_, value)| !value.is_null());
            *field = Value::Object(Map::from_iter(kept));
        }
        names.push((name.clone(), field["label"].clone()));
    }
    // The details of a row list the same fields in the same order.
    let detail = section.pointer_mut("/detail/fields");
    let detail = detail.and_then(Value::as_array_mut).into_iter().flatten();
    for (field, (_, heading)) in detail.zip(&names) {
        field["label"] = heading.clone();
    }
    let shown = &mut section["columns"];
    let known = shown.as_array().cloned().unwrap_or_default();
    // In the order of the file, also the ones a view would leave to the details.
    let columns = names.into_iter().map(|(name, _)| {
        let found = known.iter().find(|c| c["field"] == name.as_str());
        found.cloned().unwrap_or_else(|| json!({"field": name}))
    });
    *shown = columns.collect();
}

/// Draft a view of this file. `id` and `name` are for the new view.
pub fn infer(document: &Document, id: &str, name: &str) -> Result<Draft, ReadError> {
    let mut drafting = Drafting {
        document,
        datasets: Vec::new(),
        sections: Vec::new(),
        notes: BTreeMap::new(),
        ids: HashSet::new(),
        labels: HashSet::new(),
        expected: Vec::new(),
        main: None,
        nodes: 0,
        partial: false,
    };
    let root = document.root()?;
    let mut rules = Vec::new();
    let mut title = None;
    let formats = match document.format {
        Format::Csv => {
            drafting.list("/rows/*", "rows", "Rows")?;
            let table = document.table();
            let names: Vec<&String> = table.iter().flat_map(|t| &t.columns).take(6).collect();
            rules.push(json!({"csvHeaders": {"includes": names}}));
            json!(["csv"])
        }
        Format::Xml => {
            let whole = root.name.clone().unwrap_or_default();
            let path = format!("/{}", step(&whole));
            let label = humanize(&whole);
            drafting.place(&root, &path, &label, 0)?;
            let local = whole.rsplit(':').next().unwrap_or(&whole);
            rules.push(json!({"rootElement": {"name": local}}));
            json!(["xml"])
        }
        Format::Json | Format::Yaml => {
            let fields = document.root_fields(&Budget::default())?;
            if root.kind == Kind::Array {
                drafting.list("/*", "items", "Items")?;
                if let Some(first) = drafting.expected.first() {
                    rules.push(json!({"exists": first}));
                }
            } else {
                drafting.place(&root, "/", "About this file", 0)?;
            }
            if let Some(declared) = document.declared_schema(&fields)? {
                rules.push(json!({"jsonSchemaId": globset::escape(&declared)}));
            } else {
                // The large parts say more about the kind of file than a title.
                let big = |k: &Kind| matches!(k, Kind::Object | Kind::Array);
                let names = |wanted: bool| {
                    let some = fields.fields.iter().filter(move |f| {
                        root.kind == Kind::Object
                            && !f.name.trim().is_empty()
                            && big(&f.kind) == wanted
                    });
                    some.map(|f| json!({"rootKey": f.name})).take(4)
                };
                rules.extend(names(true));
                if rules.is_empty() {
                    rules.extend(names(false));
                }
            }
            let named = ["title", "name"].iter().find(|n| {
                let mut fields = fields.fields.iter();
                fields.any(|f| f.name == **n && f.kind == Kind::String)
            });
            title = named.map(|n| format!("/{n}"));
            json!(["json", "yaml"])
        }
    };
    if drafting.sections.is_empty() {
        let source = if document.format == Format::Csv {
            "/rows"
        } else {
            "/"
        };
        drafting.as_tree(
            source,
            "content",
            "Content",
            "Nothing better fits this file.",
        );
    }

    let rules_found = !rules.is_empty();
    let mut view = Map::new();
    view.insert("apiVersion".into(), json!(API_VERSION));
    view.insert("kind".into(), json!("ViewSchema"));
    view.insert(
        "metadata".into(),
        json!({"id": id, "name": name, "version": "1.0.0"}),
    );
    view.insert("match".into(), json!({"formats": formats, "all": rules}));
    let mut notes = drafting.notes;
    notes.insert(
        "/match".into(),
        if rules_found {
            "Files with these parts are offered this view."
        } else {
            "Nothing here tells such files apart, so the view is used when someone chooses it."
        }
        .into(),
    );
    if let Some(title) = title {
        view.insert("display".into(), json!({"title": title}));
    }
    let mut required = Vec::new();
    let mut watch = Vec::new();
    if let Some(main) = &drafting.main {
        if document.format != Format::Csv {
            match main.source.strip_suffix("/*") {
                Some("") => {}
                Some(list) => required.push(json!({"path": list, "kind": "array"})),
                None => required.push(json!({"path": main.source})),
            }
        }
        if let Some(key) = main.key.as_ref().filter(|_| document.format != Format::Csv) {
            let whole = format!("{}/{key}", main.source);
            drafting.expected.retain(|e| *e != whole);
            drafting.expected.insert(0, json!(whole));
        }
        watch.push(json!(main.source));
    }
    let datasets: Vec<Value> = drafting
        .datasets
        .into_iter()
        .map(open_lists(document))
        .collect();
    if !datasets.is_empty() {
        view.insert("datasets".into(), json!(datasets));
    }
    view.insert("sections".into(), json!(drafting.sections));
    drafting.expected.truncate(200);
    let mut fit = json!({"required": required, "newFields": {"watch": watch}});
    if document.format != Format::Csv {
        fit["expected"] = json!(drafting.expected);
    }
    view.insert("fit".into(), fit);
    notes.insert(
        "/fit".into(),
        "What a file must have for this view, and where to look for new fields.".into(),
    );
    if drafting.partial {
        notes.insert(
            "/sections".into(),
            "The file has more parts than are listed here. The outline shows them all.".into(),
        );
    }
    Ok(Draft {
        view: Value::Object(view),
        notes,
        partial: drafting.partial,
    })
}

/// Paths of fields that hold a list lead to its items, outside XML.
fn open_lists(document: &Document) -> impl Fn(Value) -> Value {
    let xml = document.format == Format::Xml;
    move |mut dataset| {
        let fields = dataset["fields"].as_object_mut();
        for field in fields.into_iter().flat_map(Map::values_mut) {
            let Some(field) = field.as_object_mut() else {
                continue;
            };
            if field.remove("inside").is_some()
                && !xml
                && let Some(path) = field.get("path").and_then(Value::as_str)
            {
                let items = format!("{path}/*");
                field.insert("path".into(), json!(items));
            }
        }
        dataset
    }
}

/// One field that the records of a list have, for someone to choose from.
#[derive(Debug, serde::Serialize)]
pub struct FieldFound {
    /// Leads to the field from the record.
    pub path: String,
    pub label: String,
    /// What a dataset says to read it.
    pub field: Value,
    /// What a detail list or a fields section says to show it.
    pub shown: Value,
    /// How many of the records looked at have it.
    pub records: usize,
    pub of: usize,
}

/// What the records at a path hold, in the order of the file.
pub fn fields_at(document: &Document, source: &super::FPath) -> Result<Vec<FieldFound>, ReadError> {
    let mut profile = Profile::default();
    let mut nodes = 0;
    document.records(source, &mut |record| {
        profile.records += 1;
        nodes += count(&record);
        profile.look(&record, "", 0);
        if profile.records < RECORDS && nodes < NODES {
            Flow::Continue
        } else {
            Flow::Stop
        }
    })?;
    profile.tidy();
    profile.fields.truncate(FIELDS);
    let csv = document.format == Format::Csv;
    let xml = document.format == Format::Xml;
    let open = open_lists(document);
    let found = profile.fields.iter().map(|f| {
        let label = label_of(f, &profile);
        let mut read = open(json!({"fields": {"it": field(f, csv)}}));
        let mut read = read["fields"]["it"].take();
        read["label"] = json!(humanize(&label));
        let format = match f.holds {
            Holds::List => Some("list"),
            _ => format_of(f),
        };
        let path = match f.holds {
            Holds::Groups if !xml => format!("{}/*", f.path),
            _ => f.path.clone(),
        };
        FieldFound {
            path: f.path.clone(),
            shown: shown(path, &label, format),
            label: humanize(&label),
            field: read,
            records: f.records,
            of: profile.records,
        }
    });
    Ok(found.collect())
}

/// Every section, with those inside others.
fn each_section(sections: &mut Value, change: &mut dyn FnMut(&mut Map<String, Value>)) {
    for section in sections.as_array_mut().into_iter().flatten() {
        if let Some(section) = section.as_object_mut() {
            change(section);
            if let Some(inner) = section.get_mut("sections") {
                each_section(inner, change);
            }
        }
    }
}

/// Add fields that are new in this file to a view: to its lists of records,
/// and to where the details of a record are shown. `names` are the new ones,
/// as `View::fits` gives them. Returns how many were added.
pub fn add_new(
    document: &Document,
    view: &mut Value,
    names: &[String],
) -> Result<usize, ReadError> {
    let mut added = 0;
    let watched = view.pointer("/fit/newFields/watch").cloned();
    let mut new_columns: Vec<(String, Vec<Value>, Vec<Value>)> = Vec::new();
    let datasets = view.get_mut("datasets").and_then(Value::as_array_mut);
    for dataset in datasets.into_iter().flatten() {
        let source = dataset["source"].as_str().unwrap_or_default().to_owned();
        let is_watched = watched
            .as_ref()
            .and_then(Value::as_array)
            .is_none_or(|w| w.iter().any(|w| w.as_str() == Some(&source)));
        let Ok(path) = super::FPath::parse(&source) else {
            continue;
        };
        if !is_watched {
            continue;
        }
        let known = dataset.get("fields").and_then(Value::as_object);
        let mut used: HashSet<String> = known.into_iter().flat_map(Map::keys).cloned().collect();
        let (mut columns, mut details) = (Vec::new(), Vec::new());
        for found in fields_at(document, &path)? {
            let is_new = names.iter().any(|name| {
                found.field["column"].as_str() == Some(name)
                    || [step(name), format!("@{name}")]
                        .iter()
                        .any(|own| found.path == *own || found.path.starts_with(&format!("{own}/")))
            });
            let mut read = dataset["fields"].as_object().into_iter().flatten();
            let is_known = read.any(|(_, field)| {
                let same = |name: &str| {
                    let own = field.get(name).and_then(Value::as_str);
                    own.is_some() && own == found.field[name].as_str()
                };
                same("path") || same("column")
            });
            if !is_new || is_known {
                continue;
            }
            let id = unique(&found.label, &mut used);
            if dataset.get("fields").is_none_or(Value::is_null) {
                dataset["fields"] = json!({});
            }
            dataset["fields"][&id] = found.field;
            columns.push(json!({"field": id}));
            details.push(found.shown);
            added += 1;
        }
        let id = dataset["id"].as_str().unwrap_or_default().to_owned();
        new_columns.push((id, columns, details));
    }
    let mut change = |section: &mut Map<String, Value>| {
        let own = section.get("dataset").and_then(Value::as_str);
        let Some((_, columns, details)) = new_columns.iter().find(|(id, ..)| own == Some(id))
        else {
            return;
        };
        if section.get("layout").and_then(Value::as_str) != Some("table") {
            return;
        }
        // Without a detail list the columns are all that a table shows.
        let detail = section.get_mut("detail").and_then(|d| d.get_mut("fields"));
        if let Some(Value::Array(detail)) = detail {
            detail.extend(details.iter().cloned());
        } else if let Some(Value::Array(shown)) = section.get_mut("columns") {
            shown.extend(columns.iter().cloned());
        }
    };
    if let Some(sections) = view.get_mut("sections") {
        each_section(sections, &mut change);
    }
    let pages = view.get_mut("pages").and_then(Value::as_array_mut);
    for page in pages.into_iter().flatten() {
        if let Some(sections) = page.get_mut("sections") {
            each_section(sections, &mut change);
        }
    }
    Ok(added)
}
