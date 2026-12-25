// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Reads one value near the start of a file, such as the date a document was
//! last changed, without reading the rest.

use crate::Limits;
use crate::dates::{Millis, parse_iso};
use crate::open::open_document;
use crate::parsers::json_scan::{self, decode_key};
use crate::parsers::node::{Flow, Kind, Position};
use crate::parsers::{xml, yaml};
use crate::tree::json_text;
use quick_xml::events::BytesStart;
use std::io::Read;
use std::path::Path;

const HEAD: u64 = 64 * 1024;

/// Where a format keeps its own date. `*` stands for any one name.
pub type DatePath<'a> = &'a [&'a str];

/// OSCAL documents of every kind keep their date here.
pub const OSCAL_DATE: DatePath<'static> = &["*", "metadata", "last-modified"];

struct Finder<'a> {
    bytes: &'a [u8],
    paths: &'a [DatePath<'a>],
    names: Vec<String>,
    found: Vec<Option<String>>,
}

impl Finder<'_> {
    fn enter(&mut self, depth: usize, name: Option<String>) {
        self.names.truncate(depth);
        self.names.resize(depth, String::new());
        self.names.push(name.unwrap_or_default());
    }

    fn value(&mut self, text: &str) -> Flow {
        // The root value has no name in JSON, so names start at depth 1.
        for (path, found) in self.paths.iter().zip(&mut self.found) {
            let names = &self.names[1.min(self.names.len())..];
            let fits = names.len() == path.len()
                && names.iter().zip(*path).all(|(n, p)| *p == "*" || n == p);
            if fits && found.is_none() {
                *found = Some(text.to_owned());
            }
        }
        if self.found.iter().all(Option::is_some) {
            Flow::Stop
        } else {
            Flow::Continue
        }
    }
}

impl json_scan::Sink for Finder<'_> {
    fn enter(&mut self, _kind: Kind, key: Option<&[u8]>, at: Position) -> Flow {
        Finder::enter(self, at.depth, key.map(decode_key));
        Flow::Continue
    }
    fn leave(&mut self, _depth: usize, _end: u64) -> Flow {
        Flow::Continue
    }
    fn scalar(&mut self, kind: Kind, key: Option<&[u8]>, at: Position, end: u64) -> Flow {
        Finder::enter(self, at.depth, key.map(decode_key));
        let text = json_text(kind, &self.bytes[at.start as usize..end as usize]);
        self.value(&text)
    }
    fn tick(&mut self, _bytes_read: u64) -> Flow {
        Flow::Continue
    }
}

impl xml::Sink for Finder<'_> {
    const WANTS_TEXT: bool = true;
    fn enter(&mut self, tag: &BytesStart<'_>, at: Position) -> Result<Flow, crate::ReadError> {
        // One level lower, to line up with the unnamed root of JSON.
        Finder::enter(
            self,
            at.depth + 1,
            Some(tag.local_name().as_ref().to_string()),
        );
        Ok(Flow::Continue)
    }
    fn leave(&mut self, _depth: usize, _end: u64) -> Flow {
        Flow::Continue
    }
    fn text(&mut self, at: Position, _end: u64, content: String) -> Flow {
        self.names.truncate(at.depth + 1);
        self.value(content.trim())
    }
    fn tick(&mut self, _bytes_read: u64) -> Flow {
        Flow::Continue
    }
}

fn find(head: &[u8], paths: &[DatePath<'_>], limits: &Limits) -> Vec<Option<String>> {
    let head = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
    let mut finder = Finder {
        bytes: head,
        paths,
        names: Vec::new(),
        found: vec![None; paths.len()],
    };
    // The head usually stops in the middle of a value. That is expected, so
    // errors only mean nothing more was found.
    match head.iter().find(|b| !b.is_ascii_whitespace()) {
        Some(b'{' | b'[') => {
            let _ = json_scan::scan(head, limits, &mut finder);
        }
        Some(b'<') => {
            let _ = xml::walk(head, 0, 1, false, limits, &mut finder);
        }
        Some(_) => {
            // Cut at a line end, so the last line is whole.
            let end = if (head.len() as u64) < HEAD {
                head.len()
            } else {
                head.iter().rposition(|b| *b == b'\n').unwrap_or(0)
            };
            if let Ok(tree) = yaml::parse(&head[..end], limits) {
                visit_yaml(&tree, 0, 0, &mut finder);
            }
        }
        None => {}
    }
    finder.found
}

fn visit_yaml(tree: &yaml::Tree, id: usize, depth: usize, finder: &mut Finder<'_>) {
    let node = &tree.nodes[id];
    finder.enter(depth, node.name.clone());
    if node.kind == Kind::Object {
        if depth < 8 {
            for &child in &node.children {
                visit_yaml(tree, child, depth + 1, finder);
            }
        }
    } else if node.kind != Kind::Array {
        finder.value(&node.text);
    }
}

/// The document's own date: the first path in `paths` that holds a date.
pub fn document_date(path: &Path, paths: &[DatePath<'_>], limits: &Limits) -> Option<Millis> {
    let mut head = Vec::new();
    let read = open_document(path, limits)
        .ok()?
        .take(HEAD)
        .read_to_end(&mut head);
    read.ok()?;
    let found = find(&head, paths, limits);
    found.iter().flatten().find_map(|text| parse_iso(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(text: &str) -> Option<String> {
        find(text.as_bytes(), &[OSCAL_DATE], &Limits::default()).remove(0)
    }

    #[test]
    fn dates_in_every_format_even_when_cut_off() {
        let date = Some("2026-10-14T10:00:00Z".to_owned());
        assert_eq!(
            one(
                r#"{"ssp": {"uuid": "x", "metadata": {"a": [1], "last-modified": "2026-10-14T10:00:00Z", "b": "#
            ),
            date
        );
        assert_eq!(
            one(
                "<ssp><metadata><title>t</title><last-modified>2026-10-14T10:00:00Z</last-modified><x"
            ),
            date
        );
        assert_eq!(
            one("ssp:\n  metadata:\n    last-modified: 2026-10-14T10:00:00Z\n    title: x\n"),
            date
        );
    }

    #[test]
    fn only_the_right_place_counts() {
        assert_eq!(
            one(r#"{"a": {"b": {"metadata": {"last-modified": "2026-01-01"}}}}"#),
            None
        );
        assert_eq!(
            one(r#"{"metadata": {"last-modified": "2026-01-01"}}"#),
            None
        );
        assert_eq!(one("not: [closed"), None);
        assert_eq!(one(""), None);
    }

    #[test]
    fn the_first_path_that_is_a_date_wins() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.json");
        std::fs::write(
            &path,
            r#"{"reportPeriod": {"to": "2026-10-31"}, "generatedAt": "soon"}"#,
        )
        .unwrap();
        let paths: [DatePath; 2] = [&["generatedAt"], &["reportPeriod", "to"]];
        assert_eq!(
            document_date(&path, &paths, &Limits::default()),
            parse_iso("2026-10-31")
        );
    }
}
