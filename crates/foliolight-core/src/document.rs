// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! An open document. The same operations work for every format, and results
//! are always small pages. Content stays in the file until it is asked for.

use crate::fpath::{Path as FPath, Step};
use crate::parsers::csv::{self, Encoding};
use crate::parsers::node::{Child, Flow, Kind, OffsetIndex, Page, Request};
use crate::parsers::root_scan::{Budget, RootField, RootFields, root_fields};
use crate::parsers::{json_index, xml, yaml};
use crate::source::{Source, Stamp, stamp};
use crate::tree::{self, Tree};
use crate::{Limits, ReadError, Reason, workbook};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

const SNIFF: u64 = 64 * 1024;
const ZIP: &[u8] = b"PK\x03\x04";
const OLE: &[u8] = &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
/// Longest value text sent with a listing.
const PREVIEW: usize = 4096;
/// One record or subtree may not be larger than this in memory.
const MAX_TREE_BYTES: u64 = 64 * 1024 * 1024;
const PAGE: usize = 200;
const NO_HURRY: Duration = Duration::from_secs(3600);
const ROOT_TIME: Duration = Duration::from_millis(50);
/// Table cells are numbered from here, below the largest exact number in
/// JavaScript.
const CELLS: u64 = 1 << 50;
const CELLS_PER_ROW: u64 = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Json,
    Xml,
    Yaml,
    Csv,
}

/// Something the reader should know about how the file was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// The content is a different format from the file extension.
    ExtensionDiffers,
    DuplicateKey {
        first_line: u64,
        line: u64,
    },
    MoreDocuments {
        line: u64,
    },
    InvalidText,
    /// CSV that is not Unicode, read as Windows-1252.
    OlderEncoding,
    UnevenRows {
        rows: u64,
    },
    /// Lines above a table that are not records.
    LinesAbove(Vec<String>),
    /// Cells of a workbook with a value that was calculated when it was saved.
    Formulas {
        cells: u64,
    },
    /// Sheets that a spreadsheet application would not show.
    HiddenSheets(Vec<String>),
}

/// Identifies a node in one open document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeRef {
    pub id: u64,
    pub line: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub at: NodeRef,
    /// Last part of the node's address: a key, an index, or `name[index]`.
    pub step: String,
    pub name: Option<String>,
    pub kind: Kind,
    pub preview: Option<String>,
    /// The value is longer than the preview.
    pub shortened: bool,
    pub children: Option<u64>,
    pub attributes: Vec<(String, String)>,
    pub start: u64,
    pub end: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Nodes {
    pub items: Vec<Node>,
    /// Time ran out before the page was full. Ask again for the rest.
    pub partial: bool,
    /// The damage in the file that stopped the page here, if any.
    pub damage: Option<ReadError>,
}

impl Nodes {
    /// For work that must see everything: damage is an error, not a short page.
    pub fn undamaged(self) -> Result<Self, ReadError> {
        match self.damage {
            Some(damage) => Err(damage),
            None => Ok(self),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub number: u64,
    pub start: u64,
    pub text: String,
    /// The line is longer than what is shown.
    pub shortened: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub offset: u64,
    pub line: u64,
    /// Text around the match, and where the match is inside it, in characters.
    pub context: String,
    pub from: usize,
    pub length: usize,
    /// The bytes before the match as text, also those on lines above it.
    pub before: String,
}

enum Body {
    /// JSON and XML are read from the file as needed.
    Indexed(OnceLock<OffsetIndex>),
    Yaml(yaml::Tree),
    /// A table, with its text when it had to be converted to UTF-8.
    Csv(csv::Table, Option<Source>),
}

pub struct Document {
    pub format: Format,
    pub stamp: Stamp,
    notices: Vec<Notice>,
    /// Noticed while reading to the end.
    later: OnceLock<Vec<Notice>>,
    source: Source,
    /// The text of `source` was made here, from the sheets of a workbook.
    is_workbook: bool,
    body: Body,
    limits: Limits,
    /// Offset of every 1000th line.
    lines: OnceLock<(Vec<u64>, u64)>,
    /// Lists that took long to read, because something large is in them. The
    /// top level of a file is asked for again and again.
    slow: Mutex<VecDeque<(PageAt, Page)>>,
}

/// Start of a container, first child and number of children.
type PageAt = (u64, u64, usize);
const SLOW: Duration = Duration::from_millis(10);
const MOST_SLOW: usize = 8;

fn read_error(error: &std::io::Error) -> ReadError {
    let too_large = error.kind() == std::io::ErrorKind::FileTooLarge;
    ReadError {
        reason: if too_large {
            Reason::TooLarge
        } else {
            Reason::Io
        },
        offset: 0,
        line: 0,
        detail: if too_large {
            "the file is over the size limit".into()
        } else {
            format!("read failed ({})", error.kind())
        },
    }
}

/// The format a file name promises.
pub fn extension_format(path: &Path) -> Option<Format> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    let name = name.strip_suffix(".gz").unwrap_or(&name);
    match name.rsplit_once('.')?.1 {
        // The sheets of a workbook are read as lists of records.
        "json" | "sarif" | "xlsx" | "xlsm" => Some(Format::Json),
        "xml" => Some(Format::Xml),
        "yaml" | "yml" => Some(Format::Yaml),
        "csv" | "tsv" => Some(Format::Csv),
        _ => None,
    }
}

/// Passes bytes through and notes whether they are all UTF-8.
struct TextCheck<R> {
    inner: R,
    /// The start of a character that the last read cut in two.
    cut: Vec<u8>,
    invalid: bool,
}

impl<R> TextCheck<R> {
    fn new(inner: R) -> Self {
        Self {
            inner,
            cut: Vec::new(),
            invalid: false,
        }
    }

    fn check(&mut self, mut bytes: &[u8]) {
        while !self.cut.is_empty() && !self.invalid {
            let Some((first, rest)) = bytes.split_first() else {
                return;
            };
            self.cut.push(*first);
            bytes = rest;
            match std::str::from_utf8(&self.cut) {
                Ok(_) => self.cut.clear(),
                Err(e) => self.invalid = e.error_len().is_some(),
            }
        }
        if self.invalid {
            return;
        }
        if let Err(e) = std::str::from_utf8(bytes) {
            self.invalid = e.error_len().is_some();
            self.cut = bytes[e.valid_up_to()..].to_vec();
        }
    }

    /// Call after reading to the end.
    fn is_invalid(&self) -> bool {
        self.invalid || !self.cut.is_empty()
    }
}

impl<R: std::io::Read> std::io::Read for TextCheck<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let count = self.inner.read(buffer)?;
        if !self.invalid {
            self.check(&buffer[..count]);
        }
        Ok(count)
    }
}

/// Work out the format from content first. The extension only decides
/// between formats that cannot be told apart by their first character.
fn sniff(head: &[u8], extension: Option<Format>) -> Option<Format> {
    if head.starts_with(&[0xFF, 0xFE]) || head.starts_with(&[0xFE, 0xFF]) {
        return (extension == Some(Format::Csv)).then_some(Format::Csv);
    }
    if head.contains(&0) {
        return None;
    }
    let text = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
    let first = text.iter().find(|b| !b.is_ascii_whitespace())?;
    match (first, extension) {
        (b'<', e) if e != Some(Format::Csv) => Some(Format::Xml),
        (b'{' | b'[', None | Some(Format::Json | Format::Xml)) => Some(Format::Json),
        // Flow style YAML also starts this way, and JSON is valid YAML.
        (b'{' | b'[', Some(Format::Yaml)) => Some(Format::Yaml),
        (_, Some(Format::Csv)) => Some(Format::Csv),
        (_, e) => {
            let line = text
                .split(|b| *b == b'\n')
                .find(|l| !l.is_empty() && !l.starts_with(b"#") && !l.starts_with(b"%"))?;
            let keyed = line.starts_with(b"---")
                || line.starts_with(b"- ")
                || line.windows(2).any(|w| w == b": ")
                || line.trim_ascii_end().ends_with(b":");
            (keyed || e == Some(Format::Yaml)).then_some(Format::Yaml)
        }
    }
}

impl Document {
    /// Open a file. JSON and XML return at once; call `build_index` in the
    /// background. YAML and CSV are read to the end first.
    pub fn open(
        path: &Path,
        limits: &Limits,
        progress: &mut dyn FnMut(u64) -> Flow,
    ) -> Result<Option<Self>, ReadError> {
        Self::open_table(path, &csv::Options::default(), limits, progress)
    }

    /// Open a file, reading a CSV the way a view says, such as with titles
    /// above the headings. The options change nothing for other formats.
    pub fn open_table(
        path: &Path,
        table: &csv::Options,
        limits: &Limits,
        progress: &mut dyn FnMut(u64) -> Flow,
    ) -> Result<Option<Self>, ReadError> {
        let stamp = stamp(path).map_err(|e| read_error(&e))?;
        let source = Source::open(path, limits).map_err(|e| read_error(&e))?;
        Self::read(
            source,
            stamp,
            extension_format(path),
            table,
            limits,
            progress,
        )
    }

    pub fn from_source(
        source: Source,
        stamp: Stamp,
        extension: Option<Format>,
        limits: &Limits,
        progress: &mut dyn FnMut(u64) -> Flow,
    ) -> Result<Option<Self>, ReadError> {
        let table = csv::Options::default();
        Self::read(source, stamp, extension, &table, limits, progress)
    }

    fn read(
        source: Source,
        stamp: Stamp,
        extension: Option<Format>,
        options: &csv::Options,
        limits: &Limits,
        progress: &mut dyn FnMut(u64) -> Flow,
    ) -> Result<Option<Self>, ReadError> {
        let mut source = source;
        let mut head = source.slice(0, SNIFF).map_err(|e| read_error(&e))?;
        let mut notices = Vec::new();
        let is_workbook = head.starts_with(ZIP);
        if is_workbook {
            let Some(sheets) = workbook::read(&source, limits, progress)? else {
                return Ok(None);
            };
            if !sheets.above.is_empty() {
                notices.push(Notice::LinesAbove(sheets.above));
            }
            if sheets.formulas > 0 {
                notices.push(Notice::Formulas {
                    cells: sheets.formulas,
                });
            }
            if !sheets.hidden.is_empty() {
                notices.push(Notice::HiddenSheets(sheets.hidden));
            }
            source = Source::from_bytes(sheets.json);
            head = source.slice(0, SNIFF).map_err(|e| read_error(&e))?;
        } else if head.starts_with(OLE) {
            // Older Office files, and newer ones with a password.
            return Err(ReadError {
                reason: Reason::Locked,
                offset: 0,
                line: 0,
                detail: "the file is protected with a password, or from an old application".into(),
            });
        }
        let format = sniff(&head, extension).ok_or_else(|| ReadError {
            reason: if head.iter().all(u8::is_ascii_whitespace) {
                Reason::UnexpectedEnd
            } else {
                Reason::UnknownFormat
            },
            offset: 0,
            line: 1,
            detail: "the file is empty or not a format Foliolight reads".into(),
        })?;
        if extension.is_some_and(|e| e != format) {
            notices.push(Notice::ExtensionDiffers);
        }
        let body = match format {
            Format::Json | Format::Xml => Body::Indexed(OnceLock::new()),
            Format::Yaml => {
                if source.len() > limits.max_yaml_bytes {
                    return Err(read_error(&std::io::ErrorKind::FileTooLarge.into()));
                }
                let bytes = source
                    .slice(0, limits.max_yaml_bytes)
                    .map_err(|e| read_error(&e))?;
                let tree = yaml::parse(&bytes, limits)?;
                notices.extend(tree.warnings.iter().map(|w| match *w {
                    yaml::Warning::DuplicateKey { first_line, line } => {
                        Notice::DuplicateKey { first_line, line }
                    }
                    yaml::Warning::MoreDocuments { line } => Notice::MoreDocuments { line },
                    yaml::Warning::InvalidText => Notice::InvalidText,
                }));
                Body::Yaml(tree)
            }
            Format::Csv => {
                let Some((table, text)) = csv::open(source.reader(), options, limits, progress)?
                else {
                    return Ok(None);
                };
                if table.encoding == Encoding::Windows1252 {
                    notices.push(Notice::OlderEncoding);
                }
                if !table.above.is_empty() {
                    notices.push(Notice::LinesAbove(table.above.clone()));
                }
                if table.ragged_rows > 0 {
                    notices.push(Notice::UnevenRows {
                        rows: table.ragged_rows,
                    });
                }
                let converted = match text {
                    csv::Source::File(_) => None,
                    csv::Source::Converted(c) => Some(Source::from_bytes(c.into_inner())),
                };
                Body::Csv(table, converted)
            }
        };
        Ok(Some(Self {
            format,
            stamp,
            notices,
            later: OnceLock::new(),
            source,
            is_workbook,
            body,
            limits: limits.clone(),
            lines: OnceLock::new(),
            slow: Mutex::default(),
        }))
    }

    /// What the reader should know. JSON and XML files can gain notices until
    /// the index is built.
    pub fn notices(&self) -> impl Iterator<Item = &Notice> {
        self.notices
            .iter()
            .chain(self.later.get().into_iter().flatten())
    }

    pub fn len(&self) -> u64 {
        self.source.len()
    }

    pub fn is_empty(&self) -> bool {
        self.source.is_empty()
    }

    pub fn source(&self) -> &Source {
        &self.source
    }

    /// Whether this is a workbook, with a list of records for each sheet. Its
    /// lines and offsets are not those of the file.
    pub fn is_workbook(&self) -> bool {
        self.is_workbook
    }

    pub fn table(&self) -> Option<&csv::Table> {
        match &self.body {
            Body::Csv(table, _) => Some(table),
            _ => None,
        }
    }

    /// Read the whole file once, checking it to the end and recording where
    /// long lists are. Returns false when cancelled.
    pub fn build_index(&self, progress: &mut dyn FnMut(u64) -> Flow) -> Result<bool, ReadError> {
        let Body::Indexed(slot) = &self.body else {
            return Ok(true);
        };
        if slot.get().is_some() {
            return Ok(true);
        }
        let mut reader = TextCheck::new(self.source.reader());
        let mut later = Vec::new();
        let built = match self.format {
            Format::Xml => xml::build(&mut reader, &self.limits, progress)?,
            _ => {
                json_index::build(&mut reader, &self.limits, progress)?.map(|(index, repeated)| {
                    later.extend(repeated.iter().map(|r| Notice::DuplicateKey {
                        first_line: r.first_line,
                        line: r.line,
                    }));
                    index
                })
            }
        };
        if reader.is_invalid() {
            later.push(Notice::InvalidText);
        }
        if built.is_some() {
            let _ = self.later.set(later);
        }
        Ok(built.is_some_and(|index| {
            let _ = slot.set(index);
            true
        }))
    }

    pub fn is_indexed(&self) -> bool {
        match &self.body {
            Body::Indexed(slot) => slot.get().is_some(),
            _ => true,
        }
    }

    fn index(&self) -> Option<&OffsetIndex> {
        match &self.body {
            Body::Indexed(slot) => slot.get(),
            _ => None,
        }
    }

    fn csv_reader(&self, converted: Option<&Source>) -> BufReader<crate::source::SourceReader> {
        BufReader::new(converted.unwrap_or(&self.source).reader())
    }

    pub fn root(&self) -> Result<Node, ReadError> {
        match &self.body {
            Body::Indexed(_) if self.format == Format::Xml => {
                let mut reader = self.source.reader();
                let mut read = |hurry| xml::root(&mut reader, self.index(), hurry, &self.limits);
                // Its start says enough. Its end can be very far away.
                let mut page = read(ROOT_TIME)?;
                if page.items.is_empty() && page.partial {
                    page = read(NO_HURRY)?;
                }
                let child = page
                    .items
                    .into_iter()
                    .next()
                    .ok_or_else(|| self.nothing())?;
                self.node(child, 0)
            }
            Body::Indexed(_) => {
                let (offset, line, first) = self.first_value()?;
                let kind = match first {
                    b'{' => Kind::Object,
                    b'[' => Kind::Array,
                    _ => return Err(self.nothing()),
                };
                let children = self.index().map(|i| i.child_count(offset));
                Ok(Node {
                    at: NodeRef { id: offset, line },
                    step: String::new(),
                    name: None,
                    kind,
                    preview: None,
                    shortened: false,
                    children: children.flatten(),
                    attributes: Vec::new(),
                    start: offset,
                    end: None,
                })
            }
            Body::Yaml(tree) => Ok(yaml_node(tree, 0, 0)),
            Body::Csv(table, _) => Ok(plain(
                NodeRef { id: 0, line: 1 },
                "",
                Kind::Object,
                u64::from(!table.columns.is_empty()),
            )),
        }
    }

    fn nothing(&self) -> ReadError {
        ReadError {
            reason: Reason::UnexpectedEnd,
            offset: 0,
            line: 1,
            detail: "the file has no list or object at its start".into(),
        }
    }

    fn first_value(&self) -> Result<(u64, u64, u8), ReadError> {
        let head = self.source.slice(0, SNIFF).map_err(|e| read_error(&e))?;
        let skip = if head.starts_with(b"\xEF\xBB\xBF") {
            3
        } else {
            0
        };
        let space = head[skip..]
            .iter()
            .take_while(|b| b.is_ascii_whitespace())
            .count();
        let at = skip + space;
        let line = 1 + head[..at].iter().filter(|b| **b == b'\n').count() as u64;
        let first = head.get(at).ok_or_else(|| self.nothing())?;
        Ok((at as u64, line, *first))
    }

    /// One page of a node's children.
    pub fn children(
        &self,
        of: NodeRef,
        first: u64,
        count: usize,
        budget: Duration,
    ) -> Result<Nodes, ReadError> {
        match &self.body {
            Body::Indexed(_) => {
                let page = self.raw_children(of, first, count, budget)?;
                let items = page.items.into_iter().zip(first..);
                Ok(Nodes {
                    items: items
                        .map(|(child, i)| self.node(child, i))
                        .collect::<Result<_, _>>()?,
                    partial: page.partial,
                    damage: page.damage,
                })
            }
            Body::Yaml(tree) => {
                let Some(node) = tree.nodes.get(of.id as usize) else {
                    return Ok(Nodes::default());
                };
                let page = node.children.iter().enumerate();
                let page = page.skip(first as usize).take(count);
                Ok(Nodes {
                    items: page.map(|(i, &c)| yaml_node(tree, c, i as u64)).collect(),
                    partial: false,
                    damage: None,
                })
            }
            Body::Csv(table, converted) => {
                let items = match of.id {
                    0 if first == 0 && count > 0 => {
                        let at = NodeRef { id: 1, line: 1 };
                        let mut rows = plain(at, "rows", Kind::Array, table.rows);
                        rows.name = Some("rows".into());
                        vec![rows]
                    }
                    0 => Vec::new(),
                    1 => table
                        .rows(&mut self.csv_reader(converted.as_ref()), first, count)?
                        .iter()
                        .map(|row| {
                            let at = NodeRef {
                                id: row.index + 2,
                                line: row.line,
                            };
                            let step = row.index.to_string();
                            plain(at, &step, Kind::Object, row.cells.len() as u64)
                        })
                        .collect(),
                    id if id < CELLS => {
                        let row = id - 2;
                        let tree = self.csv_row(table, converted.as_ref(), row)?;
                        let cells = tree.iter().flat_map(|t| &t.children).enumerate();
                        cells
                            .skip(first as usize)
                            .take(count)
                            .map(|(i, cell)| {
                                let id = CELLS + row * CELLS_PER_ROW + i as u64;
                                let at = NodeRef {
                                    id,
                                    line: cell.line,
                                };
                                let name = cell.name.clone().unwrap_or_default();
                                let mut node = plain(at, &escape(&name), Kind::String, 0);
                                node.name = Some(name);
                                (node.preview, node.shortened) = cut(&cell.text);
                                node.children = None;
                                node
                            })
                            .collect()
                    }
                    _ => Vec::new(),
                };
                Ok(Nodes {
                    items,
                    partial: false,
                    damage: None,
                })
            }
        }
    }

    fn csv_row(
        &self,
        table: &csv::Table,
        converted: Option<&Source>,
        row: u64,
    ) -> Result<Option<Tree>, ReadError> {
        let rows = table.rows(&mut self.csv_reader(converted), row, 1)?;
        Ok(rows.first().map(|r| tree::from_row(&table.columns, r)))
    }

    fn raw_children(
        &self,
        of: NodeRef,
        first: u64,
        count: usize,
        budget: Duration,
    ) -> Result<Page, ReadError> {
        let key = (of.id, first, count);
        let slow = || self.slow.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, page)) = slow().iter().find(|(k, _)| *k == key) {
            return Ok(page.clone());
        }
        let started = Instant::now();
        let mut reader = self.source.reader();
        let request = Request {
            container: of.id,
            line: of.line,
            first,
            count,
            budget,
        };
        let page = match self.format {
            Format::Xml => xml::children(&mut reader, self.index(), request, &self.limits),
            _ => json_index::children(&mut reader, self.index(), request, &self.limits),
        }?;
        // Only what can no longer change.
        let whole = self.is_indexed() && !page.partial && page.damage.is_none();
        if whole && started.elapsed() >= SLOW {
            let mut slow = slow();
            slow.truncate(MOST_SLOW - 1);
            slow.push_front((key, page.clone()));
        }
        Ok(page)
    }

    fn node(&self, child: Child, index: u64) -> Result<Node, ReadError> {
        let mut preview = None;
        let mut shortened = false;
        let length = child.end.map(|end| end - child.start);
        match child.kind {
            Kind::Object | Kind::Array => {}
            Kind::Element => {
                // Show the text of small elements that hold only text.
                if let Some(length) = length
                    && length <= PREVIEW as u64
                    && child.children.is_none_or(|c| c <= 1)
                {
                    let bytes = self.bytes(child.start, length)?;
                    let tree = tree::from_xml(&bytes, child.start, child.line, &self.limits)?;
                    let inside = |t: &&Tree| t.kind != Kind::Attribute;
                    if tree
                        .children
                        .iter()
                        .filter(inside)
                        .all(|t| t.kind == Kind::Text)
                    {
                        preview = tree.scalar().filter(|t| !t.is_empty());
                    }
                }
            }
            kind => {
                let length = length.unwrap_or(0);
                // Escapes take up to 6 bytes for one byte of text.
                let bytes = self.bytes(child.start, length.min(PREVIEW as u64 * 6))?;
                let whole = bytes.len() as u64 == length;
                let text = match kind {
                    Kind::Text => tree::xml_text(&bytes, &self.limits),
                    _ if whole => tree::json_text(kind, &bytes),
                    _ => partial_string(&bytes),
                };
                (preview, shortened) = cut(&text);
                shortened |= !whole;
            }
        }
        let step = match (&child.name, self.format) {
            (name, Format::Xml) => {
                format!("{}[{index}]", name.as_deref().unwrap_or("#text"))
            }
            (Some(name), _) => escape(name),
            (None, _) => index.to_string(),
        };
        Ok(Node {
            at: NodeRef {
                id: child.start,
                line: child.line,
            },
            step,
            name: child.name,
            kind: child.kind,
            preview,
            shortened,
            children: child.children,
            attributes: child.attributes,
            start: child.start,
            end: child.end,
        })
    }

    /// The whole text, from its start.
    pub(crate) fn reader(&self) -> crate::source::SourceReader {
        self.source.reader()
    }

    pub(crate) fn limits(&self) -> &Limits {
        &self.limits
    }

    fn bytes(&self, start: u64, length: u64) -> Result<Vec<u8>, ReadError> {
        self.source.slice(start, length).map_err(|e| read_error(&e))
    }

    /// Read one node and everything in it. Refuses very large ones.
    pub fn tree(&self, at: NodeRef) -> Result<Option<Tree>, ReadError> {
        match &self.body {
            Body::Indexed(_) => {
                // Bounded by the reader, so a huge node fails instead of
                // filling memory.
                let bytes = self.bytes(at.id, MAX_TREE_BYTES)?;
                let read = match self.format {
                    Format::Xml => tree::from_xml(&bytes, at.id, at.line, &self.limits),
                    _ => tree::from_json(&bytes, at.id, at.line, &self.limits),
                };
                let cut_off = bytes.len() as u64 == MAX_TREE_BYTES;
                read.map(Some).map_err(|mut e| {
                    if cut_off && e.reason == Reason::UnexpectedEnd {
                        e.reason = Reason::TooLarge;
                        e.detail = "this part of the file is too large to show at once".into();
                    }
                    e
                })
            }
            Body::Yaml(tree) => {
                let known = (at.id as usize) < tree.nodes.len();
                Ok(known.then(|| tree::from_yaml(tree, at.id as usize)))
            }
            Body::Csv(table, converted) => match at.id {
                0 | 1 => Ok(None),
                id if id < CELLS => self.csv_row(table, converted.as_ref(), id - 2),
                id => {
                    let (row, cell) = ((id - CELLS) / CELLS_PER_ROW, (id - CELLS) % CELLS_PER_ROW);
                    let tree = self.csv_row(table, converted.as_ref(), row)?;
                    Ok(tree.and_then(|t| t.children.into_iter().nth(cell as usize)))
                }
            },
        }
    }

    /// Find a node by its address, made of `step`s with `/` before each.
    pub fn find(&self, address: &str) -> Result<Option<Node>, ReadError> {
        if self.format == Format::Xml && address.is_empty() {
            return Ok(None);
        }
        Ok(self.find_way(address)?.pop().map(|(_, node)| node))
    }

    /// The nodes on the way to an address, from the root, each with its
    /// position among its siblings. Empty when the address leads nowhere.
    pub fn find_way(&self, address: &str) -> Result<Vec<(u64, Node)>, ReadError> {
        let mut steps = address.split('/');
        if steps.next() != Some("") {
            return Ok(Vec::new());
        }
        let mut node = self.root()?;
        if self.format == Format::Xml && steps.next() != Some(node.step.as_str()) {
            return Ok(Vec::new());
        }
        let mut way = vec![(0, node.clone())];
        for step in steps {
            let by_index = match (node.kind, self.format) {
                (_, Format::Xml) => step
                    .rsplit_once('[')
                    .and_then(|(_, i)| i.strip_suffix(']'))
                    .and_then(|i| i.parse::<u64>().ok()),
                (Kind::Array, _) => step.parse().ok(),
                _ => None,
            };
            let found = if let Some(index) = by_index {
                let page = self.children(node.at, index, 1, NO_HURRY)?;
                page.items.into_iter().next().map(|child| (index, child))
            } else {
                self.first_child(&node, &|n| n.step == step)?
            };
            match found {
                Some((index, child)) if child.step == step => {
                    node = child.clone();
                    way.push((index, child));
                }
                _ => return Ok(Vec::new()),
            }
        }
        Ok(way)
    }

    fn first_child(
        &self,
        node: &Node,
        wanted: &dyn Fn(&Node) -> bool,
    ) -> Result<Option<(u64, Node)>, ReadError> {
        let mut first = 0;
        loop {
            let page = self.children(node.at, first, PAGE, NO_HURRY)?;
            let count = page.items.len();
            let mut items = (first..).zip(page.items);
            if let Some(found) = items.find(|(_, n)| wanted(n)) {
                return Ok(Some(found));
            }
            if count < PAGE {
                return Ok(None);
            }
            first += count as u64;
        }
    }

    /// The nodes on the way to a place in the file, such as a search result.
    pub fn locate(&self, offset: u64, line: u64) -> Result<Vec<(u64, Node)>, ReadError> {
        // Table rows are known by line. The others know their offsets.
        let by_line = self.format == Format::Csv;
        // In XML a place before the first element inside another is in the
        // outer one's tag, so it never belongs to what comes next.
        let tagged = self.format == Format::Xml;
        let starts_after = |n: &Node| {
            if by_line {
                n.at.id > 1 && n.at.line > line
            } else {
                n.start > offset
            }
        };
        let mut node = self.root()?;
        let mut way = vec![(0, node.clone())];
        while holds(&node) && way.len() <= self.limits.max_depth {
            // Halve long lists. Reading any one item is quick.
            let mut low = 0;
            let mut high = node.children.unwrap_or(0);
            while high - low > PAGE as u64 {
                let middle = low + (high - low) / 2;
                let page = self.children(node.at, middle, 1, NO_HURRY)?;
                if page.items.first().is_none_or(&starts_after) {
                    high = middle;
                } else {
                    low = middle;
                }
            }
            let mut best = None;
            'pages: for first in (low..).step_by(PAGE) {
                let page = self.children(node.at, first, PAGE, NO_HURRY)?;
                let count = page.items.len();
                for (index, child) in (first..).zip(page.items) {
                    let after = starts_after(&child);
                    let passed = |n: &Node| !by_line && n.end.is_some_and(|end| offset >= end);
                    // A place between two values is in the next one's name.
                    if !after || (!tagged && best.as_ref().is_none_or(|(_, b)| passed(b))) {
                        best = Some((index, child));
                    }
                    if after {
                        break 'pages;
                    }
                }
                if count < PAGE {
                    break;
                }
            }
            let ended = |n: &Node| tagged && n.end.is_some_and(|end| offset >= end);
            let Some((index, child)) = best.filter(|(_, child)| !ended(child)) else {
                break;
            };
            // Rows are as close as a table gets. A place in a name belongs to
            // that value, not to anything inside it.
            let done = if by_line {
                child.at.id > 1
            } else {
                starts_after(&child)
            };
            node = child.clone();
            way.push((index, child));
            if done {
                break;
            }
        }
        // Text inside a small element is shown with the element.
        if way.last().is_some_and(|(_, n)| n.kind == Kind::Text) {
            way.pop();
        }
        Ok(way)
    }

    /// Give every record a path selects to `each`, reading one at a time.
    /// Returns false when `each` stopped early.
    pub fn records(
        &self,
        path: &FPath,
        each: &mut dyn FnMut(Tree) -> Flow,
    ) -> Result<bool, ReadError> {
        let stopped = std::cell::Cell::new(false);
        let mut visit = |record: Tree, rest: &[Step]| {
            for found in rest_of(record, rest) {
                if each(found) == Flow::Stop {
                    stopped.set(true);
                    return Flow::Stop;
                }
            }
            Flow::Continue
        };
        // Names up to the first wildcard lead to the lists to read. The last
        // step is left for the records themselves.
        let steps = path.steps();
        if steps.is_empty() {
            if let Some(tree) = self.tree(self.root()?.at)? {
                visit(tree, &[]);
            }
            return Ok(!stopped.get());
        }
        let fixed = steps.iter().take_while(|s| s.is_plain_name()).count();
        // A single place is read alone, however large its neighbours are.
        if fixed == steps.len() && self.format != Format::Xml {
            for node in self.lists(steps)?.into_iter().flatten() {
                if let Some(mut tree) = self.tree(node.at)? {
                    tree.name = node.name;
                    visit(tree, &[]);
                }
            }
            return Ok(!stopped.get());
        }
        let mut lead = fixed.min(steps.len() - 1);
        // XML attributes belong to their element and are not its children.
        if self.format == Format::Xml && steps[lead].is_attribute() {
            lead = lead.saturating_sub(1);
        }
        for list in self.lists(&steps[..lead])? {
            self.each_child(&list, &mut |child| visit(child, &steps[lead..]))?;
            if stopped.get() {
                break;
            }
        }
        Ok(!stopped.get())
    }

    /// The place that plain names lead to, without reading what it holds.
    pub fn named(&self, names: &[Step]) -> Result<Option<Node>, ReadError> {
        Ok(self.lists(names)?.into_iter().flatten().next())
    }

    /// Nodes reached by plain names. `None` stands for the document itself,
    /// whose only child is the main element in XML.
    fn lists(&self, names: &[Step]) -> Result<Vec<Option<Node>>, ReadError> {
        let root = self.root()?;
        let xml = self.format == Format::Xml;
        let mut found = if xml {
            vec![None]
        } else {
            vec![Some(root.clone())]
        };
        for step in names {
            let mut next = Vec::new();
            for node in &found {
                match node {
                    None => {
                        if step.matches_name(root.name.as_deref(), xml) {
                            next.push(Some(root.clone()));
                        }
                    }
                    // A plain value has nothing with a name inside it.
                    Some(node) if !holds(node) => {}
                    Some(node) => {
                        let mut first = 0;
                        loop {
                            let page =
                                self.children(node.at, first, PAGE, NO_HURRY)?.undamaged()?;
                            first += page.items.len() as u64;
                            let last = page.items.len() < PAGE;
                            next.extend(
                                page.items
                                    .into_iter()
                                    .filter(|n| step.matches_name(n.name.as_deref(), xml))
                                    .map(Some),
                            );
                            // A repeated JSON key counts once, as its last value.
                            if last {
                                break;
                            }
                        }
                        if !xml && next.len() > 1 {
                            next.drain(..next.len() - 1);
                        }
                    }
                }
            }
            found = next;
        }
        Ok(found)
    }

    fn each_child(
        &self,
        of: &Option<Node>,
        each: &mut dyn FnMut(Tree) -> Flow,
    ) -> Result<(), ReadError> {
        let Some(node) = of else {
            if let Some(tree) = self.tree(self.root()?.at)? {
                each(tree);
            }
            return Ok(());
        };
        match &self.body {
            Body::Indexed(_) if self.format == Format::Xml => {
                let mut reader = self.source.reader();
                reader
                    .seek(SeekFrom::Start(node.at.id))
                    .map_err(|e| read_error(&e))?;
                tree::each_xml_child(reader, node.at.id, node.at.line, &self.limits, each)
            }
            Body::Indexed(_) => {
                if !matches!(node.kind, Kind::Object | Kind::Array) {
                    return Ok(());
                }
                let mut stopped = false;
                let read = json_index::each_child(
                    &mut self.source.reader(),
                    node.at.id,
                    node.at.line,
                    &self.limits,
                    &mut |name, start, end, line| {
                        if end - start > MAX_TREE_BYTES {
                            return Err(ReadError {
                                reason: Reason::TooLarge,
                                offset: start,
                                line,
                                detail: "one record is too large to read".into(),
                            });
                        }
                        let bytes = self.bytes(start, end - start)?;
                        let mut tree = tree::from_json(&bytes, start, line, &self.limits)?;
                        tree.name = name;
                        let flow = each(tree);
                        stopped = flow == Flow::Stop;
                        Ok(flow)
                    },
                );
                if stopped { Ok(()) } else { read }
            }
            Body::Yaml(tree) => {
                for &child in &tree.nodes[node.at.id as usize].children {
                    if each(tree::from_yaml(tree, child)) == Flow::Stop {
                        break;
                    }
                }
                Ok(())
            }
            Body::Csv(table, converted) => {
                if node.at.id != 1 {
                    return Ok(());
                }
                let mut reader = self.csv_reader(converted.as_ref());
                table.each_row(&mut reader, &mut |row| {
                    each(tree::from_row(&table.columns, row))
                })
            }
        }
    }

    /// Give the items of a list from position `first` on, one at a time.
    /// Returns false when `each` stopped early.
    pub fn each_item(
        &self,
        list: &Node,
        first: u64,
        each: &mut dyn FnMut(Tree) -> Flow,
    ) -> Result<bool, ReadError> {
        let mut index = 0;
        let mut whole = true;
        self.each_child(&Some(list.clone()), &mut |tree| {
            index += 1;
            if index <= first {
                return Flow::Continue;
            }
            let flow = each(tree);
            whole &= flow == Flow::Continue;
            flow
        })?;
        Ok(whole)
    }

    /// Top-level field names and types. In XML this is the main element.
    pub fn root_fields(&self, budget: &Budget) -> Result<RootFields, ReadError> {
        if self.format == Format::Json {
            return root_fields(self.source.reader(), &self.limits, budget);
        }
        let root = self.root()?;
        let field = |node: &Node| RootField {
            name: node.name.clone().unwrap_or_default(),
            kind: match node.kind {
                Kind::Element => Kind::Object,
                kind => kind,
            },
            start: node.start,
            end: node.end,
        };
        let fields = match self.format {
            Format::Xml => vec![field(&root)],
            _ => {
                let page = self
                    .children(root.at, 0, budget.max_fields, NO_HURRY)?
                    .undamaged()?;
                page.items.iter().map(field).collect()
            }
        };
        Ok(RootFields {
            root: Some(match root.kind {
                Kind::Element => Kind::Object,
                kind => kind,
            }),
            fields,
            partial: false,
        })
    }

    /// The file's own `$schema` value. Only ever compared as text.
    pub fn declared_schema(&self, found: &RootFields) -> Result<Option<String>, ReadError> {
        const LONGEST: u64 = 2048;
        let Some(field) = found.fields.iter().find(|f| f.name == "$schema") else {
            return Ok(None);
        };
        if field.kind != Kind::String || !matches!(self.format, Format::Json | Format::Yaml) {
            return Ok(None);
        }
        let length = field.end.map_or(0, |end| end - field.start);
        if length > LONGEST {
            return Ok(None);
        }
        let bytes = self.bytes(field.start, length)?;
        let text = match self.format {
            Format::Json => tree::json_text(Kind::String, &bytes),
            _ => String::from_utf8_lossy(&bytes)
                .trim_matches(['"', '\''])
                .to_owned(),
        };
        Ok(Some(text))
    }

    fn line_index(&self) -> Result<&(Vec<u64>, u64), ReadError> {
        if let Some(found) = self.lines.get() {
            return Ok(found);
        }
        let mut reader = BufReader::with_capacity(256 * 1024, self.source.reader());
        let mut starts = vec![0];
        let mut lines = 1u64;
        let mut offset = 0u64;
        loop {
            let chunk = reader.fill_buf().map_err(|e| read_error(&e))?;
            if chunk.is_empty() {
                break;
            }
            for (i, _) in chunk.iter().enumerate().filter(|(_, b)| **b == b'\n') {
                if lines.is_multiple_of(1000) {
                    starts.push(offset + i as u64 + 1);
                }
                lines += 1;
            }
            let n = chunk.len();
            offset += n as u64;
            reader.consume(n);
        }
        Ok(self.lines.get_or_init(|| (starts, lines)))
    }

    pub fn line_count(&self) -> Result<u64, ReadError> {
        Ok(self.line_index()?.1)
    }

    /// Lines of the file as text. `first` counts from 1.
    pub fn source_lines(
        &self,
        first: u64,
        count: usize,
        width: usize,
    ) -> Result<Vec<Line>, ReadError> {
        let (starts, total) = self.line_index()?;
        let first = first.max(1);
        let mut lines = Vec::new();
        if first > *total {
            return Ok(lines);
        }
        let block = ((first - 1) / 1000) as usize;
        let mut offset = starts[block];
        let mut number = block as u64 * 1000 + 1;
        let mut reader = BufReader::with_capacity(64 * 1024, self.source.reader());
        reader
            .seek(SeekFrom::Start(offset))
            .map_err(|e| read_error(&e))?;
        while number <= *total && lines.len() < count {
            let mut kept = Vec::new();
            // Room for the widest characters, without holding a huge line.
            let room = if number >= first { width * 4 } else { 0 };
            let length = read_line(&mut reader, &mut kept, room).map_err(|e| read_error(&e))?;
            if number >= first {
                let text = String::from_utf8_lossy(&kept);
                let text = text.trim_end_matches(['\n', '\r']);
                let (text, shortened) = match text.char_indices().nth(width) {
                    Some((cut, _)) => (&text[..cut], true),
                    None => (text, length > kept.len() as u64),
                };
                lines.push(Line {
                    number,
                    start: offset,
                    text: text.to_owned(),
                    shortened,
                });
            }
            offset += length;
            number += 1;
        }
        Ok(lines)
    }

    /// Find text in the file, ignoring ASCII case. Returns false when stopped.
    pub fn search(
        &self,
        query: &str,
        found: &mut dyn FnMut(Hit) -> Flow,
        progress: &mut dyn FnMut(u64) -> Flow,
    ) -> Result<bool, ReadError> {
        let pattern = regex::escape(query);
        // Case folding can change a letter's length, so matches may be longer.
        let longest = query.len() * 4;
        search(
            &mut self.source.reader(),
            &pattern,
            longest,
            found,
            progress,
        )
        .map_err(|e| read_error(&e))
    }

    /// As [`Self::search`], for a pattern that matches at most `longest` bytes.
    ///
    /// # Errors
    /// When the file cannot be read or the pattern is not one.
    pub fn search_pattern(
        &self,
        pattern: &str,
        longest: usize,
        found: &mut dyn FnMut(Hit) -> Flow,
        progress: &mut dyn FnMut(u64) -> Flow,
    ) -> Result<bool, ReadError> {
        let mut reader = self.source.reader();
        search(&mut reader, pattern, longest, found, progress).map_err(|e| read_error(&e))
    }
}

fn holds(node: &Node) -> bool {
    matches!(node.kind, Kind::Object | Kind::Array | Kind::Element)
}

/// Reads one line, keeping at most `room` bytes. Returns its full length.
fn read_line<R: BufRead>(reader: &mut R, kept: &mut Vec<u8>, room: usize) -> std::io::Result<u64> {
    let mut length = 0;
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            return Ok(length);
        }
        let end = chunk.iter().position(|b| *b == b'\n').map(|i| i + 1);
        let n = end.unwrap_or(chunk.len());
        let keep = n.min(room.saturating_sub(kept.len()));
        kept.extend_from_slice(&chunk[..keep]);
        reader.consume(n);
        length += n as u64;
        if end.is_some() {
            return Ok(length);
        }
    }
}

/// Looks for a searched text in other text, ignoring case as the search of
/// the file does.
pub struct Needle(regex::Regex);

impl Needle {
    pub fn new(query: &str) -> Result<Self, ReadError> {
        let pattern = regex::RegexBuilder::new(&regex::escape(query))
            .case_insensitive(true)
            .build();
        let invalid = || std::io::Error::from(std::io::ErrorKind::InvalidInput);
        pattern.map(Self).map_err(|_| read_error(&invalid()))
    }

    pub fn is_in(&self, text: &str) -> bool {
        self.0.is_match(text)
    }
}

fn search<R: Read>(
    reader: &mut R,
    pattern: &str,
    longest: usize,
    found: &mut dyn FnMut(Hit) -> Flow,
    progress: &mut dyn FnMut(u64) -> Flow,
) -> std::io::Result<bool> {
    const CHUNK: usize = 1024 * 1024;
    const AROUND: usize = 60;
    if pattern.is_empty() {
        return Ok(true);
    }
    let pattern = regex::bytes::RegexBuilder::new(pattern)
        .case_insensitive(true)
        .build()
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    let overlap = longest + AROUND * 2;
    let mut window: Vec<u8> = Vec::new();
    // File offset and line of the window's first byte.
    let (mut base, mut line) = (0u64, 1u64);
    let mut from = 0;
    loop {
        let had = window.len();
        let read = reader.take(CHUNK as u64).read_to_end(&mut window)?;
        let at_end = read == 0;
        let safe = if at_end {
            window.len()
        } else {
            window.len().saturating_sub(overlap)
        };
        let mut counted = 0;
        while from < safe {
            let Some(hit) = pattern.find_at(&window, from).filter(|h| h.start() < safe) else {
                from = from.max(safe);
                break;
            };
            line += newlines(&window[counted..hit.start()]);
            counted = hit.start();
            let left = &window[hit.start().saturating_sub(AROUND)..hit.start()];
            let before = String::from_utf8_lossy(left).into_owned();
            let left = left.rsplit(|b| *b == b'\n').next().unwrap_or(left);
            let right = &window[hit.end()..(hit.end() + AROUND).min(window.len())];
            let right = right.split(|b| *b == b'\n').next().unwrap_or(right);
            let clean = |bytes: &[u8]| {
                String::from_utf8_lossy(bytes)
                    .trim_matches('\u{fffd}')
                    .replace(['\r', '\t'], " ")
            };
            let (left, middle) = (clean(left), clean(hit.as_bytes()));
            let flow = found(Hit {
                offset: base + hit.start() as u64,
                line,
                from: left.chars().count(),
                length: middle.chars().count(),
                context: format!("{left}{middle}{}", clean(right)),
                before,
            });
            if flow == Flow::Stop {
                return Ok(false);
            }
            from = hit.end();
        }
        if at_end {
            return Ok(true);
        }
        // Keep enough for context on the left of the next match.
        let drop = safe.saturating_sub(AROUND);
        if drop >= counted {
            line += newlines(&window[counted..drop]);
        } else {
            line -= newlines(&window[drop..counted]);
        }
        window.drain(..drop);
        base += drop as u64;
        from -= drop.min(from);
        debug_assert!(had <= window.len() + drop);
        if progress(base) == Flow::Stop {
            return Ok(false);
        }
    }
}

fn newlines(bytes: &[u8]) -> u64 {
    bytes.iter().filter(|b| **b == b'\n').count() as u64
}

/// Apply the steps after the list to one of its items.
fn rest_of(record: Tree, steps: &[Step]) -> Vec<Tree> {
    match steps {
        [] => vec![record],
        [only] if only.is_simple() => {
            if only.matches(&record) {
                vec![record]
            } else {
                Vec::new()
            }
        }
        _ => {
            // The first step chooses among siblings, so give it a parent.
            let parent = Tree {
                name: None,
                kind: Kind::Array,
                text: String::new(),
                start: record.start,
                end: record.end,
                line: record.line,
                children: vec![record],
            };
            crate::fpath::select(&parent, steps)
                .into_iter()
                .cloned()
                .collect()
        }
    }
}

fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

fn cut(text: &str) -> (Option<String>, bool) {
    match text.char_indices().nth(PREVIEW) {
        Some((end, _)) => (Some(text[..end].to_owned()), true),
        None => (Some(text.to_owned()), false),
    }
}

/// The start of a long JSON string whose end was not read.
fn partial_string(bytes: &[u8]) -> String {
    let body = bytes.strip_prefix(b"\"").unwrap_or(bytes);
    // Step back over an escape that may have been cut in half.
    (0..=12.min(body.len()))
        .find_map(|back| {
            let kept = &body[..body.len() - back];
            let quoted = [b"\"", kept, b"\""].concat();
            serde_json::from_slice::<String>(&quoted).ok()
        })
        .unwrap_or_else(|| String::from_utf8_lossy(body).into_owned())
}

fn plain(at: NodeRef, step: &str, kind: Kind, children: u64) -> Node {
    Node {
        at,
        step: step.to_owned(),
        name: None,
        kind,
        preview: None,
        shortened: false,
        children: Some(children),
        attributes: Vec::new(),
        start: 0,
        end: None,
    }
}

fn yaml_node(tree: &yaml::Tree, id: usize, index: u64) -> Node {
    let found = &tree.nodes[id];
    let container = matches!(found.kind, Kind::Object | Kind::Array);
    let (preview, shortened) = if container {
        (None, false)
    } else {
        cut(&found.text)
    };
    Node {
        at: NodeRef {
            id: id as u64,
            line: found.line,
        },
        step: match &found.name {
            Some(name) => escape(name),
            None if id == 0 => String::new(),
            None => index.to_string(),
        },
        name: found.name.clone(),
        kind: found.kind,
        preview,
        shortened,
        children: container.then_some(found.children.len() as u64),
        attributes: Vec::new(),
        start: found.start,
        end: Some(found.end),
    }
}

/// Open text held in memory, for tests and previews.
pub fn from_text(text: &str, format: Format, limits: &Limits) -> Result<Document, ReadError> {
    let bytes = Cursor::new(text.as_bytes().to_vec()).into_inner();
    let stamp = Stamp {
        size: bytes.len() as u64,
        modified: None,
    };
    let source = Source::from_bytes(bytes);
    let opened =
        Document::from_source(source, stamp, Some(format), limits, &mut |_| Flow::Continue)?;
    opened.ok_or(ReadError {
        reason: Reason::Io,
        offset: 0,
        line: 0,
        detail: "cancelled".into(),
    })
}

/// Shared between threads: one builds the index while others read pages.
pub type Shared = Arc<Document>;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn open(text: &str, format: Format) -> Document {
        from_text(text, format, &Limits::default()).unwrap()
    }

    fn all(document: &Document, path: &str) -> Vec<serde_json::Value> {
        let mut found = Vec::new();
        document
            .records(&FPath::parse(path).unwrap(), &mut |t| {
                found.push(t.to_json());
                Flow::Continue
            })
            .unwrap();
        found
    }

    const JSON: &str =
        r#"{"a/b": {"items": [{"id": 1, "tags": ["x","y"]}, {"id": 2, "tags": []}]}, "n": "é"}"#;
    const YAML: &str =
        "a/b:\n  items:\n    - {id: 1, tags: [x, y]}\n    - {id: 2, tags: []}\nn: é\n";

    #[test]
    fn json_and_yaml_look_the_same() {
        for document in [open(JSON, Format::Json), open(YAML, Format::Yaml)] {
            let root = document.root().unwrap();
            let top = document.children(root.at, 0, 10, NO_HURRY).unwrap();
            assert_eq!(top.items[0].step, "a~1b");
            assert_eq!(top.items[1].preview.as_deref(), Some("é"));
            let node = document.find("/a~1b/items/1/id").unwrap().unwrap();
            assert_eq!(node.preview.as_deref(), Some("2"));
            assert!(document.find("/a~1b/items/2").unwrap().is_none());
            assert_eq!(document.find("").unwrap().unwrap().kind, Kind::Object);
            assert_eq!(
                all(&document, "/\"a/b\"/items/*/tags/*"),
                [json!("x"), json!("y")]
            );
            assert_eq!(all(&document, "/\"a/b\"/items/*").len(), 2);
            assert_eq!(all(&document, "/n"), [json!("é")]);
        }
    }

    #[test]
    fn a_list_that_was_slow_to_read_is_kept_and_stays_the_same() {
        let json = format!(
            "{{\"a\": [{}1], \"b\": 2, \"c\": 3}}",
            "{\"x\": 1}, ".repeat(100_000)
        );
        let xml = format!("<r><a>{}</a><b/><c/></r>", "<x/>".repeat(200_000));
        for (text, format) in [(json, Format::Json), (xml, Format::Xml)] {
            let document = open(&text, format);
            document.build_index(&mut |_| Flow::Continue).unwrap();
            let root = document.root().unwrap();
            let ask = |first| {
                let page = document.children(root.at, first, 2, NO_HURRY).unwrap();
                let steps = page.items.into_iter().map(|n| (n.step, n.start));
                steps.collect::<Vec<_>>()
            };
            let (start, end) = (ask(0), ask(1));
            assert_eq!((start.len(), end.len()), (2, 2));
            assert_eq!(start[1], end[0]);
            assert_eq!((ask(0), ask(1)), (start, end));
            assert!(document.slow.lock().unwrap().len() <= MOST_SLOW);
        }
    }

    #[test]
    fn places_lead_back_to_nodes() {
        let many: Vec<_> = (0..2500)
            .map(|i| json!({"id": i, "word": format!("w{i}x")}))
            .collect();
        let json = json!({"first": 1, "list": many, "last": {"deep": "end"}});
        let xml: String = (0..2500)
            .map(|i| format!("<i k='w{i}x'>v{i}x</i>"))
            .collect();
        let xml = format!("<r><a/><list>{xml}</list></r>");
        let tags = "<r><a id='one'><b/></a> <a id='two'>\n <b/></a></r>".to_owned();
        let csv: String = (0..2500).map(|i| format!("{i},w{i}x\n")).collect();
        for (text, format, word, address) in [
            (json.to_string(), Format::Json, "w1777x", "/list/1777/word"),
            (json.to_string(), Format::Json, "end", "/last/deep"),
            (json.to_string(), Format::Json, "last", "/last"),
            (json.to_string(), Format::Yaml, "w1777x", "/list/1777/word"),
            (xml.clone(), Format::Xml, "v1777x", "/r[0]/list[1]/i[1777]"),
            (xml, Format::Xml, "w3x", "/r[0]/list[1]/i[3]"),
            // In a tag, with elements inside and after it.
            (tags.clone(), Format::Xml, "one", "/r[0]/a[0]"),
            (tags.clone(), Format::Xml, "two", "/r[0]/a[1]"),
            (tags, Format::Xml, "</r>", "/r[0]"),
            (
                format!("id,word\n{csv}"),
                Format::Csv,
                "w1777x",
                "/rows/1777",
            ),
        ] {
            let document = open(&text, format);
            for indexed in [false, true] {
                if indexed {
                    document.build_index(&mut |_| Flow::Continue).unwrap();
                }
                let offset = text.find(word).unwrap();
                let line = 1 + text[..offset].matches('\n').count() as u64;
                let way = document.locate(offset as u64, line).unwrap();
                let steps: Vec<_> = way.iter().map(|(_, n)| n.step.as_str()).collect();
                let found = steps.join("/");
                let found = if format == Format::Xml {
                    format!("/{found}")
                } else {
                    found
                };
                assert_eq!(found, address, "{format:?} {word} {indexed}");
                assert_eq!(way, document.find_way(address).unwrap());
            }
        }
    }

    #[test]
    fn indexing_changes_nothing_but_counts() {
        let document = open(JSON, Format::Json);
        let before = document.find("/a~1b/items/1").unwrap();
        assert!(document.build_index(&mut |_| Flow::Continue).unwrap());
        assert_eq!(document.find("/a~1b/items/1").unwrap(), before);
    }

    #[test]
    fn xml_addresses_and_records() {
        let text = "<?xml version='1.0'?>\n<r><g><i k='1'>one</i></g>\n<g><i k='2'>two &amp; more</i><i/></g></r>";
        let document = open(text, Format::Xml);
        let node = document.find("/r[0]/g[1]/i[0]").unwrap().unwrap();
        assert_eq!(node.preview.as_deref(), Some("two & more"));
        assert_eq!(node.attributes, [("k".into(), "2".into())]);
        assert_eq!(node.at.line, 3);
        assert_eq!(
            all(&document, "/r/g/i"),
            [json!("one"), json!("two & more"), json!("")]
        );
        assert_eq!(all(&document, "/r/g/i/@k"), [json!("1"), json!("2")]);
        assert_eq!(all(&document, "/r").len(), 1);
        assert!(all(&document, "/other/g").is_empty());
    }

    #[test]
    fn csv_rows_are_records() {
        let document = open("ID,Due Date\n1,2026-01-01\n2,\n", Format::Csv);
        assert_eq!(
            all(&document, "/rows/*/\"Due Date\""),
            [json!("2026-01-01"), json!("")]
        );
        let cell = document.find("/rows/1/ID").unwrap().unwrap();
        assert_eq!(cell.preview.as_deref(), Some("2"));
        assert_eq!(document.tree(cell.at).unwrap().unwrap().text, "2");
    }

    #[test]
    fn stopping_early() {
        let document = open(JSON, Format::Json);
        let mut seen = 0;
        let path = FPath::parse("/\"a/b\"/items/*").unwrap();
        let done = document.records(&path, &mut |_| {
            seen += 1;
            Flow::Stop
        });
        assert_eq!((done, seen), (Ok(false), 1));
    }

    #[test]
    fn formats_come_from_content() {
        let json = Some(Format::Json);
        assert_eq!(sniff(b" <?xml", json), Some(Format::Xml));
        assert_eq!(sniff(b"{\"a\":1}", Some(Format::Xml)), Some(Format::Json));
        assert_eq!(sniff(b"a: 1\n", None), Some(Format::Yaml));
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\n\0\0", json), None);
        assert_eq!(sniff(b"plain words", None), None);
        assert_eq!(sniff(b"a,b\n", Some(Format::Csv)), Some(Format::Csv));
        let document = open("<a/>", Format::Json);
        assert_eq!(document.notices, [Notice::ExtensionDiffers]);
    }

    #[test]
    fn long_values_are_shortened() {
        let text = json!({"a": "é\n".repeat(20_000)}).to_string();
        let document = open(&text, Format::Json);
        let node = document.find("/a").unwrap().unwrap();
        assert!(node.shortened);
        assert_eq!(node.preview.unwrap().chars().count(), PREVIEW);
        assert_eq!(document.tree(node.at).unwrap().unwrap().text.len(), 60_000);
    }

    #[test]
    fn source_lines_anywhere() {
        let mut text = String::from("[\r\n");
        for i in 0..3000 {
            text += &format!("{i},\r\n");
        }
        text += &format!("\"{}\"]", "w".repeat(9000));
        let document = open(&text, Format::Json);
        assert_eq!(document.line_count().unwrap(), 3002);
        for first in [1, 999, 1000, 1001, 2500] {
            let lines = document.source_lines(first, 3, 200).unwrap();
            assert_eq!(lines[0].number, first);
            if first > 1 {
                assert_eq!(lines[0].text, format!("{},", first - 2));
                let start = lines[0].start as usize;
                assert!(text[start..].starts_with(&lines[0].text));
            }
        }
        let last = document.source_lines(3002, 5, 200).unwrap();
        assert_eq!(
            (last.len(), last[0].text.len(), last[0].shortened),
            (1, 200, true)
        );
        assert!(document.source_lines(3003, 5, 200).unwrap().is_empty());
    }

    #[test]
    fn search_across_chunks() {
        let mut text = "filler text\n".repeat(200_000);
        let mut expected = Vec::new();
        // Around the 1 MB and 2 MB boundaries, and at both ends.
        for at in [0, 1_048_500, 1_048_572, 2_097_140, 2_399_990] {
            text.replace_range(at..at + 6, "NeeDLe");
            let line = 1 + text[..at].matches('\n').count() as u64;
            expected.push((at as u64, line));
        }
        let mut found = Vec::new();
        let done = search(
            &mut text.as_bytes(),
            "needle",
            6,
            &mut |hit| {
                let word: String = hit
                    .context
                    .chars()
                    .skip(hit.from)
                    .take(hit.length)
                    .collect();
                assert_eq!(word, "NeeDLe");
                found.push((hit.offset, hit.line));
                Flow::Continue
            },
            &mut |_| Flow::Continue,
        );
        assert!(done.unwrap());
        assert_eq!(found, expected);
    }

    fn noticed(bytes: &[u8]) -> Vec<Notice> {
        let source = Source::from_bytes(bytes.to_vec());
        let stamp = Stamp {
            size: 0,
            modified: None,
        };
        let go = &mut |_| Flow::Continue;
        let limits = Limits::default();
        let document = Document::from_source(source, stamp, None, &limits, go)
            .unwrap()
            .unwrap();
        document.build_index(go).unwrap();
        document.notices().cloned().collect()
    }

    #[test]
    fn a_name_used_twice_in_one_object_is_noticed() {
        let twice = b"{\n\"a\": 1,\n\"b\": {\"a\": 2},\n\"\\u0061\": 3}";
        let expected = Notice::DuplicateKey {
            first_line: 2,
            line: 4,
        };
        assert_eq!(noticed(twice), [expected]);
        assert_eq!(
            noticed(br#"[{"a": 1}, {"a": 2}, {"b": {"a": 1}, "a": 1}]"#),
            []
        );
    }

    #[test]
    fn xml_that_is_not_utf8_is_refused() {
        let source = Source::from_bytes(b"<a>caf\xe9</a>".to_vec());
        let error = xml::build(source.reader(), &Limits::default(), &mut |_| Flow::Continue)
            .err()
            .unwrap();
        assert_eq!(error.reason, Reason::Syntax);
    }

    #[test]
    fn text_that_is_not_utf8_is_noticed_wherever_reads_split_it() {
        assert_eq!(noticed(b"{\"a\": \"caf\xe9\"}"), [Notice::InvalidText]);
        for (bytes, invalid) in [
            ("a\u{e9}\u{6f22}\u{1f600}z".as_bytes(), false),
            (b"a\xe6\xbcz", true),
            (b"a\xe6\xbc", true),
        ] {
            for size in 1..=bytes.len() {
                let mut check = TextCheck::new(std::io::empty());
                bytes.chunks(size).for_each(|part| check.check(part));
                assert_eq!(check.is_invalid(), invalid, "{bytes:?} by {size}");
            }
        }
    }
}
