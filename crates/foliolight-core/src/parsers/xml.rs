// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! XML: the same offset index and paging as JSON, over quick-xml's streaming
//! reader. DTDs and custom entities are refused, so external entities and
//! entity expansion cannot happen.

use super::node::{
    Child, Flow, IndexBuilder, Kind, OffsetIndex, Outcome, Page, Position, Request, STRIDE, seek,
    stopped_by_damage,
};
use crate::{Limits, ReadError, Reason};
use quick_xml::errors::{Error, IllFormedError};
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use std::io::{BufRead, BufReader, Read, Seek};
use std::time::Instant;

const CHUNK: usize = 256 * 1024;
/// Events between checks for cancellation and time.
const TICK: u32 = 4096;
/// Long attribute values are shortened in listings.
const PREVIEW: usize = 4096;

pub(crate) trait Sink {
    /// Whether `text` should be given the decoded text. Skipping it is faster.
    const WANTS_TEXT: bool = false;
    /// Whether text of only spaces counts. It rarely means anything.
    const KEEPS_SPACES: bool = false;
    fn enter(&mut self, tag: &BytesStart<'_>, at: Position) -> Result<Flow, ReadError>;
    fn leave(&mut self, depth: usize, end: u64) -> Flow;
    fn text(&mut self, at: Position, end: u64, content: String) -> Flow;
    fn tick(&mut self, bytes_read: u64) -> Flow;
}

/// Refuses to hand over more than `limit` bytes for one event. Without this,
/// one enormous text node would be held in memory before it could be checked.
struct Guard<R> {
    inner: R,
    used: u64,
    limit: u64,
}

impl<R: BufRead> Read for Guard<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let n = self.fill_buf()?.read(out)?;
        self.consume(n);
        Ok(n)
    }
}

impl<R: BufRead> BufRead for Guard<R> {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        if self.used > self.limit {
            return Err(std::io::ErrorKind::FileTooLarge.into());
        }
        self.inner.fill_buf()
    }
    fn consume(&mut self, n: usize) {
        self.used += n as u64;
        self.inner.consume(n);
    }
}

fn fail(reason: Reason, offset: u64, line: u64, detail: &str) -> ReadError {
    ReadError {
        reason,
        offset,
        line,
        detail: detail.to_owned(),
    }
}

/// Messages never repeat names or text from the file.
fn explain(error: &Error, offset: u64, line: u64) -> ReadError {
    let (reason, detail) = match error {
        Error::Io(e) if e.kind() == std::io::ErrorKind::FileTooLarge => {
            (Reason::StringTooLong, "one text value is too long")
        }
        Error::Io(_) => (Reason::Io, "read failed"),
        Error::Syntax(_) => (Reason::UnexpectedEnd, "a tag or comment is not closed"),
        Error::IllFormed(IllFormedError::MismatchedEndTag { .. }) => (
            Reason::Syntax,
            "a closing tag does not match its opening tag",
        ),
        Error::IllFormed(_) => (Reason::Syntax, "not well-formed XML"),
        Error::InvalidAttr(_) => (Reason::Syntax, "an attribute is not valid"),
        _ => (Reason::Syntax, "not valid XML"),
    };
    fail(reason, offset, line, detail)
}

fn newlines(text: &str) -> u64 {
    text.bytes().filter(|b| *b == b'\n').count() as u64
}

/// Walk events from `base`. When `inside` is true the reader is at a child of
/// an open element, and children are reported at depth 1.
pub(crate) fn walk<R: Read, S: Sink>(
    reader: R,
    base: u64,
    first_line: u64,
    inside: bool,
    limits: &Limits,
    sink: &mut S,
) -> Result<Outcome, ReadError> {
    let mut xml = Reader::from_reader(Guard {
        inner: BufReader::with_capacity(CHUNK, reader),
        used: 0,
        limit: limits.max_string_bytes,
    });
    xml.config_mut().check_end_names = true;
    xml.config_mut().allow_unmatched_ends = inside;
    let floor = usize::from(inside);
    let mut depth = floor;
    let mut line = first_line;
    let mut roots = 0;
    // Text, CDATA and character references in a row are one text node.
    let mut text: Option<(Position, String)> = None;
    let mut buffer = Vec::new();
    let mut events = 0u32;
    loop {
        let start = base + xml.buffer_position();
        buffer.clear();
        xml.get_mut().used = 0;
        let event = xml
            .read_event_into(&mut buffer)
            .map_err(|e| explain(&e, start, line))?;
        let end = base + xml.buffer_position();
        if end > limits.max_file_bytes {
            return Err(fail(
                Reason::TooLarge,
                start,
                line,
                "file is over the size limit",
            ));
        }
        let at = Position {
            depth,
            start,
            line,
            entry: start,
            entry_line: line,
        };
        line += newlines(&event);

        let is_text = match &event {
            Event::Text(t) => {
                text.is_some() || !t.trim().is_empty() || (S::KEEPS_SPACES && depth > 0)
            }
            Event::CData(_) => true,
            Event::GeneralRef(r) => {
                let known = matches!(&**r, "lt" | "gt" | "amp" | "apos" | "quot");
                if !known && !matches!(r.resolve_char_ref(), Ok(Some(_))) {
                    let detail = "the file uses a custom XML entity, which is blocked for safety";
                    return Err(fail(Reason::Entity, start, at.line, detail));
                }
                true
            }
            _ => false,
        };
        if is_text {
            if depth == 0 {
                return Err(fail(
                    Reason::Syntax,
                    start,
                    at.line,
                    "text outside the main element",
                ));
            }
            let (_, content) = text.get_or_insert_with(|| (at, String::new()));
            if S::WANTS_TEXT {
                match &event {
                    Event::Text(t) => content.push_str(t),
                    Event::CData(c) => content.push_str(c),
                    Event::GeneralRef(r) => content.push(match &**r {
                        "lt" => '<',
                        "gt" => '>',
                        "amp" => '&',
                        "apos" => '\'',
                        "quot" => '"',
                        _ => r.resolve_char_ref().ok().flatten().unwrap_or('\u{fffd}'),
                    }),
                    _ => {}
                }
                if content.len() as u64 > limits.max_string_bytes {
                    let detail = "one text value is too long";
                    return Err(fail(Reason::StringTooLong, start, at.line, detail));
                }
            }
        } else if !matches!(event, Event::Text(_) | Event::Comment(_) | Event::PI(_))
            && let Some((open, content)) = text.take()
            && sink.text(open, start, content) == Flow::Stop
        {
            return Ok(Outcome::Stopped);
        }

        let flow = match &event {
            Event::Start(tag) | Event::Empty(tag) => {
                if depth == 0 {
                    roots += 1;
                    if roots > 1 {
                        let detail = "more than one main element";
                        return Err(fail(Reason::Syntax, start, at.line, detail));
                    }
                }
                if depth >= limits.max_depth {
                    let detail = "data is nested too deeply";
                    return Err(fail(Reason::TooDeep, start, at.line, detail));
                }
                if tag.name().as_ref().is_empty() {
                    let detail = "an element has no name";
                    return Err(fail(Reason::Syntax, start, at.line, detail));
                }
                if tag.name().as_ref().len() > limits.max_name_bytes {
                    let detail = "element name is too long";
                    return Err(fail(Reason::NameTooLong, start, at.line, detail));
                }
                // The limit is checked first because duplicate checks compare pairs.
                if tag.attributes().with_checks(false).count() > limits.max_attributes {
                    let detail = "an element has too many attributes";
                    return Err(fail(Reason::TooManyAttributes, start, at.line, detail));
                }
                for attribute in tag.attributes() {
                    let Ok(attribute) = attribute else {
                        let detail = "an attribute is not valid";
                        return Err(fail(Reason::Syntax, start, at.line, detail));
                    };
                    if attribute.key.as_ref().len() > limits.max_name_bytes {
                        let detail = "an attribute name is too long";
                        return Err(fail(Reason::NameTooLong, start, at.line, detail));
                    }
                    if attribute.normalized_value(XmlVersion::Implicit1_0).is_err() {
                        let detail =
                            "an attribute uses a custom XML entity, which is blocked for safety";
                        return Err(fail(Reason::Entity, start, at.line, detail));
                    }
                }
                let mut flow = sink.enter(tag, at)?;
                if matches!(event, Event::Start(_)) {
                    depth += 1;
                } else if flow == Flow::Continue {
                    flow = sink.leave(depth, end);
                }
                flow
            }
            Event::End(_) => {
                if depth == floor {
                    // The end of the element this walk started inside.
                    return Ok(Outcome::Complete);
                }
                depth -= 1;
                sink.leave(depth, end)
            }
            Event::DocType(_) => {
                let detail = "the file uses a DTD, which is blocked for safety";
                return Err(fail(Reason::Dtd, start, at.line, detail));
            }
            Event::Eof => {
                if depth > 0 || roots == 0 {
                    let detail = "the data ends unexpectedly";
                    return Err(fail(Reason::UnexpectedEnd, start, line, detail));
                }
                return Ok(Outcome::Complete);
            }
            _ => Flow::Continue,
        };
        events += 1;
        if flow == Flow::Stop
            || (events.is_multiple_of(TICK) && sink.tick(end - base) == Flow::Stop)
        {
            return Ok(Outcome::Stopped);
        }
    }
}

struct Builder<'a>(IndexBuilder<'a>);

impl Sink for Builder<'_> {
    fn enter(&mut self, _tag: &BytesStart<'_>, at: Position) -> Result<Flow, ReadError> {
        self.0.child(at);
        self.0.open(at);
        Ok(Flow::Continue)
    }
    fn leave(&mut self, depth: usize, _end: u64) -> Flow {
        self.0.close(depth);
        Flow::Continue
    }
    fn text(&mut self, at: Position, _end: u64, _content: String) -> Flow {
        self.0.child(at);
        Flow::Continue
    }
    fn tick(&mut self, bytes_read: u64) -> Flow {
        self.0.tick(bytes_read)
    }
}

/// Build the index in one pass. `progress` can cancel, which returns `None`.
pub fn build<R: Read>(
    reader: R,
    limits: &Limits,
    progress: &mut dyn FnMut(u64) -> Flow,
) -> Result<Option<OffsetIndex>, ReadError> {
    let mut builder = Builder(IndexBuilder::new(progress));
    Ok(match walk(reader, 0, 1, false, limits, &mut builder)? {
        Outcome::Complete => Some(builder.0.finish()),
        Outcome::Stopped => None,
    })
}

struct Pager {
    /// Depth of the wanted children: 0 lists the document's main element.
    level: usize,
    skip: u64,
    want: usize,
    items: Vec<Child>,
    nested: u64,
    deadline: Instant,
    timed_out: bool,
}

impl Pager {
    fn finished(&mut self) -> Flow {
        if self.skip > 0 {
            self.skip -= 1;
        } else if self.items.len() == self.want {
            return Flow::Stop;
        }
        Flow::Continue
    }
}

fn shorten(value: &str) -> String {
    match value.char_indices().nth(PREVIEW) {
        Some((cut, _)) => format!("{}\u{2026}", &value[..cut]),
        None => value.to_owned(),
    }
}

impl Sink for Pager {
    fn enter(&mut self, tag: &BytesStart<'_>, at: Position) -> Result<Flow, ReadError> {
        if at.depth == self.level + 1 {
            self.nested += 1;
        }
        if at.depth == self.level && self.skip == 0 {
            self.nested = 0;
            let mut attributes = Vec::new();
            for attribute in tag.attributes().flatten() {
                let value = attribute
                    .normalized_value(XmlVersion::Implicit1_0)
                    .map_err(|_| {
                        let detail =
                            "an attribute uses a custom XML entity, which is blocked for safety";
                        fail(Reason::Entity, at.start, at.line, detail)
                    })?;
                attributes.push((attribute.key.as_ref().to_string(), shorten(&value)));
            }
            self.items.push(Child {
                name: Some(tag.name().as_ref().to_string()),
                kind: Kind::Element,
                start: at.start,
                end: None,
                line: at.line,
                children: None,
                attributes,
            });
        }
        Ok(Flow::Continue)
    }
    fn leave(&mut self, depth: usize, end: u64) -> Flow {
        if depth < self.level {
            return Flow::Stop;
        }
        if depth > self.level {
            return Flow::Continue;
        }
        if self.skip == 0
            && let Some(child) = self.items.last_mut()
        {
            child.end = Some(end);
            child.children = Some(self.nested);
        }
        self.finished()
    }
    fn text(&mut self, at: Position, end: u64, _content: String) -> Flow {
        if at.depth == self.level + 1 {
            self.nested += 1;
        }
        if at.depth != self.level {
            return Flow::Continue;
        }
        if self.skip == 0 {
            self.items.push(Child {
                name: None,
                kind: Kind::Text,
                start: at.start,
                end: Some(end),
                line: at.line,
                children: None,
                attributes: Vec::new(),
            });
        }
        self.finished()
    }
    fn tick(&mut self, _bytes_read: u64) -> Flow {
        if Instant::now() >= self.deadline {
            self.timed_out = true;
            return Flow::Stop;
        }
        Flow::Continue
    }
}

fn run_page<R: Read + Seek>(
    reader: &mut R,
    index: Option<&OffsetIndex>,
    from: (u64, u64),
    inside: bool,
    mut pager: Pager,
    limits: &Limits,
) -> Result<Page, ReadError> {
    let mut damage = None;
    if pager.want > 0 {
        seek(reader, from.0)?;
        let scan = walk(reader, from.0, from.1, inside, limits, &mut pager);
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

/// The document's main element.
pub fn root<R: Read + Seek>(
    reader: &mut R,
    index: Option<&OffsetIndex>,
    budget: std::time::Duration,
    limits: &Limits,
) -> Result<Page, ReadError> {
    let pager = Pager {
        level: 0,
        skip: 0,
        want: 1,
        items: Vec::new(),
        nested: 0,
        deadline: Instant::now() + budget,
        timed_out: false,
    };
    run_page(reader, index, (0, 1), false, pager, limits)
}

/// One page of an element's children. Works without an index.
pub fn children<R: Read + Seek>(
    reader: &mut R,
    index: Option<&OffsetIndex>,
    request: Request,
    limits: &Limits,
) -> Result<Page, ReadError> {
    let mut from = (request.container, request.line);
    let mut inside = false;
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
        if let Some(&checkpoint) = container.checkpoints.get(nearest) {
            from = checkpoint;
            inside = true;
            skip = request.first % STRIDE;
        }
    }
    let pager = Pager {
        level: 1,
        skip,
        want: request.count,
        items: Vec::new(),
        nested: 0,
        deadline: Instant::now() + request.budget,
        timed_out: false,
    };
    run_page(reader, index, from, inside, pager, limits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::time::Duration;

    const LONG: Duration = Duration::from_secs(30);

    fn index(text: &str) -> Result<OffsetIndex, ReadError> {
        build(text.as_bytes(), &Limits::default(), &mut |_| Flow::Continue).map(Option::unwrap)
    }

    fn reason(text: &str) -> Reason {
        index(text).unwrap_err().reason
    }

    fn page(text: &str, index: Option<&OffsetIndex>, container: u64, first: u64) -> Page {
        let request = Request {
            container,
            line: 1,
            first,
            count: 5,
            budget: LONG,
        };
        let mut reader = Cursor::new(text.as_bytes());
        children(&mut reader, index, request, &Limits::default()).unwrap()
    }

    #[test]
    fn a_page_keeps_what_came_before_the_damage() {
        let text = "<r><a>1</a><b>2</b><c><d>";
        let mut reader = Cursor::new(text.as_bytes());
        let top = root(&mut reader, None, LONG, &Limits::default()).unwrap();
        assert!(top.damage.is_some());
        let got = page(text, None, top.items[0].start, 0);
        assert!(got.damage.is_some());
        let names: Vec<_> = got.items.iter().map(|c| c.name.as_deref()).collect();
        assert_eq!(names, [Some("a"), Some("b"), Some("c")]);
        assert_eq!(got.items[2].children, None);
    }

    #[test]
    fn a_page_describes_elements_attributes_and_text() {
        let text = "<?xml version=\"1.0\"?>\n<!-- note -->\n<r a=\"1 &lt; 2\">\n  <x/>\n  <y><z/>t</y>A &amp; <![CDATA[B]]>\n</r>";
        let mut reader = Cursor::new(text.as_bytes());
        let top = root(&mut reader, None, LONG, &Limits::default()).unwrap();
        let r = &top.items[0];
        assert_eq!(
            (r.name.as_deref(), r.line, r.children),
            (Some("r"), 3, Some(3))
        );
        assert_eq!(r.attributes, [("a".to_string(), "1 < 2".to_string())]);
        let got = page(text, None, r.start, 0);
        let summary: Vec<_> = got
            .items
            .iter()
            .map(|c| (&text[c.start as usize..c.end.unwrap() as usize], c.children))
            .collect();
        assert_eq!(
            summary,
            [
                ("<x/>", Some(0)),
                ("<y><z/>t</y>", Some(2)),
                ("A &amp; <![CDATA[B]]>\n", None),
            ]
        );
    }

    #[test]
    fn pages_are_the_same_with_and_without_an_index() {
        let rows: String = (0..2500)
            .map(|i| format!("\n<row id=\"{i}\"><v>{i}</v></row>"))
            .collect();
        let text = format!("<rows>{rows}\n</rows>");
        let built = index(&text).unwrap();
        assert_eq!(built.child_count(0), Some(2500));
        for first in [0, 999, 1000, 1001, 2498, 2500] {
            let with = page(&text, Some(&built), 0, first);
            assert_eq!(with, page(&text, None, 0, first), "from {first}");
        }
    }

    #[test]
    fn dtds_and_custom_entities_are_refused() {
        let external = "<!DOCTYPE r [<!ENTITY x SYSTEM \"file:///C:/Windows/win.ini\">]><r>&x;</r>";
        assert_eq!(reason(external), Reason::Dtd);
        assert_eq!(reason("<!DOCTYPE r><r/>"), Reason::Dtd);
        assert_eq!(reason("<r>&custom;</r>"), Reason::Entity);
        assert!(index("<r>&lt;&#65;&#x42;</r>").is_ok());
    }

    #[test]
    fn malformed_files_are_refused() {
        assert_eq!(reason("<a><b></a></b>"), Reason::Syntax);
        assert_eq!(reason("<a><b>"), Reason::UnexpectedEnd);
        assert_eq!(reason("<a"), Reason::UnexpectedEnd);
        assert_eq!(reason(""), Reason::UnexpectedEnd);
        assert_eq!(reason("<a/><b/>"), Reason::Syntax);
        assert_eq!(reason("<a/>text"), Reason::Syntax);
        assert_eq!(reason("<a x=\"1\" x=\"2\"/>"), Reason::Syntax);
        assert_eq!(reason("</a>"), Reason::Syntax);
        assert_eq!(reason("< a=\"1\"/>"), Reason::Syntax);
        assert_eq!(reason("<a>< b=\"1\"/></a>"), Reason::Syntax);
    }

    #[test]
    fn limits_hold_for_depth_attributes_and_text() {
        assert_eq!(reason(&"<a>".repeat(100_000)), Reason::TooDeep);
        let many: String = (0..1025).map(|i| format!(" a{i}=\"\"")).collect();
        assert_eq!(reason(&format!("<a{many}/>")), Reason::TooManyAttributes);
        let limits = Limits {
            max_string_bytes: 1024 * 1024,
            ..Limits::default()
        };
        let text = format!("<a>{}</a>", "x".repeat(3 * 1024 * 1024));
        let error = build(text.as_bytes(), &limits, &mut |_| Flow::Continue).unwrap_err();
        assert_eq!(error.reason, Reason::StringTooLong);
    }
}
