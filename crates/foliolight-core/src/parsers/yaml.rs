// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! YAML 1.2 (core schema). YAML has no safe random access, so a file is read
//! whole, within a lower size limit than other formats.

use super::node::Kind;
use crate::{Limits, ReadError, Reason};
use saphyr_parser::{Event, Parser, ScalarStyle};
use serde_json::{Map, Number, Value};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub name: Option<String>,
    pub kind: Kind,
    /// Text of a scalar. Empty for containers.
    pub text: String,
    pub start: u64,
    pub end: u64,
    pub line: u64,
    pub children: Vec<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Warning {
    /// The same key appears twice in one mapping. The last value is used.
    DuplicateKey { first_line: u64, line: u64 },
    /// Only the first document in the file is shown.
    MoreDocuments { line: u64 },
    /// Some bytes were not UTF-8 and are shown as replacement characters.
    InvalidText,
}

/// The line of the first tag, such as `!!binary`. Tags are not kept.
pub fn first_tag(bytes: &[u8]) -> Option<u64> {
    let text = String::from_utf8_lossy(bytes);
    let mut parser = Parser::new_from_str(&text);
    while let Some(Ok((event, span))) = parser.next_event() {
        if let Event::Scalar(_, _, _, Some(_))
        | Event::SequenceStart(_, Some(_))
        | Event::MappingStart(_, Some(_)) = event
        {
            return Some(span.start.line() as u64);
        }
        if event == Event::StreamEnd {
            break;
        }
    }
    None
}

/// A parsed file. Node 0 is the root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    pub nodes: Vec<Node>,
    pub warnings: Vec<Warning>,
}

const CHARS_PER_MARK: usize = 1024;

/// The parser reports characters. The rest of the app uses bytes.
/// Enough to show the problem. Every one would be a long list.
const MOST_WARNINGS: usize = 20;

struct Offsets<'a> {
    text: &'a str,
    marks: Vec<usize>,
    /// Bytes before the text, for a byte order mark.
    before: u64,
}

impl<'a> Offsets<'a> {
    fn new(text: &'a str, before: u64) -> Self {
        let marks = if text.is_ascii() {
            Vec::new()
        } else {
            text.char_indices()
                .step_by(CHARS_PER_MARK)
                .map(|(byte, _)| byte)
                .collect()
        };
        Self {
            text,
            marks,
            before,
        }
    }

    fn byte(&self, chars: usize) -> u64 {
        self.before + self.byte_of_text(chars)
    }

    fn byte_of_text(&self, chars: usize) -> u64 {
        if self.marks.is_empty() {
            return chars.min(self.text.len()) as u64;
        }
        let Some(&from) = self.marks.get(chars / CHARS_PER_MARK) else {
            return self.text.len() as u64;
        };
        let rest = &self.text[from..];
        rest.char_indices()
            .nth(chars % CHARS_PER_MARK)
            .map_or(self.text.len(), |(byte, _)| from + byte) as u64
    }
}

struct Open {
    node: usize,
    /// Key waiting for its value, with its line.
    key: Option<(String, u64)>,
    seen: std::collections::HashMap<String, u64>,
}

pub fn parse(bytes: &[u8], limits: &Limits) -> Result<Tree, ReadError> {
    let fail = |reason, offset, line, detail: &str| ReadError {
        reason,
        offset,
        line,
        detail: detail.to_owned(),
    };
    if bytes.len() as u64 > limits.max_yaml_bytes {
        return Err(fail(Reason::TooLarge, 0, 0, "the YAML file is too large"));
    }
    let whole = bytes.len();
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = String::from_utf8_lossy(bytes);
    let mut warnings = Vec::new();
    if matches!(text, std::borrow::Cow::Owned(_)) {
        warnings.push(Warning::InvalidText);
    }
    let offsets = Offsets::new(&text, (whole - bytes.len()) as u64);
    let mut nodes: Vec<Node> = Vec::new();
    let mut stack: Vec<Open> = Vec::new();
    let mut parser = Parser::new_from_str(&text);
    let mut documents = 0;

    while let Some(event) = parser.next_event() {
        let (event, span) = event.map_err(|e| {
            let at = e.marker();
            // The library's message can quote the file, so it is not passed on.
            fail(
                Reason::Syntax,
                offsets.byte(at.index()),
                at.line() as u64,
                "this is not valid YAML",
            )
        })?;
        let start = offsets.byte(span.start.index());
        let line = span.start.line() as u64;
        let (kind, scalar, anchor) = match event {
            Event::Nothing | Event::StreamStart | Event::DocumentEnd => continue,
            Event::StreamEnd => break,
            Event::DocumentStart(_) => {
                documents += 1;
                if documents > 1 {
                    warnings.push(Warning::MoreDocuments { line });
                    break;
                }
                continue;
            }
            Event::Alias(_) => {
                return Err(fail(
                    Reason::Alias,
                    start,
                    line,
                    "YAML aliases are blocked for safety",
                ));
            }
            Event::SequenceEnd | Event::MappingEnd => {
                if let Some(open) = stack.pop() {
                    nodes[open.node].end = offsets.byte(span.end.index());
                }
                continue;
            }
            Event::SequenceStart(anchor, _) => (Kind::Array, None, anchor),
            Event::MappingStart(anchor, _) => (Kind::Object, None, anchor),
            Event::Scalar(value, style, anchor, tag) => {
                let kind = if style == ScalarStyle::Plain && tag.is_none() {
                    plain_kind(&value)
                } else {
                    Kind::String
                };
                (kind, Some(value.into_owned()), anchor)
            }
        };
        if anchor != 0 {
            return Err(fail(
                Reason::Alias,
                start,
                line,
                "YAML anchors are blocked for safety",
            ));
        }
        if scalar
            .as_ref()
            .is_some_and(|s| s.len() as u64 > limits.max_string_bytes)
        {
            return Err(fail(
                Reason::StringTooLong,
                start,
                line,
                "a text value is too long",
            ));
        }

        let mut name = None;
        if let Some(open) = stack.last_mut()
            && nodes[open.node].kind == Kind::Object
        {
            match open.key.take() {
                Some((key, _)) => name = Some(key),
                None => {
                    // This event is the key itself.
                    let Some(key) = scalar else {
                        return Err(fail(
                            Reason::Syntax,
                            start,
                            line,
                            "lists and mappings cannot be used as keys",
                        ));
                    };
                    if key.len() > limits.max_name_bytes {
                        return Err(fail(Reason::NameTooLong, start, line, "a key is too long"));
                    }
                    if let Some(first_line) = open.seen.insert(key.clone(), line)
                        && warnings.len() < MOST_WARNINGS
                    {
                        warnings.push(Warning::DuplicateKey { first_line, line });
                    }
                    open.key = Some((key, line));
                    continue;
                }
            }
        }
        if nodes.len() >= limits.max_nodes {
            return Err(fail(
                Reason::TooLarge,
                start,
                line,
                "the file has too many values",
            ));
        }
        let id = nodes.len();
        if let Some(open) = stack.last() {
            nodes[open.node].children.push(id);
        }
        let container = scalar.is_none();
        nodes.push(Node {
            name,
            kind,
            text: scalar.unwrap_or_default(),
            start,
            end: offsets.byte(span.end.index()),
            line,
            children: Vec::new(),
        });
        if container {
            if stack.len() >= limits.max_depth {
                return Err(fail(
                    Reason::TooDeep,
                    start,
                    line,
                    "the file is nested too deeply",
                ));
            }
            stack.push(Open {
                node: id,
                key: None,
                seen: std::collections::HashMap::new(),
            });
        }
    }
    if nodes.is_empty() {
        return Err(fail(Reason::UnexpectedEnd, 0, 1, "the file is empty"));
    }
    Ok(Tree { nodes, warnings })
}

/// The YAML 1.2 core schema: `no`, `on` and dates stay text.
fn plain_kind(text: &str) -> Kind {
    match text {
        "" | "~" | "null" | "Null" | "NULL" => Kind::Null,
        "true" | "True" | "TRUE" | "false" | "False" | "FALSE" => Kind::Bool,
        _ if number(text).is_some() => Kind::Number,
        _ => Kind::String,
    }
}

pub fn number(text: &str) -> Option<Number> {
    for (prefix, radix) in [("0x", 16), ("0o", 8)] {
        if let Some(digits) = text.strip_prefix(prefix) {
            let plain = digits.bytes().all(|b| b.is_ascii_alphanumeric());
            return plain
                .then(|| u64::from_str_radix(digits, radix).ok())
                .flatten()
                .map(Number::from);
        }
    }
    let digits = text.trim_start_matches(['+', '-']);
    let numeric = text.len() - digits.len() <= 1
        && digits.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        && digits.bytes().any(|b| b.is_ascii_digit())
        && digits
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'));
    if !numeric {
        return None;
    }
    if let Ok(n) = text.parse::<i64>() {
        return Some(n.into());
    }
    if let Ok(n) = text.parse::<u64>() {
        return Some(n.into());
    }
    Number::from_f64(text.parse().ok()?)
}

impl Tree {
    pub fn root(&self) -> &Node {
        &self.nodes[0]
    }

    /// The same content as JSON. For duplicate keys the last value is kept.
    /// Depth is bounded by `Limits::max_depth`.
    pub fn to_json(&self) -> Value {
        self.json(0)
    }

    fn json(&self, id: usize) -> Value {
        let node = &self.nodes[id];
        match node.kind {
            Kind::Object => Value::Object(
                node.children
                    .iter()
                    .map(|&c| {
                        let name = self.nodes[c].name.clone().unwrap_or_default();
                        (name, self.json(c))
                    })
                    .collect::<Map<_, _>>(),
            ),
            Kind::Array => node.children.iter().map(|&c| self.json(c)).collect(),
            Kind::Null => Value::Null,
            Kind::Bool => Value::Bool(node.text.eq_ignore_ascii_case("true")),
            Kind::Number => number(&node.text).map_or(Value::Null, Value::Number),
            _ => Value::String(node.text.clone()),
        }
    }

    /// Children hidden by a later duplicate key, so the outline can mark them.
    pub fn replaced(&self, id: usize) -> HashSet<usize> {
        let mut last = std::collections::HashMap::new();
        let mut hidden = HashSet::new();
        for &child in &self.nodes[id].children {
            if let Some(name) = &self.nodes[child].name
                && let Some(earlier) = last.insert(name, child)
            {
                hidden.insert(earlier);
            }
        }
        hidden
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(text: &str) -> Result<Tree, ReadError> {
        parse(text.as_bytes(), &Limits::default())
    }

    #[test]
    fn core_schema_types() {
        let tree = read(
            "a: no\nb: true\nc: 0x1F\nd: 1.5\ne: ~\nf: 2026-12-01\ng: \"7\"\nh: [on, 3]\ni:\nj: -4\nk: 1.2.3\n",
        )
        .unwrap();
        assert_eq!(
            tree.to_json(),
            json!({"a": "no", "b": true, "c": 31, "d": 1.5, "e": null, "f": "2026-12-01",
                   "g": "7", "h": ["on", 3], "i": null, "j": -4, "k": "1.2.3"})
        );
    }

    #[test]
    fn positions_are_bytes_even_after_wide_characters() {
        let text = format!("first: {}\nsecond: here\n", "é".repeat(3000));
        let tree = read(&text).unwrap();
        let node = &tree.nodes[tree.root().children[1]];
        assert_eq!(&text[node.start as usize..node.end as usize], "here");
        assert_eq!(node.line, 2);
    }

    #[test]
    fn positions_count_a_byte_order_mark() {
        let text = "\u{feff}first: é\nsecond: here\n";
        let tree = read(text).unwrap();
        let node = &tree.nodes[tree.root().children[1]];
        assert_eq!(&text[node.start as usize..node.end as usize], "here");
    }

    #[test]
    fn repeated_names_are_not_listed_without_end() {
        let tree = read(&"a: 1\n".repeat(500)).unwrap();
        assert_eq!(tree.warnings.len(), MOST_WARNINGS);
    }

    #[test]
    fn aliases_and_anchors_are_refused() {
        assert_eq!(read("a: &x 1\nb: *x\n").unwrap_err().reason, Reason::Alias);
        assert_eq!(read("a: &x [1]\n").unwrap_err().reason, Reason::Alias);
    }

    #[test]
    fn duplicate_keys_keep_the_last_and_warn() {
        let tree = read("a: 1\nb: 2\na: 3\n").unwrap();
        assert_eq!(tree.to_json(), json!({"a": 3, "b": 2}));
        assert_eq!(
            tree.warnings,
            [Warning::DuplicateKey {
                first_line: 1,
                line: 3
            }]
        );
        assert_eq!(tree.replaced(0).len(), 1);
    }

    #[test]
    fn deep_nesting_stops_at_the_limit() {
        let error = read(&"[".repeat(5000)).unwrap_err();
        assert!(matches!(error.reason, Reason::TooDeep | Reason::Syntax));
        assert!(read(&format!("{}{}", "[".repeat(200), "]".repeat(200))).is_ok());
    }

    #[test]
    fn errors_do_not_quote_the_file() {
        let error = read("a: \"secret-value\n").unwrap_err();
        assert_eq!(error.reason, Reason::Syntax);
        assert!(!error.to_string().contains("secret"));
    }

    #[test]
    fn custom_tags_become_text() {
        assert_eq!(read("a: !thing 5\n").unwrap().to_json(), json!({"a": "5"}));
    }

    #[test]
    fn later_documents_are_reported() {
        let tree = read("a: 1\n---\nb: 2\n").unwrap();
        assert_eq!(tree.to_json(), json!({"a": 1}));
        assert!(matches!(tree.warnings[..], [Warning::MoreDocuments { .. }]));
    }

    #[test]
    fn empty_files_are_an_error() {
        assert_eq!(read("").unwrap_err().reason, Reason::UnexpectedEnd);
    }
}
