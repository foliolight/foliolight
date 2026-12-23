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

/// Characters that change the direction of the text around them.
fn turns(c: char) -> bool {
    matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// The comments without any words of the document, unless they are wanted.
fn wanted(all: &[Shared], excerpts: bool) -> Vec<Shared> {
    let mut all = all.to_vec();
    if !excerpts {
        for one in &mut all {
            one.comment.excerpt = None;
            one.comment.anchor.label.clear();
        }
    }
    all
}

/// The text of a comment. Lists, bold text and code stay as they were
/// written. Everything that could make a heading, a link, a picture or HTML
/// becomes text, because the file may be opened anywhere.
fn body(text: &str) -> String {
    let mut out = String::new();
    let mut lines = text.trim_end().lines();
    while let Some(line) = lines.next() {
        let clean = |line: &str| -> String {
            let line = line.chars().filter(|c| !turns(*c));
            line.map(|c| if c.is_control() { ' ' } else { c }).collect()
        };
        if line.trim().starts_with("```") {
            let code = lines.by_ref().take_while(|l| !l.trim().starts_with("```"));
            let code: Vec<String> = code.map(clean).collect();
            // Longer than anything inside, so that it ends where it should.
            let inside = code.iter().map(|l| l.matches('`').count()).max();
            let fence = "`".repeat(inside.unwrap_or(0).max(2) + 1);
            let _ = writeln!(out, "{fence}\n{}\n{fence}", code.join("\n"));
            continue;
        }
        let line = clean(line);
        let start = line.trim_start();
        // Such a line would be a rule, or make the one before it a heading.
        let ruler = !start.is_empty() && start.chars().all(|c| "=-*_ ".contains(c));
        out.push_str(&line[..line.len() - start.len()]);
        if ruler {
            out.push('\\');
        }
        let many = start.contains("```");
        for c in start.chars() {
            if matches!(c, '\\' | '<' | '>' | '[' | ']' | '#' | '!' | '~') || (many && c == '`') {
                out.push('\\');
            }
            out.push(c);
        }
        out.push('\n');
    }
    out
}

/// Text that stays text, on one line.
fn plain(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            c if turns(c) => {}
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
    for one in &wanted(all, excerpts) {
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
        if let Some(excerpt) = &comment.excerpt {
            let _ = write!(out, "\n> {}\n", plain(excerpt));
        }
        let _ = write!(out, "\n{}", body(&comment.text));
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
    let all = wanted(all, excerpts);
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
    let all = wanted(all, excerpts);
    let each = all.iter().map(|one| {
        let mut value = serde_json::to_value(&one.comment).unwrap_or_default();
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
