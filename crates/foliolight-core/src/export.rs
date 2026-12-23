// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Tables as CSV and XLSX files. Only text and numbers are ever written: no
//! formulas, links, pictures or macros.

use std::borrow::Cow;
use std::io::{self, BufWriter, Seek, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// Limits of a spreadsheet, from the published Excel specifications.
const MAX_ROWS: usize = 1_048_576;
const MAX_TEXT: usize = 32_767;
const CUT: &str = " [truncated]";
/// Longest file name suggested, with its ending.
const MAX_NAME: usize = 150;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Csv,
    Xlsx,
}

impl Kind {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Xlsx => "xlsx",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Empty,
    Text(String),
    /// A number as the file writes it.
    Number(String),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Written {
    pub rows: usize,
    /// Texts too long for a spreadsheet cell.
    pub shortened: usize,
}

/// Gives the next row, nothing at the end, or an error to stop.
pub type Next<'a> = &'a mut dyn FnMut() -> io::Result<Option<Vec<Value>>>;

/// The kind and content of a `data:` address. Prose that happens to start
/// with "Data:" is not one.
fn data_address(text: &str) -> Option<(&str, &str)> {
    let rest = text
        .get(..5)
        .filter(|s| s.eq_ignore_ascii_case("data:"))
        .and(text.get(5..))?;
    let (kind, data) = rest.split_once(',')?;
    // The kind is left out, is a type such as `text/plain`, or is only options.
    let typed = kind.is_empty() || kind.starts_with(';') || kind.contains('/');
    let plain = kind.len() <= 200 && !kind.contains(char::is_whitespace);
    (typed && plain).then_some((kind, data))
}

/// Encoded files inside a value would only fill a cell with noise.
fn without_encoded(text: &str) -> Cow<'_, str> {
    if let Some((kind, _)) = data_address(text) {
        let image = kind
            .get(..6)
            .is_some_and(|k| k.eq_ignore_ascii_case("image/"));
        return if image {
            "[image omitted]"
        } else {
            "[attachment omitted]"
        }
        .into();
    }
    let encoded =
        |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'\n' | b'\r');
    // A long word is not enough: encoded data mixes cases and digits.
    let bytes = text.as_bytes();
    let mixed = bytes.iter().any(u8::is_ascii_uppercase)
        && bytes.iter().any(u8::is_ascii_lowercase)
        && bytes.iter().any(u8::is_ascii_digit);
    if bytes.len() >= 100 && mixed && bytes.iter().all(|b| encoded(*b)) {
        let image = ["iVBORw0KGgo", "/9j/", "R0lGOD"]
            .iter()
            .any(|m| text.starts_with(m));
        return if image {
            "[image omitted]"
        } else {
            "[attachment omitted]"
        }
        .into();
    }
    text.into()
}

/// Text a spreadsheet would run as a formula gets a quote in front.
fn harmless(text: &str) -> Cow<'_, str> {
    match text.as_bytes().first() {
        Some(b'=' | b'+' | b'-' | b'@' | b'\t' | b'\r') => format!("'{text}").into(),
        _ => text.into(),
    }
}

fn is_number(text: &str) -> bool {
    let digits = text.bytes().filter(u8::is_ascii_digit).count();
    // Longer numbers would lose digits, so they stay text.
    digits <= 15
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || b"+-.eE".contains(&b))
        && text.parse::<f64>().is_ok_and(f64::is_finite)
}

pub fn csv(out: impl Write, headings: &[String], next: Next<'_>) -> io::Result<Written> {
    let mut out = BufWriter::new(out);
    // The mark tells Excel that this is UTF-8.
    out.write_all("\u{feff}".as_bytes())?;
    let mut csv = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(out);
    csv.write_record(headings.iter().map(|h| harmless(h).into_owned()))?;
    let mut written = Written::default();
    while let Some(row) = next()? {
        csv.write_record(row.iter().map(|value| match value {
            Value::Empty => String::new(),
            Value::Number(text) if is_number(text) => text.clone(),
            Value::Number(text) | Value::Text(text) => {
                harmless(&without_encoded(text)).into_owned()
            }
        }))?;
        written.rows += 1;
    }
    csv.flush()?;
    Ok(written)
}

/// Text for XML. Characters XML does not allow are left out, and the way
/// Excel writes those characters is kept from being read as one.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (i, c) in text.char_indices() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '_' if text[i..].starts_with("_x") => out.push_str("_x005F_"),
            '\t' | '\n' => out.push(c),
            '\u{fffe}' | '\u{ffff}' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

const ABOUT: &str = "About this export";

/// A name Excel accepts for a sheet.
fn sheet_name(name: &str, number: usize) -> String {
    let end = match number {
        0 | 1 => String::new(),
        n => format!(" ({n})"),
    };
    let plain: String = name
        .chars()
        .map(|c| {
            if "[]:*?/\\'".contains(c) || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect();
    let most = 31 - end.len();
    let mut cut = String::new();
    for c in plain.trim().chars() {
        // Excel counts in units of UTF-16.
        if cut.encode_utf16().count() + c.len_utf16() > most {
            break;
        }
        cut.push(c);
    }
    let cut = cut.trim();
    // Two sheets cannot share a name, and Excel keeps "History" for itself.
    let taken = [ABOUT, "History"]
        .iter()
        .any(|t| cut.eq_ignore_ascii_case(t));
    let cut = if cut.is_empty() || taken && end.is_empty() {
        "Records"
    } else {
        cut
    };
    format!("{cut}{end}")
}

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";
const TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";
const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

struct Book<W: Write + Seek> {
    zip: ZipWriter<W>,
    sheets: Vec<String>,
}

impl<W: Write + Seek> Book<W> {
    fn part(&mut self, name: &str) -> io::Result<()> {
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .large_file(true);
        Ok(self.zip.start_file(name, options)?)
    }

    fn start_sheet(&mut self, name: String, widths: &[usize]) -> io::Result<()> {
        self.sheets.push(name);
        self.part(&format!("xl/worksheets/sheet{}.xml", self.sheets.len()))?;
        write!(
            self.zip,
            "{HEAD}<worksheet xmlns=\"{MAIN}\"><sheetViews><sheetView workbookViewId=\"0\">\
             <pane ySplit=\"1\" topLeftCell=\"A2\" activePane=\"bottomLeft\" state=\"frozen\"/>\
             </sheetView></sheetViews><cols>"
        )?;
        for (i, width) in widths.iter().enumerate() {
            let at = i + 1;
            write!(
                self.zip,
                "<col min=\"{at}\" max=\"{at}\" width=\"{width}\" customWidth=\"1\"/>"
            )?;
        }
        write!(self.zip, "</cols><sheetData>")
    }

    fn row(&mut self, values: &[Value], bold: bool, written: &mut Written) -> io::Result<()> {
        let style = if bold { " s=\"1\"" } else { "" };
        let mut row = String::from("<row>");
        for value in values {
            match value {
                Value::Empty => row.push_str("<c/>"),
                Value::Number(text) if is_number(text) => {
                    row.push_str(&format!("<c><v>{text}</v></c>"));
                }
                Value::Text(text) | Value::Number(text) => {
                    let mut text = without_encoded(text);
                    if text.encode_utf16().count() > MAX_TEXT {
                        let mut kept = String::new();
                        let mut units = CUT.len();
                        for c in text.chars() {
                            units += c.len_utf16();
                            if units > MAX_TEXT {
                                break;
                            }
                            kept.push(c);
                        }
                        text = (kept + CUT).into();
                        written.shortened += 1;
                    }
                    row.push_str(&format!(
                        "<c t=\"inlineStr\"{style}><is><t xml:space=\"preserve\">{}</t></is></c>",
                        escaped(&text)
                    ));
                }
            }
        }
        row.push_str("</row>");
        self.zip.write_all(row.as_bytes())
    }

    fn end_sheet(&mut self) -> io::Result<()> {
        write!(self.zip, "</sheetData></worksheet>")
    }

    fn finish(mut self) -> io::Result<()> {
        let mut types = String::new();
        let mut sheets = String::new();
        let mut links = String::new();
        for (i, name) in self.sheets.iter().enumerate() {
            let n = i + 1;
            types.push_str(&format!(
                "<Override PartName=\"/xl/worksheets/sheet{n}.xml\" ContentType=\"{TYPE}.worksheet+xml\"/>"
            ));
            sheets.push_str(&format!(
                "<sheet name=\"{}\" sheetId=\"{n}\" r:id=\"rId{n}\"/>",
                escaped(name)
            ));
            links.push_str(&format!(
                "<Relationship Id=\"rId{n}\" Type=\"{OFFICE}/worksheet\" Target=\"worksheets/sheet{n}.xml\"/>"
            ));
        }
        let parts = [
            (
                "[Content_Types].xml",
                format!(
                    "<Types xmlns=\"{PACKAGE}/content-types\">\
                     <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
                     <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
                     <Override PartName=\"/xl/workbook.xml\" ContentType=\"{TYPE}.sheet.main+xml\"/>\
                     <Override PartName=\"/xl/styles.xml\" ContentType=\"{TYPE}.styles+xml\"/>{types}</Types>"
                ),
            ),
            (
                "_rels/.rels",
                format!(
                    "<Relationships xmlns=\"{PACKAGE}/relationships\"><Relationship Id=\"rId1\" \
                     Type=\"{OFFICE}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>"
                ),
            ),
            (
                "xl/workbook.xml",
                format!(
                    "<workbook xmlns=\"{MAIN}\" xmlns:r=\"{OFFICE}\"><sheets>{sheets}</sheets></workbook>"
                ),
            ),
            (
                "xl/_rels/workbook.xml.rels",
                format!(
                    "<Relationships xmlns=\"{PACKAGE}/relationships\">{links}<Relationship Id=\"styles\" \
                     Type=\"{OFFICE}/styles\" Target=\"styles.xml\"/></Relationships>"
                ),
            ),
            (
                "xl/styles.xml",
                format!(
                    "<styleSheet xmlns=\"{MAIN}\"><fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font>\
                     <font><b/><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts>\
                     <fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill>\
                     <fill><patternFill patternType=\"gray125\"/></fill></fills>\
                     <borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders>\
                     <cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\
                     <cellXfs count=\"2\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/>\
                     <xf numFmtId=\"0\" fontId=\"1\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyFont=\"1\"/></cellXfs></styleSheet>"
                ),
            ),
        ];
        for (name, content) in parts {
            self.part(name)?;
            write!(self.zip, "{HEAD}{content}")?;
        }
        self.zip.finish()?.flush()
    }
}

/// Write a workbook, one row at a time, with a last sheet about where the
/// rows came from.
pub fn xlsx(
    out: impl Write + Seek,
    name: &str,
    headings: &[String],
    next: Next<'_>,
    about: &dyn Fn(&Written) -> Vec<(String, String)>,
) -> io::Result<Written> {
    write_book(out, name, headings, next, about, MAX_ROWS)
}

fn write_book(
    out: impl Write + Seek,
    name: &str,
    headings: &[String],
    next: Next<'_>,
    about: &dyn Fn(&Written) -> Vec<(String, String)>,
    most: usize,
) -> io::Result<Written> {
    let mut book = Book {
        zip: ZipWriter::new(BufWriter::new(out)),
        sheets: Vec::new(),
    };
    let widths: Vec<usize> = headings
        .iter()
        .map(|h| (h.chars().count() + 4).clamp(14, 40))
        .collect();
    let names: Vec<Value> = headings.iter().cloned().map(Value::Text).collect();
    let mut written = Written::default();
    let mut on_sheet = most;
    while let Some(row) = next()? {
        if on_sheet == most {
            if !book.sheets.is_empty() {
                book.end_sheet()?;
            }
            book.start_sheet(sheet_name(name, book.sheets.len() + 1), &widths)?;
            book.row(&names, true, &mut written)?;
            on_sheet = 1;
        }
        book.row(&row, false, &mut written)?;
        written.rows += 1;
        on_sheet += 1;
    }
    if book.sheets.is_empty() {
        book.start_sheet(sheet_name(name, 1), &widths)?;
        book.row(&names, true, &mut written)?;
    }
    book.end_sheet()?;
    let title = ABOUT.to_owned();
    book.start_sheet(title.clone(), &[26, 90])?;
    let mut ignored = Written::default();
    book.row(&[Value::Text(title), Value::Empty], true, &mut ignored)?;
    for (label, text) in about(&written) {
        book.row(
            &[Value::Text(label), Value::Text(text)],
            false,
            &mut ignored,
        )?;
    }
    book.end_sheet()?;
    book.finish()?;
    Ok(written)
}

/// A file name every Windows computer accepts, made from its parts. The first
/// part is shortened in the middle when the whole would be too long.
pub fn file_name(parts: &[&str], kind: Kind) -> String {
    let clean = |text: &str| {
        let mut out = String::new();
        for c in text.chars() {
            let c = if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            };
            if !(matches!(c, ' ' | '_') && out.ends_with(c)) {
                out.push(c);
            }
        }
        out.trim_matches([' ', '.']).to_owned()
    };
    let mut parts: Vec<String> = parts
        .iter()
        .map(|p| clean(p))
        .filter(|p| !p.is_empty())
        .collect();
    let ending = format!(".{}", kind.extension());
    let length = |parts: &[String]| parts.join(" - ").chars().count() + ending.len();
    for i in 0..parts.len() {
        let over = length(&parts).saturating_sub(MAX_NAME);
        let chars: Vec<char> = parts[i].chars().collect();
        if over == 0 || chars.len() <= 23 {
            continue;
        }
        let keep = chars.len().saturating_sub(over + 3).max(20);
        let (start, end) = (keep.div_ceil(2), keep / 2);
        parts[i] = format!(
            "{}...{}",
            chars[..start].iter().collect::<String>(),
            chars[chars.len() - end..].iter().collect::<String>()
        );
    }
    let mut name = parts.join(" - ");
    let first = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_uppercase();
    let numbered = first.strip_prefix("COM").or(first.strip_prefix("LPT"));
    let device = matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || numbered.is_some_and(|n| n.chars().count() == 1 && n != "0");
    if device {
        name.insert(0, '_');
    }
    if name.trim_matches(['_', ' ', '.', '-']).is_empty() {
        name = "Foliolight export".into();
    }
    name + &ending
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read};

    fn rows(rows: Vec<Vec<Value>>) -> impl FnMut() -> io::Result<Option<Vec<Value>>> {
        let mut rows = rows.into_iter();
        move || Ok(rows.next())
    }

    fn text(text: &str) -> Value {
        Value::Text(text.into())
    }

    fn part(book: &[u8], name: &str) -> String {
        let mut zip = zip::ZipArchive::new(Cursor::new(book)).unwrap();
        let mut text = String::new();
        zip.by_name(name)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    }

    #[test]
    fn csv_is_quoted_and_harmless() {
        let given = vec![
            vec![
                text("=cmd|' /C calc'!A0"),
                text("a \"b\", c"),
                Value::Number("-5".into()),
            ],
            vec![text("\t=1+1"), text("two\nlines"), Value::Empty],
            vec![text("-1+1"), text("@SUM(A1)"), Value::Number("-1+1".into())],
        ];
        let mut out = Vec::new();
        let heads = ["=A".to_owned(), "B".into(), "C".into()];
        let written = csv(&mut out, &heads, &mut rows(given)).unwrap();
        assert_eq!(written.rows, 3);
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "\u{feff}'=A,B,C\r\n'=cmd|' /C calc'!A0,\"a \"\"b\"\", c\",-5\r\n\
             '\t=1+1,\"two\nlines\",\r\n'-1+1,'@SUM(A1),'-1+1\r\n"
        );
    }

    #[test]
    fn workbook_holds_text_and_numbers_only() {
        let given = vec![
            vec![
                text("=HYPERLINK(\"https://example.com\")"),
                Value::Number("12.5".into()),
            ],
            vec![
                text("</t></is><f>1+1</f>_x000D_\u{1}"),
                Value::Number("1<f/>".into()),
            ],
            vec![
                text("12345678901234567890"),
                Value::Number("12345678901234567890".into()),
            ],
        ];
        let mut out = Cursor::new(Vec::new());
        let heads = ["A & B".to_owned(), "C".into()];
        let about = |w: &Written| vec![("Rows".to_owned(), w.rows.to_string())];
        xlsx(&mut out, "Open: all?", &heads, &mut rows(given), &about).unwrap();
        let out = out.into_inner();
        let sheet = part(&out, "xl/worksheets/sheet1.xml");
        assert!(!sheet.contains("<f"), "{sheet}");
        assert!(sheet.contains("<v>12.5</v>") && sheet.contains("A &amp; B"));
        assert!(sheet.contains("_x005F_x000D_") && !sheet.contains('\u{1}'));
        assert!(!sheet.contains("<v>12345678901234567890"));
        assert!(part(&out, "xl/worksheets/sheet2.xml").contains(">3<"));
        assert!(part(&out, "xl/workbook.xml").contains("name=\"Open  all\""));
        for name in [
            "[Content_Types].xml",
            "xl/styles.xml",
            "xl/_rels/workbook.xml.rels",
            "_rels/.rels",
        ] {
            quick_xml::Reader::from_str(&part(&out, name))
                .read_event()
                .unwrap();
        }
    }

    #[test]
    fn rows_go_on_to_more_sheets() {
        let given = (0..7).map(|i| vec![Value::Number(i.to_string())]).collect();
        let mut out = Cursor::new(Vec::new());
        let heads = ["N".to_owned()];
        write_book(
            &mut out,
            "Records",
            &heads,
            &mut rows(given),
            &|_| Vec::new(),
            4,
        )
        .unwrap();
        let out = out.into_inner();
        let numbers = |n: usize| {
            part(&out, &format!("xl/worksheets/sheet{n}.xml"))
                .matches("<v>")
                .count()
        };
        assert_eq!([numbers(1), numbers(2), numbers(3)], [3, 3, 1]);
        assert!(part(&out, "xl/workbook.xml").contains("Records (3)"));
    }

    #[test]
    fn long_and_encoded_values() {
        let long = "ab ".repeat(20_000);
        let png = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAAECAIAAAAmkwkpAAAAEUlEQVR42mP4Oo8bjhiI4wAAr7IZ4fo+NnsAAAAASUVORK5CYII=";
        let other = "QUJD".repeat(40) + "x1";
        let link = format!("data:image/png;base64,{png}");
        let given = vec![vec![
            text(&long),
            text(png),
            text(&other),
            text(&link),
            text("https://example.com/a"),
        ]];
        let mut out = Cursor::new(Vec::new());
        let heads: Vec<String> = (0..5).map(|i| i.to_string()).collect();
        let written = xlsx(&mut out, "", &heads, &mut rows(given), &|_| Vec::new()).unwrap();
        assert_eq!(written.shortened, 1);
        let sheet = part(&out.into_inner(), "xl/worksheets/sheet1.xml");
        assert!(sheet.contains(CUT) && sheet.len() < 40_000);
        assert_eq!(sheet.matches("[image omitted]").count(), 2);
        assert_eq!(sheet.matches("[attachment omitted]").count(), 1);
        assert!(sheet.contains("https://example.com/a"));
    }

    #[test]
    fn data_addresses_are_left_out_but_prose_is_not() {
        for (given, kept) in [
            ("DATA:image/svg+xml,<svg/>", "[image omitted]"),
            ("Data:IMAGE/png;base64,AAAA", "[image omitted]"),
            ("data:text/html,<p>hi</p>", "[attachment omitted]"),
            ("data:,embedded%20secret", "[attachment omitted]"),
            (
                "Data: logs, metrics and traces",
                "Data: logs, metrics and traces",
            ),
            ("database, backups", "database, backups"),
            ("data:yes,no", "data:yes,no"),
            ("data:;base64,AAAA", "[attachment omitted]"),
        ] {
            assert_eq!(without_encoded(given), kept, "{given}");
        }
    }

    #[test]
    fn sheet_names_do_not_collide() {
        assert_eq!(sheet_name("about this export?", 1), "Records");
        assert_eq!(sheet_name("History", 1), "Records");
        assert_eq!(sheet_name("History", 2), "History (2)");
    }

    #[test]
    fn names_windows_accepts() {
        let cases = include_str!("../../../fixtures/malicious/export-hostile-names.json");
        let cases: serde_json::Value = serde_json::from_str(cases).unwrap();
        for case in cases["cases"].as_array().unwrap() {
            let source = case["source"].as_str().unwrap();
            for parts in [vec![source], vec![source, "SSP", "Open: records"]] {
                let name = file_name(&parts, Kind::Xlsx);
                assert!(name.chars().count() <= MAX_NAME, "{name}");
                assert!(
                    !name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*']),
                    "{name}"
                );
                assert!(!name.chars().any(char::is_control));
                assert!(name.ends_with(".xlsx") && !name.starts_with('.'));
                assert!(
                    !name.to_uppercase().starts_with("CON.")
                        && !name.to_uppercase().starts_with("AUX.")
                );
            }
        }
        assert_eq!(
            file_name(
                &["vuln-2026-10", "VulnReports", "Open", "IRV+LEV"],
                Kind::Csv
            ),
            "vuln-2026-10 - VulnReports - Open - IRV+LEV.csv"
        );
        assert_eq!(file_name(&["CON"], Kind::Csv), "_CON.csv");
        assert_eq!(file_name(&["com1.x"], Kind::Csv), "_com1.x.csv");
        assert_eq!(file_name(&["***"], Kind::Csv), "Foliolight export.csv");
        let long = file_name(&[&"a".repeat(300), "SSP", "Controls"], Kind::Csv);
        assert!(
            long.contains("...") && long.ends_with(" - SSP - Controls.csv"),
            "{long}"
        );
    }
}
