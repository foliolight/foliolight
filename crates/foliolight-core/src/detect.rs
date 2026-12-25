// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Recognizes a JSON file by comparing its top-level fields with known
//! formats. Formats are data: they are read from published JSON Schema files
//! in packs. A result describes structure only, never whether a file is
//! acceptable to anyone.

use crate::document::{Document, Format as FileFormat};
use crate::parsers::node::Kind;
use crate::parsers::root_scan::{Budget, RootFields};
use crate::structure::{Checker, Effort, Issue, Report};
use crate::xsd::Xsd;
use crate::{Limits, ReadError};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// `$ref` chains longer than this are treated as unknown.
const MAX_REFS: usize = 16;
/// A field required by more formats than this never decides a match.
const MAX_SHARED: usize = 2;

#[derive(Debug, Clone)]
struct Field {
    /// Allowed types. Empty means the format does not say.
    kinds: Vec<Kind>,
    required: bool,
}

/// One known format.
#[derive(Debug, Clone)]
pub struct Format {
    pub id: String,
    pub name: String,
    /// The published schema's own `$id`.
    pub schema_id: String,
    fields: BTreeMap<String, Field>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Difference {
    Missing(String),
    WrongType { field: String, found: Kind },
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub format: String,
    pub differences: Vec<Difference>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recognition {
    /// Exactly one format, with nothing missing or different at the top level.
    Matches {
        format: String,
    },
    /// Best candidates first. More than one means they tie.
    LooksLike {
        candidates: Vec<Candidate>,
        /// The scan stopped early, so fields may only seem to be missing.
        partial: bool,
    },
    NotRecognized,
}

/// Schema files that may be used to follow a `$ref`, by `$id`. Nothing else
/// is ever read or fetched.
#[derive(Debug, Default)]
pub struct SchemaSet(BTreeMap<String, Value>);

impl SchemaSet {
    /// Returns false when the schema has no `$id`.
    pub fn add(&mut self, schema: Value) -> bool {
        let Some(id) = schema.get("$id").and_then(Value::as_str) else {
            return false;
        };
        self.0.insert(id.to_owned(), schema);
        true
    }

    pub fn get(&self, id: &str) -> Option<&Value> {
        self.0.get(id)
    }

    fn follow<'a>(&'a self, base: &'a Value, reference: &str) -> Option<(&'a Value, &'a Value)> {
        let (file, pointer) = reference.split_once('#').unwrap_or((reference, ""));
        let document = if file.is_empty() {
            base
        } else {
            self.0.get(file)?
        };
        Some((document, document.pointer(pointer)?))
    }

    fn kinds(&self, base: &Value, node: &Value) -> Vec<Kind> {
        let (mut base, mut node) = (base, node);
        for _ in 0..MAX_REFS {
            if let Some(kinds) = node.get("type") {
                return named_kinds(kinds);
            }
            match node.get("$ref").and_then(Value::as_str) {
                Some(reference) => match self.follow(base, reference) {
                    Some(next) => (base, node) = next,
                    None => return Vec::new(),
                },
                None => return Vec::new(),
            }
        }
        Vec::new()
    }

    /// Describe the top level of one schema in the set.
    pub fn format(&self, schema_id: &str, id: &str, name: &str) -> Option<Format> {
        let schema = self.0.get(schema_id)?;
        let required: Vec<&str> = schema
            .get("required")?
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let properties = schema.get("properties")?.as_object()?;
        let mut fields: BTreeMap<String, Field> = properties
            .iter()
            .map(|(name, node)| {
                let field = Field {
                    kinds: self.kinds(schema, node),
                    required: required.contains(&name.as_str()),
                };
                (name.clone(), field)
            })
            .collect();
        for name in required {
            fields.entry(name.to_owned()).or_insert(Field {
                kinds: Vec::new(),
                required: true,
            });
        }
        Some(Format {
            id: id.to_owned(),
            name: name.to_owned(),
            schema_id: schema_id.to_owned(),
            fields,
        })
    }
}

fn named_kinds(value: &Value) -> Vec<Kind> {
    let one = |name: &str| match name {
        "object" => Some(Kind::Object),
        "array" => Some(Kind::Array),
        "string" => Some(Kind::String),
        "number" | "integer" => Some(Kind::Number),
        "boolean" => Some(Kind::Bool),
        "null" => Some(Kind::Null),
        _ => None,
    };
    match value {
        Value::String(name) => one(name).into_iter().collect(),
        Value::Array(names) => names
            .iter()
            .filter_map(Value::as_str)
            .filter_map(one)
            .collect(),
        _ => Vec::new(),
    }
}

impl Format {
    /// Required top-level field names, sorted.
    pub fn required(&self) -> impl Iterator<Item = &str> {
        self.fields
            .iter()
            .filter(|(_, f)| f.required)
            .map(|(name, _)| name.as_str())
    }

    fn requires(&self, name: &str, kind: Option<Kind>) -> bool {
        self.fields.get(name).is_some_and(|f| {
            f.required && kind.is_none_or(|k| f.kinds.is_empty() || f.kinds.contains(&k))
        })
    }

    fn differences(&self, found: &RootFields) -> Vec<Difference> {
        let present = |name: &str| found.fields.iter().find(|f| f.name == name);
        let mut differences: Vec<Difference> = self
            .required()
            .filter(|name| present(name).is_none())
            .map(|name| Difference::Missing(name.to_owned()))
            .collect();
        for field in found.fields.iter().filter(|f| f.name != "$schema") {
            match self.fields.get(&field.name) {
                None => differences.push(Difference::Unknown(field.name.clone())),
                Some(known) if !known.kinds.is_empty() && !known.kinds.contains(&field.kind) => {
                    differences.push(Difference::WrongType {
                        field: field.name.clone(),
                        found: field.kind,
                    });
                }
                Some(_) => {}
            }
        }
        differences
    }

    /// Whether a `$schema` value names this format, in any dated version and
    /// with or without `www`.
    fn declared_by(&self, declared: &str) -> bool {
        undated(declared) == undated(&self.schema_id)
    }
}

/// A schema identifier without its host prefix, date and extension.
fn undated(id: &str) -> &str {
    let id = plain_id(id);
    let Some((stem, date)) = id
        .len()
        .checked_sub(11)
        .and_then(|at| id.split_at_checked(at))
    else {
        return id;
    };
    let is_date = date.bytes().enumerate().all(|(i, b)| match i {
        0 | 5 | 8 => b == b'-',
        _ => b.is_ascii_digit(),
    });
    if is_date { stem } else { id }
}

/// Compare a file's top-level fields with every known format. `declared` is
/// the file's own `$schema` value, when it has one. It is only compared as
/// text.
pub fn recognize(found: &RootFields, declared: Option<&str>, formats: &[Format]) -> Recognition {
    if found.root != Some(Kind::Object) {
        return Recognition::NotRecognized;
    }
    let named = declared.and_then(|d| formats.iter().find(|f| f.declared_by(d)));
    if let Some(format) = named {
        return conclude(vec![format], found);
    }

    // Required fields present with the right type, as a share of all required.
    let mut ranked: Vec<(usize, usize, &Format)> = Vec::new();
    for format in formats {
        let total = format.required().count();
        let right = found
            .fields
            .iter()
            .filter(|f| format.requires(&f.name, Some(f.kind)))
            .count();
        let decisive = found.fields.iter().any(|f| {
            let sharing = |kind| formats.iter().filter(|o| o.requires(&f.name, kind)).count();
            (format.requires(&f.name, Some(f.kind)) && sharing(Some(f.kind)) <= MAX_SHARED)
                || (format.requires(&f.name, None) && sharing(None) <= MAX_SHARED)
        });
        if decisive && right * 2 >= total {
            ranked.push((right, total, format));
        }
    }
    // Compare right/total as fractions, without rounding.
    ranked.sort_by(|a, b| (b.0 * a.1).cmp(&(a.0 * b.1)));
    let Some(&(right, total, _)) = ranked.first() else {
        return Recognition::NotRecognized;
    };
    let best = ranked
        .iter()
        .take_while(|r| r.0 * total == right * r.1)
        .map(|r| r.2)
        .collect();
    conclude(best, found)
}

fn conclude(best: Vec<&Format>, found: &RootFields) -> Recognition {
    let candidates: Vec<Candidate> = best
        .into_iter()
        .map(|format| Candidate {
            format: format.id.clone(),
            differences: format.differences(found),
        })
        .collect();
    match candidates.as_slice() {
        [only] if only.differences.is_empty() && !found.partial => Recognition::Matches {
            format: only.format.clone(),
        },
        _ => Recognition::LooksLike {
            candidates,
            partial: found.partial,
        },
    }
}

/// The formats this copy of Foliolight knows, ready to compare files with.
#[derive(Default)]
pub struct Known {
    pub schemas: Arc<SchemaSet>,
    pub formats: Vec<Format>,
    checkers: Mutex<BTreeMap<String, Option<Arc<Checker>>>>,
    /// XML Schemas of the formats that have one, read when first needed.
    xml: BTreeMap<String, (String, OnceLock<Option<Xsd>>)>,
}

/// What a file looks like, after comparing its top level and a sample of its
/// records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Findings {
    pub recognition: Recognition,
    /// Differences found inside a file whose top level matches one format.
    pub issues: Vec<Issue>,
    /// The version the file names, when this copy does not have that version.
    pub other_version: Option<String>,
}

impl Findings {
    /// The only case shown in green: one format and no differences.
    pub fn is_match(&self) -> bool {
        matches!(self.recognition, Recognition::Matches { .. }) && self.issues.is_empty()
    }
}

impl Known {
    pub fn new(schemas: SchemaSet, formats: Vec<Format>) -> Self {
        Self {
            schemas: Arc::new(schemas),
            formats,
            checkers: Mutex::default(),
            xml: BTreeMap::new(),
        }
    }

    /// Say what the XML form of a format is compared with.
    pub fn add_xml(&mut self, format: &str, schema: &str) {
        let kept = (schema.to_owned(), OnceLock::new());
        self.xml.insert(format.to_owned(), kept);
    }

    fn xsd(&self, format: &str) -> Option<&Xsd> {
        let (text, parsed) = self.xml.get(format)?;
        let read = || Xsd::parse(text.as_bytes(), &Limits::default());
        parsed.get_or_init(read).as_ref()
    }

    /// The format an XML file is written in, told by its first element.
    pub fn xml_format(&self, document: &Document) -> Result<Option<&str>, ReadError> {
        if document.format != FileFormat::Xml {
            return Ok(None);
        }
        for id in self.xml.keys() {
            if let Some(schema) = self.xsd(id)
                && schema.describes(document)?
            {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    /// Compare a document with the published structure of a format. `None`
    /// when there is nothing to compare this kind of file with.
    pub fn compare(
        &self,
        document: &Document,
        format: &str,
        effort: Effort,
    ) -> Result<Option<Report>, ReadError> {
        match document.format {
            FileFormat::Xml => {
                let schema = self.xsd(format);
                schema.map(|s| s.check(document, effort)).transpose()
            }
            FileFormat::Csv => Ok(None),
            _ => {
                let checker = self.checker(format);
                checker.map(|c| c.check(document, effort)).transpose()
            }
        }
    }

    /// Where the published structure of a format comes from.
    pub fn source(&self, document: &Document, format: &str) -> Option<String> {
        if document.format == FileFormat::Xml {
            let schema = self.xsd(format)?;
            let version = schema.version.as_deref().unwrap_or_default();
            return Some(format!("{} (version {version})", schema.namespace));
        }
        self.format(format).map(|f| f.schema_id.clone())
    }

    pub fn format(&self, id: &str) -> Option<&Format> {
        self.formats.iter().find(|f| f.id == id)
    }

    /// Building a checker takes a moment, so each is kept.
    pub fn checker(&self, format: &str) -> Option<Arc<Checker>> {
        let schema_id = &self.format(format)?.schema_id;
        let mut checkers = self.checkers.lock().unwrap_or_else(PoisonError::into_inner);
        checkers
            .entry(format.to_owned())
            .or_insert_with(|| Checker::new(&self.schemas, schema_id).map(Arc::new))
            .clone()
    }

    /// Compare a file with every known format.
    pub fn examine(&self, document: &Document, budget: &Budget) -> Result<Findings, ReadError> {
        // Published schemas describe JSON, which YAML also writes. Comparing
        // XML or a table with one would report differences that mean nothing.
        if matches!(document.format, FileFormat::Xml | FileFormat::Csv) {
            return Ok(Findings {
                recognition: Recognition::NotRecognized,
                issues: Vec::new(),
                other_version: None,
            });
        }
        let found = document.root_fields(budget)?;
        let declared = document.declared_schema(&found)?;
        let declared = declared.as_deref();
        let recognition = recognize(&found, declared, &self.formats);
        let mut findings = Findings {
            recognition,
            issues: Vec::new(),
            other_version: None,
        };
        if let Recognition::Matches { format } = &findings.recognition {
            if let Some(checker) = self.checker(format) {
                findings.issues = checker.check(document, Effort::SAMPLE)?.issues;
            }
            let known = self.format(format).map(|f| plain_id(&f.schema_id));
            findings.other_version = declared
                .filter(|d| known.is_some_and(|k| k != plain_id(d)))
                .map(str::to_owned);
        }
        Ok(findings)
    }
}

/// An identifier without the parts that do not change its meaning.
fn plain_id(id: &str) -> &str {
    let id = id.trim().trim_end_matches('#');
    let id = id.strip_prefix("https://").unwrap_or(id);
    let id = id.strip_prefix("www.").unwrap_or(id);
    id.strip_suffix(".json").unwrap_or(id)
}

#[cfg(test)]
mod tests {
    use super::undated;

    #[test]
    fn identifiers_match_across_dates_and_hosts() {
        let base = "example.org/schemas/thing-schema";
        for id in [
            "https://example.org/schemas/thing-schema-2026-06-24.json",
            "https://www.example.org/schemas/thing-schema-2031-01-01.json",
            "https://example.org/schemas/thing-schema.json#",
        ] {
            assert_eq!(undated(id), base);
        }
        assert_eq!(undated("é"), "é");
        assert_ne!(undated("https://example.org/schemas/other.json"), base);
    }
}
