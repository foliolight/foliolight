// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Pages of children for large JSON files. The index keeps offsets only:
//! where containers near the root start and end, and a checkpoint every
//! [`STRIDE`] children so a page deep in a long list opens without rereading
//! the list from its start.

use super::json_scan::{Sink, Start, decode_key, scan, scan_from};
use super::node::{
    Child, Flow, IndexBuilder, Kind, OffsetIndex, Outcome, Page, Position, Request, STRIDE,
    io_error, seek, stopped_by_damage,
};
use crate::{Limits, ReadError};
use std::collections::HashMap;
use std::collections::hash_map::{Entry, RandomState};
use std::hash::BuildHasher;
use std::io::{Read, Seek};
use std::time::Instant;

/// A name used twice in one object. Readers show the last value, so the first
/// would be overlooked without a notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Repeated {
    pub first_line: u64,
    pub line: u64,
}

const MOST_REPEATED: usize = 20;
/// Names remembered per object, to bound memory.
const MOST_NAMES: usize = 1_000_000;

/// The names seen so far in each open object, as hashes.
#[derive(Default)]
struct Names {
    open: Vec<HashMap<u64, u64>>,
    hasher: RandomState,
    repeated: Vec<Repeated>,
}

impl Names {
    fn see(&mut self, key: Option<&[u8]>, line: u64) {
        let (Some(key), Some(names)) = (key, self.open.last_mut()) else {
            return;
        };
        if self.repeated.len() == MOST_REPEATED || names.len() == MOST_NAMES {
            return;
        }
        // The same name can be written with and without escapes.
        let hash = if key.contains(&b'\\') {
            self.hasher.hash_one(decode_key(key).as_bytes())
        } else {
            self.hasher.hash_one(key)
        };
        match names.entry(hash) {
            Entry::Vacant(free) => {
                free.insert(line);
            }
            Entry::Occupied(first) => self.repeated.push(Repeated {
                first_line: *first.get(),
                line,
            }),
        }
    }
}

struct Builder<'a>(IndexBuilder<'a>, Names);

impl Sink for Builder<'_> {
    fn enter(&mut self, _kind: Kind, key: Option<&[u8]>, at: Position) -> Flow {
        self.1.see(key, at.line);
        self.1.open.push(HashMap::new());
        self.0.child(at);
        self.0.open(at);
        Flow::Continue
    }
    fn leave(&mut self, depth: usize, _end: u64) -> Flow {
        self.1.open.pop();
        self.0.close(depth);
        Flow::Continue
    }
    fn scalar(&mut self, _kind: Kind, key: Option<&[u8]>, at: Position, _end: u64) -> Flow {
        self.1.see(key, at.line);
        self.0.child(at);
        Flow::Continue
    }
    fn tick(&mut self, bytes_read: u64) -> Flow {
        self.0.tick(bytes_read)
    }
}

/// Build the index in one pass. `progress` gets the bytes read so far and can
/// cancel, which returns `None`.
pub fn build<R: Read>(
    reader: R,
    limits: &Limits,
    progress: &mut dyn FnMut(u64) -> Flow,
) -> Result<Option<(OffsetIndex, Vec<Repeated>)>, ReadError> {
    let mut builder = Builder(IndexBuilder::new(progress), Names::default());
    Ok(match scan(reader, limits, &mut builder)? {
        Outcome::Complete => Some((builder.0.finish(), builder.1.repeated)),
        Outcome::Stopped => None,
    })
}

struct Pager {
    skip: u64,
    want: usize,
    items: Vec<Child>,
    nested: u64,
    deadline: Instant,
    timed_out: bool,
}

impl Pager {
    fn begin(&mut self, kind: Kind, key: Option<&[u8]>, at: Position, end: Option<u64>) -> Flow {
        if at.depth == 2 {
            self.nested += 1;
        }
        if at.depth != 1 || self.skip > 0 {
            return Flow::Continue;
        }
        if self.items.len() == self.want {
            return Flow::Stop;
        }
        self.nested = 0;
        self.items.push(Child {
            name: key.map(decode_key),
            kind,
            start: at.start,
            end,
            line: at.line,
            children: None,
            attributes: Vec::new(),
        });
        Flow::Continue
    }

    /// One child has ended.
    fn finished(&mut self) -> Flow {
        if self.skip > 0 {
            self.skip -= 1;
        } else if self.items.len() == self.want {
            return Flow::Stop;
        }
        Flow::Continue
    }
}

impl Sink for Pager {
    fn enter(&mut self, kind: Kind, key: Option<&[u8]>, at: Position) -> Flow {
        self.begin(kind, key, at, None)
    }
    fn leave(&mut self, depth: usize, end: u64) -> Flow {
        match depth {
            0 => Flow::Stop,
            1 => {
                if self.skip == 0
                    && let Some(child) = self.items.last_mut()
                {
                    child.end = Some(end);
                    child.children = Some(self.nested);
                }
                self.finished()
            }
            _ => Flow::Continue,
        }
    }
    fn scalar(&mut self, kind: Kind, key: Option<&[u8]>, at: Position, end: u64) -> Flow {
        if self.begin(kind, key, at, Some(end)) == Flow::Stop {
            return Flow::Stop;
        }
        if at.depth == 1 {
            self.finished()
        } else {
            Flow::Continue
        }
    }
    fn tick(&mut self, _bytes_read: u64) -> Flow {
        if Instant::now() >= self.deadline {
            self.timed_out = true;
            return Flow::Stop;
        }
        Flow::Continue
    }
}

/// Receives a child's name, start, end and line.
pub type EachChild<'a> = dyn FnMut(Option<String>, u64, u64, u64) -> Result<Flow, ReadError> + 'a;

struct Each<'a, 'b> {
    each: &'a mut EachChild<'b>,
    open: Option<(Option<String>, Position)>,
    failed: Option<ReadError>,
}

impl Each<'_, '_> {
    fn give(&mut self, name: Option<String>, at: Position, end: u64) -> Flow {
        (self.each)(name, at.start, end, at.line).unwrap_or_else(|error| {
            self.failed = Some(error);
            Flow::Stop
        })
    }
}

impl Sink for Each<'_, '_> {
    fn enter(&mut self, _kind: Kind, key: Option<&[u8]>, at: Position) -> Flow {
        if at.depth == 1 {
            self.open = Some((key.map(decode_key), at));
        }
        Flow::Continue
    }
    fn leave(&mut self, depth: usize, end: u64) -> Flow {
        match depth {
            0 => Flow::Stop,
            1 => match self.open.take() {
                Some((name, at)) => self.give(name, at, end),
                None => Flow::Continue,
            },
            _ => Flow::Continue,
        }
    }
    fn scalar(&mut self, _kind: Kind, key: Option<&[u8]>, at: Position, end: u64) -> Flow {
        if at.depth == 1 {
            return self.give(key.map(decode_key), at, end);
        }
        Flow::Continue
    }
    fn tick(&mut self, _bytes_read: u64) -> Flow {
        Flow::Continue
    }
}

/// Visit every child of the container at `offset` in one pass.
pub fn each_child<R: Read + Seek>(
    reader: &mut R,
    offset: u64,
    line: u64,
    limits: &Limits,
    each: &mut EachChild<'_>,
) -> Result<(), ReadError> {
    seek(reader, offset)?;
    let mut sink = Each {
        each,
        open: None,
        failed: None,
    };
    scan_from(reader, Start::Value { offset, line }, limits, &mut sink)?;
    sink.failed.map_or(Ok(()), Err)
}

/// Read one page of a container's children. Works without an index, which is
/// how the first page appears while indexing is still running.
pub fn children<R: Read + Seek>(
    reader: &mut R,
    index: Option<&OffsetIndex>,
    request: Request,
    limits: &Limits,
) -> Result<Page, ReadError> {
    let mut start = Start::Value {
        offset: request.container,
        line: request.line,
    };
    let mut skip = request.first;
    if let Some(container) = index.and_then(|i| i.get(request.container)) {
        if request.first >= container.children {
            return Ok(Page {
                items: Vec::new(),
                partial: false,
                damage: None,
            });
        }
        let nearest = (request.first / STRIDE) as usize;
        if let Some(&(offset, line)) = container.checkpoints.get(nearest) {
            let in_object = byte_at(reader, request.container)? == b'{';
            start = Start::Child {
                offset,
                line,
                in_object,
            };
            skip = request.first % STRIDE;
        }
    }
    let offset = match start {
        Start::Document => 0,
        Start::Value { offset, .. } | Start::Child { offset, .. } => offset,
    };
    seek(reader, offset)?;
    let mut pager = Pager {
        skip,
        want: request.count,
        items: Vec::new(),
        nested: 0,
        deadline: Instant::now() + request.budget,
        timed_out: false,
    };
    let mut damage = None;
    if request.count > 0 {
        let scan = scan_from(reader, start, limits, &mut pager);
        damage = stopped_by_damage(scan, &pager.items)?;
    }
    for child in &mut pager.items {
        if child.children.is_none() {
            child.children = index.and_then(|i| i.child_count(child.start));
        }
    }
    Ok(Page {
        items: pager.items,
        partial: pager.timed_out,
        damage,
    })
}

fn byte_at<R: Read + Seek>(reader: &mut R, offset: u64) -> Result<u8, ReadError> {
    seek(reader, offset)?;
    let mut byte = [0u8];
    reader
        .read_exact(&mut byte)
        .map_err(|e| io_error(offset, &e))?;
    Ok(byte[0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::time::Duration;

    fn page(text: &str, index: Option<&OffsetIndex>, container: u64, first: u64, n: usize) -> Page {
        let request = Request {
            container,
            line: 1,
            first,
            count: n,
            budget: Duration::from_secs(30),
        };
        children(
            &mut Cursor::new(text.as_bytes()),
            index,
            request,
            &Limits::default(),
        )
        .unwrap()
    }

    fn index(text: &str) -> OffsetIndex {
        build(text.as_bytes(), &Limits::default(), &mut |_| Flow::Continue)
            .unwrap()
            .unwrap()
            .0
    }

    #[test]
    fn a_page_describes_each_child() {
        let text = r#"{"name":"x","list":[1,2,3],"empty":{}}"#;
        let got = page(text, None, 0, 0, 50);
        let summary: Vec<_> = got
            .items
            .iter()
            .map(|c| {
                let end = c.end.unwrap() as usize;
                let source = &text[c.start as usize..end];
                (c.name.as_deref().unwrap(), source, c.children)
            })
            .collect();
        assert_eq!(
            summary,
            [
                ("name", "\"x\"", None),
                ("list", "[1,2,3]", Some(3)),
                ("empty", "{}", Some(0)),
            ]
        );
        assert!(!got.partial);
    }

    #[test]
    fn pages_are_the_same_with_and_without_an_index() {
        let rows: Vec<String> = (0..3500)
            .map(|i| format!("\n{{\"id\":{i},\"tags\":[\"a\",\"b\"]}}"))
            .collect();
        let list = format!("[{}]", rows.join(","));
        let fields: Vec<String> = (0..2500).map(|i| format!("\n\"k{i}\" : {i}")).collect();
        let object = format!("{{{}}}", fields.join(","));
        for text in [list, object] {
            let built = index(&text);
            for first in [0, 1, 999, 1000, 1001, 2400, 2499, 3499, 9000] {
                let with = page(&text, Some(&built), 0, first, 7);
                assert_eq!(with, page(&text, None, 0, first, 7), "from {first}");
            }
        }
    }

    #[test]
    fn nested_containers_are_counted_and_paged() {
        let items = vec!["{\"v\":[0,1]}"; 1200].join(",");
        let text = format!("{{\"a\":{{\"b\":[{items}]}}}}");
        let start = text.find('[').unwrap() as u64;
        let built = index(&text);
        assert_eq!(built.child_count(start), Some(1200));
        let got = page(&text, Some(&built), start, 1199, 10);
        assert_eq!((got.items.len(), got.items[0].children), (1, Some(1)));
    }

    #[test]
    fn a_page_that_runs_out_of_time_shows_what_it_found() {
        let big = "7,".repeat(2 * 1024 * 1024);
        let text = format!("{{\"title\":\"t\",\"rows\":[{big}7],\"last\":1}}");
        let request = Request {
            container: 0,
            line: 1,
            first: 0,
            count: 50,
            budget: Duration::ZERO,
        };
        let got = children(
            &mut Cursor::new(text.as_bytes()),
            None,
            request,
            &Limits::default(),
        )
        .unwrap();
        assert!(got.partial);
        assert_eq!(got.items.len(), 2);
        assert_eq!((got.items[1].end, got.items[1].children), (None, None));
    }

    #[test]
    fn a_page_keeps_what_came_before_the_damage() {
        let read = |text: &str, container, first| {
            let request = Request {
                container,
                line: 1,
                first,
                count: 50,
                budget: Duration::from_secs(30),
            };
            children(
                &mut Cursor::new(text.as_bytes()),
                None,
                request,
                &Limits::default(),
            )
        };
        let text = r#"{"a": {"b": "kept"}, "c": [1, 2"#;
        let top = read(text, 0, 0).unwrap();
        assert!(top.damage.is_some());
        let names: Vec<_> = top.items.iter().map(|c| c.name.as_deref()).collect();
        assert_eq!(names, [Some("a"), Some("c")]);
        assert_eq!((top.items[1].end, top.items[1].children), (None, None));
        assert!(read(text, top.items[0].start, 0).unwrap().damage.is_none());
        assert!(read(text, top.items[1].start, 0).unwrap().damage.is_some());
        // Nothing before the damage, so there is only the error.
        assert!(read("{\"a\" 1}", 0, 0).is_err());
        assert!(read(text, 0, 2).is_err());
    }

    #[test]
    fn indexing_can_be_cancelled() {
        let text = "1,".repeat(1024 * 1024);
        let text = format!("[{text}1]");
        let stopped = build(text.as_bytes(), &Limits::default(), &mut |_| Flow::Stop).unwrap();
        assert!(stopped.is_none());
    }
}
