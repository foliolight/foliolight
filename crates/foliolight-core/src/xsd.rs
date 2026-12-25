// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! The informational structure check for XML: how a document compares with a
//! published XML Schema that is already on this computer. It reads the part of
//! XML Schema that the OSCAL schemas are written in: elements, sequences,
//! choices, groups, attributes, extensions, patterns and lists of values.
//! Anything else is skipped and reported as a part that was not checked.
//!
//! The file is read once from start to end, so its size does not matter.

use crate::dates::day_number;
use crate::document::{Document, Format};
use crate::parsers::node::{Flow, Position};
use crate::parsers::xml;
use crate::structure::{Effort, Issue, MAX_ISSUES, Report};
use crate::tree::{self, Tree};
use crate::{Limits, ReadError, Reason};
use quick_xml::XmlVersion;
use quick_xml::events::BytesStart;
use regex::Regex;
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::time::Instant;

/// Longest piece of a file's own value repeated in a message.
const QUOTED: usize = 80;
/// Groups inside groups, and types built on types, beyond this are skipped.
const DEPTH: usize = 32;
/// States one content model may take.
const MOST_STATES: usize = 4096;
/// Names listed when one of several elements is missing.
const LISTED: usize = 6;
/// Parts of a schema that are read. A schema that repeats itself over and over
/// stops here.
const MOST_WORK: usize = 500_000;
/// Tries at finding what is missing before an element.
const TRIES: usize = 2000;
/// XML Schema types whose values are compared.
const COMPARED: [&str; 12] = [
    "string",
    "normalizedString",
    "token",
    "anyURI",
    "base64Binary",
    "date",
    "dateTime",
    "nonNegativeInteger",
    "positiveInteger",
    "integer",
    "boolean",
    "NCName",
];

/// A schema, ready to compare documents with.
#[derive(Debug)]
pub struct Xsd {
    pub namespace: String,
    pub version: Option<String>,
    /// Every element inside has to be in the namespace too.
    qualified: bool,
    /// Elements a file may start with, and their types.
    roots: HashMap<String, TypeRef>,
    complex: Vec<Complex>,
    simple: Vec<Simple>,
    /// Something in the schema uses rules this check does not read.
    partial: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TypeRef {
    Complex(usize),
    Simple(usize),
    /// Holds anything, or is described in a way this check does not read.
    Any,
}

#[derive(Debug, Default)]
struct Complex {
    states: Vec<State>,
    accept: usize,
    children: HashMap<String, TypeRef>,
    attributes: Vec<Attribute>,
    mixed: bool,
    /// The element holds a value, not other elements.
    value: Option<TypeRef>,
    /// Its content is not described, so anything goes.
    open: bool,
}

/// One state of a content model. State 0 is where it starts.
#[derive(Debug, Default)]
struct State {
    free: Vec<usize>,
    on: Vec<(String, usize)>,
}

#[derive(Debug)]
struct Attribute {
    name: String,
    value: TypeRef,
    required: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Spaces {
    Preserve,
    #[default]
    Collapse,
}

#[derive(Debug, Default)]
struct Simple {
    /// The name in the schema, which says what kind of value it is.
    name: String,
    /// One pattern from each step of the chain must match.
    patterns: Vec<Vec<Regex>>,
    values: Vec<String>,
    spaces: Spaces,
    /// The XML Schema type at the end of the chain.
    builtin: String,
}

impl Xsd {
    /// `None` when this is not an XML Schema that can be read.
    pub fn parse(bytes: &[u8], limits: &Limits) -> Option<Self> {
        let root = tree::from_xml(bytes, 0, 1, limits).ok()?;
        if local(root.name.as_deref()?) != "schema" {
            return None;
        }
        let mut reader = Reader {
            named: HashMap::new(),
            groups: HashMap::new(),
            done: HashMap::new(),
            work: 0,
            out: Self {
                namespace: attribute(&root, "targetNamespace").unwrap_or_default(),
                version: attribute(&root, "version"),
                qualified: attribute(&root, "elementFormDefault").is_some_and(|f| f == "qualified"),
                roots: HashMap::new(),
                complex: Vec::new(),
                simple: Vec::new(),
                partial: false,
            },
        };
        for part in elements(&root) {
            let Some(name) = attribute(part, "name") else {
                continue;
            };
            match kind(part) {
                "complexType" | "simpleType" => {
                    reader.named.insert(name, part);
                }
                "group" => {
                    reader.groups.insert(name, part);
                }
                _ => {}
            }
        }
        for part in elements(&root) {
            match kind(part) {
                "element" => {
                    let Some(name) = attribute(part, "name") else {
                        continue;
                    };
                    let found = reader.element_type(part, 0);
                    reader.out.roots.insert(name, found);
                }
                "annotation" | "complexType" | "simpleType" | "group" => {}
                _ => reader.out.partial = true,
            }
        }
        (!reader.out.roots.is_empty()).then_some(reader.out)
    }

    /// Whether a file that starts with this element is what the schema is for.
    pub fn describes(&self, document: &Document) -> Result<bool, ReadError> {
        if document.format != Format::Xml {
            return Ok(false);
        }
        let root = document.root()?;
        let Some(name) = root.name.as_deref() else {
            return Ok(false);
        };
        if !self.roots.contains_key(local(name)) {
            return Ok(false);
        }
        let declares = match name.split_once(':') {
            Some((prefix, _)) => format!("xmlns:{prefix}"),
            None => "xmlns".to_owned(),
        };
        let space = root.attributes.iter().find(|a| a.0 == declares);
        Ok(space.map_or("", |a| a.1.as_str()) == self.namespace)
    }

    pub fn check(&self, document: &Document, effort: Effort) -> Result<Report, ReadError> {
        let mut walk = Walk {
            schema: self,
            open: Vec::new(),
            spaces: Vec::new(),
            report: Report {
                incomplete_schema: self.partial,
                ..Report::default()
            },
            deadline: Instant::now() + effort.time,
            seen: 0,
        };
        xml::walk(document.reader(), 0, 1, false, document.limits(), &mut walk)?;
        let mut report = walk.report;
        report.issues.sort_by_key(|i| i.line);
        Ok(report)
    }
}

/// An XML Schema pattern written for the regex library: its spaces are the
/// four of XML, its `.` stops at both line ends, and `^` and `$` are letters.
fn as_rust(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len());
    let mut classes = 0usize;
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('s') => out.push_str("[ \\t\\r\\n]"),
                Some('S') => out.push_str("[^ \\t\\r\\n]"),
                Some(next) => {
                    out.push('\\');
                    out.push(next);
                }
                None => out.push('\\'),
            },
            '[' => {
                classes += 1;
                out.push(c);
            }
            ']' => {
                classes = classes.saturating_sub(1);
                out.push(c);
            }
            '.' if classes == 0 => out.push_str("[^\\n\\r]"),
            '^' | '$' if classes == 0 => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Four letters for every three bytes, with nothing left over.
fn is_base64(value: &str) -> bool {
    let letters: Vec<u8> = value.bytes().filter(|b| *b != b' ').collect();
    let padding = letters.iter().rev().take_while(|b| **b == b'=').count();
    let data = &letters[..letters.len() - padding];
    let last = data.last().copied().unwrap_or_default();
    letters.len().is_multiple_of(4)
        && data
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
        && match padding {
            0 => true,
            // The bits that the padding leaves unused are zero.
            1 => b"AEIMQUYcgkosw048".contains(&last),
            2 => b"AQgw".contains(&last),
            _ => false,
        }
}

fn is_uri(value: &str) -> bool {
    let bytes = value.as_bytes();
    let escaped = |i: usize| {
        let pair = bytes.get(i + 1..i + 3);
        pair.is_some_and(|p| p.iter().all(u8::is_ascii_hexdigit))
    };
    bytes.iter().filter(|b| **b == b'#').count() <= 1
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| *b != b'%' || escaped(i))
}

/// A real day, with a real time when `timed`, and a real zone when there is one.
fn is_date(value: &str, timed: bool) -> bool {
    let number = |t: &str, width: usize| {
        let digits = t.len() == width && t.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| t.parse::<u32>().ok()).flatten()
    };
    let (value, zone) = match value.strip_suffix('Z') {
        Some(rest) => (rest, None),
        None => match value
            .len()
            .checked_sub(6)
            .and_then(|at| value.split_at_checked(at))
        {
            Some((rest, zone)) if zone.starts_with(['+', '-']) && zone.contains(':') => {
                (rest, Some(&zone[1..]))
            }
            _ => (value, None),
        },
    };
    if zone.is_some_and(|z| {
        let parts = z.split_once(':');
        let parts = parts.and_then(|(h, m)| Some((number(h, 2)?, number(m, 2)?)));
        !parts.is_some_and(|(h, m)| h < 14 && m < 60 || (h, m) == (14, 0))
    }) {
        return false;
    }
    let (day, time) = match value.split_once('T') {
        Some((day, time)) if timed => (day, Some(time)),
        None if !timed => (value, None),
        _ => return false,
    };
    let mut parts = day.strip_prefix('-').unwrap_or(day).split('-');
    let (year, month, date) = (parts.next(), parts.next(), parts.next());
    let year = year.filter(|y| y.len() >= 4 && y.bytes().all(|b| b.is_ascii_digit()));
    let real = || {
        let year = year?.parse().ok()?;
        day_number(year, number(month?, 2)?, number(date?, 2)?)
    };
    if parts.next().is_some() || real().is_none() {
        return false;
    }
    time.is_none_or(|time| {
        let (whole, fraction) = time
            .split_once('.')
            .map_or((time, None), |p| (p.0, Some(p.1)));
        let mut parts = whole.split(':').map(|p| number(p, 2));
        let clock = (parts.next(), parts.next(), parts.next(), parts.next());
        let fraction_fits =
            fraction.is_none_or(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()));
        fraction_fits
            && matches!(clock, (Some(Some(h)), Some(Some(m)), Some(Some(s)), None)
                if h < 24 && m < 60 && s < 60 || (h, m, s) == (24, 0, 0))
    })
}

fn local(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |n| n.1)
}

fn kind(tree: &Tree) -> &str {
    tree.name.as_deref().map(local).unwrap_or_default()
}

fn elements(tree: &Tree) -> impl Iterator<Item = &Tree> {
    let inside = tree.children.iter();
    inside.filter(|t| t.kind == crate::parsers::node::Kind::Element)
}

fn attribute(tree: &Tree, name: &str) -> Option<String> {
    let mut all = tree.children.iter();
    let found = all.find(|t| {
        t.kind == crate::parsers::node::Kind::Attribute && t.name.as_deref() == Some(name)
    });
    found.map(|t| t.text.clone())
}

struct Reader<'t> {
    named: HashMap<String, &'t Tree>,
    groups: HashMap<String, &'t Tree>,
    /// Named types already read, or being read.
    done: HashMap<String, TypeRef>,
    work: usize,
    out: Xsd,
}

/// A content model being built.
struct Model {
    states: Vec<State>,
    children: HashMap<String, TypeRef>,
    full: bool,
}

impl Model {
    fn new() -> Self {
        Self {
            states: vec![State::default()],
            children: HashMap::new(),
            full: false,
        }
    }

    fn state(&mut self) -> usize {
        if self.states.len() >= MOST_STATES {
            self.full = true;
            return 0;
        }
        self.states.push(State::default());
        self.states.len() - 1
    }

    fn free(&mut self, from: usize, to: usize) {
        self.states[from].free.push(to);
    }
}

impl<'t> Reader<'t> {
    fn unread(&mut self) -> TypeRef {
        self.out.partial = true;
        TypeRef::Any
    }

    fn element_type(&mut self, element: &'t Tree, depth: usize) -> TypeRef {
        if let Some(name) = attribute(element, "type") {
            return self.named_type(&name, depth);
        }
        let inline = elements(element).find(|c| matches!(kind(c), "complexType" | "simpleType"));
        match inline {
            Some(part) if kind(part) == "complexType" => {
                let slot = self.reserve();
                self.complex_type(part, slot, depth + 1);
                TypeRef::Complex(slot)
            }
            Some(part) => self.simple_type(part, "", depth + 1),
            None => TypeRef::Any,
        }
    }

    fn reserve(&mut self) -> usize {
        self.out.complex.push(Complex::default());
        self.out.complex.len() - 1
    }

    fn named_type(&mut self, name: &str, depth: usize) -> TypeRef {
        if let Some(&found) = self.done.get(name) {
            return found;
        }
        if depth > DEPTH * 4 {
            return self.unread();
        }
        if let Some(builtin) = name.strip_prefix("xs:") {
            self.out.partial |= !COMPARED.contains(&builtin);
            self.out.simple.push(Simple {
                name: builtin.to_owned(),
                spaces: if builtin == "string" {
                    Spaces::Preserve
                } else {
                    Spaces::Collapse
                },
                builtin: builtin.to_owned(),
                ..Simple::default()
            });
            let found = TypeRef::Simple(self.out.simple.len() - 1);
            self.done.insert(name.to_owned(), found);
            return found;
        }
        let Some(&part) = self.named.get(local(name)) else {
            return self.unread();
        };
        if kind(part) == "complexType" {
            // Known before it is read, so that it may hold itself.
            let slot = self.reserve();
            self.done.insert(name.to_owned(), TypeRef::Complex(slot));
            self.complex_type(part, slot, depth + 1);
            TypeRef::Complex(slot)
        } else {
            self.done.insert(name.to_owned(), TypeRef::Any);
            let found = self.simple_type(part, local(name), depth + 1);
            self.done.insert(name.to_owned(), found);
            found
        }
    }

    fn simple_type(&mut self, part: &'t Tree, name: &str, depth: usize) -> TypeRef {
        let Some(restriction) = elements(part).find(|c| kind(c) == "restriction") else {
            return self.unread();
        };
        let base = match attribute(restriction, "base") {
            Some(base) if depth <= DEPTH => self.named_type(&base, depth + 1),
            _ => return self.unread(),
        };
        let TypeRef::Simple(base) = base else {
            return self.unread();
        };
        let base = &self.out.simple[base];
        let mut made = Simple {
            name: if name.is_empty() {
                base.name.clone()
            } else {
                name.to_owned()
            },
            patterns: base.patterns.clone(),
            values: base.values.clone(),
            spaces: base.spaces,
            builtin: base.builtin.clone(),
        };
        let mut patterns = Vec::new();
        let mut values = Vec::new();
        for facet in elements(restriction) {
            let value = attribute(facet, "value").unwrap_or_default();
            match kind(facet) {
                "pattern" => match Regex::new(&format!("^(?:{})$", as_rust(&value))) {
                    Ok(pattern) => patterns.push(pattern),
                    Err(_) => self.out.partial = true,
                },
                "enumeration" => values.push(value),
                "whiteSpace" if value == "preserve" => made.spaces = Spaces::Preserve,
                "whiteSpace" => made.spaces = Spaces::Collapse,
                "annotation" => {}
                _ => self.out.partial = true,
            }
        }
        if !patterns.is_empty() {
            made.patterns.push(patterns);
        }
        if !values.is_empty() {
            made.values = values;
        }
        self.out.simple.push(made);
        TypeRef::Simple(self.out.simple.len() - 1)
    }

    fn complex_type(&mut self, part: &'t Tree, slot: usize, depth: usize) {
        let mut made = Complex {
            mixed: attribute(part, "mixed").is_some_and(|m| m == "true"),
            ..Complex::default()
        };
        let mut model = Model::new();
        let mut end = 0;
        if depth > DEPTH * 4 || self.work > MOST_WORK {
            made.open = true;
            self.out.partial = true;
        } else {
            self.content(part, &mut made, &mut model, &mut end, depth);
        }
        if model.full {
            made.open = true;
            self.out.partial = true;
        }
        made.states = model.states;
        made.children = model.children;
        made.accept = end;
        self.out.complex[slot] = made;
    }

    /// Add what `part` says about a type: its particles one after another, and
    /// its attributes.
    fn content(
        &mut self,
        part: &'t Tree,
        made: &mut Complex,
        model: &mut Model,
        end: &mut usize,
        depth: usize,
    ) {
        for child in elements(part) {
            self.work += 1;
            if self.work > MOST_WORK {
                made.open = true;
                self.out.partial = true;
                return;
            }
            match kind(child) {
                "annotation" => {}
                "sequence" | "choice" | "group" => *end = self.particle(child, model, *end, depth),
                "attribute" => self.attribute(child, made, depth),
                "complexContent" | "simpleContent" => {
                    let simple = kind(child) == "simpleContent";
                    let Some(extension) = elements(child).find(|c| kind(c) == "extension") else {
                        made.open = true;
                        self.out.partial = true;
                        continue;
                    };
                    let base = attribute(extension, "base").unwrap_or_default();
                    made.mixed |= attribute(child, "mixed").is_some_and(|m| m == "true");
                    match self.named.get(local(&base)).copied() {
                        Some(found) if kind(found) == "complexType" && depth <= DEPTH => {
                            made.mixed |= attribute(found, "mixed").is_some_and(|m| m == "true");
                            self.content(found, made, model, end, depth + 1);
                        }
                        _ if simple => made.value = Some(self.named_type(&base, depth + 1)),
                        _ => {
                            made.open = true;
                            self.out.partial = true;
                        }
                    }
                    self.content(extension, made, model, end, depth + 1);
                }
                _ => {
                    made.open = true;
                    self.out.partial = true;
                }
            }
        }
    }

    fn attribute(&mut self, part: &'t Tree, made: &mut Complex, depth: usize) {
        let Some(name) = attribute(part, "name") else {
            self.out.partial = true;
            return;
        };
        let value = self.element_type(part, depth);
        let required = attribute(part, "use").is_some_and(|u| u == "required");
        made.attributes.push(Attribute {
            name,
            value,
            required,
        });
    }

    /// Add one particle after `from`. Returns the state it ends in.
    fn particle(&mut self, part: &'t Tree, model: &mut Model, from: usize, depth: usize) -> usize {
        let at_least = attribute(part, "minOccurs").map_or(1, |n| u64::from(n != "0"));
        let many = attribute(part, "maxOccurs").is_some_and(|n| n != "1" && n != "0");
        // A count this check does not keep, such as 2 to 5.
        let counted = ["minOccurs", "maxOccurs"].iter().any(|which| {
            let count = attribute(part, which);
            count.is_some_and(|n| !matches!(n.as_str(), "0" | "1" | "unbounded"))
        });
        self.out.partial |= counted;
        if attribute(part, "maxOccurs").is_some_and(|n| n == "0") {
            return from;
        }
        self.work += 1;
        if self.work > MOST_WORK {
            model.full = true;
            return from;
        }
        let start = model.state();
        let end = model.state();
        model.free(from, start);
        match kind(part) {
            "element" => {
                let Some(name) = attribute(part, "name") else {
                    self.out.partial = true;
                    return from;
                };
                let found = self.element_type(part, depth);
                model.children.insert(name.clone(), found);
                model.states[start].on.push((name, end));
            }
            "sequence" => {
                let mut at = start;
                for child in elements(part).filter(|c| kind(c) != "annotation") {
                    at = self.particle(child, model, at, depth);
                }
                model.free(at, end);
            }
            "choice" => {
                for child in elements(part).filter(|c| kind(c) != "annotation") {
                    let last = self.particle(child, model, start, depth);
                    model.free(last, end);
                }
            }
            "group" => {
                let name = attribute(part, "ref").unwrap_or_default();
                match self.groups.get(local(&name)).copied() {
                    Some(group) if depth <= DEPTH && !model.full => {
                        let mut at = start;
                        for child in elements(group).filter(|c| kind(c) != "annotation") {
                            at = self.particle(child, model, at, depth + 1);
                        }
                        model.free(at, end);
                    }
                    _ => {
                        model.full = true;
                        model.free(start, end);
                    }
                }
            }
            _ => {
                self.out.partial = true;
                model.free(start, end);
            }
        }
        // A way round, so that what comes before cannot repeat what follows.
        let after = model.state();
        model.free(end, after);
        if at_least == 0 {
            model.free(from, after);
        }
        if many {
            model.free(end, start);
        }
        after
    }
}

impl Complex {
    /// The states reached without reading an element.
    fn closure(&self, from: impl IntoIterator<Item = usize>) -> BTreeSet<usize> {
        let mut found = BTreeSet::new();
        let mut next: Vec<usize> = from.into_iter().collect();
        while let Some(state) = next.pop() {
            if found.insert(state) {
                next.extend(&self.states[state].free);
            }
        }
        found
    }

    fn read(&self, at: &BTreeSet<usize>, name: &str) -> BTreeSet<usize> {
        let edges = at.iter().flat_map(|&s| &self.states[s].on);
        self.closure(edges.filter(|e| e.0 == name).map(|e| e.1))
    }

    /// The names that could come next.
    fn expected(&self, at: &BTreeSet<usize>) -> Vec<&str> {
        let edges = at.iter().flat_map(|&s| &self.states[s].on);
        let mut names: Vec<&str> = edges.map(|e| e.0.as_str()).collect();
        let mut seen = BTreeSet::new();
        names.retain(|n| seen.insert(*n));
        names
    }

    /// The elements that would have to be added before the model can read
    /// `name`, or can end when `name` is `None`. Each step lists the names
    /// that would do. Also returns the states reached once they are added.
    fn needed(
        &self,
        at: &BTreeSet<usize>,
        name: Option<&str>,
    ) -> Option<(Vec<Vec<&str>>, BTreeSet<usize>)> {
        let (path, end) = self.shortest(at, name)?;
        let mut steps = Vec::new();
        let mut states = at.clone();
        for (i, taken) in path.iter().enumerate() {
            let left = path.len() - i - 1;
            let mut names = self.expected(&states);
            names.retain(|n| {
                let after = self.shortest(&self.read(&states, n), name);
                Some(*n) != name && after.is_some_and(|a| a.0.len() == left)
            });
            steps.push(names);
            states = self.read(&states, taken);
        }
        Some((steps, end))
    }

    /// The fewest elements that have to be added. Returns their names and the
    /// states reached once they are.
    fn shortest(
        &self,
        at: &BTreeSet<usize>,
        name: Option<&str>,
    ) -> Option<(Vec<&str>, BTreeSet<usize>)> {
        let ready = |states: &BTreeSet<usize>| match name {
            Some(name) => !self.read(states, name).is_empty(),
            None => states.contains(&self.accept),
        };
        let mut queue = VecDeque::from([(at.clone(), Vec::new())]);
        let mut seen: BTreeSet<BTreeSet<usize>> = BTreeSet::from([at.clone()]);
        let mut tries = 0;
        while let Some((states, added)) = queue.pop_front() {
            if ready(&states) {
                return Some((added, states));
            }
            for next in self.expected(&states) {
                tries += 1;
                if tries > TRIES {
                    return None;
                }
                let reached = self.read(&states, next);
                if seen.len() < 256 && seen.insert(reached.clone()) {
                    let mut added = added.clone();
                    added.push(next);
                    queue.push_back((reached, added));
                }
            }
        }
        None
    }
}

/// An element being read.
struct Frame {
    name: String,
    ty: TypeRef,
    at: BTreeSet<usize>,
    address: String,
    line: u64,
    /// Elements and runs of text inside it so far.
    inside: u64,
    text: String,
    /// It holds text it should not, and that has been said.
    stray: bool,
    /// How many namespaces were declared before this element.
    declared: usize,
}

struct Walk<'s> {
    schema: &'s Xsd,
    open: Vec<Frame>,
    /// Prefixes and the namespaces they stand for, innermost last.
    spaces: Vec<(String, String)>,
    report: Report,
    deadline: Instant,
    seen: u32,
}

fn quoted(value: &str) -> String {
    let mut cut: String = value.chars().take(QUOTED).collect();
    if cut.len() < value.len() {
        cut.push('\u{2026}');
    }
    format!("\"{cut}\"")
}

/// What a value of this type has to look like, when there are words for it.
fn looks(simple: &Simple) -> Option<&'static str> {
    let name = simple.name.as_str();
    Some(match () {
        () if name.starts_with("DateTime") => "a date and time, such as 2026-01-31T09:00:00Z",
        () if name.starts_with("Date") => "a date, such as 2026-01-31",
        () if name.starts_with("UUID") => "a UUID",
        () if name.starts_with("URI") => "a web or document address",
        () if name.starts_with("Email") => "an email address",
        () if simple.builtin == "nonNegativeInteger" => "a whole number, 0 or more",
        () if simple.builtin == "positiveInteger" => "a whole number, 1 or more",
        () => return None,
    })
}

impl Simple {
    /// Why `raw` is not a value of this type.
    fn problem(&self, raw: &str) -> Option<String> {
        let collapsed;
        let value = if self.spaces == Spaces::Collapse {
            let parts = raw.split([' ', '\t', '\r', '\n']);
            let parts: Vec<&str> = parts.filter(|p| !p.is_empty()).collect();
            collapsed = parts.join(" ");
            &collapsed
        } else {
            raw
        };
        if !self.values.is_empty() {
            if self.values.iter().any(|v| v == value) {
                return None;
            }
            let allowed = self.values.join(", ");
            return Some(format!(
                "should be one of: {allowed}. Found: {}.",
                quoted(value)
            ));
        }
        let number = || value.strip_prefix('+').unwrap_or(value);
        let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
        let zero = || {
            let rest = value.strip_prefix('-').unwrap_or_default();
            !rest.is_empty() && rest.bytes().all(|b| b == b'0')
        };
        let fits = match self.builtin.as_str() {
            "base64Binary" => is_base64(value),
            "anyURI" => is_uri(value),
            "date" => is_date(value, false),
            "dateTime" => is_date(value, true),
            "nonNegativeInteger" => digits(number()) || zero(),
            "positiveInteger" => digits(number()) && number().bytes().any(|b| b != b'0'),
            "integer" => digits(value.strip_prefix('-').unwrap_or_else(number)),
            "boolean" => matches!(value, "true" | "false" | "1" | "0"),
            "NCName" => {
                value
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_alphabetic() || c == '_')
                    && value
                        .chars()
                        .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))
            }
            _ => true,
        };
        let matches = self
            .patterns
            .iter()
            .all(|step| step.iter().any(|p| p.is_match(value)));
        if fits && matches {
            return None;
        }
        if value.is_empty() {
            return Some("should not be empty.".to_owned());
        }
        Some(match looks(self) {
            Some(wanted) => format!("should be {wanted}. Found: {}.", quoted(value)),
            None => format!(
                "is not written the way the format describes. Found: {}.",
                quoted(value)
            ),
        })
    }
}

impl Walk<'_> {
    fn issue(&mut self, address: String, line: u64, message: String) {
        if self.report.issues.len() == MAX_ISSUES {
            self.report.more = true;
            return;
        }
        self.report.issues.push(Issue {
            address,
            line,
            message,
        });
    }

    fn missing(&mut self, parent: &str, address: &str, line: u64, names: &[&str]) {
        let message = match names {
            [one] => format!("The required element \"{one}\" is missing from \"{parent}\"."),
            _ => {
                let mut listed: Vec<String> = names
                    .iter()
                    .take(LISTED)
                    .map(|n| format!("\"{n}\""))
                    .collect();
                if names.len() > LISTED {
                    listed.push("others".to_owned());
                }
                let listed = listed.join(", ");
                format!("\"{parent}\" needs one of these elements: {listed}.")
            }
        };
        self.issue(address.to_owned(), line, message);
    }

    /// Put an element in its place in the parent, and give its type.
    fn place(&mut self, name: &str, space: &str, address: &str, line: u64) -> TypeRef {
        let schema = self.schema;
        let Some(parent) = self.open.last_mut() else {
            let found = schema.roots.get(name).copied();
            return found
                .filter(|_| space == schema.namespace)
                .unwrap_or_else(|| {
                    let message = format!(
                        "The first element, {}, is not the one this structure starts with.",
                        quoted(name)
                    );
                    self.issue(address.to_owned(), line, message);
                    TypeRef::Any
                });
        };
        let TypeRef::Complex(index) = parent.ty else {
            if let TypeRef::Simple(_) = parent.ty
                && !parent.stray
            {
                parent.stray = true;
                let message = format!("\"{}\" should hold a value, not elements.", parent.name);
                self.issue(address.to_owned(), line, message);
            }
            return TypeRef::Any;
        };
        let ty = &schema.complex[index];
        if ty.open {
            return TypeRef::Any;
        }
        if schema.qualified && space != schema.namespace && ty.children.contains_key(name) {
            let message = format!(
                "{} is in another namespace than the one this structure uses.",
                quoted(name)
            );
            self.issue(address.to_owned(), line, message);
            return TypeRef::Any;
        }
        let Some(&found) = ty.children.get(name) else {
            let message = format!("{} is not part of \"{}\".", quoted(name), parent.name);
            self.issue(address.to_owned(), line, message);
            return TypeRef::Any;
        };
        let next = ty.read(&parent.at, name);
        if !next.is_empty() {
            parent.at = next;
            return found;
        }
        let (holder, holder_address, holder_line) =
            (parent.name.clone(), parent.address.clone(), parent.line);
        match ty.needed(&parent.at, Some(name)) {
            Some((steps, states)) => {
                parent.at = ty.read(&states, name);
                for names in steps {
                    self.missing(&holder, &holder_address, holder_line, &names);
                }
            }
            None => {
                let message = format!(
                    "{} is out of order, or appears more often than \"{holder}\" allows.",
                    quoted(name)
                );
                self.issue(address.to_owned(), line, message);
            }
        }
        found
    }

    fn attributes(
        &mut self,
        tag: &BytesStart<'_>,
        ty: TypeRef,
        name: &str,
        address: &str,
        line: u64,
    ) -> Result<(), ReadError> {
        let schema = self.schema;
        let declared: &[Attribute] = match ty {
            TypeRef::Complex(index) if !schema.complex[index].open => {
                &schema.complex[index].attributes
            }
            TypeRef::Simple(_) => &[],
            _ => return Ok(()),
        };
        let mut given = BTreeSet::new();
        for attribute in tag.attributes().flatten() {
            let key = attribute.key.as_ref().to_string();
            // About XML itself, not about the content.
            if key == "xmlns"
                || key.starts_with("xmlns:")
                || key == "xsi:schemaLocation"
                || key == "xsi:noNamespaceSchemaLocation"
            {
                continue;
            }
            let value = attribute
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(|_| ReadError {
                    reason: Reason::Entity,
                    offset: 0,
                    line,
                    detail: "an attribute uses a custom XML entity, which is blocked for safety"
                        .into(),
                })?;
            match declared.iter().find(|a| a.name == key) {
                Some(known) => {
                    if let TypeRef::Simple(index) = known.value
                        && let Some(problem) = schema.simple[index].problem(&value)
                    {
                        let message = format!("\"{key}\" of \"{name}\" {problem}");
                        self.issue(address.to_owned(), line, message);
                    }
                }
                None => {
                    let message = format!(
                        "The attribute {} is not part of {}.",
                        quoted(&key),
                        quoted(name)
                    );
                    self.issue(address.to_owned(), line, message);
                }
            }
            given.insert(key);
        }
        for wanted in declared
            .iter()
            .filter(|a| a.required && !given.contains(&a.name))
        {
            let message = format!(
                "The required attribute \"{}\" is missing from \"{name}\".",
                wanted.name
            );
            self.issue(address.to_owned(), line, message);
        }
        Ok(())
    }

    fn stop(&mut self) -> Flow {
        if self.report.more {
            return Flow::Stop;
        }
        self.seen = self.seen.wrapping_add(1);
        if self.seen.is_multiple_of(1024) && Instant::now() >= self.deadline {
            self.report.sampled = true;
            return Flow::Stop;
        }
        Flow::Continue
    }
}

impl xml::Sink for Walk<'_> {
    const WANTS_TEXT: bool = true;
    // They are part of a value.
    const KEEPS_SPACES: bool = true;

    fn enter(&mut self, tag: &BytesStart<'_>, at: Position) -> Result<Flow, ReadError> {
        let full = tag.name().as_ref().to_string();
        // The same addresses as the document tree uses.
        let address = match self.open.last_mut() {
            Some(parent) => {
                let index = parent.inside;
                parent.inside += 1;
                format!("{}/{full}[{index}]", parent.address)
            }
            None => format!("/{full}[0]"),
        };
        let name = local(&full).to_owned();
        let declared = self.spaces.len();
        for attribute in tag.attributes().flatten() {
            let key = attribute.key.as_ref().to_string();
            let prefix = match key.strip_prefix("xmlns") {
                Some("") => "",
                Some(rest) => match rest.strip_prefix(':') {
                    Some(prefix) => prefix,
                    None => continue,
                },
                None => continue,
            };
            let space = attribute.normalized_value(XmlVersion::Implicit1_0);
            let space = space.map(std::borrow::Cow::into_owned).unwrap_or_default();
            self.spaces.push((prefix.to_owned(), space));
        }
        let prefix = full.rsplit_once(':').map_or("", |p| p.0);
        let space = self.spaces.iter().rev().find(|s| s.0 == prefix);
        let space = space.map_or_else(String::new, |s| s.1.clone());
        let ty = self.place(&name, &space, &address, at.line);
        self.attributes(tag, ty, &name, &address, at.line)?;
        let states = match ty {
            TypeRef::Complex(index) => self.schema.complex[index].closure([0]),
            _ => BTreeSet::new(),
        };
        self.open.push(Frame {
            name,
            ty,
            at: states,
            address,
            line: at.line,
            inside: 0,
            text: String::new(),
            stray: false,
            declared,
        });
        Ok(self.stop())
    }

    fn leave(&mut self, _depth: usize, _end: u64) -> Flow {
        let Some(frame) = self.open.pop() else {
            return Flow::Stop;
        };
        self.spaces.truncate(frame.declared);
        let schema = self.schema;
        let mut value = None;
        match frame.ty {
            TypeRef::Simple(index) if !frame.stray => value = Some(index),
            TypeRef::Complex(index) => {
                let ty = &schema.complex[index];
                if let Some(TypeRef::Simple(index)) = ty.value {
                    value = Some(index);
                } else if !ty.open && !frame.at.contains(&ty.accept) {
                    match ty.needed(&frame.at, None) {
                        Some((steps, _)) => {
                            for names in steps {
                                self.missing(&frame.name, &frame.address, frame.line, &names);
                            }
                        }
                        // Too many ways to try. Say that much.
                        None => {
                            let message =
                                format!("\"{}\" ends before the elements it requires.", frame.name);
                            self.issue(frame.address.clone(), frame.line, message);
                        }
                    }
                }
            }
            _ => {}
        }
        if let Some(index) = value
            && let Some(problem) = schema.simple[index].problem(&frame.text)
        {
            let message = format!("\"{}\" {problem}", frame.name);
            self.issue(frame.address, frame.line, message);
        }
        self.stop()
    }

    fn text(&mut self, at: Position, _end: u64, content: String) -> Flow {
        let schema = self.schema;
        let Some(frame) = self.open.last_mut() else {
            return Flow::Continue;
        };
        let index = frame.inside;
        // The document tree does not count text of only spaces.
        frame.inside += u64::from(!content.trim().is_empty());
        match frame.ty {
            TypeRef::Simple(_) => frame.text.push_str(&content),
            TypeRef::Complex(ty) => {
                let ty = &schema.complex[ty];
                if ty.value.is_some() {
                    frame.text.push_str(&content);
                } else if !ty.mixed && !ty.open && !frame.stray && !content.trim().is_empty() {
                    frame.stray = true;
                    let address = format!("{}/#text[{index}]", frame.address);
                    let message = format!(
                        "\"{}\" should hold elements, not text of its own.",
                        frame.name
                    );
                    self.issue(address, at.line, message);
                }
            }
            TypeRef::Any => {}
        }
        self.stop()
    }

    fn tick(&mut self, _bytes_read: u64) -> Flow {
        if Instant::now() >= self.deadline {
            self.report.sampled = true;
            return Flow::Stop;
        }
        Flow::Continue
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::document::from_text;

    const SCHEMA: &str = r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"
        xmlns="urn:test" targetNamespace="urn:test" version="2.0">
      <xs:element name="list" type="list"/>
      <xs:complexType name="list">
        <xs:annotation><xs:documentation><b>A list.</b></xs:documentation></xs:annotation>
        <xs:sequence>
          <xs:element name="title" type="Word"/>
          <xs:element name="item" type="item" minOccurs="0" maxOccurs="unbounded"/>
          <xs:group ref="end" minOccurs="0"/>
        </xs:sequence>
        <xs:attribute name="id" type="Code" use="required"/>
      </xs:complexType>
      <xs:complexType name="item">
        <xs:complexContent><xs:extension base="named">
          <xs:choice>
            <xs:element name="open" type="xs:nonNegativeInteger"/>
            <xs:element name="done" type="State"/>
          </xs:choice>
        </xs:extension></xs:complexContent>
      </xs:complexType>
      <xs:complexType name="named">
        <xs:sequence><xs:element name="name" type="xs:string"/></xs:sequence>
      </xs:complexType>
      <xs:complexType name="prose" mixed="true">
        <xs:choice minOccurs="0" maxOccurs="unbounded">
          <xs:element name="b" type="xs:string"/>
        </xs:choice>
      </xs:complexType>
      <xs:group name="end"><xs:sequence><xs:element name="note" type="prose"/></xs:sequence></xs:group>
      <xs:simpleType name="Word">
        <xs:restriction base="xs:token"><xs:pattern value="\p{L}+"/></xs:restriction>
      </xs:simpleType>
      <xs:simpleType name="Code">
        <xs:restriction base="Word"><xs:pattern value="[A-Z]+"/></xs:restriction>
      </xs:simpleType>
      <xs:simpleType name="State">
        <xs:restriction base="xs:string">
          <xs:enumeration value="yes"/><xs:enumeration value="no"/>
        </xs:restriction>
      </xs:simpleType>
    </xs:schema>"#;

    fn schema() -> Xsd {
        Xsd::parse(SCHEMA.as_bytes(), &Limits::default()).unwrap()
    }

    fn check(schema: &Xsd, text: &str) -> Vec<(String, String)> {
        let document = from_text(text, Format::Xml, &Limits::default()).unwrap();
        let report = schema.check(&document, Effort::FULL).unwrap();
        let found = report.issues.into_iter();
        found.map(|i| (i.address, i.message)).collect()
    }

    fn messages(body: &str) -> Vec<String> {
        let text = format!(r#"<list xmlns="urn:test" id="AB">{body}</list>"#);
        check(&schema(), &text).into_iter().map(|i| i.1).collect()
    }

    #[test]
    fn a_file_that_fits_has_no_differences() {
        let body = "<title>\n  Things </title>\
            <item><name>one</name><open>2</open></item>\
            <item><name>two</name><done>no</done></item>\
            <note>Read <b>this</b> first &amp; then that.</note>";
        assert_eq!(messages(body), Vec::<String>::new());
    }

    #[test]
    fn missing_extra_and_misplaced_elements_are_named() {
        assert_eq!(
            messages("<item><name>one</name></item><other><name/></other>"),
            [
                "The required element \"title\" is missing from \"list\".",
                "\"item\" needs one of these elements: \"open\", \"done\".",
                "\"other\" is not part of \"list\".",
            ]
        );
        assert_eq!(
            messages("<title>A</title><note/><title>B</title>"),
            ["\"title\" is out of order, or appears more often than \"list\" allows."]
        );
        // The group is optional, and nothing in it is expected without it.
        assert_eq!(messages("<title>A</title>"), Vec::<String>::new());
    }

    #[test]
    fn values_and_attributes_are_compared() {
        let text = r#"<list xmlns="urn:test" id="ab" extra="1" xmlns:xsi="x" xsi:schemaLocation="urn:test list.xsd">
            <title>two words</title>
            <item><name>one</name><open>-1</open></item>
            <item><name>two</name><done>maybe</done>loose</item>
        </list>"#;
        let found = check(&schema(), text);
        let expected = [
            (
                "/list[0]",
                "\"id\" of \"list\" is not written the way the format describes. Found: \"ab\".",
            ),
            (
                "/list[0]",
                "The attribute \"extra\" is not part of \"list\".",
            ),
            (
                "/list[0]/title[0]",
                "\"title\" is not written the way the format describes. Found: \"two words\".",
            ),
            (
                "/list[0]/item[1]/open[1]",
                "\"open\" should be a whole number, 0 or more. Found: \"-1\".",
            ),
            (
                "/list[0]/item[2]/done[1]",
                "\"done\" should be one of: yes, no. Found: \"maybe\".",
            ),
            (
                "/list[0]/item[2]/#text[2]",
                "\"item\" should hold elements, not text of its own.",
            ),
        ];
        let found: Vec<(&str, &str)> = found.iter().map(|f| (&*f.0, &*f.1)).collect();
        assert_eq!(found, expected);
        // The addresses lead to the elements they name.
        let document = from_text(text, Format::Xml, &Limits::default()).unwrap();
        for (address, _) in expected {
            assert!(document.find(address).unwrap().is_some(), "{address}");
        }
    }

    #[test]
    fn a_required_attribute_is_asked_for() {
        assert_eq!(
            check(
                &schema(),
                r#"<list xmlns="urn:test"><title>A</title></list>"#
            )[0]
            .1,
            "The required attribute \"id\" is missing from \"list\"."
        );
    }

    #[test]
    fn only_files_of_its_own_kind_are_described() {
        let described = |text: &str| {
            let document = from_text(text, Format::Xml, &Limits::default()).unwrap();
            schema().describes(&document).unwrap()
        };
        assert!(described(r#"<list xmlns="urn:test"/>"#));
        assert!(described(r#"<t:list xmlns:t="urn:test"/>"#));
        assert!(!described(r#"<list xmlns="urn:other"/>"#));
        assert!(!described("<list/>"));
        assert!(!described(r#"<table xmlns="urn:test"/>"#));
        let json = from_text("{}", Format::Json, &Limits::default()).unwrap();
        assert!(!schema().describes(&json).unwrap());
    }

    #[test]
    fn rules_that_are_not_read_are_said_to_be_so() {
        let text = r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">
          <xs:element name="a"><xs:complexType><xs:all>
            <xs:element name="b" type="xs:string"/>
          </xs:all></xs:complexType></xs:element></xs:schema>"#;
        let schema = Xsd::parse(text.as_bytes(), &Limits::default()).unwrap();
        let document = from_text("<a><c/></a>", Format::Xml, &Limits::default()).unwrap();
        let report = schema.check(&document, Effort::FULL).unwrap();
        assert!(report.incomplete_schema && report.issues.is_empty());
    }

    #[test]
    fn a_schema_that_repeats_itself_is_cut_short() {
        let mut text = String::from(r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">"#);
        for i in 0..40 {
            let next = format!(r#"<xs:group ref="g{}"/>"#, i + 1);
            text += &format!(
                r#"<xs:group name="g{i}"><xs:sequence>{next}{next}</xs:sequence></xs:group>"#
            );
        }
        text += r#"<xs:group name="g40"><xs:sequence/></xs:group>
          <xs:element name="a" type="t"/>
          <xs:complexType name="t"><xs:group ref="g0"/></xs:complexType></xs:schema>"#;
        let started = Instant::now();
        let schema = Xsd::parse(text.as_bytes(), &Limits::default()).unwrap();
        assert!(schema.partial);
        assert!(started.elapsed().as_secs() < 5);
    }

    #[test]
    fn namespaces_are_compared_on_every_element() {
        let schema = SCHEMA.replace("version=\"2.0\"", "elementFormDefault=\"qualified\"");
        let schema = Xsd::parse(schema.as_bytes(), &Limits::default()).unwrap();
        let found = |text: &str| {
            check(&schema, text)
                .into_iter()
                .map(|i| i.1)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            found(r#"<t:list xmlns:t="urn:test" id="AB"><title>A</title></t:list>"#),
            [
                "\"title\" is in another namespace than the one this structure uses.",
                "The required element \"title\" is missing from \"list\".",
            ]
        );
        assert_eq!(
            found(r#"<list xmlns="urn:other"/>"#),
            ["The first element, \"list\", is not the one this structure starts with."]
        );
        // A prefix declared inside holds only inside.
        let text = r#"<list xmlns="urn:test" id="AB"><title xmlns="urn:test">A</title>
            <item><name>n</name><open>1</open></item></list>"#;
        assert_eq!(found(text), Vec::<String>::new());
    }

    #[test]
    fn values_of_xml_schema_types_are_compared() {
        assert!(is_base64("aGVsbG8=") && is_base64("aGVs bG8=") && is_base64(""));
        assert!(!is_base64("A") && !is_base64("aGVsbG9=") && !is_base64("a=Vs"));
        assert!(is_uri("a b#c%20") && !is_uri("a#b#c") && !is_uri("100%"));
        for (value, timed, fits) in [
            ("2024-02-29", false, true),
            ("2023-02-29", false, false),
            ("19-02-28", false, false),
            ("2026-01-31T09:00:00Z", true, true),
            ("2026-01-31T09:00:00.5+14:00", true, true),
            ("2026-01-31T24:00:00", true, true),
            ("2026-01-31T09:60:00Z", true, false),
            ("2026-01-31T09:00:00+15:00", true, false),
            ("2026-01-31", true, false),
        ] {
            assert_eq!(is_date(value, timed), fits, "{value}");
        }
    }

    #[test]
    fn patterns_mean_what_xml_schema_means_by_them() {
        let text = Regex::new(&format!("^(?:{})$", as_rust(r"\S(.*\S)?"))).unwrap();
        assert!(text.is_match("\u{a0}1.0") && !text.is_match("   1.0") && !text.is_match("a\rb"));
        let letters = Regex::new(&format!("^(?:{})$", as_rust(r"[\s.]+^$"))).unwrap();
        assert!(letters.is_match(" .^$") && !letters.is_match("a^$"));
    }

    #[test]
    fn spaces_are_part_of_a_value_and_not_of_an_address() {
        let found = messages("<title>A</title><item><name> </name><open> 2 </open></item>");
        assert_eq!(found, Vec::<String>::new());
        let text = "<list xmlns=\"urn:test\" id=\"AB\">\n  <title>A</title>\n  <other/>\n</list>";
        let document = from_text(text, Format::Xml, &Limits::default()).unwrap();
        let issue = &check(&schema(), text)[0];
        assert_eq!(issue.0, "/list[0]/other[1]");
        assert!(document.find(&issue.0).unwrap().is_some());
    }

    #[test]
    fn attributes_about_xml_are_compared_too() {
        let text = r#"<list xmlns="urn:test" id="AB" xml:lang="en" xsi:schemaLocation="a b"
            xsi:nil="true"><title>A</title></list>"#;
        assert_eq!(
            check(&schema(), text)
                .into_iter()
                .map(|i| i.1)
                .collect::<Vec<_>>(),
            [
                "The attribute \"xml:lang\" is not part of \"list\".",
                "The attribute \"xsi:nil\" is not part of \"list\".",
            ]
        );
    }

    #[test]
    fn a_count_of_none_allows_none() {
        let text = SCHEMA.replace(
            "<xs:element name=\"title\" type=\"Word\"/>",
            "<xs:element name=\"title\" type=\"Word\"/><xs:element name=\"old\" minOccurs=\"0\" maxOccurs=\"0\"/>",
        );
        let schema = Xsd::parse(text.as_bytes(), &Limits::default()).unwrap();
        let text = r#"<list xmlns="urn:test" id="AB"><title>A</title><old/></list>"#;
        assert_eq!(check(&schema, text).len(), 1);
    }

    #[test]
    fn a_long_list_of_differences_is_cut_short() {
        let body = format!("<title>A</title>{}", "<x/>".repeat(1000));
        let text = format!(r#"<list xmlns="urn:test" id="AB">{body}</list>"#);
        let document = from_text(&text, Format::Xml, &Limits::default()).unwrap();
        let report = schema().check(&document, Effort::FULL).unwrap();
        assert_eq!((report.issues.len(), report.more), (MAX_ISSUES, true));
    }
}
