// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Whether a file holds what a view needs. This reads the lists a view uses
//! and a sample of their records, never the whole file.

use super::{Body, Dataset, Needed, Section, Shown, View};
use crate::ReadError;
use crate::dataset::Origin;
use crate::document::{Document, Format};
use crate::fpath::Path as FPath;
use crate::parsers::csv::Table;
use crate::parsers::node::{Flow, Kind};
use crate::tree::{EXTRA, Tree};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    Fits,
    Differs,
    DoesNotFit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Fits {
    pub outcome: Outcome,
    /// What the view cannot work without and the file does not have.
    pub missing: Vec<String>,
    /// Fields the view shows that no sampled record states.
    pub blank: Vec<String>,
    /// Fields of the file that the view does not show, as written.
    pub new: Vec<String>,
}

fn has(document: &Document, needed: &Needed) -> Result<bool, ReadError> {
    let xml = document.format == Format::Xml;
    if !xml && needed.path.steps().iter().all(|s| s.is_plain_name()) {
        // Only the place itself is read, which matters for a long list.
        let node = document.named(needed.path.steps())?;
        return Ok(node.is_some_and(|n| match needed.list {
            Some(true) => n.kind == Kind::Array,
            Some(false) => n.kind == Kind::Object,
            None => true,
        }));
    }
    let mut found = false;
    document.records(&needed.path, &mut |_| {
        found = true;
        Flow::Stop
    })?;
    Ok(found)
}

/// The path inside a record of this list, if the path goes through it.
fn inside(source: &FPath, path: &FPath) -> Option<FPath> {
    let rest = path.as_str().strip_prefix(source.as_str())?;
    FPath::parse(rest.strip_prefix('/')?).ok()
}

/// Paths inside each record of a dataset that the view puts on screen.
fn shown<'v>(view: &'v View, dataset: &'v Dataset) -> Vec<&'v FPath> {
    fn details(section: &Section) -> &[Shown] {
        match &section.body {
            Body::Table(table) => &table.detail,
            _ => &[],
        }
    }
    let fields = dataset.definition.fields.iter();
    let fields = fields.filter_map(|f| match &f.origin {
        Origin::Path(path) => Some(path),
        Origin::Column(_) => None,
    });
    let sections = view.sections().into_iter();
    let sections = sections.filter(|s| s.dataset.as_deref() == Some(&dataset.id));
    fields
        .chain(sections.flat_map(details).map(|s| &s.path))
        .collect()
}

impl View {
    /// Compare a file with what this view needs.
    pub fn fits(&self, document: &Document) -> Result<Fits, ReadError> {
        let mut missing = Vec::new();
        for needed in &self.fit.required {
            if !has(document, needed)? {
                missing.push(needed.label.clone());
            }
        }
        let mut blank = Vec::new();
        let mut new = Vec::new();
        let mut looked_up = vec![false; self.fit.expected.len()];
        for dataset in &self.datasets {
            if let Some(table) = document.table() {
                columns(dataset, table, &mut missing, &mut blank, &mut new);
                continue;
            }
            let source = &dataset.definition.source;
            let expected: Vec<(usize, FPath)> = self
                .fit
                .expected
                .iter()
                .enumerate()
                .filter_map(|(i, n)| Some((i, inside(source, &n.path)?)))
                .collect();
            let shown = shown(self, dataset);
            let watched = self.fit.watch.contains(source);
            let mut stated = vec![false; expected.len()];
            let mut others: BTreeMap<String, usize> = BTreeMap::new();
            let mut sampled = 0;
            document.records(source, &mut |record| {
                sampled += 1;
                for ((_, path), stated) in expected.iter().zip(&mut stated) {
                    *stated = *stated || !path.select(&record).is_empty();
                }
                if watched {
                    for name in unshown(self, source, &shown, &record) {
                        *others.entry(name).or_default() += 1;
                    }
                }
                if sampled < self.fit.sample {
                    Flow::Continue
                } else {
                    Flow::Stop
                }
            })?;
            for ((i, _), stated) in expected.iter().zip(stated) {
                looked_up[*i] = true;
                // An empty list says nothing about its fields.
                if !stated && sampled > 0 {
                    add(&mut blank, &self.fit.expected[*i].label);
                }
            }
            let least = self.fit.min_share * sampled as f64;
            for (name, _) in others.into_iter().filter(|(_, n)| *n as f64 >= least) {
                add(&mut new, &name);
            }
        }
        for (needed, _) in self.fit.expected.iter().zip(looked_up).filter(|(_, l)| !l) {
            if !has(document, needed)? {
                add(&mut blank, &needed.label);
            }
        }
        Ok(Fits {
            outcome: if !missing.is_empty() {
                Outcome::DoesNotFit
            } else if blank.is_empty() && new.is_empty() {
                Outcome::Fits
            } else {
                Outcome::Differs
            },
            missing,
            blank,
            new,
        })
    }
}

fn add(list: &mut Vec<String>, name: &str) {
    if !list.iter().any(|n| n == name) {
        list.push(name.to_owned());
    }
}

/// Names in a record that the view neither shows nor hides.
fn unshown(view: &View, source: &FPath, shown: &[&FPath], record: &Tree) -> Vec<String> {
    if record.kind != Kind::Object {
        return Vec::new();
    }
    let is_hidden = |name: &str| {
        let whole = format!("{}/{name}", source.as_str());
        let anywhere = format!("**/{name}");
        view.hidden
            .iter()
            .any(|h| h.as_str() == whole || h.as_str().trim_start_matches('/') == anywhere)
    };
    let named = record.children.iter().filter(|child| {
        !shown
            .iter()
            // A view that picks some items of a list still shows that list.
            .any(|p| {
                p.steps()
                    .first()
                    .is_none_or(|step| step.name_matches(child))
            })
    });
    named
        .filter_map(|child| child.name.clone())
        .filter(|name| !is_hidden(name))
        .collect()
}

/// A table says what it holds in its heading row.
fn columns(
    dataset: &Dataset,
    table: &Table,
    missing: &mut Vec<String>,
    blank: &mut Vec<String>,
    new: &mut Vec<String>,
) {
    let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
    let found = &table.columns;
    // Cells beyond the last heading have a name of ours, not one of the file.
    let beyond = |name: &str| table.ragged_rows > 0 && name.starts_with(EXTRA);
    let mut used = Vec::new();
    for field in &dataset.definition.fields {
        let Origin::Column(name) = &field.origin else {
            continue;
        };
        used.push(name);
        if !found.iter().any(|f| same(f, name)) && !beyond(name) {
            let needed = dataset.key.as_ref() == Some(&field.id);
            add(if needed { missing } else { blank }, name);
        }
    }
    if used.is_empty() {
        return;
    }
    for name in found {
        if !used.iter().any(|u| same(u, name)) {
            add(new, name);
        }
    }
}
