// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! What must hold for any bytes at all. Each function is one fuzz target.
//! Besides never crashing, the parts of the core must agree with each other.

use foliolight_core::archive::Archive;
use foliolight_core::comments::Store;
use foliolight_core::document::{Document, Format, Node};
use foliolight_core::fpath::Path as FPath;
use foliolight_core::launch::{Link, classify, classify_link};
use foliolight_core::pack::{self, Trust};
use foliolight_core::parsers::node::{Flow, Kind};
use foliolight_core::parsers::root_scan::Budget;
use foliolight_core::paths::segments;
use foliolight_core::source::{Source, Stamp};
use foliolight_core::structure::Effort;
use foliolight_core::xsd::Xsd;
use foliolight_core::{Limits, dates, detect, oscal, view, yaml_write};
use std::collections::BTreeMap;
use std::io::Cursor;
use std::time::Duration;

/// Work done for one input, so that a large one is not a slow one.
const MOST_NODES: usize = 300;
const LONG: Duration = Duration::from_secs(60);

fn open(bytes: &[u8], format: Format) -> Option<Document> {
    let stamp = Stamp {
        size: bytes.len() as u64,
        modified: None,
    };
    let source = Source::from_bytes(bytes.to_vec());
    let go = &mut |_| Flow::Continue;
    Document::from_source(source, stamp, Some(format), &Limits::default(), go)
        .ok()
        .flatten()
        .filter(|d| d.format == format)
}

/// Up to `MOST_NODES` values with their addresses, or `None` for a damaged file.
fn walk(document: &Document) -> Option<Vec<(String, Node)>> {
    let root = document.root().ok()?;
    let start = match document.format {
        Format::Xml => format!("/{}", root.step),
        _ => String::new(),
    };
    let mut found = vec![(start, root)];
    let mut at = 0;
    while at < found.len() && found.len() < MOST_NODES {
        let (address, node) = found[at].clone();
        at += 1;
        if !matches!(node.kind, Kind::Object | Kind::Array | Kind::Element) {
            continue;
        }
        let page = document.children(node.at, 0, 50, LONG).ok()?;
        for child in page.undamaged().ok()?.items {
            found.push((format!("{address}/{}", child.step), child));
        }
    }
    Some(found)
}

fn document(bytes: &[u8], format: Format) -> Option<Document> {
    let document = open(bytes, format)?;
    // Everything here is asked for while the file is still being read.
    let early = walk(&document);
    let budget = Budget::default();
    if let Ok(fields) = document.root_fields(&budget) {
        let declared = document.declared_schema(&fields).ok().flatten();
        detect::recognize(&fields, declared.as_deref(), &[]);
    }
    let _ = oscal::identify(&document);
    let lines = document.line_count().unwrap_or(0);
    let shown = document.source_lines(1, 1000, 200).unwrap_or_default();
    assert_eq!(shown.len() as u64, lines.min(1000));

    let whole = document.build_index(&mut |_| Flow::Continue);
    if whole != Ok(true) {
        return None;
    }
    let late = walk(&document).expect("a file read to its end can be walked");
    let early = early.expect("a file without damage can be walked before it is read");
    assert_eq!(early.len(), late.len());
    for ((a, before), (b, after)) in early.iter().zip(&late) {
        assert_eq!(
            (a, &before.kind, before.start),
            (b, &after.kind, after.start)
        );
        assert_eq!(before.preview, after.preview);
    }
    for (address, node) in &late {
        // A name with / in it, or used twice, has no address of its own.
        let plain = address.matches('/').count() == depth_of(&late, address);
        if let Ok(Some(found)) = document.find(address) {
            assert!(!plain || found.step == node.step);
        }
        document
            .locate(node.start, node.at.line)
            .expect("any place");
    }
    let mut hits = 0;
    let _ = document.search(
        "a",
        &mut |_| {
            hits += 1;
            if hits < 100 {
                Flow::Continue
            } else {
                Flow::Stop
            }
        },
        &mut |_| Flow::Continue,
    );

    // A view made from the file is a view that can be used on it.
    let draft = view::infer(&document, "user/fuzz", "Fuzz").expect("a sound file");
    if !draft.view["sections"].as_array().is_none_or(Vec::is_empty) {
        let written = yaml_write::to_yaml_with(&draft.view, &draft.notes);
        let saved = pack::read_value("a.yaml", written.as_bytes()).expect("its own text");
        assert_eq!(saved, draft.view, "{written}");
        let (made, report) = view::parse(&saved);
        let made = made.unwrap_or_else(|| panic!("{:?}\n{written}", report.errors));
        let fits = made.fits(&document).expect("a sound file");
        assert!(
            draft.partial || fits.outcome == view::Outcome::Fits,
            "{fits:?}\n{written}"
        );
    }
    view::plain_table(&document, "plain").expect("a sound file");
    Some(document)
}

fn depth_of(all: &[(String, Node)], address: &str) -> usize {
    let above = |a: &&(String, Node)| address.starts_with(&format!("{}/", a.0));
    all.iter().filter(above).count()
}

/// JSON: accepted exactly when another reader accepts it, with the same values.
pub fn json(bytes: &[u8]) {
    let read = document(bytes, Format::Json);
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let Ok(text) = std::str::from_utf8(bytes) else {
        return;
    };
    let other = serde_json::from_str::<serde::de::IgnoredAny>(text);
    match (&read, other) {
        // It stops at a smaller depth, and it wants pairs of surrogates.
        (Some(_), Err(e)) => {
            let e = e.to_string();
            let known = e.contains("recursion") || e.contains("surrogate");
            assert!(known, "accepted, but: {e}");
        }
        (None, Ok(_)) => {
            let long_name = text.len() > Limits::default().max_name_bytes;
            let sniffed = open(bytes, Format::Json).is_none();
            assert!(long_name || sniffed, "refused");
        }
        (Some(document), Ok(_)) => {
            let Ok(same) = serde_json::from_str::<serde_json::Value>(text) else {
                return;
            };
            let root = document.root().expect("a root");
            if let Ok(Some(tree)) = document.tree(root.at) {
                assert_eq!(tree.to_json(), same);
            }
        }
        (None, Err(_)) => {}
    }
}

pub fn xml(bytes: &[u8]) {
    document(bytes, Format::Xml);
}

pub fn yaml(bytes: &[u8]) {
    document(bytes, Format::Yaml);
}

pub fn csv(bytes: &[u8]) {
    document(bytes, Format::Csv);
}

/// A path is written back the way it was read, and selects without trouble.
pub fn path(bytes: &[u8]) {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return;
    };
    let (path, sample) = text
        .split_once('\n')
        .unwrap_or((text, r#"{"a":[{"b":1}]}"#));
    if let Ok(read) = FPath::parse(path) {
        let again = FPath::parse(read.as_str()).expect("its own text");
        assert_eq!(read.steps(), again.steps());
        if let Some(document) = open(sample.as_bytes(), Format::Json) {
            let _ = document.records(&read, &mut |_| Flow::Continue);
            let tree = document.root().and_then(|r| document.tree(r.at));
            if let Ok(Some(tree)) = tree {
                read.select(&tree);
            }
        }
    }
}

/// A view file is read or refused with a reason, and never half read.
pub fn view(bytes: &[u8]) {
    for name in ["a.json", "a.yaml"] {
        if let Ok(value) = pack::read_value(name, bytes) {
            let (read, report) = view::parse(&value);
            assert_eq!(read.is_some(), report.errors.is_empty());
        }
    }
}

/// A pack: files after each other, with a line `== name` before each.
pub fn pack(bytes: &[u8]) {
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut name = String::from("pack.yaml");
    for line in bytes.split_inclusive(|b| *b == b'\n') {
        match line.strip_prefix(b"== ") {
            Some(rest) => name = String::from_utf8_lossy(rest).trim_end().to_owned(),
            None => files.entry(name.clone()).or_default().extend(line),
        }
    }
    let files = files.iter().map(|(n, b)| (n.clone(), &b[..])).collect();
    if let Err(mistakes) = pack::read(&files, Trust::Unsigned) {
        assert!(!mistakes.is_empty());
    }
}

/// An XML Schema, then `== doc` on a line of its own, then a document to
/// compare with it. Whatever either says, the comparison ends.
pub fn xsd(bytes: &[u8]) {
    const MARK: &[u8] = b"\n== doc\n";
    let Some(at) = bytes.windows(MARK.len()).position(|w| w == MARK) else {
        return;
    };
    let limits = Limits::default();
    let Some(schema) = Xsd::parse(&bytes[..at], &limits) else {
        return;
    };
    if let Some(document) = open(&bytes[at + MARK.len()..], Format::Xml) {
        let _ = schema.describes(&document);
        let _ = schema.check(&document, Effort::FULL);
    }
}

/// Comments that were read are the same after they are written.
pub fn comments(bytes: &[u8]) {
    if let Ok(read) = Store::read(bytes) {
        let text = read.to_yaml();
        let again = Store::read(text.as_bytes()).expect("what was written");
        assert_eq!(text, again.to_yaml());
    }
}

/// Whatever an archive says, only safe names come out, and only so much of each.
pub fn archive(bytes: &[u8]) {
    let Ok(mut archive) = Archive::read_from(Cursor::new(bytes)) else {
        return;
    };
    // The same bytes as a workbook give JSON that can be read, or a reason.
    if let Some(workbook) = open(bytes, Format::Json).filter(Document::is_workbook) {
        assert_eq!(workbook.build_index(&mut |_| Flow::Continue), Ok(true));
        walk(&workbook).expect("sound JSON");
    }
    let limits = Limits {
        max_file_bytes: 1024 * 1024,
        ..Limits::default()
    };
    let mut look = vec![String::new()];
    let mut seen = 0;
    while let Some(at) = look.pop() {
        for item in archive.list(&at) {
            segments(&item.path).expect("a safe name");
            seen += 1;
            if item.is_folder {
                look.push(item.path);
            } else if seen < 50
                && let Ok(content) = archive.read(&item.path, &limits)
            {
                assert!(content.len() as u64 <= limits.max_file_bytes);
            }
        }
    }
}

/// Short texts: links, file names and dates.
pub fn text(bytes: &[u8]) {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return;
    };
    classify(text, &[".pdf".into()]);
    if let Link::Local(path) = classify_link(text, "Example/SSP") {
        for name in path.split('/') {
            assert!(name != ".." && !name.contains(['\\', ':', '\0']), "{path}");
        }
        assert!(!path.starts_with('/'), "{path}");
    }
    if let Some(time) = dates::parse_iso(text) {
        // It is written to the second.
        let again = dates::parse_iso(&dates::to_iso(time)).expect("its own text");
        assert_eq!(again.div_euclid(1000), time.div_euclid(1000));
    }
}
