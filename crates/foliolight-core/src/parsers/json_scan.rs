// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! A streaming JSON scanner. It checks syntax and reports where values start
//! and end, without building a tree. Nesting is tracked on an explicit stack,
//! so hostile depth cannot exhaust the call stack.

use crate::{Limits, ReadError, Reason};
use std::io::Read;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Object,
    Array,
    String,
    Number,
    Bool,
    Null,
}

/// Whether the scan should go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Continue,
    Stop,
}

/// Where a value starts. `depth` is 0 for the document root.
#[derive(Debug, Clone, Copy)]
pub struct Position {
    pub depth: usize,
    pub start: u64,
    pub line: u64,
    /// Start of the field name for object members, otherwise same as `start`.
    pub entry: u64,
    pub entry_line: u64,
}

/// Receives values as the scanner meets them. `key` is the raw key text
/// between the quotes, still escaped. Use [`decode_key`] to read it.
pub trait Sink {
    fn enter(&mut self, _kind: Kind, _key: Option<&[u8]>, _at: Position) -> Flow {
        Flow::Continue
    }
    fn leave(&mut self, _depth: usize, _end: u64) -> Flow {
        Flow::Continue
    }
    fn scalar(&mut self, _kind: Kind, _key: Option<&[u8]>, _at: Position, _end: u64) -> Flow {
        Flow::Continue
    }
    /// Called between chunks, for cancellation, progress and time limits.
    fn tick(&mut self, _bytes_read: u64) -> Flow {
        Flow::Continue
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Complete,
    Stopped,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Value,
    ValueOrEnd,
    Key,
    KeyOrEnd,
    InKey,
    Colon,
    InString,
    InBare,
    AfterValue,
}

/// Progress through a string escape.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Escape {
    None,
    Started,
    Hex(u8),
}

const CHUNK: usize = 256 * 1024;
/// Longer bare tokens are not real numbers.
const MAX_BARE: usize = 4096;

struct Scanner<'a, S> {
    limits: &'a Limits,
    sink: &'a mut S,
    state: State,
    escape: Escape,
    /// One entry per open container: true for an object.
    stack: Vec<bool>,
    key: Vec<u8>,
    has_key: bool,
    bare: Vec<u8>,
    start: Position,
    key_start: u64,
    key_line: u64,
    line: u64,
}

pub fn decode_key(raw: &[u8]) -> String {
    if raw.contains(&b'\\') {
        let mut quoted = Vec::with_capacity(raw.len() + 2);
        quoted.push(b'"');
        quoted.extend_from_slice(raw);
        quoted.push(b'"');
        if let Ok(text) = serde_json::from_slice::<String>(&quoted) {
            return text;
        }
    }
    String::from_utf8_lossy(raw).into_owned()
}

/// Where a scan begins. The reader must already be positioned at `offset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    Document,
    /// At the first byte of a value, which is reported at depth 0.
    Value {
        offset: u64,
        line: u64,
    },
    /// At a child of an open container. Children are reported at depth 1.
    Child {
        offset: u64,
        line: u64,
        in_object: bool,
    },
}

/// Scan one JSON document from `reader`.
pub fn scan<R: Read, S: Sink>(
    reader: R,
    limits: &Limits,
    sink: &mut S,
) -> Result<Outcome, ReadError> {
    scan_from(reader, Start::Document, limits, sink)
}

/// Scan from a known position. A sink that starts inside a document should
/// stop when its value ends, because what follows belongs to the parent.
pub fn scan_from<R: Read, S: Sink>(
    mut reader: R,
    start: Start,
    limits: &Limits,
    sink: &mut S,
) -> Result<Outcome, ReadError> {
    let (mut offset, line, state, stack) = match start {
        Start::Document => (0, 1, State::Value, Vec::new()),
        Start::Value { offset, line } => (offset, line, State::Value, Vec::new()),
        Start::Child {
            offset,
            line,
            in_object: true,
        } => (offset, line, State::Key, vec![true]),
        Start::Child { offset, line, .. } => (offset, line, State::Value, vec![false]),
    };
    let mut scanner = Scanner {
        limits,
        sink,
        state,
        escape: Escape::None,
        stack,
        key: Vec::new(),
        has_key: false,
        bare: Vec::new(),
        start: Position {
            depth: 0,
            start: offset,
            line,
            entry: offset,
            entry_line: line,
        },
        key_start: offset,
        key_line: line,
        line,
    };
    let mut chunk = vec![0u8; CHUNK];
    loop {
        let filled = fill(&mut reader, &mut chunk).map_err(|e| {
            scanner.error(Reason::Io, offset, &format!("read failed ({})", e.kind()))
        })?;
        if filled == 0 {
            return scanner.finish(offset);
        }
        if offset + filled as u64 > limits.max_file_bytes {
            return Err(scanner.error(Reason::TooLarge, offset, "file is over the size limit"));
        }
        let bom = start == Start::Document
            && offset == 0
            && chunk[..filled].starts_with(&[0xEF, 0xBB, 0xBF]);
        let skip = if bom { 3 } else { 0 };
        if scanner.feed(&chunk[skip..filled], offset + skip as u64)? == Flow::Stop {
            return Ok(Outcome::Stopped);
        }
        offset += filled as u64;
        if scanner.sink.tick(offset) == Flow::Stop {
            return Ok(Outcome::Stopped);
        }
    }
}

/// Fill the buffer as far as possible, so short reads do not matter.
fn fill<R: Read>(reader: &mut R, buffer: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match reader.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

impl<S: Sink> Scanner<'_, S> {
    fn error(&self, reason: Reason, offset: u64, detail: &str) -> ReadError {
        ReadError {
            reason,
            offset,
            line: self.line,
            detail: detail.to_owned(),
        }
    }

    fn syntax<T>(&self, offset: u64, detail: &str) -> Result<T, ReadError> {
        Err(self.error(Reason::Syntax, offset, detail))
    }

    fn feed(&mut self, bytes: &[u8], base: u64) -> Result<Flow, ReadError> {
        let mut i = 0;
        while i < bytes.len() {
            let at = base + i as u64;
            match self.state {
                State::InString | State::InKey => {
                    let (used, closed) = self.string_bytes(&bytes[i..], at)?;
                    i += used;
                    if closed {
                        if self.state == State::InKey {
                            self.has_key = true;
                            self.state = State::Colon;
                        } else if self.emit(Kind::String, base + i as u64) == Flow::Stop {
                            return Ok(Flow::Stop);
                        }
                    }
                }
                State::InBare => {
                    let b = bytes[i];
                    if b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.') {
                        if self.bare.len() >= MAX_BARE {
                            return self.syntax(at, "number is too long");
                        }
                        self.bare.push(b);
                        i += 1;
                    } else if self.end_bare(at)? == Flow::Stop {
                        // The byte that ended the token is handled next time round.
                        return Ok(Flow::Stop);
                    }
                }
                _ => {
                    let b = bytes[i];
                    i += 1;
                    if b == b'\n' {
                        self.line += 1;
                    } else if !matches!(b, b' ' | b'\t' | b'\r')
                        && self.structural(b, at)? == Flow::Stop
                    {
                        return Ok(Flow::Stop);
                    }
                }
            }
        }
        Ok(Flow::Continue)
    }

    /// Consume string content. Returns bytes used and whether the string closed.
    fn string_bytes(&mut self, bytes: &[u8], at: u64) -> Result<(usize, bool), ReadError> {
        let in_key = self.state == State::InKey;
        let mut used = 0;
        let mut closed = false;
        for &b in bytes {
            let here = at + used as u64;
            used += 1;
            match self.escape {
                Escape::Started => {
                    self.escape = match b {
                        b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => Escape::None,
                        b'u' => Escape::Hex(4),
                        _ => return self.syntax(here, "unknown escape in text"),
                    };
                }
                Escape::Hex(left) => {
                    if !b.is_ascii_hexdigit() {
                        return self.syntax(here, "bad unicode escape in text");
                    }
                    self.escape = if left == 1 {
                        Escape::None
                    } else {
                        Escape::Hex(left - 1)
                    };
                }
                Escape::None => match b {
                    b'"' => {
                        closed = true;
                        break;
                    }
                    b'\\' => self.escape = Escape::Started,
                    0..=0x1F => return self.syntax(here, "control character in text"),
                    _ => {}
                },
            }
        }
        let content = used - usize::from(closed);
        if in_key {
            if self.key.len() + content > self.limits.max_name_bytes {
                return Err(self.error(Reason::NameTooLong, at, "field name is too long"));
            }
            self.key.extend_from_slice(&bytes[..content]);
        } else if at + content as u64 - (self.start.start + 1) > self.limits.max_string_bytes {
            return Err(self.error(Reason::StringTooLong, at, "one text value is too long"));
        }
        Ok((used, closed))
    }

    fn structural(&mut self, b: u8, at: u64) -> Result<Flow, ReadError> {
        match (self.state, b) {
            (State::ValueOrEnd, b']') | (State::KeyOrEnd, b'}') => Ok(self.close(at)),
            (State::Value | State::ValueOrEnd, _) => self.begin_value(b, at),
            (State::Key | State::KeyOrEnd, b'"') => {
                self.key.clear();
                self.key_start = at;
                self.key_line = self.line;
                self.escape = Escape::None;
                self.state = State::InKey;
                Ok(Flow::Continue)
            }
            (State::Key | State::KeyOrEnd, _) => self.syntax(at, "expected a field name"),
            (State::Colon, b':') => {
                self.state = State::Value;
                Ok(Flow::Continue)
            }
            (State::Colon, _) => self.syntax(at, "expected a colon"),
            (State::AfterValue, _) => match (self.stack.last(), b) {
                (Some(true), b',') => {
                    self.state = State::Key;
                    Ok(Flow::Continue)
                }
                (Some(false), b',') => {
                    self.state = State::Value;
                    Ok(Flow::Continue)
                }
                (Some(true), b'}') | (Some(false), b']') => Ok(self.close(at)),
                (None, _) => self.syntax(at, "extra content after the end of the data"),
                _ => self.syntax(at, "expected a comma or a closing bracket"),
            },
            (State::InKey | State::InString | State::InBare, _) => {
                self.syntax(at, "unexpected character")
            }
        }
    }

    fn begin_value(&mut self, b: u8, at: u64) -> Result<Flow, ReadError> {
        self.start = Position {
            depth: self.stack.len(),
            start: at,
            line: self.line,
            entry: if self.has_key { self.key_start } else { at },
            entry_line: if self.has_key {
                self.key_line
            } else {
                self.line
            },
        };
        match b {
            b'{' | b'[' => {
                if self.stack.len() >= self.limits.max_depth {
                    return Err(self.error(Reason::TooDeep, at, "data is nested too deeply"));
                }
                let object = b == b'{';
                let (kind, state) = if object {
                    (Kind::Object, State::KeyOrEnd)
                } else {
                    (Kind::Array, State::ValueOrEnd)
                };
                let key = self.has_key.then_some(self.key.as_slice());
                let flow = self.sink.enter(kind, key, self.start);
                self.has_key = false;
                self.stack.push(object);
                self.state = state;
                Ok(flow)
            }
            b'"' => {
                self.escape = Escape::None;
                self.state = State::InString;
                Ok(Flow::Continue)
            }
            b'-' | b'0'..=b'9' | b't' | b'f' | b'n' => {
                self.bare.clear();
                self.bare.push(b);
                self.state = State::InBare;
                Ok(Flow::Continue)
            }
            _ => self.syntax(at, "expected a value"),
        }
    }

    fn end_bare(&mut self, end: u64) -> Result<Flow, ReadError> {
        let kind = match self.bare.as_slice() {
            b"true" | b"false" => Kind::Bool,
            b"null" => Kind::Null,
            token if is_number(token) => Kind::Number,
            _ => return self.syntax(self.start.start, "not a valid value"),
        };
        Ok(self.emit(kind, end))
    }

    fn emit(&mut self, kind: Kind, end: u64) -> Flow {
        let key = self.has_key.then_some(self.key.as_slice());
        let flow = self.sink.scalar(kind, key, self.start, end);
        self.has_key = false;
        self.state = State::AfterValue;
        flow
    }

    fn close(&mut self, at: u64) -> Flow {
        self.stack.pop();
        self.state = State::AfterValue;
        self.sink.leave(self.stack.len(), at + 1)
    }

    fn finish(&mut self, offset: u64) -> Result<Outcome, ReadError> {
        if self.state == State::InBare && self.end_bare(offset)? == Flow::Stop {
            return Ok(Outcome::Stopped);
        }
        if self.state == State::AfterValue && self.stack.is_empty() {
            return Ok(Outcome::Complete);
        }
        Err(self.error(Reason::UnexpectedEnd, offset, "the data ends unexpectedly"))
    }
}

/// The JSON number grammar.
fn is_number(token: &[u8]) -> bool {
    fn digits(t: &[u8]) -> usize {
        t.iter().take_while(|b| b.is_ascii_digit()).count()
    }
    let mut t = token.strip_prefix(b"-").unwrap_or(token);
    let whole = digits(t);
    if whole == 0 || (whole > 1 && t[0] == b'0') {
        return false;
    }
    t = &t[whole..];
    if let Some(rest) = t.strip_prefix(b".") {
        let n = digits(rest);
        if n == 0 {
            return false;
        }
        t = &rest[n..];
    }
    if let [b'e' | b'E', rest @ ..] = t {
        let rest = match rest {
            [b'+' | b'-', r @ ..] => r,
            r => r,
        };
        let n = digits(rest);
        return n > 0 && n == rest.len();
    }
    t.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Spans(Vec<(Kind, usize, u64, u64)>);
    impl Sink for Spans {
        fn scalar(&mut self, kind: Kind, _key: Option<&[u8]>, at: Position, end: u64) -> Flow {
            self.0.push((kind, at.depth, at.start, end));
            Flow::Continue
        }
    }

    /// Returns one byte per read, to exercise short reads.
    struct Trickle<'a>(&'a [u8]);
    impl Read for Trickle<'_> {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.len().min(1).min(out.len());
            out[..n].copy_from_slice(&self.0[..n]);
            self.0 = &self.0[n..];
            Ok(n)
        }
    }

    fn check(text: &[u8]) -> Result<Outcome, ReadError> {
        scan(text, &Limits::default(), &mut Spans::default())
    }

    #[test]
    fn agrees_with_serde_json_on_what_is_valid() {
        let cases: &[&str] = &[
            "{}",
            "[]",
            "1",
            "-0",
            "0.5",
            "1e9",
            "1E-2",
            "\"a\"",
            "true",
            "null",
            " [1, 2] ",
            r#"{"a":{"b":[1,"x",null]}}"#,
            r#""\u00e9\n""#,
            "",
            "{",
            "[1,]",
            r#"{"a":1,}"#,
            "01",
            "1.",
            ".5",
            "+1",
            "1e",
            "tru",
            "[1 2]",
            r#"{"a" 1}"#,
            "{} {}",
            r#""\x""#,
            r#""\u12g4""#,
            "\"a\nb\"",
            "[}",
            "{]",
            "nul",
            "-",
            "[,1]",
            "{1:2}",
            "\"open",
        ];
        for text in cases {
            let ours = check(text.as_bytes()).is_ok();
            let theirs = serde_json::from_str::<serde_json::Value>(text).is_ok();
            assert_eq!(ours, theirs, "disagree on {text:?}");
        }
    }

    #[test]
    fn spans_point_at_the_exact_source_text() {
        let text = br#"{"a": "x\"y", "b": [12, true]}"#;
        let mut sink = Spans::default();
        scan(Trickle(text), &Limits::default(), &mut sink).unwrap();
        let found: Vec<&[u8]> = sink
            .0
            .iter()
            .map(|s| &text[s.2 as usize..s.3 as usize])
            .collect();
        assert_eq!(found, [&br#""x\"y""#[..], b"12", b"true"]);
    }

    #[test]
    fn tokens_may_cross_a_chunk_boundary() {
        for pad in CHUNK - 12..CHUNK + 2 {
            let text = format!(
                "{}{{\"key\":\"va\\u00e9lue\",\"n\":12345}}",
                " ".repeat(pad)
            );
            assert_eq!(check(text.as_bytes()), Ok(Outcome::Complete), "pad {pad}");
        }
    }

    #[test]
    fn hostile_depth_is_refused_without_a_stack_overflow() {
        let text = "[".repeat(100_000);
        assert_eq!(check(text.as_bytes()).unwrap_err().reason, Reason::TooDeep);
    }

    #[test]
    fn limits_apply_to_names_strings_and_files() {
        let limits = Limits {
            max_file_bytes: 64,
            max_string_bytes: 8,
            max_name_bytes: 4,
            ..Limits::default()
        };
        let reason = |text: &str| {
            scan(text.as_bytes(), &limits, &mut Spans::default())
                .unwrap_err()
                .reason
        };
        assert_eq!(reason(r#"{"abcde":1}"#), Reason::NameTooLong);
        assert_eq!(reason(r#"["123456789"]"#), Reason::StringTooLong);
        assert_eq!(reason(&" ".repeat(65)), Reason::TooLarge);
        assert!(
            scan(
                &br#"{"abcd":"12345678"}"#[..],
                &limits,
                &mut Spans::default()
            )
            .is_ok()
        );
    }

    #[test]
    fn truncated_data_says_where_it_ended() {
        let error = check(b"{\n\"a\": [1,\n2").unwrap_err();
        assert_eq!((error.reason, error.line), (Reason::UnexpectedEnd, 3));
    }

    #[test]
    fn a_byte_order_mark_is_skipped() {
        assert_eq!(check(b"\xEF\xBB\xBF{}"), Ok(Outcome::Complete));
    }
}
