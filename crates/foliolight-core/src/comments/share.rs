// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Comments for someone else: as Markdown, as a table, or as JSON.

use super::anchor::{Anchor, Kind, State};
use super::store::{API_VERSION, Comment, Severity, Status};
use crate::export::{Value as Cell, csv};
use serde_json::{Value, json};
use std::fmt::Write;
use std::io;

/// A comment with where it is now.
#[derive(Debug, Clone)]
pub struct Shared {
    pub system: String,
    pub document_type: String,
    /// The file it was looked for in, usually the newest one.
    pub file: String,
    /// `None` when that file could not be read.
    pub state: Option<State>,
    /// The position in that file.
    pub address: String,
    pub comment: Comment,
}

impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Resolved => "resolved",
            Self::AcceptedRisk => "accepted-risk",
            Self::Info => "info",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::Resolved => "Resolved",
            Self::AcceptedRisk => "Accepted risk",
            Self::Info => "Information",
        }
    }
}

impl Severity {
    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Moderate => "moderate",
            Self::High => "high",
        }
    }
}

impl Anchor {
    /// What it is about, in a few words.
    pub fn title(&self) -> String {
        let place = match self.kind {
            _ if !self.label.is_empty() => self.label.clone(),
            Kind::File => return "Whole document".into(),
            Kind::OscalControlId => self.value.to_uppercase(),
            // A whole UUID says nothing to a person. Its start tells it apart.
            Kind::OscalUuid => {
                let sort = self.source.rsplit('/').next().unwrap_or_default();
                let start: String = self.value.chars().take(8).collect();
                format!("{sort} {start}")
            }
            _ => self.value.clone(),
        };
        let inside = self.inside.trim_start_matches('/');
        if inside.is_empty() {
            place
        } else {
            format!("{place}, {inside}")
        }
    }
}

fn state(of: &Shared) -> &'static str {
    match of.state {
        Some(State::Attached) => "attached",
        Some(State::Relocated) => "attached, moved",
        Some(State::Changed) => "content changed since the comment",
        Some(State::Orphaned) => "not found in this version",
        None => "not checked, the file could not be read",
    }
}

/// Text that stays text, on one line.
fn plain(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            c if c.is_control() || c.is_whitespace() => out.push(' '),
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '|' | '~' | '!' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

/// Sorted by system, type and status before calling this.
pub fn to_markdown(all: &[Shared], excerpts: bool) -> String {
    let mut out = String::from("# Review comments\n");
    let mut last = (None, None, None);
    for one in all {
        let system = Some(&one.system);
        if last.0 != system {
            let _ = write!(out, "\n## {}\n", plain(&one.system));
            last = (system, None, None);
        }
        let of_type = Some(&one.document_type);
        if last.1 != of_type {
            let _ = write!(out, "\n### {}\n", plain(&one.document_type));
            last = (system, of_type, None);
        }
        let status = Some(one.comment.status);
        if last.2 != status {
            let _ = write!(out, "\n#### {}\n", one.comment.status.title());
            last.2 = status;
        }
        let comment = &one.comment;
        let _ = write!(out, "\n**{}** (", plain(&comment.anchor.title()));
        if let Some(severity) = comment.severity {
            let _ = write!(out, "{}, ", severity.name());
        }
        let day = comment.created.get(..10).unwrap_or(&comment.created);
        let who = if comment.author.is_empty() {
            "no name"
        } else {
            &comment.author
        };
        let _ = writeln!(out, "{}, {})  ", plain(who), plain(day));
        let _ = writeln!(out, "In {}: {}.", plain(&one.file), state(one));
        if !comment.tags.is_empty() {
            let tags: Vec<_> = comment.tags.iter().map(|t| plain(t)).collect();
            let _ = writeln!(out, "Tags: {}.", tags.join(", "));
        }
        if let (true, Some(excerpt)) = (excerpts, &comment.excerpt) {
            let _ = write!(out, "\n> {}\n", plain(excerpt));
        }
        let _ = write!(out, "\n{}\n", comment.text.trim_end());
    }
    out
}

pub fn to_csv(all: &[Shared], excerpts: bool) -> io::Result<Vec<u8>> {
    let mut headings = vec![
        "System",
        "Document type",
        "File",
        "About",
        "State",
        "Status",
        "Severity",
        "Author",
        "Created",
        "Updated",
        "Tags",
        "Comment",
        "Position",
        "Id",
    ];
    if excerpts {
        headings.push("Excerpt");
    }
    let headings: Vec<String> = headings.into_iter().map(str::to_owned).collect();
    let mut rows = all.iter().map(|one| {
        let comment = &one.comment;
        let severity = comment.severity.map_or("", Severity::name);
        let mut row = vec![
            one.system.clone(),
            one.document_type.clone(),
            one.file.clone(),
            comment.anchor.title(),
            state(one).to_owned(),
            comment.status.name().to_owned(),
            severity.to_owned(),
            comment.author.clone(),
            comment.created.clone(),
            comment.updated.clone(),
            comment.tags.join("; "),
            comment.text.clone(),
            one.address.clone(),
            comment.id.clone(),
        ];
        if excerpts {
            row.push(comment.excerpt.clone().unwrap_or_default());
        }
        row.into_iter().map(Cell::Text).collect()
    });
    let mut out = Vec::new();
    csv(&mut out, &headings, &mut || Ok(rows.next()))?;
    Ok(out)
}

pub fn to_json(all: &[Shared], excerpts: bool) -> Value {
    let each = all.iter().map(|one| {
        let mut value = serde_json::to_value(&one.comment).unwrap_or_default();
        if !excerpts && let Value::Object(fields) = &mut value {
            fields.shift_remove("excerpt");
        }
        value["resolved"] = json!({
            "csp": one.system,
            "documentType": one.document_type,
            "file": one.file,
            "state": one.state.map(State::name),
            "address": one.address,
        });
        value
    });
    json!({
        "apiVersion": API_VERSION,
        "kind": "CommentExport",
        "comments": each.collect::<Vec<_>>(),
    })
}
