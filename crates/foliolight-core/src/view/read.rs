// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Reads a view file and checks all of it. Every mistake is reported with a
//! pointer to it, not only the first.

use super::matching::{Match, Rule};
use super::{
    API_VERSION, Base, Body, Chart, Column, CrossLink, Dataset, Fit, Formatter, IdKind, Needed,
    Page, Report, Section, Shape, Shown, TableBody, Tone, View, Widget, Width,
};
use crate::condition::{Condition, Mistake};
use crate::dataset::{Bucket, Definition, Derived, Field, FieldType, Measure, Origin};
use crate::document::Format;
use crate::fpath::Path as FPath;
use globset::{GlobBuilder, GlobMatcher};
use semver::{Version, VersionReq};
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::HashSet;

const MAX_SECTIONS: usize = 200;
const MAX_FIELDS: usize = 200;
const MAX_WIDGETS: usize = 60;
const MAX_NESTED: usize = 4;
/// How deeply a view may nest conditions.
const MAX_CONDITION: usize = 4;
const SAMPLE: usize = 500;
const MIN_SHARE: f64 = 0.2;

type Notes = RefCell<Report>;

/// One object in the file. It remembers which names were read, so the others
/// can be pointed out.
struct Item<'v> {
    value: &'v Map<String, Value>,
    at: String,
    used: RefCell<HashSet<&'static str>>,
    notes: &'v Notes,
}

fn error(notes: &Notes, at: &str, message: impl Into<String>) {
    notes.borrow_mut().errors.push(Mistake {
        at: at.to_owned(),
        message: message.into(),
    });
}

impl<'v> Item<'v> {
    fn new(value: &'v Value, at: String, notes: &'v Notes) -> Option<Self> {
        let Some(value) = value.as_object() else {
            error(notes, &at, "This should be a set of named fields.");
            return None;
        };
        Some(Self {
            value,
            at,
            used: RefCell::default(),
            notes,
        })
    }

    fn at(&self, name: &str) -> String {
        format!("{}/{name}", self.at)
    }

    fn fail(&self, name: &str, message: impl Into<String>) {
        error(self.notes, &self.at(name), message);
    }

    fn get(&self, name: &'static str) -> Option<&'v Value> {
        self.used.borrow_mut().insert(name);
        self.value.get(name).filter(|v| !v.is_null())
    }

    fn has(&self, name: &str) -> bool {
        self.value.get(name).is_some_and(|v| !v.is_null())
    }

    /// Nothing was written there, as opposed to something with mistakes.
    fn list_is_empty(&self, name: &str) -> bool {
        let list = self.value.get(name).and_then(Value::as_array);
        list.is_none_or(Vec::is_empty)
    }

    fn text(&self, name: &'static str) -> Option<&'v str> {
        let value = self.get(name)?;
        if value.as_str().is_none() {
            self.fail(name, "This should be text.");
        }
        value.as_str()
    }

    fn needed(&self, name: &'static str) -> &'v str {
        match self.text(name) {
            Some(text) if !text.trim().is_empty() => text,
            _ => {
                if !self.has(name) || self.value[name].is_string() {
                    self.fail(name, format!("\"{name}\" is needed here."));
                }
                ""
            }
        }
    }

    fn owned(&self, name: &'static str) -> String {
        self.text(name).unwrap_or_default().to_owned()
    }

    fn flag(&self, name: &'static str) -> bool {
        let value = self.get(name);
        if value.is_some_and(|v| !v.is_boolean()) {
            self.fail(name, "Use true or false.");
        }
        value.and_then(Value::as_bool).unwrap_or_default()
    }

    fn number(&self, name: &'static str, low: u64, high: u64) -> Option<u64> {
        let value = self.get(name)?;
        let number = value.as_u64().filter(|n| (low..=high).contains(n));
        if number.is_none() {
            self.fail(name, format!("Use a whole number from {low} to {high}."));
        }
        number
    }

    fn list(&self, name: &'static str, most: usize) -> Vec<(String, &'v Value)> {
        let Some(value) = self.get(name) else {
            return Vec::new();
        };
        let Some(items) = value.as_array() else {
            self.fail(name, "This should be a list.");
            return Vec::new();
        };
        if items.len() > most {
            self.fail(name, format!("There can be at most {most} of these."));
        }
        let at = self.at(name);
        let each = items.iter().take(most).enumerate();
        each.map(|(i, v)| (format!("{at}/{i}"), v)).collect()
    }

    fn items(&self, name: &'static str, most: usize) -> Vec<Item<'v>> {
        let list = self.list(name, most).into_iter();
        list.filter_map(|(at, v)| Item::new(v, at, self.notes))
            .collect()
    }

    fn item(&self, name: &'static str) -> Option<Item<'v>> {
        Item::new(self.get(name)?, self.at(name), self.notes)
    }

    /// A list of plain values, or one alone.
    fn texts(&self, name: &'static str) -> Vec<String> {
        let one = |at: &str, v: &Value| match v {
            Value::String(text) => Some(text.clone()),
            Value::Number(_) | Value::Bool(_) => Some(v.to_string()),
            _ => {
                error(self.notes, at, "This should be one plain value.");
                None
            }
        };
        match self.get(name) {
            Some(Value::Array(_)) => {
                let list = self.list(name, 1000).into_iter();
                list.filter_map(|(at, v)| one(&at, v)).collect()
            }
            Some(value) => one(&self.at(name), value).into_iter().collect(),
            None => Vec::new(),
        }
    }

    /// Names and the words to show for them, in order.
    fn words(&self, name: &'static str) -> Vec<(String, String)> {
        let Some(item) = self.item(name) else {
            return Vec::new();
        };
        let pairs = item.value.iter().filter_map(|(key, value)| {
            if value.as_str().is_none() {
                item.fail(key, "This should be text.");
            }
            Some((key.clone(), value.as_str()?.to_owned()))
        });
        pairs.collect()
    }

    fn choice<T>(
        &self,
        name: &'static str,
        read: fn(&str) -> Option<T>,
        names: &[&str],
    ) -> Option<T> {
        let text = self.text(name)?;
        let found = read(text);
        if found.is_none() {
            self.fail(name, format!("Use one of: {}.", names.join(", ")));
        }
        found
    }

    fn path(&self, name: &'static str) -> Option<FPath> {
        path_at(self.text(name)?, &self.at(name), self.notes)
    }

    fn whole_path(&self, name: &'static str) -> Option<FPath> {
        let path = self.path(name)?;
        if !path.is_absolute() {
            self.fail(name, "Start this path with a slash.");
        }
        Some(path)
    }

    fn formats(&self, name: &'static str) -> Vec<Format> {
        let mut found = Vec::new();
        for text in self.texts(name) {
            match text.as_str() {
                "json" => found.push(Format::Json),
                "yaml" => found.push(Format::Yaml),
                "xml" => found.push(Format::Xml),
                "csv" => found.push(Format::Csv),
                _ => self.fail(name, "Use json, yaml, xml or csv."),
            }
        }
        found
    }

    /// Point out names this version does not know. They are ignored.
    fn done(self) {
        let used = self.used.borrow();
        let mut notes = self.notes.borrow_mut();
        for name in self.value.keys() {
            // Names starting with x- are for other programs.
            if !used.contains(name.as_str()) && !name.starts_with("x-") {
                notes.warnings.push(Mistake {
                    at: format!("{}/{name}", self.at),
                    message: format!("\"{name}\" is not known here and is ignored."),
                });
            }
        }
    }
}

fn path_at(text: &str, at: &str, notes: &Notes) -> Option<FPath> {
    let found = FPath::parse(text);
    if let Err(e) = &found {
        let message = format!("{} (character {} of the path)", e.message, e.at + 1);
        error(notes, at, message);
    }
    found.ok()
}

fn glob(text: &str, at: &str, notes: &Notes) -> Option<GlobMatcher> {
    let built = GlobBuilder::new(text)
        .case_insensitive(true)
        .literal_separator(false)
        .build();
    if built.is_err() || text.len() > 512 {
        error(notes, at, "This name pattern cannot be used.");
        return None;
    }
    built.ok().map(|g| g.compile_matcher())
}

/// An id for a user's own view, from any text.
pub fn id_from(name: &str) -> String {
    let small = humanize(name).to_lowercase();
    let parts = small.split(|c: char| !c.is_ascii_alphanumeric());
    let parts: Vec<_> = parts.filter(|p| !p.is_empty()).collect();
    let name: String = parts.join("-").chars().take(80).collect();
    match name.trim_end_matches('-') {
        "" => "local/view".to_owned(),
        name => format!("local/{name}"),
    }
}

pub fn is_id(text: &str) -> bool {
    let part = |p: &str| {
        !p.is_empty()
            && p.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    let slashes = text.strip_prefix("builtin:").unwrap_or(text).split('/');
    let parts: Vec<_> = slashes.collect();
    text.len() <= 200 && parts.len() == 2 && parts.into_iter().all(part)
}

fn base(text: &str) -> Option<Base> {
    let (id, version) = text.split_once('@').unwrap_or((text, "*"));
    let version = VersionReq::parse(version).ok()?;
    is_id(id).then(|| Base {
        id: id.to_owned(),
        version,
    })
}

/// The view this one builds on, before anything else is read.
pub fn base_of(value: &Value) -> Result<Option<Base>, Mistake> {
    let Some(given) = value.get("extends").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let found = given.as_str().and_then(base);
    found.map(Some).ok_or_else(|| Mistake {
        at: "/extends".into(),
        message: "Name the other view like publisher/name@^1.".into(),
    })
}

fn rule(item: &Item<'_>) -> Option<Rule> {
    let notes = item.notes;
    if item.value.len() != 1 {
        error(notes, &item.at, "Give each rule exactly one condition.");
        return None;
    }
    let name = item.value.keys().next()?.as_str();
    Some(match name {
        "structure" => Rule::Structure(item.needed("structure").to_owned()),
        "oscal" => {
            let inner = item.item("oscal")?;
            let versions = inner.text("versions").and_then(|text| {
                let found = VersionReq::parse(text).ok();
                if found.is_none() {
                    inner.fail("versions", "Write versions like \">=1.1.0, <2.0.0\".");
                }
                found
            });
            let model = inner.needed("model").to_owned();
            inner.done();
            Rule::Oscal { model, versions }
        }
        "rootKey" => Rule::RootKey(item.needed("rootKey").to_owned()),
        "rootElement" => {
            if let Some(name) = item.value["rootElement"].as_str() {
                return Some(Rule::RootElement {
                    name: name.to_owned(),
                    namespace: None,
                });
            }
            let inner = item.item("rootElement")?;
            let namespace = inner.text("namespace").map(str::to_owned);
            let name = inner.needed("name").to_owned();
            inner.done();
            Rule::RootElement { name, namespace }
        }
        "jsonSchemaId" => {
            let at = item.at("jsonSchemaId");
            Rule::JsonSchemaId(glob(item.needed("jsonSchemaId"), &at, notes)?)
        }
        "csvHeaders" => {
            let inner = item.item("csvHeaders")?;
            let exactly = inner.has("equals");
            let names = inner.texts(if exactly { "equals" } else { "includes" });
            if names.is_empty() {
                error(
                    notes,
                    &inner.at,
                    "List column headings with includes or equals.",
                );
            }
            inner.done();
            Rule::CsvHeaders { names, exactly }
        }
        "exists" => Rule::Exists(item.whole_path("exists")?),
        "equals" => {
            let inner = item.item("equals")?;
            let path = inner.whole_path("path");
            let value = inner.texts("value").pop();
            inner.done();
            match (path, value) {
                (Some(path), Some(value)) => Rule::Equals(path, value),
                _ => {
                    error(notes, &inner_at(item), "Give a path and a value.");
                    return None;
                }
            }
        }
        "fileGlob" => {
            let at = item.at("fileGlob");
            let texts = item.texts("fileGlob");
            Rule::FileGlob(texts.iter().filter_map(|t| glob(t, &at, notes)).collect())
        }
        "documentTypes" => Rule::DocumentTypes(item.texts("documentTypes")),
        _ => {
            item.fail(name, "There is no such condition.");
            return None;
        }
    })
}

fn inner_at(item: &Item<'_>) -> String {
    item.at("equals")
}

fn matches(view: &Item<'_>) -> Match {
    let Some(item) = view.item("match") else {
        return Match::default();
    };
    let rules = |name: &'static str| -> Vec<Rule> {
        item.items(name, 50).iter().filter_map(rule).collect()
    };
    let found = Match {
        formats: item.formats("formats"),
        document_types: item.texts("documentTypes"),
        all: rules("all"),
        any: rules("any"),
    };
    item.done();
    found
}

fn shape(item: &Item<'_>) -> Shape {
    let format = item.choice("format", Formatter::parse, Formatter::NAMES);
    let badges = item
        .words("badges")
        .into_iter()
        .filter_map(|(value, tone)| {
            let found = Tone::parse(&tone);
            if found.is_none() {
                item.fail("badges", format!("Use one of: {}.", Tone::NAMES.join(", ")));
            }
            Some((value, found?))
        });
    Shape {
        badges: badges.collect(),
        labels: item.words("enumLabels"),
        format: format.unwrap_or_default(),
    }
}

/// `implementation-status` and `dueDate` become words.
pub fn humanize(name: &str) -> String {
    let mut out = String::new();
    let letters: Vec<char> = name.trim_start_matches(['@', '$']).chars().collect();
    for (i, &c) in letters.iter().enumerate() {
        if matches!(c, '-' | '_' | '.' | ' ') {
            if !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
            }
            continue;
        }
        let next_low = letters.get(i + 1).is_some_and(|n| n.is_lowercase());
        let last_low = i > 0 && (letters[i - 1].is_lowercase() || letters[i - 1].is_numeric());
        let last_up = i > 0 && letters[i - 1].is_uppercase();
        let starts = c.is_uppercase() && (last_low || last_up && next_low);
        if starts && !out.ends_with(' ') {
            out.push(' ');
        }
        // Short forms such as URI keep their capitals.
        let word = c.is_uppercase() && !next_low;
        if out.is_empty() {
            out.extend(c.to_uppercase());
        } else if word {
            out.push(c);
        } else {
            out.extend(c.to_lowercase());
        }
    }
    out
}

/// The last name in a path that says something.
fn name_in(path: &str) -> String {
    let steps = path.rsplit('/').map(|s| s.split('[').next().unwrap_or(s));
    let mut names = steps.filter(|s| !matches!(*s, "" | "*" | "**" | "#text" | "." | "value"));
    names.next().map(humanize).unwrap_or_default()
}

fn shown(item: Item<'_>) -> Option<Shown> {
    let path = item.path("path");
    if path.is_none() && !item.has("path") {
        item.fail("path", "\"path\" is needed here.");
    }
    let label = item.text("label").map(str::to_owned);
    let shape = shape(&item);
    item.done();
    let path = path?;
    Some(Shown {
        label: label.unwrap_or_else(|| name_in(path.as_str())),
        path,
        shape,
        link: None,
    })
}

fn all_shown(item: &Item<'_>, name: &'static str) -> Vec<Shown> {
    let items = item.items(name, MAX_FIELDS).into_iter();
    items.filter_map(shown).collect()
}

fn field_type(text: &str) -> Option<FieldType> {
    Some(match text {
        "text" => FieldType::Text,
        "number" => FieldType::Number,
        "boolean" => FieldType::Boolean,
        "date" | "datetime" => FieldType::Date,
        "count" => FieldType::Count,
        "family" => FieldType::Family,
        "distinct" => FieldType::Distinct,
        _ => return None,
    })
}
const FIELD_TYPES: &[&str] = &[
    "text", "number", "boolean", "date", "datetime", "count", "family", "distinct",
];

/// The type a column needs, so that it sorts the way it reads.
fn type_for(format: Formatter) -> FieldType {
    match format {
        Formatter::Date | Formatter::DateTime => FieldType::Date,
        Formatter::Number | Formatter::Bytes | Formatter::Percent => FieldType::Number,
        Formatter::Boolean => FieldType::Boolean,
        Formatter::Count => FieldType::Count,
        Formatter::ControlFamily => FieldType::Family,
        _ => FieldType::Text,
    }
}

fn origin(item: &Item<'_>) -> Option<Origin> {
    if let Some(column) = item.text("column") {
        return Some(Origin::Column(column.to_owned()));
    }
    if !item.has("path") {
        item.fail("path", "Give a path, or a column heading for CSV.");
    }
    item.path("path").map(Origin::Path)
}

impl Dataset {
    fn field(&self, id: &str) -> bool {
        self.definition.fields.iter().any(|f| f.id == id)
            || self.definition.derived.iter().any(|d| d.id == id)
    }

    /// Add a field that a table names by its path.
    fn field_for(&mut self, origin: Origin, kind: FieldType) -> String {
        let same = |f: &&Field| f.origin == origin && f.kind == kind;
        if let Some(found) = self.definition.fields.iter().find(same) {
            return found.id.clone();
        }
        let id = format!("column:{}", self.definition.fields.len());
        self.definition.fields.push(Field {
            id: id.clone(),
            origin,
            kind,
            date_formats: Vec::new(),
            yes: Vec::new(),
            no: Vec::new(),
        });
        id
    }

    pub fn label<'s>(&'s self, field: &'s str) -> &'s str {
        let found = self.labels.iter().find(|(id, _)| id == field);
        found.map_or(field, |(_, label)| label)
    }
}

fn dataset(item: Item<'_>) -> Option<Dataset> {
    let id = item.needed("id").to_owned();
    let source = item.whole_path("source");
    if source.is_none() && !item.has("source") {
        item.fail("source", "\"source\" is needed here.");
    }
    let mut result = Dataset {
        label: item
            .text("label")
            .map_or_else(|| humanize(&id), str::to_owned),
        id,
        key: None,
        labels: Vec::new(),
        definition: Definition {
            source: source?,
            fields: Vec::new(),
            derived: Vec::new(),
        },
    };
    let named = |name: &'static str| {
        let group = item.item(name);
        if group.as_ref().is_some_and(|g| g.value.len() > MAX_FIELDS) {
            item.fail(name, format!("There can be at most {MAX_FIELDS} of these."));
        }
        let pairs = group.into_iter().flat_map(|g| {
            let at = g.at.clone();
            let each = g.value.iter().take(MAX_FIELDS);
            each.map(move |(id, v)| (id.clone(), Item::new(v, format!("{at}/{id}"), item.notes)))
        });
        pairs.filter_map(|(id, item)| Some((id, item?)))
    };
    for (id, field) in named("fields") {
        let kind = field.choice("type", field_type, FIELD_TYPES);
        let made = origin(&field).map(|origin| Field {
            id: id.clone(),
            origin,
            kind: kind.unwrap_or_default(),
            date_formats: field.texts("formats"),
            yes: field.texts("true"),
            no: field.texts("false"),
        });
        let label = field
            .text("label")
            .map_or_else(|| humanize(&id), str::to_owned);
        field.done();
        result.labels.push((id, label));
        result.definition.fields.extend(made);
    }
    for (id, derived) in named("derived") {
        if result.field(&id) {
            error(
                item.notes,
                &derived.at,
                "Another field already has this name.",
            );
        }
        let mut rules = Vec::new();
        for rule in derived.items("rules", 100) {
            let value = rule.needed("value").to_owned();
            if let Some(when) = condition(&rule, "when", &result) {
                rules.push((when, value));
            } else if !rule.has("when") {
                rule.fail("when", "\"when\" is needed here.");
            }
            rule.done();
        }
        let label = derived
            .text("label")
            .map_or_else(|| humanize(&id), str::to_owned);
        let otherwise = derived.text("otherwise").map(str::to_owned);
        derived.done();
        result.labels.push((id.clone(), label));
        result.definition.derived.push(Derived {
            id,
            rules,
            otherwise,
        });
    }
    // A key can be a field's name, a path, or a column heading.
    if let Some(key) = item.get("key") {
        result.key = match key.as_str() {
            Some(name) if result.field(name) => Some(name.to_owned()),
            Some(text) => path_at(text, &item.at("key"), item.notes)
                .map(|p| result.field_for(Origin::Path(p), FieldType::Text)),
            None => item.item("key").and_then(|key| {
                let origin = origin(&key);
                key.done();
                Some(result.field_for(origin?, FieldType::Text))
            }),
        };
    }
    item.done();
    Some(result)
}

fn depth(condition: &Condition) -> usize {
    match condition {
        Condition::All(list) | Condition::Any(list) => {
            1 + list.iter().map(depth).max().unwrap_or(0)
        }
        Condition::Not(inner) => 1 + depth(inner),
        Condition::Field { .. } => 1,
    }
}

fn condition(item: &Item<'_>, name: &'static str, dataset: &Dataset) -> Option<Condition> {
    let value = item.get(name)?;
    let found = match Condition::parse(value, &item.at(name)) {
        Ok(found) => found,
        Err(mistake) => {
            item.notes.borrow_mut().errors.push(mistake);
            return None;
        }
    };
    if depth(&found) > MAX_CONDITION {
        item.fail(
            name,
            format!("Conditions can be nested {MAX_CONDITION} deep."),
        );
    }
    for field in found.fields() {
        if !dataset.field(field) {
            item.fail(name, format!("There is no field called \"{field}\"."));
        }
    }
    Some(found)
}

/// A field named directly, or by the label of a column.
fn field_named(
    item: &Item<'_>,
    name: &'static str,
    dataset: &Dataset,
    columns: &[Column],
) -> Option<String> {
    let text = item.text(name)?;
    if dataset.field(text) {
        return Some(text.to_owned());
    }
    let found = columns.iter().find(|c| c.label == text);
    if found.is_none() {
        item.fail(name, format!("There is no field called \"{text}\"."));
    }
    found.map(|c| c.field.clone())
}

fn column(item: Item<'_>, dataset: &mut Dataset) -> Option<Column> {
    let shape = shape(&item);
    let field = if item.has("field") {
        field_named(&item, "field", dataset, &[])
    } else {
        // `column` here is a CSV heading, as in a dataset.
        origin(&item).map(|o| dataset.field_for(o, type_for(shape.format)))
    };
    let given = item.text("path").or(item.text("column")).map(name_in);
    let label = item.text("label").map(str::to_owned);
    let width = item.choice("width", Width::parse, Width::NAMES);
    item.text("sort");
    item.done();
    let field = field?;
    let label = label
        .or(given)
        .unwrap_or_else(|| dataset.label(&field).to_owned());
    if !dataset.labels.iter().any(|(id, _)| *id == field) {
        dataset.labels.push((field.clone(), label.clone()));
    }
    Some(Column {
        link: None,
        label,
        field,
        width: width.unwrap_or_default(),
        shape,
    })
}

fn sort(
    item: &Item<'_>,
    name: &'static str,
    dataset: &Dataset,
    columns: &[Column],
) -> Option<(String, bool)> {
    let inner = item.item(name)?;
    let by = if inner.has("field") {
        "field"
    } else {
        "column"
    };
    let field = field_named(&inner, by, dataset, columns);
    let down = |text: &str| match text {
        "asc" => Some(false),
        "desc" => Some(true),
        _ => None,
    };
    let down = inner.choice("direction", down, &["asc", "desc"]);
    if field.is_none() && !inner.has(by) {
        inner.fail("field", "\"field\" is needed here.");
    }
    inner.done();
    Some((field?, down.unwrap_or(false)))
}

fn table(item: &Item<'_>, dataset: &mut Dataset) -> TableBody {
    let columns: Vec<Column> = item
        .items("columns", MAX_FIELDS)
        .into_iter()
        .filter_map(|c| column(c, dataset))
        .collect();
    if columns.is_empty() {
        item.fail("columns", "A table needs at least one column.");
    }
    if dataset.key.is_none()
        && let Some(key) = item.path("rowKey")
    {
        dataset.key = Some(dataset.field_for(Origin::Path(key), FieldType::Text));
    }
    let mut detail = Vec::new();
    if let Some(inner) = item.item("detail") {
        detail = all_shown(&inner, "fields");
        inner.text("layout");
        inner.done();
    }
    let group_by = match item.get("groupBy") {
        Some(Value::String(_)) => field_named(item, "groupBy", dataset, &columns),
        Some(_) => item.item("groupBy").and_then(|inner| {
            let kind = type_for(shape(&inner).format);
            let origin = origin(&inner);
            let label = inner.text("label").map(str::to_owned);
            inner.done();
            let id = dataset.field_for(origin?, kind);
            let label = label.unwrap_or_else(|| "Group".to_owned());
            dataset.labels.push((id.clone(), label));
            Some(id)
        }),
        None => None,
    };
    let filters = item.items("filters", 20).into_iter().filter_map(|inner| {
        let by = if inner.has("field") {
            "field"
        } else {
            "column"
        };
        let found = field_named(&inner, by, dataset, &columns);
        inner.text("type");
        inner.done();
        found
    });
    let filters = filters.collect();
    TableBody {
        sort: sort(item, "defaultSort", dataset, &columns),
        columns,
        detail,
        group_by,
        filters,
    }
}

fn measure(item: &Item<'_>, dataset: &Dataset) -> Measure {
    let Some(value) = item.get("measure") else {
        return Measure::Count;
    };
    if value.as_str() == Some("count") {
        return Measure::Count;
    }
    let one = value.as_object().filter(|o| o.len() == 1);
    let pair = one.and_then(|o| o.iter().next());
    let field = pair.and_then(|(_, field)| field.as_str());
    let (Some((name, _)), Some(field)) = (pair, field) else {
        item.fail("measure", "Use count, or a measure and its field.");
        return Measure::Count;
    };
    if !dataset.field(field) {
        item.fail("measure", format!("There is no field called \"{field}\"."));
    }
    let field = field.to_owned();
    match name.as_str() {
        "countDistinct" => Measure::CountDistinct(field),
        "sum" => Measure::Sum(field),
        "min" => Measure::Min(field),
        "max" => Measure::Max(field),
        "average" => Measure::Average(field),
        _ => {
            item.fail(
                "measure",
                "Use count, countDistinct, sum, min, max or average.",
            );
            Measure::Count
        }
    }
}

fn widget(item: Item<'_>, dataset: &mut Dataset) -> Option<Widget> {
    let chart = item.choice("type", Chart::parse, Chart::NAMES);
    if !item.has("type") {
        item.fail("type", "\"type\" is needed here.");
    }
    let chart = chart?;
    let (first, second) = match chart {
        Chart::Matrix => ("rows", Some("columns")),
        Chart::Timeline => ("dateField", None),
        Chart::StackedBar => ("groupBy", Some("stackBy")),
        Chart::Bar | Chart::Donut => ("groupBy", None),
        Chart::Tile | Chart::Table => ("", None),
    };
    let mut named = |name: &'static str| {
        if !item.has(name) {
            item.fail(name, format!("\"{name}\" is needed here."));
        }
        field_named(&item, name, dataset, &[])
    };
    let group = if first.is_empty() { None } else { named(first) };
    let then = second.and_then(&mut named);
    if chart == Chart::Timeline
        && let Some(field) = &group
        && !(dataset.definition.fields.iter()).any(|f| f.id == *field && f.kind == FieldType::Date)
    {
        item.fail("dateField", "This field needs the type date.");
    }
    let bucket = item.choice(
        "bucket",
        Bucket::parse,
        &["day", "week", "month", "quarter", "year"],
    );
    let columns: Vec<Column> = if chart == Chart::Table {
        let columns = item.items("columns", 20).into_iter();
        columns.filter_map(|c| column(c, dataset)).collect()
    } else {
        Vec::new()
    };
    if chart == Chart::Table && columns.is_empty() {
        item.fail("columns", "A table needs at least one column.");
    }
    let made = Widget {
        chart,
        label: item.needed("label").to_owned(),
        note: item.owned("note"),
        tone: item
            .choice("tone", Tone::parse, Tone::NAMES)
            .unwrap_or_default(),
        filter: condition(&item, "filter", dataset),
        measure: measure(&item, dataset),
        of_total: item.flag("ofTotal"),
        group,
        then,
        bucket: if chart == Chart::Timeline {
            bucket.or(Some(Bucket::Month))
        } else {
            bucket
        },
        order: item.texts("order"),
        then_order: item.texts("stackOrder"),
        labels: item.words("labels"),
        then_labels: item.words("stackLabels"),
        limit: item.number("limit", 1, 1000),
        sort: sort(&item, "sort", dataset, &columns),
        columns,
        span: item.number("span", 1, 4).unwrap_or(1),
    };
    item.done();
    Some(made)
}

const LAYOUTS: &[&str] = &[
    "fields",
    "table",
    "dashboard",
    "list",
    "tree",
    "cards",
    "text",
];

struct Reading {
    datasets: Vec<Dataset>,
    ids: HashSet<String>,
}

impl Reading {
    fn section(&mut self, item: Item<'_>, level: usize) -> Option<Section> {
        let id = item.needed("id").to_owned();
        if !id.is_empty() && !self.ids.insert(id.clone()) {
            item.fail("id", "Another section already has this id.");
        }
        if self.ids.len() > MAX_SECTIONS {
            item.fail(
                "id",
                format!("There can be at most {MAX_SECTIONS} sections."),
            );
            return None;
        }
        let layout = item.text("layout");
        let source = item.whole_path("source");
        let named = item.text("dataset").map(str::to_owned);
        let mut filter = None;
        let mut dataset = None;
        let body = match layout {
            Some("table" | "dashboard") => {
                let at = match &named {
                    Some(name) => self.datasets.iter().position(|d| d.id == *name),
                    None => {
                        // A table over a source is a dataset of its own.
                        let made = source.clone().map(|source| Dataset {
                            id: format!("table:{id}"),
                            label: item.owned("label"),
                            key: None,
                            labels: Vec::new(),
                            definition: Definition {
                                source,
                                fields: Vec::new(),
                                derived: Vec::new(),
                            },
                        });
                        self.datasets.extend(made);
                        source.as_ref().map(|_| self.datasets.len() - 1)
                    }
                };
                let Some(at) = at else {
                    item.fail("dataset", "Name a dataset of this view, or give a source.");
                    return None;
                };
                let records = &mut self.datasets[at];
                let body = if layout == Some("table") {
                    Body::Table(table(&item, records))
                } else {
                    let widgets = item.items("widgets", MAX_WIDGETS).into_iter();
                    Body::Dashboard {
                        widgets: widgets.filter_map(|w| widget(w, records)).collect(),
                        columns: item.number("columns", 1, 4).unwrap_or(3),
                    }
                };
                filter = condition(&item, "filter", records);
                dataset = Some(records.id.clone());
                body
            }
            Some("fields") => Body::Fields {
                fields: all_shown(&item, "fields"),
            },
            Some("cards") => Body::Cards {
                fields: all_shown(&item, "fields"),
            },
            Some("list") => Body::List,
            Some("tree") => Body::Tree,
            Some("text") => Body::Text {
                format: shape(&item).format,
            },
            None if item.has("sections") => Body::Group,
            Some(_) => {
                item.fail("layout", format!("Use one of: {}.", LAYOUTS.join(", ")));
                return None;
            }
            None => {
                item.fail("layout", "\"layout\" is needed here.");
                return None;
            }
        };
        if source.is_none() && dataset.is_none() && !matches!(body, Body::Group) {
            item.fail("source", "\"source\" is needed here.");
        }
        let sections = if level < MAX_NESTED {
            let inner = item.items("sections", MAX_SECTIONS).into_iter();
            inner.filter_map(|s| self.section(s, level + 1)).collect()
        } else {
            Vec::new()
        };
        let made = Section {
            label: item
                .text("label")
                .map_or_else(|| humanize(&id), str::to_owned),
            id,
            formats: item.formats("formats"),
            collapsed: item.flag("collapsed"),
            empty_text: item.owned("emptyText"),
            source: source.or_else(|| FPath::parse("/").ok())?,
            dataset,
            filter,
            body,
            sections,
        };
        // Read when comments and charts of a single table are built.
        for later in ["anchor", "charts"] {
            item.get(later);
        }
        item.done();
        Some(made)
    }

    fn pages(&mut self, view: &Item<'_>) -> Vec<Page> {
        let mut pages = Vec::new();
        let mut ids = HashSet::new();
        for page in view.items("pages", 20) {
            let id = page.needed("id").to_owned();
            if !ids.insert(id.clone()) {
                page.fail("id", "Another page already has this id.");
            }
            let sections = page.items("sections", MAX_SECTIONS).into_iter();
            let sections: Vec<_> = sections.filter_map(|s| self.section(s, 1)).collect();
            pages.push(Page {
                label: page
                    .text("label")
                    .map_or_else(|| humanize(&id), str::to_owned),
                id,
                sections,
            });
            page.done();
        }
        let own = view.items("sections", MAX_SECTIONS).into_iter();
        let own: Vec<_> = own.filter_map(|s| self.section(s, 1)).collect();
        if pages.is_empty() && !own.is_empty() {
            pages.push(Page {
                id: "main".into(),
                label: "View".into(),
                sections: own,
            });
        } else if !own.is_empty() {
            view.fail("sections", "Put sections inside the pages.");
        } else if pages.is_empty() && view.list_is_empty("sections") {
            view.fail("sections", "A view needs at least one section.");
        }
        add_missing_tables(&mut pages, &self.datasets);
        pages
    }
}

/// Mark the fields a link to another file is about.
fn cross_link(item: Item<'_>, pages: &mut [Page], datasets: &[Dataset]) {
    fn mark(
        sections: &mut [Section],
        datasets: &[Dataset],
        field: &FPath,
        link: &CrossLink,
    ) -> bool {
        let mut found = false;
        for section in sections {
            // A table without a list of details shows its columns there.
            if let Body::Table(table) = &mut section.body
                && table.detail.is_empty()
                && let Some(dataset) = datasets
                    .iter()
                    .find(|d| Some(&d.id) == section.dataset.as_ref())
            {
                let of = |id: &str| dataset.definition.fields.iter().find(|f| f.id == id);
                let is_it = |c: &&mut Column| {
                    of(&c.field).is_some_and(|f| matches!(&f.origin, Origin::Path(p) if p == field))
                };
                for column in table.columns.iter_mut().filter(is_it) {
                    column.link = Some(link.clone());
                    found = true;
                }
            }
            let shown = match &mut section.body {
                Body::Fields { fields } | Body::Cards { fields } => fields.as_mut_slice(),
                Body::Table(table) => &mut table.detail,
                _ => &mut [],
            };
            for shown in shown.iter_mut().filter(|s| s.path == *field) {
                shown.link = Some(link.clone());
                found = true;
            }
            found |= mark(&mut section.sections, datasets, field, link);
        }
        found
    }
    item.needed("id");
    let label = item.text("label").map(str::to_owned);
    item.needed("field");
    let field = item.path("field");
    if let Some(target) = item.item("target") {
        let document_type = target.needed("documentType").to_owned();
        let same = |text: &str| match text {
            "current" => Some(false),
            "same-period" => Some(true),
            _ => None,
        };
        let same_period = target.choice("version", same, &["current", "same-period"]);
        target.needed("idKind");
        let id_kind = target.choice("idKind", IdKind::parse, IdKind::NAMES);
        let link = CrossLink {
            label: label.unwrap_or_else(|| format!("Open in {document_type}")),
            document_type,
            same_period: same_period.unwrap_or_default(),
            id_kind: id_kind.unwrap_or_default(),
            view: target.text("schema").map(str::to_owned),
        };
        target.done();
        let is_shown = field.is_none_or(|field| {
            let marks = pages
                .iter_mut()
                .map(|p| mark(&mut p.sections, datasets, &field, &link));
            marks.fold(false, |found, one| found | one)
        });
        if !is_shown {
            item.notes.borrow_mut().warnings.push(Mistake {
                at: item.at("field"),
                message: "No part of this view shows this field, so the link is never offered."
                    .into(),
            });
        }
    } else if !item.has("target") {
        item.fail("target", "\"target\" is needed here.");
    }
    item.done();
}

/// A dashboard whose records have no table gets a plain one, so that every
/// number still opens what it counts.
fn add_missing_tables(pages: &mut [Page], datasets: &[Dataset]) {
    fn has(sections: &[Section], id: &str, table: bool) -> bool {
        sections.iter().any(|s| {
            let kind = match s.body {
                Body::Table(_) => table,
                Body::Dashboard { .. } => !table,
                _ => false,
            };
            kind && s.dataset.as_deref() == Some(id) || has(&s.sections, id, table)
        })
    }
    for dataset in datasets {
        if pages.iter().any(|p| has(&p.sections, &dataset.id, true)) {
            continue;
        }
        let shown = |p: &&mut Page| has(&p.sections, &dataset.id, false);
        let Some(page) = pages.iter_mut().find(shown) else {
            continue;
        };
        let definition = &dataset.definition;
        let fields = definition.fields.iter().map(|f| (&f.id, f.kind));
        let derived = definition.derived.iter();
        let derived = derived.map(|d| (&d.id, FieldType::Text));
        let columns: Vec<Column> = fields
            .chain(derived)
            .map(|(id, kind)| Column {
                link: None,
                field: id.clone(),
                label: dataset.label(id).to_owned(),
                width: Width::default(),
                shape: Shape {
                    format: match kind {
                        FieldType::Date => Formatter::DateTime,
                        FieldType::Number => Formatter::Number,
                        FieldType::Boolean => Formatter::Boolean,
                        FieldType::Count => Formatter::Count,
                        FieldType::Family => Formatter::ControlFamily,
                        FieldType::Text | FieldType::Distinct => Formatter::Text,
                    },
                    ..Shape::default()
                },
            })
            .collect();
        if columns.is_empty() {
            continue;
        }
        page.sections.push(Section {
            id: format!("records:{}", dataset.id),
            label: "Records".into(),
            formats: Vec::new(),
            collapsed: false,
            empty_text: String::new(),
            source: definition.source.clone(),
            dataset: Some(dataset.id.clone()),
            filter: None,
            body: Body::Table(TableBody {
                columns,
                detail: Vec::new(),
                sort: None,
                group_by: None,
                filters: Vec::new(),
            }),
            sections: Vec::new(),
        });
    }
}

fn needed(at: &str, value: &Value, notes: &Notes) -> Option<Needed> {
    let (path, list) = match value {
        Value::String(text) => (path_at(text, at, notes)?, None),
        _ => {
            let item = Item::new(value, at.to_owned(), notes)?;
            let kind = |text: &str| match text {
                "array" => Some(true),
                "object" => Some(false),
                _ => None,
            };
            let list = item.choice("kind", kind, &["array", "object"]);
            let path = item.whole_path("path");
            item.done();
            (path?, list)
        }
    };
    Some(Needed {
        label: name_in(path.as_str()),
        path,
        list,
    })
}

fn joined(source: &FPath, inner: &FPath) -> Option<FPath> {
    if inner.is_absolute() || inner.as_str() == "." {
        return None;
    }
    let source = source.as_str().trim_end_matches('/');
    FPath::parse(&format!("{source}/{}", inner.as_str())).ok()
}

/// What the view needs, worked out from what it uses.
fn usual_fit(datasets: &[Dataset]) -> Fit {
    let mut fit = Fit {
        min_share: MIN_SHARE,
        sample: SAMPLE,
        ..Fit::default()
    };
    for dataset in datasets {
        let source = &dataset.definition.source;
        // The list itself is needed. It may well be empty.
        let list = source.as_str().strip_suffix("/*").filter(|l| !l.is_empty());
        if let Some(path) = list.and_then(|l| FPath::parse(l).ok()) {
            fit.required.push(Needed {
                label: name_in(path.as_str()),
                path,
                list: Some(true),
            });
        }
        for field in &dataset.definition.fields {
            let Origin::Path(inner) = &field.origin else {
                continue;
            };
            if let Some(path) = joined(source, inner) {
                fit.expected.push(Needed {
                    label: dataset.label(&field.id).to_owned(),
                    path,
                    list: None,
                });
            }
        }
        fit.watch.push(source.clone());
    }
    fit
}

fn fit(view: &Item<'_>, datasets: &[Dataset]) -> Fit {
    let mut fit = usual_fit(datasets);
    let Some(item) = view.item("fit") else {
        return fit;
    };
    let list = |name: &'static str| -> Vec<Needed> {
        let list = item.list(name, 500).into_iter();
        list.filter_map(|(at, v)| needed(&at, v, item.notes))
            .collect()
    };
    if item.has("required") {
        fit.required = list("required");
    }
    if item.has("expected") {
        fit.expected = list("expected");
    }
    if let Some(new) = item.item("newFields") {
        if new.has("watch") {
            let at = new.at("watch");
            let texts = new.texts("watch");
            let paths = texts.iter().filter_map(|t| path_at(t, &at, item.notes));
            fit.watch = paths.collect();
        }
        if let Some(share) = new.get("minShare") {
            match share.as_f64().filter(|s| (0.0..=1.0).contains(s)) {
                Some(share) => fit.min_share = share,
                None => new.fail("minShare", "Use a number from 0 to 1."),
            }
        }
        new.done();
    }
    if let Some(sample) = item.number("sample", 1, 100_000) {
        fit.sample = sample as usize;
    }
    item.done();
    fit
}

/// Read a view. `extends` must have been applied already.
pub fn parse(value: &Value) -> (Option<View>, Report) {
    let notes = Notes::default();
    let view = read(value, &notes);
    let report = notes.into_inner();
    (view.filter(|_| report.errors.is_empty()), report)
}

fn read(value: &Value, notes: &Notes) -> Option<View> {
    let item = Item::new(value, String::new(), notes)?;
    match item.text("apiVersion") {
        Some(API_VERSION) => {}
        Some(_) => {
            item.fail(
                "apiVersion",
                "This view is for another version of Foliolight.",
            );
            return None;
        }
        None => item.fail(
            "apiVersion",
            format!("Start with apiVersion: {API_VERSION}."),
        ),
    }
    if item.text("kind").is_some_and(|k| k != "ViewSchema") {
        item.fail("kind", "This should be ViewSchema.");
    }
    if item.has("extends") {
        item.fail("extends", "The view this one builds on was not found.");
    }
    item.get("extends");
    let about = item.item("metadata");
    let Some(about) = about else {
        if !item.has("metadata") {
            item.fail("metadata", "\"metadata\" is needed here.");
        }
        return None;
    };
    let id = about.needed("id").to_owned();
    if !id.is_empty() && !is_id(&id) {
        about.fail("id", "Write the id like publisher/name, in small letters.");
    }
    let version = about.needed("version");
    let version = Version::parse(version).unwrap_or_else(|_| {
        if !version.is_empty() {
            about.fail("version", "Write the version like 1.2.0.");
        }
        Version::new(0, 0, 0)
    });
    let name = about.text("name").or(about.text("title"));
    let name = name.map_or_else(|| id.clone(), str::to_owned);
    let description = about.owned("description");
    about.get("license");
    about.get("homepage");
    about.done();

    let datasets = item.items("datasets", 20).into_iter();
    let datasets: Vec<Dataset> = datasets.filter_map(dataset).collect();
    let mut seen = HashSet::new();
    for (i, dataset) in datasets.iter().enumerate() {
        if !seen.insert(&dataset.id) {
            let at = format!("/datasets/{i}/id");
            error(notes, &at, "Another dataset already has this id.");
        }
    }
    let mut reading = Reading {
        datasets,
        ids: HashSet::new(),
    };
    let mut pages = reading.pages(&item);
    let datasets = reading.datasets;

    let (mut title, mut summary) = (None, Vec::new());
    if let Some(display) = item.item("display") {
        title = display.whole_path("title");
        summary = all_shown(&display, "summary");
        display.done();
    }
    let mut hidden = Vec::new();
    for (at, path) in item.list("hidden", 1000) {
        match path.as_str() {
            Some(text) => hidden.extend(path_at(text, &at, notes)),
            None => error(notes, &at, "This should be text."),
        }
    }
    let structure = item.item("structureSchema").and_then(|s| {
        s.text("kind");
        s.get("appliesWhen");
        let file = s.text("file").map(str::to_owned);
        s.done();
        file
    });
    let priority = item.get("priority").and_then(|p| {
        if p.as_i64().is_none() {
            item.fail("priority", "Use a whole number.");
        }
        p.as_i64()
    });
    if let Some(links) = item.item("links") {
        // Safety rules for links always come from the app.
        links.get("remoteUrls");
        links.get("localFiles");
        let mut seen = HashSet::new();
        for link in links.items("crossDocument", 50) {
            if link
                .text("id")
                .is_some_and(|id| !seen.insert(id.to_owned()))
            {
                link.fail("id", "Another link has this id already.");
            }
            cross_link(link, &mut pages, &datasets);
        }
        links.done();
    }
    item.get("attachments");
    let view = View {
        id,
        name,
        version,
        description,
        priority: priority.unwrap_or(0),
        matches: matches(&item),
        title,
        summary,
        fit: fit(&item, &datasets),
        datasets,
        pages,
        hidden,
        structure,
        version_field: item.whole_path("versionField"),
    };
    item.done();
    Some(view)
}
