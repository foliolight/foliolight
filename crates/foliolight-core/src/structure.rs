// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! The informational structure check: how a document compares with a published
//! JSON Schema that is already on this computer. It never says whether a file
//! is acceptable to anyone, and it never fetches anything.

use crate::ReadError;
use crate::detect::SchemaSet;
use crate::document::Document;
use crate::parsers::node::{Flow, Kind};
use crate::tree::Tree;
use jsonschema::error::{TypeKind, ValidationErrorKind};
use jsonschema::{Retrieve, Uri, ValidationError, Validator};
use serde_json::Value;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) const MAX_ISSUES: usize = 200;
/// Longest piece of a file's own value repeated in a message.
const QUOTED: usize = 80;
/// Records are checked in groups, so a long check can stop part way.
const GROUP: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    /// JSON Pointer to the value in the file.
    pub address: String,
    pub line: u64,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    pub issues: Vec<Issue>,
    /// There are more issues than were kept.
    pub more: bool,
    /// Only the first records of long lists were checked, or time ran out.
    pub sampled: bool,
    /// The schema refers to another file that is not on this computer.
    pub incomplete_schema: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Effort {
    /// Records to check in each top-level list. `None` checks them all.
    pub records: Option<usize>,
    pub time: Duration,
}

impl Effort {
    /// Quick enough to run on many files.
    pub const SAMPLE: Self = Self {
        records: Some(500),
        time: Duration::from_secs(2),
    };
    pub const FULL: Self = Self {
        records: None,
        time: Duration::from_secs(10),
    };
}

/// Hands out schemas already loaded, and nothing else.
struct LocalOnly(Arc<SchemaSet>);

impl Retrieve for LocalOnly {
    fn retrieve(
        &self,
        uri: &Uri<String>,
    ) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        let id = uri.as_str().trim_end_matches('#');
        let mut schema = self
            .0
            .get(id)
            .ok_or("this schema is not available")?
            .clone();
        drop_missing(&mut schema, id, &self.0);
        Ok(schema)
    }
}

/// Remove references to schemas that are not on this computer, so the rest of
/// the schema can still be used. Returns true if any were removed.
fn drop_missing(node: &mut Value, base: &str, schemas: &SchemaSet) -> bool {
    match node {
        Value::Object(fields) => {
            let mut dropped = false;
            for name in ["$ref", "$dynamicRef"] {
                let missing = fields.get(name).and_then(Value::as_str).is_some_and(|r| {
                    let file = r.split('#').next().unwrap_or("");
                    let folder = base.rfind('/').map_or("", |i| &base[..=i]);
                    !file.is_empty()
                        && schemas.get(file).is_none()
                        && schemas.get(&format!("{folder}{file}")).is_none()
                });
                if missing {
                    fields.remove(name);
                    dropped = true;
                }
            }
            for value in fields.values_mut() {
                dropped |= drop_missing(value, base, schemas);
            }
            dropped
        }
        Value::Array(items) => {
            let mut dropped = false;
            for item in items {
                dropped |= drop_missing(item, base, schemas);
            }
            dropped
        }
        _ => false,
    }
}

/// A schema ready to check documents with.
pub struct Checker {
    validator: Validator,
    incomplete: bool,
}

impl Checker {
    pub fn new(schemas: &Arc<SchemaSet>, schema_id: &str) -> Option<Self> {
        let mut schema = schemas.get(schema_id)?.clone();
        let incomplete = drop_missing(&mut schema, schema_id, schemas);
        let validator = jsonschema::options()
            .should_validate_formats(true)
            .with_retriever(LocalOnly(Arc::clone(schemas)))
            .build(&schema)
            .ok()?;
        Some(Self {
            validator,
            incomplete,
        })
    }

    /// Compare a document with the schema.
    pub fn check(&self, document: &Document, effort: Effort) -> Result<Report, ReadError> {
        let deadline = Instant::now() + effort.time;
        let mut report = Report {
            incomplete_schema: self.incomplete,
            ..Report::default()
        };
        let root = document.root()?;
        let mut shell = Tree {
            name: None,
            kind: root.kind,
            text: String::new(),
            children: Vec::new(),
            start: root.start,
            end: root.start,
            line: root.at.line,
        };
        if root.kind != Kind::Object {
            shell = document.tree(root.at)?.unwrap_or(shell);
            self.compare(&shell, 0, "", &mut report);
            return Ok(report);
        }

        // Everything but long lists is checked first, with each list cut to
        // its first records.
        let mut lists = Vec::new();
        let mut first = 0;
        loop {
            let page = document
                .children(root.at, first, 200, Duration::from_secs(60))?
                .undamaged()?;
            first += page.items.len() as u64;
            let last = page.items.len() < 200;
            for node in page.items {
                if node.kind == Kind::Array {
                    let mut list = Tree {
                        name: node.name.clone(),
                        kind: Kind::Array,
                        text: String::new(),
                        children: Vec::new(),
                        start: node.start,
                        end: node.start,
                        line: node.at.line,
                    };
                    let whole = document.each_item(&node, 0, &mut |record| {
                        list.children.push(record);
                        if list.children.len() < GROUP {
                            Flow::Continue
                        } else {
                            Flow::Stop
                        }
                    })?;
                    if !whole {
                        lists.push(node);
                    }
                    shell.children.push(list);
                } else if let Some(tree) = document.tree(node.at)? {
                    shell.children.push(Tree {
                        name: node.name,
                        ..tree
                    });
                }
            }
            if last {
                break;
            }
        }
        self.compare(&shell, 0, "", &mut report);

        for list in lists {
            if effort.records.is_some() || report.more || Instant::now() >= deadline {
                report.sampled = true;
                break;
            }
            // Check the rest in groups, each as a short list of its own.
            let name = list.name.clone().unwrap_or_default();
            let mut group = shell.clone();
            let Some(slot) = group.children.iter().position(|c| c.name == list.name) else {
                continue;
            };
            for (i, child) in group.children.iter_mut().enumerate() {
                if i != slot && child.kind == Kind::Array {
                    child.children.truncate(1);
                }
            }
            group.children[slot].children.clear();
            let mut offset = GROUP;
            let whole = document.each_item(&list, GROUP as u64, &mut |record| {
                group.children[slot].children.push(record);
                if group.children[slot].children.len() < GROUP {
                    return Flow::Continue;
                }
                self.compare(&group, offset, &name, &mut report);
                offset += GROUP;
                group.children[slot].children.clear();
                if report.more || Instant::now() >= deadline {
                    Flow::Stop
                } else {
                    Flow::Continue
                }
            })?;
            if !group.children[slot].children.is_empty() {
                self.compare(&group, offset, &name, &mut report);
            }
            report.sampled |= !whole;
        }
        report.issues.sort_by_key(|i| i.line);
        Ok(report)
    }

    /// `offset` is the position in the file of the first record of `list`.
    /// Issues outside that list were already reported, so they are left out.
    fn compare(&self, tree: &Tree, offset: usize, list: &str, report: &mut Report) {
        let value = tree.to_json();
        for error in self.validator.iter_errors(&value) {
            let path = error.instance_path().as_str();
            let mut address = path.to_owned();
            if offset > 0 {
                let mut parts = path.splitn(4, '/').skip(1);
                let (name, index) = (parts.next(), parts.next());
                let index = index.and_then(|i| i.parse::<usize>().ok());
                match (name, index) {
                    (Some(name), Some(index)) if unescape(name) == list => {
                        address = format!("/{name}/{}", index + offset);
                        if let Some(rest) = parts.next() {
                            address += "/";
                            address += rest;
                        }
                    }
                    _ => continue,
                }
            }
            if report.issues.len() == MAX_ISSUES {
                report.more = true;
                return;
            }
            let found = locate(tree, path);
            report.issues.push(Issue {
                address,
                line: found.map_or(tree.line, |t| t.line),
                message: describe(&error, found),
            });
        }
    }
}

fn unescape(step: &str) -> String {
    step.replace("~1", "/").replace("~0", "~")
}

fn locate<'t>(tree: &'t Tree, address: &str) -> Option<&'t Tree> {
    let mut at = tree;
    for step in address.split('/').skip(1) {
        at = match at.kind {
            Kind::Array => at.children.get(step.parse::<usize>().ok()?)?,
            _ => at.child(&unescape(step))?,
        };
    }
    Some(at)
}

fn shorten(text: &str) -> String {
    match text.char_indices().nth(QUOTED) {
        Some((cut, _)) => format!("{}...", &text[..cut]),
        None => text.to_owned(),
    }
}

fn plain(value: &Value) -> String {
    match value {
        Value::String(text) => shorten(text),
        other => shorten(&other.to_string()),
    }
}

fn kind_name(name: &str) -> &str {
    match name {
        "string" => "text",
        "array" => "a list",
        "object" => "a group of fields",
        "boolean" => "true or false",
        "integer" => "a whole number",
        "number" => "a number",
        "null" => "empty",
        other => other,
    }
}

fn describe(error: &ValidationError<'_>, found: Option<&Tree>) -> String {
    let field = found.and_then(|t| t.name.as_deref()).map(shorten);
    let subject = field.map_or_else(|| "This value".to_owned(), |f| format!("\"{f}\""));
    let value = found.and_then(Tree::scalar).map(|v| shorten(&v));
    let ending = value.map_or_else(String::new, |v| format!(" Found: \"{v}\"."));
    use ValidationErrorKind as K;
    match error.kind() {
        K::Required { property } => {
            format!("The required field \"{}\" is missing.", plain(property))
        }
        K::AdditionalProperties { unexpected } | K::UnevaluatedProperties { unexpected } => {
            let names: Vec<_> = unexpected.iter().take(5).map(|n| shorten(n)).collect();
            format!(
                "The format does not include {}: \"{}\".",
                if unexpected.len() == 1 {
                    "this field"
                } else {
                    "these fields"
                },
                names.join("\", \"")
            )
        }
        K::Type { kind } => {
            let names = match kind {
                TypeKind::Single(kind) => kind_name(kind.as_str()).to_owned(),
                TypeKind::Multiple(kinds) => kinds
                    .iter()
                    .map(|k| kind_name(k.as_str()).to_owned())
                    .collect::<Vec<_>>()
                    .join(" or "),
            };
            format!("{subject} should be {names}.{ending}")
        }
        K::Enum { options } => {
            let options = options.as_array().map_or(&[][..], Vec::as_slice);
            let names: Vec<_> = options.iter().take(12).map(plain).collect();
            format!("{subject} should be one of: {}.{ending}", names.join(", "))
        }
        K::Constant { expected_value } => {
            format!("{subject} should be \"{}\".{ending}", plain(expected_value))
        }
        K::Format { format } => {
            let wanted = match format.as_str() {
                "date-time" => "a date and time, such as 2026-01-31T09:00:00Z",
                "date" => "a date, such as 2026-01-31",
                "uri" => "a full web address",
                "email" => "an email address",
                other => other,
            };
            format!("{subject} should be {wanted}.{ending}")
        }
        K::Pattern { .. } => format!("{subject} is not written the way the format asks.{ending}"),
        K::MinItems { limit } => format!("{subject} should have at least {limit} items."),
        K::MaxItems { limit } => format!("{subject} should have at most {limit} items."),
        K::MinLength { limit } => {
            format!("{subject} should have at least {limit} characters.{ending}")
        }
        K::MaxLength { limit } => format!("{subject} should have at most {limit} characters."),
        K::Minimum { limit } => format!("{subject} should be {limit} or more.{ending}"),
        K::Maximum { limit } => format!("{subject} should be {limit} or less.{ending}"),
        K::UniqueItems => format!("{subject} has the same item more than once."),
        K::AnyOf { .. } | K::OneOfNotValid { .. } | K::OneOfMultipleValid { .. } => {
            format!("{subject} does not fit any of the forms the format allows.")
        }
        _ => format!("{subject} differs from what the format describes."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Limits;
    use crate::document::{Format, from_text};
    use serde_json::json;

    fn check(schema: Value, value: &Value, effort: Effort) -> Report {
        let mut set = SchemaSet::default();
        assert!(set.add(schema));
        let checker = Checker::new(&Arc::new(set), "https://example.org/s.json").unwrap();
        let text = serde_json::to_string_pretty(value).unwrap();
        let document = from_text(&text, Format::Json, &Limits::default()).unwrap();
        checker.check(&document, effort).unwrap()
    }

    fn list_schema() -> Value {
        json!({
            "$id": "https://example.org/s.json",
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object",
            "required": ["when", "items"],
            "properties": {
                "when": {"type": "string", "format": "date-time"},
                "items": {"type": "array", "items": {"type": "object", "required": ["id"],
                    "properties": {"id": {"type": "integer"}, "state": {"enum": ["open", "done"]}}}}
            }
        })
    }

    #[test]
    fn messages_are_plain_and_have_lines() {
        let value =
            json!({"items": [{"id": 1, "state": "in progress"}, {"id": "2"}, {}], "when": "soon"});
        let report = check(list_schema(), &value, Effort::FULL);
        let found: Vec<_> = report
            .issues
            .iter()
            .map(|i| (i.address.as_str(), i.line, i.message.as_str()))
            .collect();
        assert_eq!(
            found,
            [
                (
                    "/items/0/state",
                    5,
                    "\"state\" should be one of: open, done. Found: \"in progress\"."
                ),
                (
                    "/items/1/id",
                    8,
                    "\"id\" should be a whole number. Found: \"2\"."
                ),
                ("/items/2", 10, "The required field \"id\" is missing."),
                (
                    "/when",
                    12,
                    "\"when\" should be a date and time, such as 2026-01-31T09:00:00Z. Found: \"soon\"."
                ),
            ]
        );
        assert!(!report.sampled && !report.more);
    }

    #[test]
    fn long_lists_are_sampled_or_checked_in_full() {
        let mut items: Vec<_> = (0..1700).map(|i| json!({"id": i})).collect();
        items[1650] = json!({"id": "x"});
        items[700] = json!({});
        let value = json!({"when": "2026-01-01T00:00:00Z", "items": items});
        let quick = check(list_schema(), &value, Effort::SAMPLE);
        assert_eq!((quick.issues.len(), quick.sampled), (0, true));
        let full = check(list_schema(), &value, Effort::FULL);
        let at: Vec<_> = full.issues.iter().map(|i| i.address.as_str()).collect();
        assert_eq!(at, ["/items/700", "/items/1650/id"]);
        assert!(!full.sampled);
    }

    #[test]
    fn issues_have_a_limit() {
        let items: Vec<_> = (0..1000).map(|_| json!({})).collect();
        let value = json!({"when": "2026-01-01T00:00:00Z", "items": items});
        let report = check(list_schema(), &value, Effort::FULL);
        assert_eq!((report.issues.len(), report.more), (MAX_ISSUES, true));
    }

    #[test]
    fn references_elsewhere_are_never_followed() {
        for target in [
            "https://example.com/other.json",
            "file:///etc/hosts",
            "other.json#/$defs/x",
        ] {
            let schema = json!({
                "$id": "https://example.org/s.json",
                "type": "object",
                "required": ["a"],
                "properties": {"b": {"$ref": target}}
            });
            let report = check(schema, &json!({"b": 1}), Effort::FULL);
            assert!(report.incomplete_schema, "{target}");
            assert_eq!(report.issues.len(), 1, "{target}");
        }
    }
}
