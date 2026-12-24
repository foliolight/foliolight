// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Showing an open file with a view: which views suit it, its records, the
//! numbers on a dashboard, and one record in full.

use crate::builder::PLAIN;
use crate::failure::{Answer, Failure};
use crate::images;
use crate::libraries::{self, LOOSE};
use crate::session::Session;
use crate::tables::{conditions, now, unknown};
use crate::{Service, read, shelf};
use foliolight_core::condition::Condition;
use foliolight_core::config::{Binding, BindingMatch};
use foliolight_core::dataset::{
    Bucket, Cell, Field, FieldType, Group, GroupKind, Grouping, Measure, Table,
};
use foliolight_core::detect::{Difference, Findings, Recognition};
use foliolight_core::document::{Document, Format};
use foliolight_core::fpath::Path as FPath;
use foliolight_core::pack::{Installed, Shelf};
use foliolight_core::parsers::node::{Flow, Kind};
use foliolight_core::parsers::root_scan::Budget;
use foliolight_core::structure::Effort;
use foliolight_core::tree::Tree;
use foliolight_core::view::{Body, Chart, Dataset, Facts, Formatter, Section, Shown, View, Widget};
use serde::Deserialize;
use serde_json::{Value, json};
use std::cmp::Reverse;
use std::sync::Arc;

const MAX_ROWS: usize = 500;
/// Groups shown for one field. The rest are counted together.
const MAX_GROUPS: usize = 200;
/// Bars for one column of a table. The rest are counted together.
const MAX_BARS: usize = 20;
/// Months or quarters side by side before a longer period is used.
const MAX_PERIODS: usize = 24;
/// Values shown for one label, and items in one list or set of cards.
pub const MAX_VALUES: usize = 200;
/// Embedded files read out of one record.
const MAX_PICTURES: usize = 10;

#[derive(Deserialize)]
struct OfView {
    view: String,
}

#[derive(Deserialize)]
struct OfSection {
    view: String,
    section: String,
    #[serde(default)]
    filters: Vec<Value>,
}

/// The records of a table, counted by one of its columns.
#[derive(Deserialize)]
struct ChartAsked {
    view: String,
    dataset: String,
    field: String,
    #[serde(default)]
    filters: Vec<Value>,
    #[serde(default)]
    search: String,
}

#[derive(Deserialize)]
struct Bind {
    /// `None` forgets the choice.
    view: Option<String>,
    /// Only files with this name pattern, not the whole folder.
    #[serde(default)]
    pattern: Option<String>,
}

#[derive(Deserialize, Clone)]
pub struct RowsAsked {
    pub view: String,
    pub dataset: String,
    #[serde(default)]
    pub filters: Vec<Value>,
    #[serde(default)]
    pub search: String,
    /// A field, and whether the largest comes first.
    #[serde(default)]
    pub sort: Option<(String, bool)>,
    /// Keep rows with the same value of this field together.
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub fields: Vec<String>,
    #[serde(default)]
    from: usize,
    #[serde(default)]
    count: usize,
    /// A record whose position among these rows is wanted.
    #[serde(default)]
    row: Option<u32>,
}

#[derive(Deserialize)]
struct ValuesAsked {
    view: String,
    dataset: String,
    field: String,
    #[serde(default)]
    filters: Vec<Value>,
}

#[derive(Deserialize)]
struct RecordAsked {
    view: String,
    section: String,
    row: usize,
}

#[derive(Deserialize)]
struct CheckAsked {
    format: String,
}

/// A value for the window. Not stated is null, and a value of the wrong type
/// is marked, so neither can be mistaken for the real thing.
fn cell(cell: &Cell) -> Value {
    match cell {
        Cell::Missing => Value::Null,
        Cell::Unreadable(text) => json!({ "unreadable": text }),
        _ => json!(cell.text()),
    }
}

fn group(found: &Group) -> Value {
    json!({
        "kind": match found.kind {
            GroupKind::Value => "value",
            GroupKind::Other => "other",
            GroupKind::NotStated => "not-stated",
            GroupKind::Unreadable => "unreadable",
        },
        "value": found.value,
        "rows": found.rows,
        "measure": found.measure,
        "filter": found.condition.to_json(),
        "parts": found.parts.iter().map(group).collect::<Vec<_>>(),
    })
}

fn field_type(field: &Field) -> &'static str {
    match field.kind {
        FieldType::Text | FieldType::Family | FieldType::Distinct => "text",
        FieldType::Number | FieldType::Count => "number",
        FieldType::Boolean => "boolean",
        FieldType::Date => "date",
    }
}

fn describe_dataset(dataset: &Dataset) -> Value {
    let fields = dataset.definition.fields.iter();
    let fields =
        fields.map(|f| json!({"id": f.id, "label": dataset.label(&f.id), "type": field_type(f)}));
    let derived = dataset.definition.derived.iter();
    let derived =
        derived.map(|d| json!({"id": d.id, "label": dataset.label(&d.id), "type": "text"}));
    json!({
        "id": dataset.id,
        "label": dataset.label,
        "key": dataset.key,
        "fields": fields.chain(derived).collect::<Vec<_>>(),
    })
}

fn describe_view(installed: &Installed) -> Value {
    json!({
        "id": installed.view.id,
        "name": installed.view.name,
        "description": installed.view.description,
        "version": installed.view.version,
        "pack": installed.pack,
        "own": installed.pack.is_none(),
        "trust": shelf::trust_word(installed.trust),
    })
}

pub fn plain(tree: &Tree) -> Value {
    // <property name="a">b</property> says what JSON writes as two keys.
    if tree.kind == Kind::Element
        && let [name, text] = tree.children.as_slice()
        && (name.kind, name.name.as_deref()) == (Kind::Attribute, Some("name"))
        && text.kind == Kind::Text
    {
        return json!({"name": name.text, "value": text.text});
    }
    // An XML element can say everything in attributes and have no text.
    if tree.kind == Kind::Element && tree.scalar().is_none_or(|t| t.trim().is_empty()) {
        let attributes = tree.children.iter().filter(|c| c.kind == Kind::Attribute);
        let found: serde_json::Map<_, _> = attributes
            .map(|c| (c.name.clone().unwrap_or_default(), json!(c.text)))
            .collect();
        if !found.is_empty() {
            return Value::Object(found);
        }
    }
    tree.scalar().map_or_else(|| tree.to_json(), |t| json!(t))
}

/// Every value a path leads to. Lists give their items.
fn values(path: &FPath, record: &Tree) -> Vec<Value> {
    let found = path.select(record).into_iter();
    let each = found.flat_map(|tree| match tree.kind {
        Kind::Array => tree.children.iter().collect(),
        _ => vec![tree],
    });
    let each = each.map(plain).filter(|v| !is_empty(v));
    each.take(MAX_VALUES).collect()
}

pub fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.trim().is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(fields) => fields.is_empty(),
        _ => false,
    }
}

fn in_record(fields: &[Shown], record: &Tree, most: u64) -> Value {
    let each = fields.iter().map(|f| {
        let mut value = json!(f);
        value["values"] = if f.shape.format == Formatter::Image {
            let found = f.path.select(record).into_iter();
            let found = found.filter_map(|tree| images::embedded(tree, most));
            found.take(MAX_PICTURES).collect()
        } else {
            json!(values(&f.path, record))
        };
        value
    });
    each.collect()
}

/// Values a path leads to from the top of the file.
fn from_top(document: &Document, path: &FPath) -> Answer<Vec<Value>> {
    let mut found = Vec::new();
    document.records(path, &mut |tree| {
        let value = plain(&tree);
        if !is_empty(&value) {
            found.push(value);
        }
        if found.len() < MAX_VALUES {
            Flow::Continue
        } else {
            Flow::Stop
        }
    })?;
    Ok(found)
}

fn difference(found: &Difference) -> Value {
    match found {
        Difference::Missing(field) => json!({"kind": "missing", "field": field}),
        Difference::WrongType { field, found } => json!({
            "kind": "wrong-type", "field": field, "found": crate::session::kind_name(*found),
        }),
        Difference::Unknown(field) => json!({"kind": "unknown", "field": field}),
    }
}

/// What a file looks like, for the window.
pub fn describe_findings(shelf: &Shelf, findings: &Findings) -> Value {
    let name = |id: &str| {
        let found = shelf.known.format(id);
        found.map_or_else(|| id.to_owned(), |f| f.name.clone())
    };
    let mut value = match &findings.recognition {
        Recognition::Matches { format } => json!({
            "result": if findings.issues.is_empty() { "matches" } else { "looks-like" },
            "formats": [{"id": format, "name": name(format), "differences": []}],
            "partial": false,
        }),
        Recognition::LooksLike {
            candidates,
            partial,
        } => json!({
            "result": "looks-like",
            "formats": candidates.iter().map(|c| json!({
                "id": c.format,
                "name": name(&c.format),
                "differences": c.differences.iter().map(difference).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "partial": partial,
        }),
        Recognition::NotRecognized => {
            json!({"result": "not-recognized", "formats": [], "partial": false})
        }
    };
    value["otherVersion"] = json!(findings.other_version);
    let issues = findings.issues.iter().take(20);
    value["issues"] = issues.map(issue).collect();
    value
}

fn issue(issue: &foliolight_core::structure::Issue) -> Value {
    json!({"address": issue.address, "line": issue.line, "message": issue.message})
}

/// Formats a file has the structure of, as view rules see it. A file that only
/// resembles a format is offered its view, and the window says how it differs.
fn structures(findings: &Findings) -> Vec<String> {
    match &findings.recognition {
        Recognition::Matches { format } => vec![format.clone()],
        Recognition::LooksLike { candidates, .. } => {
            candidates.iter().map(|c| c.format.clone()).collect()
        }
        Recognition::NotRecognized => Vec::new(),
    }
}

/// How a file compares with the known formats, and the views made for it.
pub fn suit<'s>(
    shelf: &'s Shelf,
    document: &Document,
    file_name: &str,
    document_type: Option<&str>,
) -> Answer<(Findings, Vec<&'s Installed>)> {
    suit_knowing(shelf, document, file_name, document_type, Vec::new())
}

/// The same, where the file is already known to have these formats.
fn suit_knowing<'s>(
    shelf: &'s Shelf,
    document: &Document,
    file_name: &str,
    document_type: Option<&str>,
    mut known: Vec<String>,
) -> Answer<(Findings, Vec<&'s Installed>)> {
    let budget = Budget::default();
    let findings = shelf.known.examine(document, &budget)?;
    let root = document.root_fields(&budget)?;
    let declared = document.declared_schema(&root)?;
    let oscal = foliolight_core::oscal::identify(document).ok().flatten();
    known.extend(structures(&findings));
    let matching = shelf.matching(&Facts {
        document,
        file_name,
        document_type,
        oscal: oscal.as_ref(),
        root: &root,
        declared: declared.as_deref(),
        structures: &known,
    })?;
    Ok((findings, matching))
}

pub fn find_view<'s>(shelf: &'s Shelf, id: &str) -> Answer<&'s View> {
    let found = shelf.get(id).map(|i| &i.view);
    found.ok_or_else(|| Failure::with("no-view", id))
}

pub fn find_dataset<'v>(view: &'v View, id: &str) -> Answer<&'v Dataset> {
    let found = view.dataset(id);
    found.ok_or_else(|| Failure::with("bad-request", format!("no dataset {id}")))
}

pub fn find_section<'v>(view: &'v View, id: &str) -> Answer<&'v Section> {
    let found = view.sections().into_iter().find(|s| s.id == id);
    found.ok_or_else(|| Failure::with("bad-request", format!("no section {id}")))
}

pub fn waiting(read: u64) -> Value {
    json!({ "waiting": true, "read": read })
}

/// Which rows pass the filters and hold the text searched for.
fn passing(table: &Table, dataset: &Dataset, filters: &[Value], search: &str) -> Answer<Vec<bool>> {
    let mut mask = table.select(&conditions(filters)?).map_err(unknown)?;
    let text = search.trim();
    if !text.is_empty() {
        let fields = dataset.definition.fields.iter().map(|f| f.id.as_str());
        let derived = dataset.definition.derived.iter().map(|d| d.id.as_str());
        let fields: Vec<&str> = fields.chain(derived).collect();
        let found = table.search(text, &fields).map_err(unknown)?;
        for (slot, fits) in mask.iter_mut().zip(found) {
            *slot &= fits;
        }
    }
    Ok(mask)
}

/// When there are more values than bars, the ones with the most records come
/// first. What is not stated or not readable always keeps its own bar.
fn most_common(mut groups: Vec<Group>) -> Vec<Group> {
    if groups.len() > MAX_BARS {
        let is_value = |g: &Group| g.kind == GroupKind::Value;
        groups.sort_by_key(|g| (is_value(g), Reverse(g.rows)));
        let special = groups.iter().filter(|g| !is_value(g)).count();
        // Shown last, as in every other chart.
        groups[..MAX_BARS].rotate_left(special.min(MAX_BARS));
    }
    groups
}

/// Rows a question selects, in order.
pub fn select(table: &Table, dataset: &Dataset, asked: &RowsAsked) -> Answer<Vec<u32>> {
    let mask = passing(table, dataset, &asked.filters, &asked.search)?;
    let group = asked.group.as_ref().map(|f| (f.as_str(), false));
    let sort = asked.sort.as_ref().map(|(f, down)| (f.as_str(), *down));
    let sort: Vec<_> = group.into_iter().chain(sort).collect();
    table.rows(&mask, &sort).map_err(unknown)
}

fn widget(table: &Table, widget: &Widget, base: &Condition) -> Answer<Value> {
    let mut all = vec![base.clone()];
    all.extend(widget.filter.clone());
    let before = table.select(base).map_err(unknown)?;
    let mask = table.select(&Condition::All(all)).map_err(unknown)?;
    let count = |mask: &[bool]| mask.iter().filter(|m| **m).count();
    let mut value = json!({"rows": count(&mask), "total": count(&before)});
    let Some(by) = &widget.group else {
        if widget.chart == Chart::Table {
            let sort = widget.sort.as_ref().map(|(f, down)| (f.as_str(), *down));
            let sort: Vec<_> = sort.into_iter().collect();
            let rows = table.rows(&mask, &sort).map_err(unknown)?;
            let most = widget.limit.unwrap_or(10) as usize;
            let fields: Vec<String> = widget.columns.iter().map(|c| c.field.clone()).collect();
            let rows = rows.into_iter().take(most);
            let rows = rows.map(|row| one_row(table, row, &fields));
            value["table"] = rows.collect::<Answer<_>>()?;
        } else {
            value["measure"] = json!(table.measure(&mask, &widget.measure).map_err(unknown)?);
        }
        return Ok(value);
    };
    let grouping = |field: &String, order: &Vec<String>, bucket| Grouping {
        field: field.clone(),
        bucket,
        order: order.clone(),
    };
    let first = grouping(by, &widget.order, widget.bucket);
    let then = widget.then.as_ref();
    let then = then.map(|f| grouping(f, &widget.then_order, None));
    let groups = table
        .groups(&mask, &first, then.as_ref(), &widget.measure)
        .map_err(unknown)?;
    let most = widget
        .limit
        .map_or(MAX_GROUPS, |l| (l as usize).min(MAX_GROUPS));
    let left: usize = groups.iter().skip(most).map(|g| g.rows).sum();
    value["groups"] = groups.iter().take(most).map(group).collect();
    // Never leave records out of a chart without saying so.
    value["left"] = json!({"groups": groups.len().saturating_sub(most), "rows": left});
    value["counts"] = json!(widget.measure == Measure::Count);
    Ok(value)
}

fn one_row(table: &Table, row: u32, fields: &[String]) -> Answer<Value> {
    let place = table.place(row as usize);
    let cells = fields
        .iter()
        .map(|f| table.cell(row as usize, f).map(cell).map_err(unknown));
    Ok(json!({
        "row": row,
        "line": place.line,
        "cells": cells.collect::<Answer<Vec<_>>>()?,
    }))
}

impl Service {
    fn most_embedded(&self) -> u64 {
        u64::from(self.state().settings.config.limits.max_attachment_mb) * 1024 * 1024
    }

    /// Every view in use. Built when first needed and again after a change.
    pub(crate) fn shelf(&self) -> Arc<Shelf> {
        self.built().0
    }

    /// The views in use, with the packs from outside that they come from.
    pub(crate) fn built(&self) -> (Arc<Shelf>, Arc<shelf::Outside>) {
        let ready = || self.state().shelf.clone();
        if let Some(built) = ready() {
            return built;
        }
        // Those who ask meanwhile wait for this one, and do not build their own.
        let _turn = self.shelf_turn.lock();
        if let Some(built) = ready() {
            return built;
        }
        let (settings, changes) = {
            let state = self.state();
            (state.settings.clone(), state.shelf_changes)
        };
        // Not while holding the lock: packs may be on a slow network share.
        let data = self.folders.readable();
        let outside = Arc::new(crate::packs::active(&settings, data));
        let shelf = Arc::new(shelf::build_with(&settings, data, &outside));
        let mut state = self.state();
        if state.shelf_changes == changes {
            state.shelf = Some((Arc::clone(&shelf), Arc::clone(&outside)));
        }
        (shelf, outside)
    }

    pub(crate) fn view_call(&self, command: &str, args: Value) -> Answer<Value> {
        let session = self.session(&args)?;
        match command {
            "views" => self.views(&session),
            "bindView" => self.bind(&session, read(args)?),
            "view" => self.view(&session, &read::<OfView>(args)?.view),
            "rows" => self.rows(&session, &read(args)?),
            "values" => self.values(&session, &read(args)?),
            "chart" => self.chart(&session, &read(args)?),
            "dashboard" => self.dashboard(&session, &read(args)?),
            "record" => self.record(&session, &read(args)?),
            "section" => self.section(&session, &read(args)?),
            "shownAt" => self.shown_at(&session, args),
            "structure" => self.structure(&session, &read(args)?),
            _ => Err(Failure::with("unknown-command", command)),
        }
    }

    /// The table of a dataset, or how far reading it has come.
    pub(crate) fn table(
        &self,
        session: &Session,
        view: &View,
        dataset: &Dataset,
    ) -> Answer<Result<Arc<Table>, u64>> {
        self.records(session, view, dataset)?.table()
    }

    pub(crate) fn records(
        &self,
        session: &Session,
        view: &View,
        dataset: &Dataset,
    ) -> Answer<Arc<crate::tables::Records>> {
        if view.id.starts_with(crate::builder::DRAFT) {
            return session.draft_records(&view.datasets, &dataset.definition);
        }
        let key = format!("{}@{} {}", view.id, view.version, dataset.id);
        session.records(key, &dataset.definition)
    }

    /// Views for this file, best first, and the one its folder uses.
    fn views(&self, session: &Session) -> Answer<Value> {
        let document = session.document()?;
        let shelf = self.shelf();
        let place = self.place(&session.library)?;
        let (_, inside) = place.split(&session.relative);
        let folder = inside.rsplit_once('/').map_or("", |p| p.0);
        let types: Vec<&str> = folder.split('/').filter(|n| !n.is_empty()).collect();
        let document_type = place.rules.document_type(&types);
        let name = session.relative.rsplit('/').next().unwrap_or_default();
        let (findings, matching) = suit(&shelf, &document, name, document_type)?;
        let bound = {
            let state = self.state();
            let config = &state.settings.config;
            libraries::binding(config, &place, &session.relative).map(|b| {
                json!({
                    "view": b.schema,
                    "pattern": b.matches.file_glob,
                    "installed": shelf.get(&b.schema).is_some(),
                })
            })
        };
        // What the file can be compared with: for XML, told by its first
        // element; otherwise, the format it looks like.
        let check = match (shelf.known.xml_format(&document)?, &findings.recognition) {
            (Some(format), _) => Some(format.to_owned()),
            (None, Recognition::Matches { format }) => Some(format.clone()),
            (None, Recognition::LooksLike { candidates, .. }) => {
                candidates.first().map(|c| c.format.clone())
            }
            _ => None,
        };
        Ok(json!({
            "provided": self.describe_provided(session, &document, name, document_type, &findings)?,
            "check": check,
            "recognition": describe_findings(&shelf, &findings),
            "matching": matching.iter().map(|v| &v.view.id).collect::<Vec<_>>(),
            "all": shelf.views.iter().map(describe_view).collect::<Vec<_>>(),
            "bound": bound,
            // Every CSV file can be shown as a table, also without a view.
            "plain": session.plain().map(|_| PLAIN),
            // A file opened on its own has no folder to remember a view for.
            // An archive is a file, so it is no folder either.
            "canBind": !session.library.starts_with(LOOSE) && session.location.inside.is_none(),
        }))
    }

    /// The pack that came with the file: its views made for this file, or why
    /// they are not offered.
    fn describe_provided(
        &self,
        session: &Session,
        document: &Document,
        name: &str,
        document_type: Option<&str>,
        known: &Findings,
    ) -> Answer<Value> {
        let Some(found) = self.provided(session) else {
            return Ok(Value::Null);
        };
        Ok(match &found.pack {
            Err((reason, detail)) => {
                json!({"folder": found.folder, "refused": reason, "detail": detail})
            }
            Ok(pack) => {
                // A view may be for a format that the app or a pack describes.
                let known = structures(known);
                let (_, matching) =
                    suit_knowing(&pack.shelf, document, name, document_type, known)?;
                let views: Vec<Value> = matching.into_iter().map(describe_view).collect();
                if views.is_empty() {
                    return Ok(Value::Null);
                }
                json!({
                    "folder": found.folder,
                    "name": pack.name,
                    "publisher": pack.publisher,
                    "namespace": pack.namespace,
                    "trust": pack.trust,
                    "views": views,
                })
            }
        })
    }

    /// Remember a view for the folder of this file, in the app only.
    fn bind(&self, session: &Session, args: Bind) -> Answer<Value> {
        if session.library.starts_with(LOOSE) || session.location.inside.is_some() {
            return Err(Failure::new("setting-refused"));
        }
        if let Some(view) = &args.view {
            find_view(&self.shelf(), view)?;
        }
        let place = self.place(&session.library)?;
        self.bind_folder(&place, &session.relative, args.view, args.pattern);
        Ok(Value::Null)
    }

    pub(crate) fn bind_folder(
        &self,
        place: &libraries::Place,
        file: &str,
        view: Option<String>,
        pattern: Option<String>,
    ) {
        let (csp, inside) = place.split(file);
        let folder = inside.rsplit_once('/').map_or("", |p| p.0);
        let matches = BindingMatch {
            library: place.id.clone(),
            csp,
            folder: folder.to_owned(),
            document_type: None,
            // A file name, or the system folder itself, means just this folder.
            exact: pattern.is_some() || folder.is_empty(),
            file_glob: pattern,
        };
        let mut state = self.state();
        let mut config = state.settings.config.clone();
        if let Some(schema) = view {
            config.schema_bindings.retain(|b| b.matches != matches);
            config.schema_bindings.push(Binding { matches, schema });
        } else {
            // Forget whatever decided the view of this file.
            let used = libraries::binding(&config, place, file).cloned();
            config.schema_bindings.retain(|b| Some(b) != used.as_ref());
        }
        self.store(&mut state, config);
    }

    /// The layout of a view, with what the file says about itself.
    fn view(&self, session: &Session, id: &str) -> Answer<Value> {
        let document = session.document()?;
        let shelf = self.shelf_for(session, id);
        let installed = shelf.get(id).ok_or_else(|| Failure::with("no-view", id))?;
        let view = &installed.view;
        let summary = view.summary.iter().map(|shown| {
            let mut value = json!(shown);
            value["values"] = json!(from_top(&document, &shown.path)?);
            Ok(value)
        });
        let mut layout = json!(view);
        layout["summary"] = summary.collect::<Answer<_>>()?;
        let title = match &view.title {
            Some(path) => from_top(&document, path)?.into_iter().next(),
            None => None,
        };
        for page in layout["pages"].as_array_mut().into_iter().flatten() {
            keep_format(&mut page["sections"], view, document.format);
        }
        let mut fit = json!(view.fits(&document)?);
        let new = fit["new"].as_array().into_iter().flatten();
        let new = new.filter_map(Value::as_str);
        let new = new.map(|n| json!({"name": n, "label": shelf::words(n)}));
        fit["new"] = new.collect();
        Ok(json!({
            "about": describe_view(installed),
            "title": title,
            "layout": layout,
            "datasets": view.datasets.iter().map(describe_dataset).collect::<Vec<_>>(),
            "fit": fit,
            "today": now(),
        }))
    }

    fn rows(&self, session: &Session, asked: &RowsAsked) -> Answer<Value> {
        let shelf = self.shelf_for(session, &asked.view);
        let view = find_view(&shelf, &asked.view)?;
        let dataset = find_dataset(view, &asked.dataset)?;
        let records = self.records(session, view, dataset)?;
        let table = match records.table()? {
            Ok(table) => table,
            Err(read) => return Ok(waiting(read)),
        };
        let question = json!([asked.filters, asked.search, asked.group, asked.sort]).to_string();
        let rows = records.rows(question, || select(&table, dataset, asked))?;
        let page = rows.iter().skip(asked.from).take(asked.count.min(MAX_ROWS));
        let page = page.map(|row| one_row(&table, *row, &asked.fields));
        Ok(json!({
            "total": rows.len(),
            "all": table.len(),
            // Null when the filters or the search leave the record out.
            "at": asked.row.and_then(|row| rows.iter().position(|r| *r == row)),
            "rows": page.collect::<Answer<Vec<_>>>()?,
        }))
    }

    /// The values of one field with how many records have each.
    fn values(&self, session: &Session, asked: &ValuesAsked) -> Answer<Value> {
        let shelf = self.shelf_for(session, &asked.view);
        let view = find_view(&shelf, &asked.view)?;
        let dataset = find_dataset(view, &asked.dataset)?;
        let table = match self.table(session, view, dataset)? {
            Ok(table) => table,
            Err(read) => return Ok(waiting(read)),
        };
        let mask = table
            .select(&conditions(&asked.filters)?)
            .map_err(unknown)?;
        let by = Grouping {
            field: asked.field.clone(),
            bucket: None,
            order: Vec::new(),
        };
        let groups = table
            .groups(&mask, &by, None, &Measure::Count)
            .map_err(unknown)?;
        Ok(json!({
            "groups": groups.iter().take(MAX_GROUPS).map(group).collect::<Vec<_>>(),
            "more": groups.len().saturating_sub(MAX_GROUPS),
        }))
    }

    /// Answers like one chart of a dashboard, for the records a table shows.
    fn chart(&self, session: &Session, asked: &ChartAsked) -> Answer<Value> {
        let shelf = self.shelf_for(session, &asked.view);
        let view = find_view(&shelf, &asked.view)?;
        let dataset = find_dataset(view, &asked.dataset)?;
        let table = match self.table(session, view, dataset)? {
            Ok(table) => table,
            Err(read) => return Ok(waiting(read)),
        };
        let mask = passing(&table, dataset, &asked.filters, &asked.search)?;
        let count = |bucket| {
            let by = Grouping {
                field: asked.field.clone(),
                bucket,
                order: Vec::new(),
            };
            let groups = table.groups(&mask, &by, None, &Measure::Count);
            groups.map_err(unknown)
        };
        let mut fields = dataset.definition.fields.iter();
        let is_date = fields.any(|f| f.id == asked.field && f.kind == FieldType::Date);
        let groups = if is_date {
            // The finest period that still fits, so no stretch of time is cut.
            let mut found = count(Some(Bucket::Month))?;
            for bucket in [Bucket::Quarter, Bucket::Year] {
                if found.len() > MAX_PERIODS {
                    found = count(Some(bucket))?;
                }
            }
            found
        } else {
            most_common(count(None)?)
        };
        let most = if is_date { MAX_GROUPS } else { MAX_BARS };
        let left: usize = groups.iter().skip(most).map(|g| g.rows).sum();
        Ok(json!({
            "rows": mask.iter().filter(|m| **m).count(),
            "total": table.len(),
            "groups": groups.iter().take(most).map(group).collect::<Vec<_>>(),
            "left": {"groups": groups.len().saturating_sub(most), "rows": left},
            "counts": true,
        }))
    }

    fn dashboard(&self, session: &Session, asked: &OfSection) -> Answer<Value> {
        let shelf = self.shelf_for(session, &asked.view);
        let view = find_view(&shelf, &asked.view)?;
        let section = find_section(view, &asked.section)?;
        let (Body::Dashboard { widgets, .. }, Some(dataset)) = (&section.body, &section.dataset)
        else {
            return Err(Failure::with("bad-request", "not a dashboard"));
        };
        let dataset = find_dataset(view, dataset)?;
        let table = match self.table(session, view, dataset)? {
            Ok(table) => table,
            Err(read) => return Ok(waiting(read)),
        };
        let mut base = vec![conditions(&asked.filters)?];
        base.extend(section.filter.clone());
        let base = Condition::All(base);
        let widgets = widgets.iter().map(|w| widget(&table, w, &base));
        Ok(json!({"all": table.len(), "widgets": widgets.collect::<Answer<Vec<_>>>()?}))
    }

    /// One record in full, read again from the file.
    fn record(&self, session: &Session, asked: &RecordAsked) -> Answer<Value> {
        let document = session.document()?;
        let shelf = self.shelf_for(session, &asked.view);
        let view = find_view(&shelf, &asked.view)?;
        let section = find_section(view, &asked.section)?;
        let (Body::Table(body), Some(dataset)) = (&section.body, &section.dataset) else {
            return Err(Failure::with("bad-request", "not a table"));
        };
        let dataset = find_dataset(view, dataset)?;
        let table = match self.table(session, view, dataset)? {
            Ok(table) => table,
            Err(read) => return Ok(waiting(read)),
        };
        if asked.row >= table.len() {
            return Err(Failure::with("bad-request", "no such row"));
        }
        let place = table.place(asked.row);
        let (tree, address) = whole_record(&document, &table, asked.row)?;
        // A table without a detail list shows its own columns in full.
        let fields = if body.detail.is_empty() {
            let columns = body.columns.iter().map(|c| {
                let mut value = json!(c);
                let found = table.cell(asked.row, &c.field).map_err(unknown)?;
                value["values"] = match cell(found) {
                    Value::Null => json!([]),
                    found => json!([found]),
                };
                Ok(value)
            });
            columns.collect::<Answer<Value>>()?
        } else {
            in_record(&body.detail, &tree, self.most_embedded())
        };
        let title = match &dataset.key {
            Some(key) => cell(table.cell(asked.row, key).map_err(unknown)?),
            None => Value::Null,
        };
        Ok(json!({
            "row": asked.row,
            "title": title,
            "line": place.line,
            "address": address,
            "fields": fields,
        }))
    }

    /// The content of a section that is not about a dataset.
    fn section(&self, session: &Session, asked: &OfSection) -> Answer<Value> {
        let document = session.document()?;
        let shelf = self.shelf_for(session, &asked.view);
        let view = find_view(&shelf, &asked.view)?;
        let section = find_section(view, &asked.section)?;
        let most = self.most_embedded();
        let mut items = Vec::new();
        let mut more = false;
        document.records(&section.source, &mut |tree| {
            if items.len() == MAX_VALUES {
                more = true;
                return Flow::Stop;
            }
            items.push(match &section.body {
                Body::Fields { fields } | Body::Cards { fields } => {
                    json!({"line": tree.line, "fields": in_record(fields, &tree, most)})
                }
                _ => json!({"line": tree.line, "value": plain(&tree)}),
            });
            Flow::Continue
        })?;
        items.retain(|i| i["fields"].is_array() || !is_empty(&i["value"]));
        Ok(json!({ "items": items, "more": more }))
    }

    /// Compare the whole file with a published schema. For information only.
    fn structure(&self, session: &Session, asked: &CheckAsked) -> Answer<Value> {
        let document = session.document()?;
        let shelf = self.shelf();
        let missing = || Failure::with("no-view", &asked.format);
        let format = shelf.known.format(&asked.format).ok_or_else(missing)?;
        let report = shelf
            .known
            .compare(&document, &asked.format, Effort::FULL)?;
        let report = report.ok_or_else(missing)?;
        Ok(json!({
            "name": format.name,
            "source": shelf.known.source(&document, &asked.format),
            "issues": report.issues.iter().map(issue).collect::<Vec<_>>(),
            "more": report.more,
            "sampled": report.sampled,
            "partial": report.incomplete_schema,
        }))
    }
}

/// One record in full, read again from the file, and its address.
pub fn whole_record(document: &Document, table: &Table, row: usize) -> Answer<(Tree, String)> {
    let place = table.place(row);
    let mut way = document.locate(place.start, place.line)?;
    // The way can lead on to the first value inside the record.
    let own = way.iter().skip(1).position(|(_, n)| n.start == place.start);
    if document.format != Format::Csv {
        way.truncate(own.map_or(1, |i| i + 2));
    }
    let steps = way.iter().map(|(_, n)| &n.step);
    let address = steps.filter(|s| !s.is_empty()).map(|s| format!("/{s}"));
    let address: String = address.collect();
    let tree = match way.last() {
        Some((_, node)) => document.tree(node.at)?,
        None => None,
    };
    let tree = tree.ok_or_else(|| Failure::new("too-large"))?;
    Ok((tree, address))
}

/// Leave out sections meant for another format.
fn keep_format(sections: &mut Value, view: &View, format: Format) {
    let Some(list) = sections.as_array_mut() else {
        return;
    };
    list.retain(|s| {
        let id = s["id"].as_str().unwrap_or_default();
        let found = view.sections().into_iter().find(|v| v.id == id);
        found.is_none_or(|v| v.formats.is_empty() || v.formats.contains(&format))
    });
    for section in list {
        keep_format(&mut section["sections"], view, format);
    }
}
