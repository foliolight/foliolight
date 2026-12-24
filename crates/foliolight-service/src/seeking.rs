// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Where a view shows a place in the file, such as a search result.

use crate::failure::Answer;
use crate::session::Session;
use crate::viewing::{MAX_VALUES, find_dataset, find_view, is_empty, plain, waiting, whole_record};
use crate::{Service, read};
use foliolight_core::dataset::{Field, FieldType, Origin, Table};
use foliolight_core::document::{Document, Format, Needle, Node};
use foliolight_core::fpath::Path as FPath;
use foliolight_core::parsers::node::{Flow, Kind};
use foliolight_core::tree::Tree;
use foliolight_core::view::{Body, Dataset, Section, Shown, TableBody, View};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Deserialize)]
struct Asked {
    view: String,
    offset: u64,
    line: u64,
    /// What was searched for.
    text: String,
}

/// A place in the file, and the values around it.
struct Spot<'d> {
    document: &'d Document,
    way: Vec<(u64, Node)>,
    /// Where each value on the way starts.
    starts: HashSet<u64>,
    offset: u64,
    line: u64,
    needle: Needle,
}

impl<'d> Spot<'d> {
    fn new(document: &'d Document, asked: &Asked) -> Answer<Self> {
        let way = document.locate(asked.offset, asked.line)?;
        Ok(Self {
            document,
            starts: way.iter().map(|(_, n)| n.start).collect(),
            way,
            offset: asked.offset,
            line: asked.line,
            needle: Needle::new(asked.text.trim())?,
        })
    }

    fn says(&self, text: &str) -> bool {
        self.needle.is_in(text)
    }

    /// The names on the way below the document.
    fn names(&self) -> impl Iterator<Item = Option<&str>> + Clone {
        // Only in XML does the main value have a name.
        let skip = usize::from(self.document.format != Format::Xml);
        self.way.iter().skip(skip).map(|(_, n)| n.name.as_deref())
    }

    /// Whether something this path selects could hold the place. It saves
    /// reading parts of the file that cannot.
    fn may_be_in(&self, path: &FPath) -> bool {
        // A table file is found by row, so the names stop above the cells.
        self.document.format == Format::Csv
            || path.may_lead_along(self.names(), self.document.format == Format::Xml)
    }

    /// Whether a section of fields is worth reading. One made from the whole
    /// file holds every place, so only its fields can rule it out.
    fn may_be_shown_by(&self, source: &FPath, fields: &[Shown]) -> bool {
        let xml = self.document.format == Format::Xml;
        // In XML the whole file may be named by its main element.
        if source.steps().len() > usize::from(xml) || self.document.format == Format::Csv {
            return true;
        }
        let mut paths = fields.iter().map(|f| &f.path);
        paths.any(|path| path.may_lead_along(self.names().skip(usize::from(xml)), xml))
    }

    /// Whether the place is in a row of a table file, and not above the rows.
    fn is_row(&self) -> bool {
        let row = self.way.get(2..).and_then(<[_]>::last);
        self.document.format == Format::Csv && row.is_some_and(|(_, n)| n.at.line <= self.line)
    }

    /// Whether the place is between the start and the end of a value as the
    /// file writes it. A place before it is in its name or in a note.
    fn is_inside(&self, tree: &Tree) -> bool {
        (tree.start..tree.end).contains(&self.offset)
    }

    /// Whether the place is in the text of an element, not in its tags, its
    /// attributes or a note.
    fn is_in_text(&self, tree: &Tree) -> bool {
        tree.children.iter().any(|child| match child.kind {
            Kind::Text => self.is_inside(child),
            Kind::Element => self.is_in_text(child),
            _ => false,
        })
    }

    /// Whether the place is on the tag that starts an element.
    fn is_on_tag(&self, tree: &Tree) -> bool {
        self.way.last().is_some_and(|(_, n)| n.start == tree.start)
    }

    fn is_named_or_says(&self, tree: &Tree) -> bool {
        self.says(&tree.text) || tree.name.as_deref().is_some_and(|n| self.says(n))
    }

    /// Whether a value drawn whole shows the place.
    fn is_in(&self, tree: &Tree) -> bool {
        // The cells of a table row do not know where they are.
        if self.document.format == Format::Csv {
            let has = |t: &Tree| self.says(&t.text);
            return self.is_row() && (has(tree) || tree.children.iter().any(has));
        }
        match tree.kind {
            // An attribute is only known by the element it is on.
            Kind::Attribute => self.is_on_tag(tree) && self.says(&tree.text),
            Kind::Element => {
                if !self.starts.contains(&tree.start) {
                    return false;
                }
                let mut attributes = tree.children.iter().filter(|c| c.kind == Kind::Attribute);
                if tree.scalar().is_some_and(|t| !t.trim().is_empty()) {
                    // <property name="a">b</property> shows its name too.
                    let named = plain(tree).get("name").is_some() && self.is_on_tag(tree);
                    return self.is_in_text(tree)
                        || named && attributes.any(|a| self.says(&a.text));
                }
                // Without text, an element is shown by what its tag says.
                self.is_on_tag(tree) && attributes.any(|a| self.is_named_or_says(a))
            }
            _ => self.is_inside(tree),
        }
    }

    /// Whether the cell of a table made from this value shows the place.
    fn is_in_cell(&self, tree: &Tree) -> bool {
        if self.document.format == Format::Csv {
            return self.is_in(tree);
        }
        match tree.kind {
            Kind::Array => tree.children.iter().any(|c| self.is_in_cell(c)),
            // A cell lists the simple values of an object, each with its name.
            Kind::Object => tree.children.iter().any(|c| {
                let listed = c.scalar().is_some_and(|t| !t.trim().is_empty());
                let in_name = self.offset < c.start
                    && self.starts.contains(&c.start)
                    && c.name.as_deref().is_some_and(|n| self.says(n));
                listed && (self.is_inside(c) || in_name)
            }),
            // A cell takes the text of an element, and never its attributes.
            Kind::Element => self.is_in_text(tree),
            _ => self.is_in(tree),
        }
    }

    /// Whether a field of a record shows the place. Empty values are not
    /// drawn, and only the first of the others.
    fn is_in_field(&self, path: &FPath, record: &Tree) -> bool {
        let found = path.select(record).into_iter();
        let mut each = found.flat_map(|tree| match tree.kind {
            Kind::Array => tree.children.iter().collect(),
            _ => vec![tree],
        });
        let mut drawn = each.by_ref().filter(|t| !is_empty(&plain(t)));
        drawn.by_ref().take(MAX_VALUES).any(|t| self.is_in(t))
    }

    fn first_field(&self, fields: &[Shown], record: &Tree) -> Option<usize> {
        let mut paths = fields.iter().map(|f| &f.path);
        paths.position(|path| self.is_in_field(path, record))
    }

    /// Whether a column of a table shows the place.
    fn is_in_column(&self, field: &Field, record: &Tree) -> bool {
        // These say something about the values, and not the values.
        if matches!(field.kind, FieldType::Count | FieldType::Family) {
            return false;
        }
        match &field.origin {
            Origin::Path(path) => path.select(record).iter().any(|t| self.is_in_cell(t)),
            // The column of this very name, or else one that differs in case.
            Origin::Column(name) => {
                let mut cells = record.children.iter();
                let exact = cells.clone().find(|c| c.name.as_deref() == Some(name));
                let cell = exact.or_else(|| {
                    cells.find(|c| {
                        let own = c.name.as_deref().unwrap_or_default().trim();
                        own.eq_ignore_ascii_case(name.trim())
                    })
                });
                cell.is_some_and(|c| self.is_in(c))
            }
        }
    }

    /// Whether the first `most` values from the top of the file, as the window
    /// shows them, include the place.
    fn is_in_summary(&self, path: &FPath, most: usize) -> bool {
        let (mut seen, mut found) = (0, false);
        if self.may_be_in(path) {
            // A part that cannot be read is not shown either.
            let _ = self.document.records(path, &mut |tree| {
                if is_empty(&plain(&tree)) {
                    return Flow::Continue;
                }
                seen += 1;
                found = self.is_in(&tree);
                if found || seen == most {
                    Flow::Stop
                } else {
                    Flow::Continue
                }
            });
        }
        found
    }

    /// The part of a section that holds the place, as the window counts them,
    /// and which of its fields.
    fn in_section(&self, section: &Section) -> Option<Value> {
        if !self.may_be_in(&section.source) {
            return None;
        }
        let fields = match &section.body {
            Body::Fields { fields } | Body::Cards { fields } => Some(fields),
            _ => None,
        };
        if fields.is_some_and(|f| !self.may_be_shown_by(&section.source, f)) {
            return None;
        }
        let (mut item, mut read) = (0, 0);
        let mut found: Option<(usize, Option<usize>, bool)> = None;
        let _ = self.document.records(&section.source, &mut |tree| {
            if read == MAX_VALUES {
                return Flow::Stop;
            }
            read += 1;
            // What is empty is left out by the window's own request too.
            if fields.is_none() && is_empty(&plain(&tree)) {
                return Flow::Continue;
            }
            let holds = match tree.kind {
                Kind::Text | Kind::Attribute => self.is_in(&tree),
                _ if self.document.format == Format::Csv => self.is_on_line(tree.line),
                _ => self.starts.contains(&tree.start),
            };
            if holds {
                let field = fields.and_then(|f| self.first_field(f, &tree));
                let shown = match fields {
                    Some(_) => field.is_some(),
                    None => self.is_in(&tree),
                };
                // Of records inside one another the inner one counts, and of
                // the cells of a row the one that has the text.
                if shown || found.is_none_or(|(_, _, shown)| !shown) {
                    found = Some((item, field, shown));
                }
            }
            item += 1;
            Flow::Continue
        });
        found.map(|(item, field, shown)| json!({"item": item, "field": field, "shown": shown}))
    }

    fn is_on_line(&self, line: u64) -> bool {
        self.is_row() && self.way.last().is_some_and(|(_, n)| n.at.line == line)
    }

    /// The record that holds the place, and which of its fields.
    fn in_table(&self, table: &Table, body: &TableBody, dataset: &Dataset) -> Option<Value> {
        let fields = &dataset.definition.fields;
        let field = |id: &str| fields.iter().find(|f| f.id == id);
        if self.document.format == Format::Csv && !self.is_row() {
            // The headings of the file are those of the table.
            let mut columns = body.columns.iter().filter_map(|c| field(&c.field));
            let shown = columns.any(|f| match &f.origin {
                Origin::Column(name) => self.says(name),
                Origin::Path(path) => self.says(path.as_str()),
            });
            return shown.then(|| json!({"kind": "heading", "shown": true}));
        }
        let row = table.row_at(|place| {
            if self.document.format == Format::Csv {
                self.is_on_line(place.line)
            } else {
                self.starts.contains(&place.start)
            }
        })?;
        // A record too large to show still has its row.
        let record = whole_record(self.document, table, row).ok();
        let (mut in_columns, mut detail) = (None, None);
        if let Some((record, _)) = &record {
            let mut columns = body.columns.iter().map(|c| field(&c.field));
            in_columns =
                columns.position(|f| f.is_some_and(|field| self.is_in_column(field, record)));
            // Without a list of details, those are the columns.
            detail = if body.detail.is_empty() {
                in_columns
            } else {
                self.first_field(&body.detail, record)
            };
        }
        Some(json!({
            "kind": "row",
            "row": row,
            "column": in_columns.is_some(),
            "field": detail,
            "shown": in_columns.is_some() || detail.is_some(),
        }))
    }
}

/// Sections with content, in order, also those inside others.
fn sections<'v>(list: &'v [Section], format: Format, out: &mut Vec<&'v Section>) {
    for section in list {
        if section.formats.is_empty() || section.formats.contains(&format) {
            out.push(section);
            sections(&section.sections, format, out);
        }
    }
}

impl Service {
    /// Every part of a view that shows a place in the file, in page order.
    /// Parts that hold it but leave it out are marked as not showing it.
    pub(crate) fn shown_at(&self, session: &Session, args: Value) -> Answer<Value> {
        let asked: Asked = read(args)?;
        let document = session.document()?;
        let shelf = self.shelf_for(session, &asked.view);
        let view: &View = find_view(&shelf, &asked.view)?;
        let spot = Spot::new(&document, &asked)?;
        let mut places = Vec::new();
        // Only the first value of the title is drawn.
        if view
            .title
            .as_ref()
            .is_some_and(|p| spot.is_in_summary(p, 1))
        {
            places.push(json!({"kind": "title", "shown": true}));
        }
        let mut summary = view.summary.iter();
        if let Some(field) = summary.position(|s| spot.is_in_summary(&s.path, MAX_VALUES)) {
            places.push(json!({"kind": "summary", "field": field, "shown": true}));
        }
        for page in &view.pages {
            let mut all = Vec::new();
            sections(&page.sections, document.format, &mut all);
            for section in all {
                let found = match (&section.body, &section.dataset) {
                    (Body::Group | Body::Dashboard { .. }, _) => None,
                    (Body::Table(body), Some(id)) => {
                        let dataset = find_dataset(view, id)?;
                        if !spot.may_be_in(&dataset.definition.source) {
                            continue;
                        }
                        match self.table(session, view, dataset) {
                            Ok(Ok(table)) => spot.in_table(&table, body, dataset),
                            Ok(Err(read)) => return Ok(waiting(read)),
                            // The table itself says why it cannot be shown.
                            Err(_) => None,
                        }
                    }
                    _ => spot.in_section(section).map(|mut found| {
                        found["kind"] = json!("item");
                        found
                    }),
                };
                if let Some(mut found) = found {
                    found["page"] = json!(page.id);
                    found["section"] = json!(section.id);
                    places.push(found);
                }
            }
        }
        Ok(json!({ "places": places }))
    }
}
