// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Collects every top-level field name and its type, wherever it sits in the
//! file. A deciding field can come after megabytes of data, so reading only
//! the start of a file is not enough to recognize its format.

use super::json_scan::{Sink, decode_key, scan};
use super::node::{Flow, Kind, Outcome, Position};
use crate::{Limits, ReadError};
use std::io::Read;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootField {
    pub name: String,
    pub kind: Kind,
    /// Where the value starts, and where it ends for simple values.
    pub start: u64,
    pub end: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootFields {
    /// `None` when the scan stopped before any value.
    pub root: Option<Kind>,
    /// In file order. For a repeated name, the last type is kept.
    pub fields: Vec<RootField>,
    /// True when a cap was reached, so fields may be missing from the list.
    pub partial: bool,
}

/// How much work one check may do.
#[derive(Debug, Clone)]
pub struct Budget {
    pub max_bytes: u64,
    pub max_time: Duration,
    pub max_fields: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            max_bytes: 512 * 1024 * 1024,
            max_time: Duration::from_secs(5),
            max_fields: 10_000,
        }
    }
}

struct Collector<'a> {
    budget: &'a Budget,
    started: Instant,
    root: Option<Kind>,
    fields: Vec<RootField>,
}

impl Collector<'_> {
    fn record(&mut self, kind: Kind, key: Option<&[u8]>, at: Position, end: Option<u64>) -> Flow {
        match (at.depth, key) {
            (0, _) => self.root = Some(kind),
            (1, Some(raw)) => {
                let name = decode_key(raw);
                if let Some(field) = self.fields.iter_mut().find(|f| f.name == name) {
                    (field.kind, field.start, field.end) = (kind, at.start, end);
                } else if self.fields.len() >= self.budget.max_fields {
                    return Flow::Stop;
                } else {
                    self.fields.push(RootField {
                        name,
                        kind,
                        start: at.start,
                        end,
                    });
                }
            }
            _ => {}
        }
        Flow::Continue
    }
}

impl Sink for Collector<'_> {
    fn enter(&mut self, kind: Kind, key: Option<&[u8]>, at: Position) -> Flow {
        self.record(kind, key, at, None)
    }
    fn scalar(&mut self, kind: Kind, key: Option<&[u8]>, at: Position, end: u64) -> Flow {
        self.record(kind, key, at, Some(end))
    }
    fn tick(&mut self, bytes_read: u64) -> Flow {
        if bytes_read >= self.budget.max_bytes || self.started.elapsed() >= self.budget.max_time {
            Flow::Stop
        } else {
            Flow::Continue
        }
    }
}

pub fn root_fields<R: Read>(
    reader: R,
    limits: &Limits,
    budget: &Budget,
) -> Result<RootFields, ReadError> {
    let mut collector = Collector {
        budget,
        started: Instant::now(),
        root: None,
        fields: Vec::new(),
    };
    let outcome = scan(reader, limits, &mut collector)?;
    Ok(RootFields {
        root: collector.root,
        fields: collector.fields,
        partial: outcome == Outcome::Stopped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str, budget: &Budget) -> RootFields {
        root_fields(text.as_bytes(), &Limits::default(), budget).unwrap()
    }

    fn six_megabytes_then_a_field() -> String {
        let row = format!("{{\"note\":\"{}\"}},", "x".repeat(1000));
        format!(
            "{{\"first\":[{}{{}}],\"deciding\":[]}}",
            row.repeat(6 * 1024)
        )
    }

    #[test]
    fn finds_a_field_that_comes_after_five_megabytes() {
        let text = six_megabytes_then_a_field();
        assert!(text.find("deciding").unwrap() > 5 * 1024 * 1024);
        let found = read(&text, &Budget::default());
        assert!(!found.partial);
        assert_eq!(found.root, Some(Kind::Object));
        let names: Vec<_> = found.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["first", "deciding"]);
    }

    #[test]
    fn says_so_when_it_stops_early() {
        let budget = Budget {
            max_bytes: 1024 * 1024,
            ..Budget::default()
        };
        let found = read(&six_megabytes_then_a_field(), &budget);
        assert!(found.partial);
        assert_eq!(found.fields.len(), 1);
    }

    #[test]
    fn ignores_nested_names_and_keeps_the_last_type_of_a_repeat() {
        let found = read(
            r#"{"a":{"inner":1},"b":"text","a":[1],"caf\u00e9":null}"#,
            &Budget::default(),
        );
        let got: Vec<_> = found
            .fields
            .iter()
            .map(|f| (f.name.as_str(), f.kind))
            .collect();
        assert_eq!(
            got,
            [
                ("a", Kind::Array),
                ("b", Kind::String),
                ("café", Kind::Null)
            ]
        );
    }

    #[test]
    fn a_list_at_the_root_has_no_fields() {
        let found = read(r#"[{"a":1}]"#, &Budget::default());
        assert_eq!((found.root, found.fields.len()), (Some(Kind::Array), 0));
    }
}
