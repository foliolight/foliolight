// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Reads an Excel workbook as plain values: each sheet becomes a list of
//! records, named by the headings of its table. Nothing is calculated, and
//! macros, links to other files and drawings are never read.

use crate::archive::{Archive, ArchiveError};
use crate::dates::from_day_number;
use crate::parsers::csv::header_names;
use crate::parsers::node::{Flow, Outcome, Position};
use crate::parsers::xml::{self, walk};
use crate::source::Source;
use crate::{Limits, ReadError, Reason};
use quick_xml::XmlVersion;
use quick_xml::events::BytesStart;
use std::collections::{HashMap, HashSet};
use std::io::{self, Read, Seek};
use std::sync::Arc;

/// Most text that the sheets of one workbook may become.
const MAX_TEXT: usize = 256 * 1024 * 1024;
/// Columns a sheet can have in Excel.
const MAX_COLUMNS: usize = 16_384;
/// Rows looked at to find the headings.
const LOOKED_AT: usize = 30;
/// Most sheets in one workbook.
const MAX_SHEETS: usize = 500;
/// Most bytes that all the parts of one workbook may expand to.
const MAX_EXPANDED: u64 = 1024 * 1024 * 1024;
const LONGEST_HEADING: usize = 200;
const LONGEST_LINE: usize = 2000;
const NO_VALUE: &str = "(a formula with no saved value)";

/// A workbook as one JSON object, with a list for each sheet.
#[derive(Debug, Default)]
pub struct Sheets {
    pub json: Vec<u8>,
    /// What stands above the headings, with the name of the sheet.
    pub above: Vec<String>,
    /// Cells whose value was calculated by whoever saved the file.
    pub formulas: u64,
    /// Sheets that Excel would not show.
    pub hidden: Vec<String>,
}

fn fail(reason: Reason, detail: &str) -> ReadError {
    ReadError {
        reason,
        offset: 0,
        line: 0,
        detail: detail.to_owned(),
    }
}

fn damaged() -> ReadError {
    fail(Reason::Syntax, "not a workbook, or a damaged one")
}

fn too_large() -> ReadError {
    fail(Reason::TooLarge, "the workbook holds too much text")
}

fn packed(error: ArchiveError) -> ReadError {
    match error {
        ArchiveError::TooLarge | ArchiveError::TooManyFiles => too_large(),
        ArchiveError::Locked => fail(Reason::Locked, "the file is protected with a password"),
        ArchiveError::Unreadable | ArchiveError::Denied => fail(Reason::Io, "read failed"),
        _ => damaged(),
    }
}

/// The value of an attribute, whatever its prefix is.
fn attribute(tag: &BytesStart<'_>, name: &str) -> Option<String> {
    let found = tag.attributes().flatten().find(|a| {
        let key = a.key.as_ref();
        key.rsplit(':').next() == Some(name)
    })?;
    let value = found.normalized_value(XmlVersion::Implicit1_0).ok()?;
    Some(value.into_owned())
}

type Entered = Result<Flow, ReadError>;

/// Tells `take` about every element, for the small parts of a workbook.
struct Elements<F>(F, Vec<String>);

impl<F: FnMut(&[String], &BytesStart<'_>)> xml::Sink for Elements<F> {
    fn enter(&mut self, tag: &BytesStart<'_>, at: Position) -> Entered {
        self.1.truncate(at.depth);
        self.1.push(tag.local_name().as_ref().to_owned());
        (self.0)(&self.1, tag);
        Ok(Flow::Continue)
    }
    fn leave(&mut self, _depth: usize, _end: u64) -> Flow {
        Flow::Continue
    }
    fn text(&mut self, _at: Position, _end: u64, _content: String) -> Flow {
        Flow::Continue
    }
    fn tick(&mut self, _bytes_read: u64) -> Flow {
        Flow::Continue
    }
}

/// The texts that cells refer to by number.
#[derive(Default)]
struct Texts {
    names: Vec<String>,
    all: Vec<Arc<str>>,
    now: String,
    size: usize,
}

impl xml::Sink for Texts {
    const WANTS_TEXT: bool = true;
    const KEEPS_SPACES: bool = true;
    fn enter(&mut self, tag: &BytesStart<'_>, at: Position) -> Entered {
        self.names.truncate(at.depth);
        self.names.push(tag.local_name().as_ref().to_owned());
        Ok(Flow::Continue)
    }
    fn leave(&mut self, depth: usize, _end: u64) -> Flow {
        if depth == 1 {
            let text = unescape(&std::mem::take(&mut self.now));
            self.size += text.len() + 16;
            self.all.push(text.into());
        }
        if self.size > MAX_TEXT {
            Flow::Stop
        } else {
            Flow::Continue
        }
    }
    fn text(&mut self, at: Position, _end: u64, content: String) -> Flow {
        if is_shown_text(&self.names[..at.depth.min(self.names.len())]) {
            self.now.push_str(&content);
        }
        if self.size + self.now.len() > MAX_TEXT {
            return Flow::Stop;
        }
        Flow::Continue
    }
    fn tick(&mut self, _bytes_read: u64) -> Flow {
        Flow::Continue
    }
}

/// Text in `t`, but not how to pronounce it.
fn is_shown_text(names: &[String]) -> bool {
    names.last().is_some_and(|n| n == "t") && !names.iter().any(|n| n == "rPh")
}

/// Excel writes characters that XML does not allow as `_x000D_`.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("_x") {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let code = rest
            .get(2..6)
            .filter(|_| rest.as_bytes().get(6) == Some(&b'_'));
        let code = code.filter(|c| c.bytes().all(|b| b.is_ascii_hexdigit()));
        let code = code.and_then(|c| u32::from_str_radix(c, 16).ok());
        if let Some(c) = code.and_then(char::from_u32) {
            if c != '\r' {
                out.push(c);
            }
            rest = &rest[7..];
        } else {
            out.push_str("_x");
            rest = &rest[2..];
        }
    }
    out.push_str(rest);
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shows {
    Number,
    Day,
    Time,
}

/// What a number format makes of a number.
fn shows(format: &str) -> Shows {
    let (mut day, mut time) = (false, false);
    let mut chars = format.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                chars.by_ref().find(|c| *c == '"');
            }
            '\\' | '_' | '*' => {
                chars.next();
            }
            '[' => {
                let inside: String = chars.by_ref().take_while(|c| *c != ']').collect();
                let inside = inside.to_lowercase();
                let elapsed = !inside.is_empty() && inside.chars().all(|c| "hms".contains(c));
                if elapsed {
                    // A length of time, which can be more than a day.
                    return Shows::Number;
                }
            }
            'y' | 'Y' | 'd' | 'D' => day = true,
            'h' | 'H' | 's' | 'S' => time = true,
            // Only the first part, for positive numbers.
            ';' => break,
            'G' | 'g' if !day && !time => return Shows::Number,
            _ => {}
        }
    }
    match (day, time) {
        (true, _) => Shows::Day,
        (false, true) => Shows::Time,
        _ => Shows::Number,
    }
}

fn shows_built_in(id: u32) -> Shows {
    match id {
        14..=17 | 22 | 27..=31 | 34..=36 | 50..=58 => Shows::Day,
        18..=21 | 32 | 33 | 45 | 47 => Shows::Time,
        _ => Shows::Number,
    }
}

/// Days since 1899-12-30 as a date, with the time if there is one.
fn date(serial: f64, from_1904: bool, shows: Shows) -> Option<String> {
    if !(0.0..2_958_466.0).contains(&serial) {
        return None;
    }
    let seconds = (serial * 86_400.0).round() as i64;
    let (days, seconds) = (seconds / 86_400, seconds % 86_400);
    let (hour, minute, second) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    let time = format!("{hour:02}:{minute:02}:{second:02}");
    if shows == Shows::Time && days == 0 {
        return Some(time);
    }
    let days = match (from_1904, days) {
        (true, days) => days + 1462,
        // Excel counts 29 February 1900, a day that never was.
        (false, 0 | 60) => return None,
        (false, days @ ..60) => days + 1,
        (false, days) => days,
    };
    // 1899-12-30 is this many days before 1970-01-01.
    let (year, month, day) = from_day_number(days - 25_569);
    let day = format!("{year:04}-{month:02}-{day:02}");
    Some(if seconds == 0 {
        day
    } else {
        format!("{day}T{time}")
    })
}

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Text(Arc<str>),
    /// Already written the way JSON writes it.
    Plain(String),
}

fn number(raw: &str) -> Value {
    let Ok(value) = serde_json::from_str::<f64>(raw) else {
        return Value::Text(raw.into());
    };
    // Excel keeps 15 digits. The rest is how computers store fractions.
    let digits = raw.bytes().filter(u8::is_ascii_digit).count();
    let short = format!("{value:.14e}").parse::<f64>().ok();
    // Rounding the very largest numbers gives infinity, which JSON has not.
    match short.filter(|short| digits > 15 && short.is_finite()) {
        Some(short) => Value::Plain(short.to_string()),
        None => Value::Plain(raw.to_owned()),
    }
}

/// The column of a cell such as `AB12`, counted from 0.
fn column_of(cell: &str) -> Option<usize> {
    let letters = cell.bytes().take_while(u8::is_ascii_alphabetic);
    let number = letters.fold(0usize, |n, b| {
        n.saturating_mul(26)
            .saturating_add(usize::from(b.to_ascii_uppercase() - b'A') + 1)
    });
    (1..=MAX_COLUMNS).contains(&number).then(|| number - 1)
}

type Row = Vec<(usize, Value)>;

/// Turns the rows of a sheet into records as they come.
struct Records<'a> {
    out: &'a mut Vec<u8>,
    above: Vec<String>,
    held: Vec<Row>,
    /// Names of the columns. No names at all for a sheet with one column.
    names: Option<Vec<String>>,
    /// The columns that have a heading. Only these are listed when empty.
    headed: Vec<usize>,
    /// The same names, to look one up.
    taken: HashSet<String>,
    any: bool,
}

fn write_text(out: &mut Vec<u8>, text: &str) {
    // Writing to memory cannot fail.
    let _ = serde_json::to_writer(out, text);
}

fn write_value(out: &mut Vec<u8>, value: &Value) {
    match value {
        Value::Text(text) => write_text(out, text),
        Value::Plain(text) => out.extend_from_slice(text.as_bytes()),
    }
}

fn plain(value: &Value) -> &str {
    match value {
        Value::Text(text) => text,
        Value::Plain(text) => text,
    }
}

/// The cells of a row with commas between them, up to a sensible length.
fn in_one_line(row: &Row) -> String {
    let mut line = String::new();
    for (i, (_, value)) in row.iter().enumerate() {
        if line.len() > LONGEST_LINE {
            line.push('…');
            break;
        }
        if i > 0 {
            line.push_str(", ");
        }
        line.extend(plain(value).chars().take(LONGEST_LINE));
    }
    line
}

impl Records<'_> {
    fn row(&mut self, row: Row) {
        if row.is_empty() {
            return;
        }
        if self.names.is_some() {
            self.record(&row);
            return;
        }
        self.held.push(row);
        if self.held.len() == LOOKED_AT {
            self.settle();
        }
    }

    /// Find the headings. Titles and notes above a table fill a few cells,
    /// where its headings fill most of the width.
    fn settle(&mut self) {
        let held = std::mem::take(&mut self.held);
        let widest = held.iter().map(Vec::len).max().unwrap_or(0);
        if widest < 2 {
            self.names = Some(Vec::new());
            for row in &held {
                self.record(row);
            }
            return;
        }
        let wide = |row: &Row| row.len() >= 2 && row.len() * 5 >= widest * 3;
        let texts = |row: &Row| {
            let texts = row.iter().filter(|c| matches!(c.1, Value::Text(_)));
            texts.count() * 2 > row.len()
        };
        let at = held.iter().position(|r| wide(r) && texts(r));
        let at = at.or_else(|| held.iter().position(wide)).unwrap_or(0);
        for row in &held[..at] {
            self.above.push(in_one_line(row));
        }
        let mut headings = vec![String::new(); held[at].last().map_or(0, |c| c.0 + 1)];
        for (column, value) in &held[at] {
            // A line break in a heading is only there to make it narrow.
            let words: Vec<&str> = plain(value).split_whitespace().collect();
            headings[*column] = words.join(" ").chars().take(LONGEST_HEADING).collect();
        }
        let headed = headings.iter().enumerate().filter(|h| !h.1.is_empty());
        self.headed = headed.map(|h| h.0).collect();
        let names = header_names(headings.iter().map(String::as_str));
        self.taken = names.iter().cloned().collect();
        self.names = Some(names);
        for row in &held[at + 1..] {
            self.record(row);
        }
    }

    fn record(&mut self, row: &Row) {
        let out = &mut *self.out;
        out.extend_from_slice(if self.any { b",\n" } else { b"\n" });
        self.any = true;
        let names = self.names.as_deref().unwrap_or_default();
        if names.is_empty() {
            // Notes in one column are a list of texts. Should a wider row
            // follow, it becomes one text.
            match row.as_slice() {
                [(_, only)] => write_text(out, plain(only)),
                _ => write_text(out, &in_one_line(row)),
            }
            return;
        }
        out.push(b'{');
        let mut cells = row.iter().peekable();
        let mut first = true;
        let mut write = |name: &str, value: Option<&Value>| {
            if !std::mem::take(&mut first) {
                out.push(b',');
            }
            write_text(out, name);
            out.push(b':');
            match value {
                // Many cells can point to one long text. The sheet is refused
                // after this row.
                Some(value) if out.len() <= MAX_TEXT => write_value(out, value),
                Some(_) => out.extend_from_slice(b"null"),
                None => out.extend_from_slice(b"null"),
            }
        };
        // Every heading, and every other column that has a value.
        let mut headed = self.headed.iter().copied().peekable();
        loop {
            let value = cells.peek().map(|c| c.0);
            let Some(column) = headed.peek().copied().into_iter().chain(value).min() else {
                break;
            };
            headed.next_if_eq(&column);
            let value = cells.next_if(|c| c.0 == column).map(|c| &c.1);
            if let Some(name) = names.get(column) {
                write(name, value);
                continue;
            }
            // To the right of the last heading.
            let mut name = format!("Column {}", column + 1);
            while self.taken.contains(&name) {
                name.push('+');
            }
            write(&name, value);
        }
        out.push(b'}');
    }
}

/// What the cells of every sheet need.
#[derive(Default)]
struct Shared {
    texts: Vec<Arc<str>>,
    styles: Vec<Shows>,
    from_1904: bool,
}

#[derive(Default)]
struct Cell {
    column: usize,
    kind: String,
    style: usize,
    value: Option<String>,
    formula: Option<String>,
}

struct Sheet<'a> {
    shared: &'a Shared,
    records: Records<'a>,
    names: Vec<String>,
    row: Row,
    cell: Cell,
    formulas: u64,
    error: Option<ReadError>,
    progress: &'a mut dyn FnMut(u64) -> Flow,
}

impl Sheet<'_> {
    fn finish_cell(&mut self) {
        let Cell {
            column,
            kind,
            style,
            value,
            formula,
        } = std::mem::take(&mut self.cell);
        self.cell.column = column + 1;
        self.formulas += u64::from(formula.is_some());
        let value = match (value, formula) {
            (Some(raw), _) => match kind.as_str() {
                "s" => {
                    let text = raw.trim().parse::<usize>().ok();
                    let text = text.and_then(|i| self.shared.texts.get(i));
                    let Some(text) = text else {
                        self.error = Some(damaged());
                        return;
                    };
                    Value::Text(Arc::clone(text))
                }
                "b" => Value::Plain((raw.trim() == "1").to_string()),
                "" | "n" => {
                    let shows = self.shared.styles.get(style).copied();
                    let raw = raw.trim();
                    let as_date = shows
                        .filter(|s| *s != Shows::Number)
                        .and_then(|shows| date(raw.parse().ok()?, self.shared.from_1904, shows));
                    as_date.map_or_else(|| number(raw), |d| Value::Text(d.into()))
                }
                // Text, an error such as #REF!, or a date in words.
                _ => Value::Text(unescape(&raw).into()),
            },
            (None, Some(formula)) if formula.is_empty() => Value::Text(NO_VALUE.into()),
            (None, Some(formula)) => Value::Text(format!("={formula}").into()),
            (None, None) => return,
        };
        if plain(&value).trim().is_empty() {
            return;
        }
        // Cells are in order. One that is not is damage, or a trick.
        if self.row.last().is_some_and(|last| last.0 >= column) || column >= MAX_COLUMNS {
            self.error = Some(damaged());
            return;
        }
        self.row.push((column, value));
    }
}

impl xml::Sink for Sheet<'_> {
    const WANTS_TEXT: bool = true;
    const KEEPS_SPACES: bool = true;

    fn enter(&mut self, tag: &BytesStart<'_>, at: Position) -> Entered {
        self.names.truncate(at.depth);
        self.names.push(tag.local_name().as_ref().to_owned());
        let name = self.names[at.depth].as_str();
        match (at.depth, name) {
            (2, "row") => {
                self.row.clear();
                self.cell = Cell::default();
            }
            (3, "c") => {
                if let Some(cell) = attribute(tag, "r") {
                    self.cell.column = column_of(&cell).ok_or_else(damaged)?;
                }
                self.cell.kind = attribute(tag, "t").unwrap_or_default();
                let style = attribute(tag, "s").and_then(|s| s.parse().ok());
                self.cell.style = style.unwrap_or(0);
            }
            (4, "f") => self.cell.formula = Some(String::new()),
            // A formula whose result is empty text.
            (4, "v") if self.cell.kind == "str" => self.cell.value = Some(String::new()),
            _ => {}
        }
        Ok(Flow::Continue)
    }

    fn leave(&mut self, depth: usize, _end: u64) -> Flow {
        if self.names.get(1).is_none_or(|n| n != "sheetData") {
            return Flow::Continue;
        }
        let name = self.names.get(depth).map(String::as_str);
        match (depth, name) {
            (3, Some("c")) => self.finish_cell(),
            (2, Some("row")) => {
                let row = std::mem::take(&mut self.row);
                self.records.row(row);
                if self.records.out.len() > MAX_TEXT {
                    self.error = Some(too_large());
                }
            }
            _ => {}
        }
        if self.error.is_some() {
            Flow::Stop
        } else {
            Flow::Continue
        }
    }

    fn text(&mut self, at: Position, _end: u64, content: String) -> Flow {
        let names = &self.names[..at.depth.min(self.names.len())];
        match names.last().map(String::as_str) {
            Some("v") if at.depth == 5 => self.cell.value = Some(content),
            Some("f") if at.depth == 5 => self.cell.formula = Some(content),
            Some("t") if names.get(4).is_some_and(|n| n == "is") && is_shown_text(names) => {
                let value = self.cell.value.get_or_insert_default();
                value.push_str(&content);
                if value.len() > MAX_TEXT {
                    self.error = Some(too_large());
                    return Flow::Stop;
                }
            }
            _ => {}
        }
        Flow::Continue
    }

    fn tick(&mut self, bytes_read: u64) -> Flow {
        (self.progress)(bytes_read)
    }
}

/// Where a part named in the relationships of the workbook is.
fn part(target: &str) -> String {
    let whole = match target.strip_prefix('/') {
        Some(whole) => whole.to_owned(),
        None => format!("xl/{target}"),
    };
    whole.replace("/./", "/")
}

struct Package<R: Read + Seek> {
    archive: Archive<R>,
    limits: Limits,
    /// Bytes that may still be expanded.
    left: u64,
}

/// Counts what comes out of a part against what the workbook may hold.
struct Counted<'a, R> {
    inner: R,
    left: &'a mut u64,
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(out)?;
        let left = self.left.checked_sub(n as u64);
        *self.left = left.ok_or(io::ErrorKind::FileTooLarge)?;
        Ok(n)
    }
}

impl<R: Read + Seek> Package<R> {
    fn walk<S: xml::Sink>(&mut self, name: &str, sink: &mut S) -> Result<Outcome, ReadError> {
        let stream = self.archive.stream(name, &self.limits).map_err(packed)?;
        let counted = Counted {
            inner: stream,
            left: &mut self.left,
        };
        walk(counted, 0, 1, false, &self.limits, sink)
    }

    /// Look at the elements of a part. A part that is not there has none.
    fn elements(
        &mut self,
        name: &str,
        take: impl FnMut(&[String], &BytesStart<'_>),
    ) -> Result<(), ReadError> {
        if self.archive.size_of(name).is_some() {
            self.walk(name, &mut Elements(take, Vec::new()))?;
        }
        Ok(())
    }
}

/// Read a workbook. `None` when stopped.
pub fn read(
    source: &Source,
    limits: &Limits,
    progress: &mut dyn FnMut(u64) -> Flow,
) -> Result<Option<Sheets>, ReadError> {
    let archive = Archive::read_from(source.reader()).map_err(packed)?;
    let mut package = Package {
        archive,
        limits: limits.clone(),
        left: MAX_EXPANDED,
    };
    if package.archive.size_of("xl/workbook.xml").is_none() {
        return Err(fail(Reason::UnknownFormat, "an archive, not a workbook"));
    }
    let mut parts: HashMap<String, (String, String)> = HashMap::new();
    package.elements("xl/_rels/workbook.xml.rels", |_, tag| {
        let get = |name| attribute(tag, name);
        if get("TargetMode").is_some_and(|m| m == "External") {
            return;
        }
        if let (Some(id), Some(kind), Some(target)) = (get("Id"), get("Type"), get("Target")) {
            let kind = kind.rsplit('/').next().unwrap_or_default().to_owned();
            parts.insert(id, (kind, part(&target)));
        }
    })?;
    let mut shared = Shared::default();
    // The name of each sheet, its relationship, and whether it is hidden.
    let mut sheets: Vec<(String, String, bool)> = Vec::new();
    package.elements("xl/workbook.xml", |names, tag| {
        match names.last().map(String::as_str) {
            Some("workbookPr") => {
                let set = attribute(tag, "date1904");
                shared.from_1904 = set.is_some_and(|v| v == "1" || v == "true");
            }
            Some("sheet") => {
                let id = tag
                    .attributes()
                    .flatten()
                    .find(|a| a.key.as_ref().ends_with(":id"));
                let id = id.and_then(|a| {
                    let value = a.normalized_value(XmlVersion::Implicit1_0).ok()?;
                    Some(value.into_owned())
                });
                let hidden = attribute(tag, "state").is_some_and(|s| s != "visible");
                let name = attribute(tag, "name").unwrap_or_default();
                sheets.push((name, id.unwrap_or_default(), hidden));
            }
            _ => {}
        }
    })?;
    let of = |kind: &str| {
        let mut all = parts.values();
        all.find(|(k, _)| k == kind)
            .map(|(_, target)| target.clone())
    };
    if let Some(styles) = of("styles") {
        let mut custom: HashMap<u32, Shows> = HashMap::new();
        package.elements(&styles, |names, tag| {
            let id = || attribute(tag, "numFmtId").and_then(|i| i.parse().ok());
            match names.last().map(String::as_str) {
                Some("numFmt") => {
                    if let (Some(id), Some(code)) = (id(), attribute(tag, "formatCode")) {
                        custom.insert(id, shows(&code));
                    }
                }
                Some("xf") if names.len() == 3 && names[1] == "cellXfs" => {
                    let id = id().unwrap_or(0);
                    let known = custom.get(&id).copied();
                    shared
                        .styles
                        .push(known.unwrap_or_else(|| shows_built_in(id)));
                }
                _ => {}
            }
        })?;
    }
    if let Some(name) = of("sharedStrings").filter(|n| package.archive.size_of(n).is_some()) {
        let mut texts = Texts::default();
        if package.walk(&name, &mut texts)? == Outcome::Stopped {
            return Err(too_large());
        }
        shared.texts = texts.all;
    }

    if sheets.len() > MAX_SHEETS {
        return Err(fail(Reason::TooLarge, "the workbook has too many sheets"));
    }
    let mut found = Sheets::default();
    let mut used = HashSet::new();
    let mut read_parts = HashSet::new();
    found.json.push(b'{');
    for (name, id, hidden) in sheets {
        let Some((kind, target)) = parts.get(&id) else {
            return Err(damaged());
        };
        // Sheets that are one chart have no cells.
        if kind != "worksheet" {
            continue;
        }
        // Naming one part for many sheets would multiply the work.
        let again = !read_parts.insert(target.as_str());
        if again || name.len() > limits.max_name_bytes || !used.insert(name.clone()) {
            return Err(damaged());
        }
        found
            .json
            .extend_from_slice(if used.len() > 1 { b",\n" } else { b"\n" });
        write_text(&mut found.json, &name);
        found.json.extend_from_slice(b":[");
        let mut sheet = Sheet {
            shared: &shared,
            records: Records {
                out: &mut found.json,
                above: Vec::new(),
                held: Vec::new(),
                names: None,
                headed: Vec::new(),
                taken: HashSet::new(),
                any: false,
            },
            names: Vec::new(),
            row: Row::new(),
            cell: Cell::default(),
            formulas: 0,
            error: None,
            progress,
        };
        let outcome = package.walk(target, &mut sheet)?;
        if let Some(error) = sheet.error {
            return Err(error);
        }
        if outcome == Outcome::Stopped {
            return Ok(None);
        }
        if sheet.records.names.is_none() {
            sheet.records.settle();
        }
        let above = std::mem::take(&mut sheet.records.above);
        found.formulas += sheet.formulas;
        found
            .above
            .extend(above.into_iter().map(|a| format!("{name}: {a}")));
        if hidden {
            found.hidden.push(name);
        }
        found.json.push(b']');
    }
    found.json.extend_from_slice(b"\n}");
    if found.json.len() > MAX_TEXT {
        return Err(too_large());
    }
    Ok(Some(found))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    const STYLES: &str = r##"<styleSheet><numFmts count="2">
        <numFmt numFmtId="164" formatCode="[$-409]d\-mmm\-yy;@"/>
        <numFmt numFmtId="165" formatCode="#,##0.00\ &quot;days&quot;"/></numFmts>
        <cellStyleXfs><xf numFmtId="14"/></cellStyleXfs>
        <cellXfs><xf numFmtId="0"/><xf numFmtId="14"/><xf numFmtId="164"/><xf numFmtId="165"/>
        <xf numFmtId="22"/><xf numFmtId="20"/><xf numFmtId="46"/></cellXfs></styleSheet>"##;

    fn pack(files: &[(String, String)]) -> Source {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in files {
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file(name.as_str(), options).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        Source::from_bytes(zip.finish().unwrap().into_inner())
    }

    /// A workbook with these sheets, given as the rows inside `sheetData`.
    fn workbook(sheets: &[(&str, &str)], texts: &str) -> Source {
        let mut names = String::new();
        let mut parts = String::new();
        let mut files = Vec::new();
        for (i, (name, rows)) in sheets.iter().enumerate() {
            let (name, state) = match name.strip_prefix('!') {
                Some(name) => (name, "hidden"),
                None => (*name, "visible"),
            };
            names +=
                &format!(r#"<sheet name="{name}" sheetId="{i}" state="{state}" r:id="r{i}"/>"#);
            parts += &format!(
                r#"<Relationship Id="r{i}" Type="http://x/worksheet" Target="worksheets/s{i}.xml"/>"#
            );
            let sheet = format!("<worksheet><cols/><sheetData>{rows}</sheetData></worksheet>");
            files.push((format!("xl/worksheets/s{i}.xml"), sheet));
        }
        parts += r#"<Relationship Id="a" Type="http://x/styles" Target="/xl/styles.xml"/>
            <Relationship Id="b" Type="http://x/sharedStrings" Target="sharedStrings.xml"/>
            <Relationship Id="c" Type="http://x/externalLink" Target="file://host/x" TargetMode="External"/>"#;
        let book = format!("<workbook><workbookPr/><sheets>{names}</sheets></workbook>");
        files.push(("xl/workbook.xml".into(), book));
        files.push((
            "xl/_rels/workbook.xml.rels".into(),
            format!("<Relationships>{parts}</Relationships>"),
        ));
        files.push(("xl/styles.xml".into(), STYLES.into()));
        files.push(("xl/sharedStrings.xml".into(), format!("<sst>{texts}</sst>")));
        pack(&files)
    }

    fn load(source: &Source) -> Result<(serde_json::Value, Sheets), ReadError> {
        let found = read(source, &Limits::default(), &mut |_| Flow::Continue)?.unwrap();
        Ok((serde_json::from_slice(&found.json).unwrap(), found))
    }

    fn text(cell: &str, text: &str) -> String {
        format!(r#"<c r="{cell}" t="inlineStr"><is><t>{text}</t></is></c>"#)
    }

    #[test]
    fn sheets_become_lists_of_records() {
        let texts = r#"<si><t>ID</t></si><si><r><t>Due</t></r><r><t xml:space="preserve"> </t></r><r>
            <t>Date</t></r><rPh><t>no</t></rPh></si><si><t>P-1</t></si><si><t>a_x000D_
b_x</t></si>"#;
        let rows = format!(
            r#"<row r="1">{}</row><row r="2"/><row r="3"><c r="A3" t="s"><v>0</v></c><c r="B3" t="s"><v>1</v></c>
            {}{}{}</row>
            <row r="4"><c r="A4" t="s"><v>2</v></c><c r="B4" s="1"><v>46296</v></c><c r="C4" t="b"><v>1</v></c>
            <c r="E4" t="s"><v>3</v></c><c r="G4"><f>1+1</f><v>2</v></c></row>
            <row><c t="str"><f>A4</f><v>P-2</v></c><c/><c t="e"><v>#REF!</v></c><c><v>0.30000000000000004</v></c>
            <c><f>SUM(A1:A9)</f></c></row>"#,
            text("A1", "Plan of an example system"),
            text("C3", "Done"),
            text("D3", "Done"),
            text("E3", "Notes\n here"),
        );
        let notes = format!(
            "<row>{}</row><row>{}</row>",
            text("B1", "First"),
            text("B2", "Second")
        );
        let source = workbook(
            &[("Open items", &rows), ("!Notes", &notes), ("Empty", "")],
            texts,
        );
        let (json, found) = load(&source).unwrap();
        let expected = serde_json::json!({
            "Open items": [
                {"ID": "P-1", "Due Date": "2026-10-01", "Done": true, "Done (2)": null,
                    "Notes here": "a\nb_x", "Column 7": 2},
                {"ID": "P-2", "Due Date": null, "Done": "#REF!", "Done (2)": 0.3,
                    "Notes here": "=SUM(A1:A9)"},
            ],
            "Notes": ["First", "Second"],
            "Empty": [],
        });
        assert_eq!(json, expected);
        assert_eq!(found.above, ["Open items: Plan of an example system"]);
        assert_eq!(found.formulas, 3);
        assert_eq!(found.hidden, ["Notes"]);
    }

    #[test]
    fn headings_are_found_below_a_block_of_facts() {
        let mut rows = String::from("<row>");
        rows += &(text("A1", "Provider") + &text("B1", "System") + "</row><row>");
        rows += &(text("A2", "Example") + &text("B2", "Core") + "</row><row>");
        let columns = ["A", "B", "C", "D", "E", "F"];
        for (i, column) in columns.iter().enumerate() {
            rows += &text(&format!("{column}3"), &format!("Heading {i}"));
        }
        rows += "</row><row><c><v>1</v></c><c><v>2</v></c></row>";
        let (json, found) = load(&workbook(&[("S", &rows)], "")).unwrap();
        assert_eq!(json["S"][0]["Heading 1"], 2);
        assert_eq!(json["S"].as_array().unwrap().len(), 1);
        assert_eq!(found.above, ["S: Provider, System", "S: Example, Core"]);
    }

    #[test]
    fn dates_follow_the_number_format() {
        let day = |serial, shows| date(serial, false, shows);
        assert_eq!(day(1.0, Shows::Day).unwrap(), "1900-01-01");
        assert_eq!(day(59.0, Shows::Day).unwrap(), "1900-02-28");
        assert_eq!(day(60.0, Shows::Day), None);
        assert_eq!(day(61.0, Shows::Day).unwrap(), "1900-03-01");
        assert_eq!(day(46296.75, Shows::Day).unwrap(), "2026-10-01T18:00:00");
        assert_eq!(day(0.5, Shows::Time).unwrap(), "12:00:00");
        assert_eq!(day(-1.0, Shows::Day), None);
        assert_eq!(date(0.0, true, Shows::Day).unwrap(), "1904-01-01");
        for (format, expected) in [
            ("General", Shows::Number),
            ("0.00E+00", Shows::Number),
            ("[Red]#,##0", Shows::Number),
            ("[h]:mm", Shows::Number),
            ("yyyy-mm-dd", Shows::Day),
            ("h:mm AM/PM", Shows::Time),
            ("\"day\" 0", Shows::Number),
            ("0;d", Shows::Number),
        ] {
            assert_eq!(shows(format), expected, "{format}");
        }
        let rows = r#"<row><c s="2"><v>46296</v></c><c s="3"><v>46296</v></c><c s="4"><v>46296.5</v></c>
            <c s="5"><v>0.25</v></c><c s="6"><v>1.5</v></c></row>"#;
        let heads = "<row>".to_owned()
            + &["a", "b", "c", "d", "e"]
                .map(|t| text("", t).replace(r#" r="""#, ""))
                .concat()
            + "</row>";
        let (json, _) = load(&workbook(&[("S", &(heads + rows))], "")).unwrap();
        let expected = serde_json::json!([{"a": "2026-10-01", "b": 46296,
            "c": "2026-10-01T12:00:00", "d": "06:00:00", "e": 1.5}]);
        assert_eq!(json["S"], expected);
    }

    #[test]
    fn a_far_heading_does_not_fill_every_row() {
        let mut rows = format!(
            "<row>{}{}{}</row>",
            text("A1", "a"),
            text("B1", "b"),
            text("XFD1", "z")
        );
        rows += &format!("<row>{}</row>", text("A2", "1"));
        rows += &format!("<row>{}{}</row>", text("B3", "2"), text("D3", "3"));
        let (json, _) = load(&workbook(&[("S", &rows)], "")).unwrap();
        let expected = serde_json::json!([
            {"a": "1", "b": null, "z": null},
            {"a": null, "b": "2", "Column 4": "3", "z": null},
        ]);
        assert_eq!(json["S"], expected);
    }

    #[test]
    fn odd_values_stay_readable() {
        let heads: String = ["a", "b", "c", "d"]
            .iter()
            .map(|t| text("", t).replace(r#" r="""#, ""))
            .collect();
        let rows = format!(
            "<row>{heads}</row>{}",
            r#"<row><c><v>1.7976931348623157E308</v></c>
            <c t="str"><f>""</f><v></v></c><c t="str"><f>A1</f><v/></c><c><v>2</v></c></row>"#
        );
        let (json, found) = load(&workbook(&[("S", &rows)], "")).unwrap();
        let row = json["S"][0].as_object().unwrap();
        let values: Vec<String> = row.values().map(ToString::to_string).collect();
        assert_eq!(values, ["1.7976931348623157e+308", "null", "null", "2"]);
        assert_eq!(found.formulas, 2);
    }

    #[test]
    fn sheets_cannot_multiply_the_work() {
        let one = |id: usize| format!(r#"<sheet name="s{id}" r:id="r0"/>"#);
        let book = |count: usize| {
            let names: String = (0..count).map(one).collect();
            pack(&[
                (
                    "xl/workbook.xml".into(),
                    format!("<workbook><sheets>{names}</sheets></workbook>"),
                ),
                (
                    "xl/_rels/workbook.xml.rels".into(),
                    r#"<Relationships><Relationship Id="r0" Type="x/worksheet" Target="s.xml"/></Relationships>"#.into(),
                ),
                ("xl/s.xml".into(), "<worksheet><sheetData/></worksheet>".into()),
            ])
        };
        assert!(load(&book(1)).is_ok());
        assert_eq!(load(&book(2)).unwrap_err().reason, Reason::Syntax);
        assert_eq!(
            load(&book(MAX_SHEETS + 1)).unwrap_err().reason,
            Reason::TooLarge
        );

        let mut left = 10;
        let mut counted = Counted {
            inner: &b"more than ten bytes"[..],
            left: &mut left,
        };
        let error = counted.read_to_end(&mut Vec::new()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
    }

    #[test]
    fn what_is_not_a_sound_workbook_is_refused() {
        let reason = |source: &Source| load(source).unwrap_err().reason;
        assert_eq!(
            reason(&pack(&[("a.json".into(), "{}".into())])),
            Reason::UnknownFormat
        );
        for rows in [
            r#"<row><c t="s"><v>9</v></c></row>"#,
            r#"<row><c r="ZZZZ1"><v>9</v></c></row>"#,
            r#"<row><c r="B1"><v>9</v></c><c r="A1"><v>9</v></c></row>"#,
        ] {
            assert_eq!(reason(&workbook(&[("S", rows)], "")), Reason::Syntax);
        }
        assert_eq!(
            reason(&workbook(&[("S", ""), ("S", "")], "")),
            Reason::Syntax
        );
        let entity = r#"<row><c t="str"><v>&x;</v></c></row>"#;
        assert_eq!(reason(&workbook(&[("S", entity)], "")), Reason::Entity);
        let kind = "<!DOCTYPE a><workbook/>".to_owned();
        assert_eq!(
            reason(&pack(&[("xl/workbook.xml".into(), kind)])),
            Reason::Dtd
        );
        // One long text, used by very many cells.
        let long = format!("<si><t>{}</t></si>", "x".repeat(1024 * 1024));
        let rows = r#"<row><c t="s"><v>0</v></c></row>"#.repeat(400);
        assert_eq!(reason(&workbook(&[("S", &rows)], &long)), Reason::TooLarge);
        // The same in one row.
        let rows = format!(
            "<row>{0}</row><row>{0}</row>",
            r#"<c t="s"><v>0</v></c>"#.repeat(400)
        );
        assert_eq!(reason(&workbook(&[("S", &rows)], &long)), Reason::TooLarge);
        let stopped = read(&workbook(&[("S", "")], ""), &Limits::default(), &mut |_| {
            Flow::Stop
        });
        assert!(stopped.is_ok());
    }
}
