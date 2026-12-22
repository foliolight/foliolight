// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Pages of children for large JSON files. The index keeps offsets only:
//! where containers near the root start and end, and a checkpoint every
//! [`STRIDE`] children so a page deep in a long list opens without rereading
//! the list from its start.

use super::json_scan::{Flow, Kind, Outcome, Position, Sink, Start, decode_key, scan, scan_from};
use crate::{Limits, ReadError, Reason};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::time::{Duration, Instant};

const STRIDE: u64 = 1000;
/// Containers deeper than this are found on demand.
const INDEX_DEPTH: usize = 4;
/// Containers with fewer children are quick to rescan, so are not recorded.
const MIN_CHILDREN: u64 = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Child {
    pub name: Option<String>,
    pub kind: Kind,
    pub start: u64,
    /// `None` when the page was returned before the end was reached.
    pub end: Option<u64>,
    pub line: u64,
    /// Direct children, for a container whose end was reached.
    pub children: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub items: Vec<Child>,
    /// True when the time budget ran out before the page was full.
    pub partial: bool,
}

#[derive(Debug, Clone)]
struct Container {
    children: u64,
    /// Offset and line of child 0, 1000, 2000 and so on.
    checkpoints: Vec<(u64, u64)>,
}

#[derive(Debug, Default)]
pub struct JsonIndex {
    containers: HashMap<u64, Container>,
}

impl JsonIndex {
    /// Direct children of the container that starts at `offset`, if recorded.
    pub fn child_count(&self, offset: u64) -> Option<u64> {
        self.containers.get(&offset).map(|c| c.children)
    }

    /// Approximate memory used, for the budget in the parsers spec.
    pub fn bytes(&self) -> usize {
        self.containers
            .values()
            .map(|c| size_of::<(u64, Container)>() + c.checkpoints.capacity() * 16)
            .sum()
    }
}

struct Builder<'a> {
    index: JsonIndex,
    open: Vec<(u64, Container)>,
    progress: &'a mut dyn FnMut(u64) -> Flow,
}

impl Builder<'_> {
    fn child(&mut self, at: Position) {
        if at.depth == 0 || at.depth > INDEX_DEPTH + 1 {
            return;
        }
        if let Some((_, parent)) = self.open.get_mut(at.depth - 1) {
            if parent.children.is_multiple_of(STRIDE) {
                parent.checkpoints.push((at.entry, at.entry_line));
            }
            parent.children += 1;
        }
    }
}

impl Sink for Builder<'_> {
    fn enter(&mut self, _kind: Kind, _key: Option<&[u8]>, at: Position) -> Flow {
        self.child(at);
        if at.depth <= INDEX_DEPTH {
            let empty = Container {
                children: 0,
                checkpoints: Vec::new(),
            };
            self.open.push((at.start, empty));
        }
        Flow::Continue
    }
    fn leave(&mut self, depth: usize, _end: u64) -> Flow {
        if depth <= INDEX_DEPTH
            && let Some((start, mut container)) = self.open.pop()
            && container.children >= MIN_CHILDREN
        {
            container.checkpoints.shrink_to_fit();
            self.index.containers.insert(start, container);
        }
        Flow::Continue
    }
    fn scalar(&mut self, _kind: Kind, _key: Option<&[u8]>, at: Position, _end: u64) -> Flow {
        self.child(at);
        Flow::Continue
    }
    fn tick(&mut self, bytes_read: u64) -> Flow {
        (self.progress)(bytes_read)
    }
}

/// Build the index in one pass. `progress` gets the bytes read so far and can
/// cancel, which returns `None`.
pub fn build<R: Read>(
    reader: R,
    limits: &Limits,
    progress: &mut dyn FnMut(u64) -> Flow,
) -> Result<Option<JsonIndex>, ReadError> {
    let mut builder = Builder {
        index: JsonIndex::default(),
        open: Vec::new(),
        progress,
    };
    Ok(match scan(reader, limits, &mut builder)? {
        Outcome::Complete => Some(builder.index),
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

/// Which children to return.
#[derive(Debug, Clone, Copy)]
pub struct Request {
    /// Start offset and line of the container.
    pub container: u64,
    pub line: u64,
    pub first: u64,
    pub count: usize,
    pub budget: Duration,
}

/// Read one page of a container's children. Works without an index, which is
/// how the first page appears while indexing is still running.
pub fn children<R: Read + Seek>(
    reader: &mut R,
    index: Option<&JsonIndex>,
    request: Request,
    limits: &Limits,
) -> Result<Page, ReadError> {
    let mut start = Start::Value {
        offset: request.container,
        line: request.line,
    };
    let mut skip = request.first;
    if let Some(container) = index.and_then(|i| i.containers.get(&request.container)) {
        if request.first >= container.children {
            return Ok(Page {
                items: Vec::new(),
                partial: false,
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
    if request.count > 0 {
        scan_from(reader, start, limits, &mut pager)?;
    }
    for child in &mut pager.items {
        if child.children.is_none() {
            child.children = index.and_then(|i| i.child_count(child.start));
        }
    }
    Ok(Page {
        items: pager.items,
        partial: pager.timed_out,
    })
}

fn io_error(offset: u64, error: &std::io::Error) -> ReadError {
    ReadError {
        reason: Reason::Io,
        offset,
        line: 0,
        detail: format!("read failed ({})", error.kind()),
    }
}

fn seek<R: Seek>(reader: &mut R, offset: u64) -> Result<(), ReadError> {
    reader
        .seek(SeekFrom::Start(offset))
        .map(|_| ())
        .map_err(|e| io_error(offset, &e))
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

    fn page(text: &str, index: Option<&JsonIndex>, container: u64, first: u64, n: usize) -> Page {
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

    fn index(text: &str) -> JsonIndex {
        build(text.as_bytes(), &Limits::default(), &mut |_| Flow::Continue)
            .unwrap()
            .unwrap()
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
    fn indexing_can_be_cancelled() {
        let text = "1,".repeat(1024 * 1024);
        let text = format!("[{text}1]");
        let stopped = build(text.as_bytes(), &Limits::default(), &mut |_| Flow::Stop).unwrap();
        assert!(stopped.is_none());
    }
}
