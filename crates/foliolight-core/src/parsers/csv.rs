// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! CSV tables. Every cell stays text and nothing is evaluated.

use super::node::{Flow, io_error};
use crate::{Limits, ReadError, Reason};
use ::csv::{ByteRecord, Reader, ReaderBuilder};
use std::io::{Cursor, Read, Seek, SeekFrom};

const SNIFF_BYTES: u64 = 64 * 1024;
const STRIDE: u64 = 1000;
/// Title lines above a table.
const MAX_TITLES: usize = 20;
const MAX_TITLE: usize = 300;
const MAX_COLUMNS: usize = 1024;
const MAX_CELL_BYTES: usize = 1024 * 1024;
const MAX_HEADER_BYTES: usize = 32 * 1024;
const DELIMITERS: [u8; 4] = *b",;\t|";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf16,
    /// Not Unicode, so read as Windows-1252. The UI warns about this.
    Windows1252,
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// `None` works it out from the first 64 KB.
    pub delimiter: Option<u8>,
    /// 1-based row holding the column names, not counting blank lines.
    /// `None` skips title lines above the table, if there are any.
    pub header_row: Option<u64>,
    pub no_header: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub index: u64,
    pub offset: u64,
    pub line: u64,
    pub cells: Vec<String>,
    /// The row has more or fewer cells than the header.
    pub ragged: bool,
}

/// An open table: column names and row offsets, no cell content.
#[derive(Debug, Clone)]
pub struct Table {
    pub columns: Vec<String>,
    pub delimiter: u8,
    pub encoding: Encoding,
    pub rows: u64,
    pub ragged_rows: u64,
    /// Lines above the column names, such as a report's title.
    pub above: Vec<String>,
    checkpoints: Vec<::csv::Position>,
}

/// The bytes of the file as UTF-8. Other encodings are converted in memory.
pub enum Source<R> {
    File(R),
    Converted(Cursor<Vec<u8>>),
}

impl<R: Read> Read for Source<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::File(r) => r.read(out),
            Self::Converted(c) => c.read(out),
        }
    }
}

impl<R: Seek> Seek for Source<R> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        match self {
            Self::File(r) => r.seek(to),
            Self::Converted(c) => c.seek(to),
        }
    }
}

fn fail(reason: Reason, at: Option<&::csv::Position>, detail: &str) -> ReadError {
    ReadError {
        reason,
        offset: at.map_or(0, ::csv::Position::byte),
        line: at.map_or(0, ::csv::Position::line),
        detail: detail.to_owned(),
    }
}

fn csv_error(error: &::csv::Error) -> ReadError {
    match error.kind() {
        ::csv::ErrorKind::Io(e) => io_error(0, e),
        _ => fail(Reason::Syntax, error.position(), "this is not valid CSV"),
    }
}

fn reader<S: Read>(source: S, delimiter: u8) -> Reader<S> {
    ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(source)
}

fn blank(record: &ByteRecord) -> bool {
    record.iter().all(|c| c.iter().all(u8::is_ascii_whitespace))
}

/// Open a table in one pass. Returns `None` if `progress` cancels.
pub fn open<R: Read + Seek>(
    mut file: R,
    options: &Options,
    limits: &Limits,
    progress: &mut dyn FnMut(u64) -> Flow,
) -> Result<Option<(Table, Source<R>)>, ReadError> {
    let mut head = Vec::new();
    file.by_ref()
        .take(SNIFF_BYTES)
        .read_to_end(&mut head)
        .map_err(|e| io_error(0, &e))?;
    rewind(&mut file)?;
    let mut encoding = Encoding::Utf8;
    let mut source = if head.starts_with(&[0xFF, 0xFE]) || head.starts_with(&[0xFE, 0xFF]) {
        encoding = Encoding::Utf16;
        Source::Converted(convert(&mut file, limits, from_utf16)?)
    } else {
        Source::File(file)
    };
    loop {
        match index(&mut source, encoding, options, limits, progress)? {
            Pass::Done(table) => return Ok(Some((table, source))),
            Pass::Cancelled => return Ok(None),
            Pass::NotUtf8 => {
                rewind(&mut source)?;
                encoding = Encoding::Windows1252;
                source = Source::Converted(convert(&mut source, limits, from_windows_1252)?);
            }
        }
    }
}

enum Pass {
    Done(Table),
    Cancelled,
    NotUtf8,
}

fn index<S: Read + Seek>(
    source: &mut S,
    encoding: Encoding,
    options: &Options,
    limits: &Limits,
    progress: &mut dyn FnMut(u64) -> Flow,
) -> Result<Pass, ReadError> {
    let mut head = Vec::new();
    source
        .take(SNIFF_BYTES)
        .read_to_end(&mut head)
        .map_err(|e| io_error(0, &e))?;
    rewind(source)?;
    let delimiter = options.delimiter.unwrap_or_else(|| sniff_delimiter(&head));
    let mut reader = reader(source, delimiter);
    let mut record = ByteRecord::new();
    let mut columns: Option<Vec<String>> = None;
    let mut before_header = match options.header_row {
        Some(row) => row.max(1) - 1,
        None => title_lines(&head, delimiter),
    };
    let mut table = Table {
        columns: Vec::new(),
        delimiter,
        encoding,
        rows: 0,
        ragged_rows: 0,
        above: Vec::new(),
        checkpoints: Vec::new(),
    };
    let mut seen: u64 = 0;
    while reader
        .read_byte_record(&mut record)
        .map_err(|e| csv_error(&e))?
    {
        seen += 1;
        let at = record.position().cloned();
        let position = at.as_ref();
        if position.is_some_and(|p| p.byte() > limits.max_file_bytes) {
            return Err(fail(Reason::TooLarge, position, "the file is too large"));
        }
        if record.len() > MAX_COLUMNS {
            return Err(fail(
                Reason::TooLarge,
                position,
                "the table has too many columns",
            ));
        }
        if record.iter().any(|c| c.len() > MAX_CELL_BYTES) {
            return Err(fail(Reason::StringTooLong, position, "a cell is too long"));
        }
        if encoding == Encoding::Utf8 && record.iter().any(|c| std::str::from_utf8(c).is_err()) {
            return Ok(Pass::NotUtf8);
        }
        if seen.is_multiple_of(STRIDE)
            && progress(position.map_or(0, ::csv::Position::byte)) == Flow::Stop
        {
            return Ok(Pass::Cancelled);
        }
        if blank(&record) {
            continue;
        }
        let width = match &columns {
            Some(names) => names.len(),
            None if options.no_header => {
                let names: Vec<_> = (1..=record.len()).map(|i| format!("Column {i}")).collect();
                let width = names.len();
                columns = Some(names);
                width
            }
            None => {
                if before_header > 0 {
                    before_header -= 1;
                    let cells = record.iter().map(String::from_utf8_lossy);
                    let cells: Vec<_> = cells.filter(|c| !c.trim().is_empty()).collect();
                    let line: String = cells.join(" ").chars().take(MAX_TITLE).collect();
                    let line = line.trim_start_matches('\u{feff}').trim();
                    if table.above.len() < MAX_TITLES {
                        table.above.push(line.to_owned());
                    }
                    continue;
                }
                if record.iter().map(<[u8]>::len).sum::<usize>() > MAX_HEADER_BYTES {
                    return Err(fail(
                        Reason::NameTooLong,
                        position,
                        "the header is too long",
                    ));
                }
                let texts: Vec<_> = record.iter().map(String::from_utf8_lossy).collect();
                columns = Some(header_names(texts.iter().map(|t| &**t)));
                continue;
            }
        };
        if table.rows.is_multiple_of(STRIDE)
            && let Some(at) = at
        {
            table.checkpoints.push(at);
        }
        table.rows += 1;
        table.ragged_rows += u64::from(record.len() != width);
    }
    table.columns =
        columns.ok_or_else(|| fail(Reason::UnexpectedEnd, None, "the file is empty"))?;
    Ok(Pass::Done(table))
}

/// Empty names become `Column 3`. Repeated names get a number, so every
/// column can be addressed.
pub(crate) fn header_names<'a>(cells: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut used = std::collections::HashSet::new();
    for (i, cell) in cells.enumerate() {
        let text = cell.trim_start_matches('\u{feff}').trim();
        let base = if text.is_empty() {
            format!("Column {}", i + 1)
        } else {
            text.to_owned()
        };
        let mut name = base.clone();
        let mut n = 2;
        while !used.insert(name.clone()) {
            name = format!("{base} ({n})");
            n += 1;
        }
        names.push(name);
    }
    names
}

/// How many rows stand above the column names. A title fills one or two cells,
/// where the table below it is wider. When in doubt the first row is the names.
fn title_lines(head: &[u8], delimiter: u8) -> u64 {
    let rows = reader(head, delimiter).into_byte_records();
    let rows = rows.map_while(Result::ok).filter(|r| !blank(r));
    let mut rows: Vec<ByteRecord> = rows.take(MAX_TITLES + 10).collect();
    if head.len() as u64 >= SNIFF_BYTES {
        // The sample may end in the middle of a row.
        rows.pop();
    }
    let filled = |r: &ByteRecord| r.iter().filter(|c| !c.trim_ascii().is_empty()).count();
    let Some(first) = rows.iter().position(|r| filled(r) > 2) else {
        return 0;
    };
    let names = &rows[first];
    let has_number = names.iter().any(|c| {
        let text = std::str::from_utf8(c.trim_ascii()).unwrap_or_default();
        text.parse::<f64>().is_ok()
    });
    let alike = rows[first + 1..].iter().filter(|r| r.len() == names.len());
    if first > MAX_TITLES || has_number || alike.count() == 0 {
        return 0;
    }
    first as u64
}

/// The delimiter giving the most cells consistently over the first rows.
fn sniff_delimiter(head: &[u8]) -> u8 {
    let score = |delimiter: u8| {
        let widths: Vec<usize> = reader(head, delimiter)
            .into_byte_records()
            .take(20)
            .map_while(Result::ok)
            .map(|r| r.len())
            .collect();
        let widest = widths.iter().copied().max().unwrap_or(0);
        // The number of rows sharing the most common width of 2 or more.
        let agree = widths
            .iter()
            .filter(|w| **w > 1)
            .map(|w| widths.iter().filter(|x| *x == w).count())
            .max()
            .unwrap_or(0);
        (agree, widest)
    };
    let mut best = (DELIMITERS[0], score(DELIMITERS[0]));
    for delimiter in &DELIMITERS[1..] {
        let found = score(*delimiter);
        if found > best.1 {
            best = (*delimiter, found);
        }
    }
    best.0
}

impl Table {
    /// Read rows `first..first + count`. `source` is the one `open` returned.
    pub fn rows<S: Read + Seek>(
        &self,
        source: &mut S,
        first: u64,
        count: usize,
    ) -> Result<Vec<Row>, ReadError> {
        let mut rows = Vec::new();
        let Some(checkpoint) = self.checkpoints.get((first / STRIDE) as usize) else {
            return Ok(rows);
        };
        rewind(source)?;
        let mut reader = reader(source, self.delimiter);
        reader.seek(checkpoint.clone()).map_err(|e| csv_error(&e))?;
        let mut record = ByteRecord::new();
        let mut index = first / STRIDE * STRIDE;
        while rows.len() < count
            && reader
                .read_byte_record(&mut record)
                .map_err(|e| csv_error(&e))?
        {
            if blank(&record) {
                continue;
            }
            if index >= first {
                rows.push(Row {
                    index,
                    offset: record.position().map_or(0, ::csv::Position::byte),
                    line: record.position().map_or(0, ::csv::Position::line),
                    ragged: record.len() != self.columns.len(),
                    cells: record
                        .iter()
                        .map(|c| String::from_utf8_lossy(c).into_owned())
                        .collect(),
                });
            }
            index += 1;
        }
        Ok(rows)
    }

    /// Visit every row in one pass.
    pub fn each_row<S: Read + Seek>(
        &self,
        source: &mut S,
        each: &mut dyn FnMut(&Row) -> Flow,
    ) -> Result<(), ReadError> {
        const BATCH: usize = STRIDE as usize;
        for block in 0..self.checkpoints.len() as u64 {
            for row in self.rows(source, block * STRIDE, BATCH)? {
                if each(&row) == Flow::Stop {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

fn rewind<S: Seek>(source: &mut S) -> Result<(), ReadError> {
    source.rewind().map_err(|e| io_error(0, &e))
}

fn convert<S: Read>(
    source: &mut S,
    limits: &Limits,
    decode: fn(&[u8]) -> String,
) -> Result<Cursor<Vec<u8>>, ReadError> {
    let mut bytes = Vec::new();
    source
        .take(limits.max_file_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| io_error(0, &e))?;
    if bytes.len() as u64 > limits.max_file_bytes {
        return Err(fail(Reason::TooLarge, None, "the file is too large"));
    }
    Ok(Cursor::new(decode(&bytes).into_bytes()))
}

fn from_utf16(bytes: &[u8]) -> String {
    let big = bytes.starts_with(&[0xFE, 0xFF]);
    let units = bytes[2..].as_chunks::<2>().0.iter().map(|&pair| {
        if big {
            u16::from_be_bytes(pair)
        } else {
            u16::from_le_bytes(pair)
        }
    });
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

fn from_windows_1252(bytes: &[u8]) -> String {
    /// Characters for 0x80 to 0x9F. The rest match Latin-1.
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    bytes
        .iter()
        .map(|&b| match b {
            0x80..=0x9F => HIGH[(b - 0x80) as usize],
            _ => char::from(b),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(bytes: &[u8], options: &Options) -> (Table, Source<Cursor<Vec<u8>>>) {
        open(
            Cursor::new(bytes.to_vec()),
            options,
            &Limits::default(),
            &mut |_| Flow::Continue,
        )
        .unwrap()
        .unwrap()
    }

    #[test]
    fn quotes_commas_and_line_breaks() {
        let (table, mut source) = load(
            b"\xEF\xBB\xBFID,Note\r\n1,\"a, \"\"b\"\"\nc\"\r\n\r\n2,=SUM(A1:A9)\r\n",
            &Options::default(),
        );
        assert_eq!(table.columns, ["ID", "Note"]);
        assert_eq!((table.rows, table.ragged_rows), (2, 0));
        let rows = table.rows(&mut source, 0, 10).unwrap();
        assert_eq!(rows[0].cells, ["1", "a, \"b\"\nc"]);
        assert_eq!(rows[1].cells, ["2", "=SUM(A1:A9)"]);
    }

    #[test]
    fn delimiters_are_worked_out() {
        for d in [";", "\t", "|"] {
            let text = format!("a{d}b{d}c\n1,5{d}2{d}3\n4,5{d}5{d}6\n");
            let (table, _) = load(text.as_bytes(), &Options::default());
            assert_eq!(table.delimiter, d.as_bytes()[0]);
            assert_eq!(table.columns, ["a", "b", "c"]);
        }
    }

    #[test]
    fn header_choices() {
        let text = b"Report title\n\nID,ID,\n1,2,3,4\n5\n";
        let options = Options {
            header_row: Some(2),
            ..Options::default()
        };
        let (table, _) = load(text, &options);
        assert_eq!(table.columns, ["ID", "ID (2)", "Column 3"]);
        assert_eq!((table.rows, table.ragged_rows), (2, 2));
        let options = Options {
            no_header: true,
            ..Options::default()
        };
        let (table, _) = load(b"1,2\n3,4\n", &options);
        assert_eq!(table.columns, ["Column 1", "Column 2"]);
        assert_eq!(table.rows, 2);
    }

    #[test]
    fn title_lines_are_skipped_and_kept() {
        let load = |text: &str| load(text.as_bytes(), &Options::default()).0;
        let table = load("Report\nPeriod;October\n\nID;State;Note\n1;open;\n2;done;x\n");
        assert_eq!(table.columns, ["ID", "State", "Note"]);
        assert_eq!(table.rows, 2);
        assert_eq!(table.above, ["Report", "Period October"]);
        // A spreadsheet fills title rows up with empty cells.
        let table = load("Report,,\nID,State,Note\n1,open,\n");
        assert_eq!((table.columns[0].as_str(), table.rows), ("ID", 1));
        // These have no title. Nothing may be lost from them.
        for text in [
            "a,b\n1,2\n",
            "a\n1,2,3\n4,5,6\n",
            "a,b,c\n1,,\n2,3,4\n",
            "a,b,c\n",
            "a\nb\nc\n",
        ] {
            let table = load(text);
            assert!(table.above.is_empty(), "{text}");
            assert!(table.columns[0] == "a", "{text}");
        }
    }

    #[test]
    fn other_encodings() {
        let (table, mut source) = load(b"Name\nCaf\xE9 \x93x\x94\n", &Options::default());
        assert_eq!(table.encoding, Encoding::Windows1252);
        assert_eq!(
            table.rows(&mut source, 0, 1).unwrap()[0].cells,
            ["Café “x”"]
        );
        let mut wide = vec![0xFF, 0xFE];
        wide.extend("Náme,B\n1,2\n".encode_utf16().flat_map(u16::to_le_bytes));
        let (table, _) = load(&wide, &Options::default());
        assert_eq!(table.encoding, Encoding::Utf16);
        assert_eq!(table.columns, ["Náme", "B"]);
    }

    #[test]
    fn deep_pages_match_a_plain_read() {
        let mut text = String::from("n,t\n");
        for i in 0..5321 {
            text += &format!("{i},\"line\n{i}\"\n");
        }
        let (table, mut source) = load(text.as_bytes(), &Options::default());
        assert_eq!(table.rows, 5321);
        for first in [0, 999, 1000, 4567, 5320] {
            let rows = table.rows(&mut source, first, 3).unwrap();
            assert_eq!(rows[0].index, first);
            assert_eq!(rows[0].cells[0], first.to_string());
            assert_eq!(rows[0].line, 2 + first * 2);
        }
        assert!(table.rows(&mut source, 5321, 3).unwrap().is_empty());
        assert!(table.rows(&mut source, 99999, 3).unwrap().is_empty());
    }

    #[test]
    fn limits_and_cancel() {
        let wide = "x,".repeat(MAX_COLUMNS + 1);
        let limits = Limits::default();
        let result = open(
            Cursor::new(wide.into_bytes()),
            &Options::default(),
            &limits,
            &mut |_| Flow::Continue,
        );
        assert_eq!(result.err().unwrap().reason, Reason::TooLarge);
        let long = "a\n".repeat(3000);
        let result = open(
            Cursor::new(long.into_bytes()),
            &Options::default(),
            &limits,
            &mut |_| Flow::Stop,
        );
        assert!(result.unwrap().is_none());
    }
}
