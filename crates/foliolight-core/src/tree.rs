// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! A small part of a document held in memory, the same for every format.
//! Views read records through this and never see the format.

use crate::parsers::json_scan::{self, Start, decode_key};
use crate::parsers::node::{Flow, Kind, Position};
use crate::parsers::{csv, xml, yaml};
use crate::{Limits, ReadError};
use quick_xml::XmlVersion;
use quick_xml::events::BytesStart;
use serde_json::{Map, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    pub name: Option<String>,
    pub kind: Kind,
    /// Text of a simple value. Numbers keep the digits the file has.
    pub text: String,
    pub children: Vec<Tree>,
    pub start: u64,
    pub end: u64,
    pub line: u64,
}

impl Tree {
    fn new(name: Option<String>, kind: Kind, at: Position) -> Self {
        Self {
            name,
            kind,
            text: String::new(),
            children: Vec::new(),
            start: at.start,
            end: at.start,
            line: at.line,
        }
    }

    pub fn is_container(&self) -> bool {
        matches!(self.kind, Kind::Object | Kind::Array | Kind::Element)
    }

    pub fn child(&self, name: &str) -> Option<&Tree> {
        self.children
            .iter()
            .rev()
            .find(|c| c.name.as_deref() == Some(name))
    }

    /// The value as one piece of text. For an XML element this is the text
    /// inside it. `None` for null, and for objects and lists.
    pub fn scalar(&self) -> Option<String> {
        match self.kind {
            Kind::Null | Kind::Object | Kind::Array => None,
            Kind::Element => {
                let mut text = String::new();
                self.gather(&mut text);
                Some(text)
            }
            _ => Some(self.text.clone()),
        }
    }

    fn gather(&self, out: &mut String) {
        // Set after an element that stands on its own line.
        let mut after_block = false;
        for child in &self.children {
            match child.kind {
                Kind::Text if child.text.trim().is_empty() && child.text.contains('\n') => {}
                Kind::Text => {
                    if after_block && !child.text.trim().is_empty() {
                        new_line(out, 1);
                    }
                    out.push_str(&child.text);
                    after_block = false;
                }
                Kind::Element => {
                    let name = child.name.as_deref().unwrap_or_default();
                    let name = name.rsplit(':').next().unwrap_or(name);
                    let block = !INLINE.contains(&name);
                    if block || after_block {
                        new_line(out, if PARAGRAPHS.contains(&name) { 2 } else { 1 });
                    }
                    if name == "li" {
                        out.push_str("- ");
                    }
                    child.gather(out);
                    after_block = block;
                }
                _ => {}
            }
        }
    }

    /// The same content as JSON, for the structure check.
    pub fn to_json(&self) -> Value {
        match self.kind {
            Kind::Object => {
                let field = |c: &Tree| (c.name.clone().unwrap_or_default(), c.to_json());
                Value::Object(self.children.iter().map(field).collect::<Map<_, _>>())
            }
            Kind::Array => self.children.iter().map(Tree::to_json).collect(),
            Kind::Null => Value::Null,
            Kind::Bool => Value::Bool(self.text.eq_ignore_ascii_case("true")),
            Kind::Number => serde_json::from_str(&self.text)
                .unwrap_or_else(|_| yaml::number(&self.text).map_or(Value::Null, Value::Number)),
            _ => Value::String(self.scalar().unwrap_or_default()),
        }
    }
}

/// Elements that mark up text instead of holding fields.
const MARKUP: &[&str] = &[
    "p",
    "b",
    "i",
    "em",
    "strong",
    "code",
    "a",
    "span",
    "sub",
    "sup",
    "q",
    "ul",
    "ol",
    "li",
    "br",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "pre",
    "table",
    "tr",
    "td",
    "th",
    "img",
    "blockquote",
    "insert",
];

pub(crate) fn is_markup(name: Option<&str>) -> bool {
    let name = name.unwrap_or_default();
    MARKUP.contains(&name.rsplit(':').next().unwrap_or(name))
}

/// Elements that are part of a sentence. Any other element inside text starts
/// a new line, so neighbouring values do not run together.
const INLINE: &[&str] = &[
    "a", "b", "code", "em", "i", "img", "insert", "q", "span", "strong", "sub", "sup",
];
/// Elements with an empty line before them.
const PARAGRAPHS: &[&str] = &[
    "p",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "ul",
    "ol",
    "pre",
    "table",
    "blockquote",
];

/// End the line, unless nothing is written yet or it has ended already.
fn new_line(out: &mut String, wanted: usize) {
    if out.is_empty() || out.ends_with("- ") {
        return;
    }
    let ended = out.bytes().rev().take_while(|b| *b == b'\n').count();
    for _ in ended..wanted {
        out.push('\n');
    }
}

struct JsonBuilder<'a> {
    bytes: &'a [u8],
    base: u64,
    open: Vec<Tree>,
    done: Option<Tree>,
}

impl JsonBuilder<'_> {
    fn place(&mut self, tree: Tree) -> Flow {
        match self.open.last_mut() {
            Some(parent) => {
                parent.children.push(tree);
                Flow::Continue
            }
            None => {
                self.done = Some(tree);
                Flow::Stop
            }
        }
    }
}

impl json_scan::Sink for JsonBuilder<'_> {
    fn enter(&mut self, kind: Kind, key: Option<&[u8]>, at: Position) -> Flow {
        self.open.push(Tree::new(key.map(decode_key), kind, at));
        Flow::Continue
    }
    fn leave(&mut self, _depth: usize, end: u64) -> Flow {
        match self.open.pop() {
            Some(mut tree) => {
                tree.end = end;
                self.place(tree)
            }
            None => Flow::Stop,
        }
    }
    fn scalar(&mut self, kind: Kind, key: Option<&[u8]>, at: Position, end: u64) -> Flow {
        let mut tree = Tree::new(key.map(decode_key), kind, at);
        let raw = &self.bytes[(at.start - self.base) as usize..(end - self.base) as usize];
        tree.text = json_text(kind, raw);
        tree.end = end;
        self.place(tree)
    }
    fn tick(&mut self, _bytes_read: u64) -> Flow {
        Flow::Continue
    }
}

/// Text of a JSON value from its bytes, quotes included for strings.
pub fn json_text(kind: Kind, raw: &[u8]) -> String {
    if kind == Kind::String && raw.len() >= 2 {
        decode_key(&raw[1..raw.len() - 1])
    } else {
        String::from_utf8_lossy(raw).into_owned()
    }
}

/// Read one JSON value that starts at `base` in the file.
pub fn from_json(bytes: &[u8], base: u64, line: u64, limits: &Limits) -> Result<Tree, ReadError> {
    let mut builder = JsonBuilder {
        bytes,
        base,
        open: Vec::new(),
        done: None,
    };
    let start = Start::Value { offset: base, line };
    json_scan::scan_from(bytes, start, limits, &mut builder)?;
    builder.done.ok_or_else(|| ended(base, line))
}

fn ended(offset: u64, line: u64) -> ReadError {
    ReadError {
        reason: crate::Reason::UnexpectedEnd,
        offset,
        line,
        detail: "the data ends unexpectedly".into(),
    }
}

/// Gives each finished child of the element being read to `each`, or the
/// whole element when `each` is not set.
struct XmlBuilder<'a> {
    open: Vec<Tree>,
    done: Option<Tree>,
    /// Depth of the trees to hand over.
    level: usize,
    each: Option<&'a mut dyn FnMut(Tree) -> Flow>,
}

impl XmlBuilder<'_> {
    fn place(&mut self, tree: Tree) -> Flow {
        if let Some(parent) = self.open.last_mut() {
            parent.children.push(tree);
            return Flow::Continue;
        }
        if let Some(each) = self.each.as_mut() {
            return each(tree);
        }
        self.done = Some(tree);
        Flow::Stop
    }
}

impl xml::Sink for XmlBuilder<'_> {
    const WANTS_TEXT: bool = true;

    fn enter(&mut self, tag: &BytesStart<'_>, at: Position) -> Result<Flow, ReadError> {
        if at.depth < self.level {
            return Ok(Flow::Continue);
        }
        let mut tree = Tree::new(Some(tag.name().as_ref().to_string()), Kind::Element, at);
        for attribute in tag.attributes().flatten() {
            let value = attribute
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(|_| ReadError {
                    reason: crate::Reason::Entity,
                    offset: at.start,
                    line: at.line,
                    detail: "an attribute uses a custom XML entity, which is blocked for safety"
                        .into(),
                })?;
            let name = attribute.key.as_ref().to_string();
            let mut child = Tree::new(Some(name), Kind::Attribute, at);
            child.text = value.into_owned();
            tree.children.push(child);
        }
        self.open.push(tree);
        Ok(Flow::Continue)
    }
    fn leave(&mut self, depth: usize, end: u64) -> Flow {
        if depth < self.level {
            return Flow::Stop;
        }
        match self.open.pop() {
            Some(mut tree) => {
                tree.end = end;
                self.place(tree)
            }
            None => Flow::Stop,
        }
    }
    fn text(&mut self, at: Position, end: u64, content: String) -> Flow {
        if at.depth < self.level {
            return Flow::Continue;
        }
        let mut tree = Tree::new(None, Kind::Text, at);
        tree.text = content;
        tree.end = end;
        self.place(tree)
    }
    fn tick(&mut self, _bytes_read: u64) -> Flow {
        Flow::Continue
    }
}

/// Read one XML element that starts at `base` in the file.
pub fn from_xml(bytes: &[u8], base: u64, line: u64, limits: &Limits) -> Result<Tree, ReadError> {
    let mut builder = XmlBuilder {
        open: Vec::new(),
        done: None,
        level: 0,
        each: None,
    };
    xml::walk(bytes, base, line, false, limits, &mut builder)?;
    builder.done.ok_or_else(|| ended(base, line))
}

/// Hand over each child of the element at `base`, one at a time.
pub fn each_xml_child<R: std::io::Read>(
    reader: R,
    base: u64,
    line: u64,
    limits: &Limits,
    each: &mut dyn FnMut(Tree) -> Flow,
) -> Result<(), ReadError> {
    let mut builder = XmlBuilder {
        open: Vec::new(),
        done: None,
        level: 1,
        each: Some(each),
    };
    xml::walk(reader, base, line, false, limits, &mut builder)?;
    Ok(())
}

/// The text of a run of character data, with entities replaced.
pub fn xml_text(bytes: &[u8], limits: &Limits) -> String {
    let mut found = String::new();
    let mut each = |tree: Tree| {
        found = tree.text;
        Flow::Stop
    };
    let mut builder = XmlBuilder {
        open: Vec::new(),
        done: None,
        level: 1,
        each: Some(&mut each),
    };
    let read = xml::walk(bytes, 0, 1, true, limits, &mut builder);
    if read.is_err() && found.is_empty() {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    found
}

/// A value of a YAML document, by its position in the node list.
pub fn from_yaml(tree: &yaml::Tree, id: usize) -> Tree {
    let node = &tree.nodes[id];
    Tree {
        name: node.name.clone(),
        kind: node.kind,
        text: node.text.clone(),
        children: node.children.iter().map(|&c| from_yaml(tree, c)).collect(),
        start: node.start,
        end: node.end,
        line: node.line,
    }
}

/// Starts the name of a cell that is beyond the last heading.
pub const EXTRA: &str = "Extra ";

/// A CSV row as an object with one field per column.
pub fn from_row(columns: &[String], row: &csv::Row) -> Tree {
    let at = Position {
        depth: 0,
        start: row.offset,
        line: row.line,
        entry: row.offset,
        entry_line: row.line,
    };
    let mut tree = Tree::new(None, Kind::Object, at);
    for (i, cell) in row.cells.iter().enumerate() {
        let name = columns
            .get(i)
            .cloned()
            .unwrap_or_else(|| format!("{EXTRA}{}", i + 1 - columns.len()));
        let mut child = Tree::new(Some(name), Kind::String, at);
        child.text.clone_from(cell);
        tree.children.push(child);
    }
    tree
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn json_and_yaml_give_the_same_tree() {
        let limits = Limits::default();
        let text = r#"{"a": [1, 2.50, true, null, "x\ny"], "b": {"c": ""}}"#;
        let from_text = from_json(text.as_bytes(), 0, 1, &limits).unwrap();
        assert_eq!(
            from_text.to_json(),
            json!({"a": [1, 2.5, true, null, "x\ny"], "b": {"c": ""}})
        );
        assert_eq!(from_text.child("a").unwrap().children[1].text, "2.50");
        let parsed = yaml::parse(text.as_bytes(), &limits).unwrap();
        assert_eq!(from_yaml(&parsed, 0).to_json(), from_text.to_json());
    }

    #[test]
    fn positions_are_those_of_the_file() {
        let tree = from_json(b"[\n {\"k\": 5}]", 100, 7, &Limits::default()).unwrap();
        let value = &tree.children[0].children[0];
        assert_eq!((value.start, value.end, value.line), (109, 110, 8));
    }

    #[test]
    fn xml_text_and_attributes() {
        let text = b"<a id='1&amp;2'>x &lt; <b>y</b><![CDATA[<z>]]>&#65;</a>";
        let tree = from_xml(text, 0, 1, &Limits::default()).unwrap();
        assert_eq!(tree.child("id").unwrap().text, "1&2");
        assert_eq!(tree.scalar().unwrap(), "x < y<z>A");
        assert_eq!(xml_text(b"a &amp; b", &Limits::default()), "a & b");
    }

    #[test]
    fn children_come_one_at_a_time() {
        let mut names = Vec::new();
        let text: &[u8] = b"<r><i n='1'/><!-- c --><i n='2'><t>q</t></i>tail</r>";
        each_xml_child(text, 0, 1, &Limits::default(), &mut |t| {
            names.push((t.name.clone(), t.children.len()));
            Flow::Continue
        })
        .unwrap();
        assert_eq!(
            names,
            [(Some("i".into()), 1), (Some("i".into()), 2), (None, 0)]
        );
    }

    #[test]
    fn extra_cells_are_kept() {
        let row = csv::Row {
            index: 0,
            offset: 0,
            line: 2,
            cells: vec!["1".into(), "2".into(), "3".into()],
            ragged: true,
        };
        let tree = from_row(&["A".into()], &row);
        assert_eq!(
            tree.to_json(),
            json!({"A": "1", "Extra 1": "2", "Extra 2": "3"})
        );
    }
}
