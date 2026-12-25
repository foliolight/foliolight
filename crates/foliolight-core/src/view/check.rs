// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Check a view file for its author: everything the app checks when it reads
//! a view, the published JSON Schema, and where in the file each problem is.

use crate::Limits;
use crate::condition::Mistake;
use crate::pack::read_value;
use crate::parsers::node::Kind;
use crate::parsers::yaml::{self, Tree};
use serde_json::Value;

const SCHEMA: &str = include_str!("../../../../schemas/spec/view-schema-v1.schema.json");
const MOST: usize = 100;
const LONGEST: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// Both start at 1. Zero when the place is not known.
    pub line: u64,
    pub column: u64,
    /// JSON Pointer to the place.
    pub at: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Checked {
    pub id: Option<String>,
    pub errors: Vec<Problem>,
    pub warnings: Vec<Problem>,
}

/// The view with what it builds on already applied. `others` are the views it
/// may name; the newest that fits is used.
pub fn whole(value: &Value, others: &[&Value]) -> Result<Value, Mistake> {
    let Some(base) = super::base_of(value)? else {
        return Ok(value.clone());
    };
    let version = |v: &Value| {
        let text = v.pointer("/metadata/version")?.as_str()?;
        semver::Version::parse(text).ok()
    };
    let fits = |v: &&Value| {
        v.pointer("/metadata/id").and_then(Value::as_str) == Some(&base.id)
            && version(v).is_some_and(|v| base.version.matches(&v))
    };
    let found = others.iter().copied().filter(fits);
    let found = found.max_by_key(|v| version(v)).ok_or_else(|| Mistake {
        at: "/extends".into(),
        message: "The view this one builds on was not found.".into(),
    })?;
    super::extend(found, value)
}

fn column(text: &[u8], start: u64) -> u64 {
    let start = usize::try_from(start).unwrap_or(usize::MAX).min(text.len());
    let line = text[..start].rsplit(|b| *b == b'\n').next();
    let characters = String::from_utf8_lossy(line.unwrap_or_default());
    characters.chars().count() as u64 + 1
}

/// The line and column of a pointer, or of the nearest thing above it.
fn place(tree: Option<&Tree>, text: &[u8], pointer: &str) -> (u64, u64) {
    let Some(tree) = tree else { return (0, 0) };
    let Some(mut node) = tree.nodes.first() else {
        return (0, 0);
    };
    for step in pointer.split('/').skip(1) {
        let step = step.replace("~1", "/").replace("~0", "~");
        let mut children = node.children.iter().filter_map(|i| tree.nodes.get(*i));
        let next = match node.kind {
            Kind::Array => step.parse().ok().and_then(|i| children.nth(i)),
            _ => children.rfind(|c| c.name.as_deref() == Some(&step)),
        };
        match next {
            Some(next) => node = next,
            None => break,
        }
    }
    (node.line, column(text, node.start))
}

fn short(message: &str) -> String {
    let mut out: String = message.chars().take(LONGEST).collect();
    if out.len() < message.len() {
        out.push_str("...");
    }
    out
}

/// Whether one place is the other, or inside it.
fn related(a: &str, b: &str) -> bool {
    let inside = |a: &str, b: &str| a == b || a.starts_with(&format!("{b}/"));
    inside(a, b) || inside(b, a)
}

fn schema_problems(value: &Value) -> Vec<Mistake> {
    let schema: Option<Value> = serde_json::from_str(SCHEMA).ok();
    let validator = schema.and_then(|s| jsonschema::validator_for(&s).ok());
    let Some(validator) = validator else {
        return vec![Mistake {
            at: String::new(),
            message: "The published schema for views could not be read.".into(),
        }];
    };
    let errors = validator.iter_errors(value).take(MOST);
    errors
        .map(|e| Mistake {
            at: e.instance_path().to_string(),
            message: e.to_string(),
        })
        .collect()
}

/// Check the bytes of one view file. The name says whether it is JSON.
pub fn check(name: &str, bytes: &[u8], others: &[&Value]) -> Checked {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let tree = yaml::parse(bytes, &Limits::default());
    let mut found = Checked::default();
    let value = match read_value(name, bytes) {
        Ok(value) => value,
        Err(mistake) => {
            let (line, column) = match &tree {
                Err(e) => (e.line, column(bytes, e.offset)),
                Ok(_) => (0, 0),
            };
            let message = match &tree {
                Err(e) => e.detail.clone(),
                Ok(_) => mistake.message,
            };
            found.errors.push(Problem {
                line,
                column,
                at: String::new(),
                message: short(&message),
            });
            return found;
        }
    };
    let tree = tree.ok();
    let id = value.pointer("/metadata/id").and_then(Value::as_str);
    found.id = id.map(str::to_owned);
    let at = |mistake: Mistake| {
        let (line, column) = place(tree.as_ref(), bytes, &mistake.at);
        Problem {
            line,
            column,
            message: short(&mistake.message),
            at: mistake.at,
        }
    };
    match whole(&value, others) {
        Ok(whole) => {
            let (_, report) = super::parse(&whole);
            let mut errors = report.errors;
            let also: Vec<Mistake> = schema_problems(&whole)
                .into_iter()
                .filter(|s| !errors.iter().any(|e| related(&e.at, &s.at)))
                .collect();
            errors.extend(also);
            errors.truncate(MOST);
            found.errors = errors.into_iter().map(at).collect();
            found.warnings = report.warnings.into_iter().take(MOST).map(at).collect();
        }
        Err(mistake) => found.errors.push(at(mistake)),
    }
    found
}
