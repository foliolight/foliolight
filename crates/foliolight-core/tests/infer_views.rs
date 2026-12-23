// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! A drafted view must work for the file it was drafted from.

#![allow(clippy::unwrap_used)]

use foliolight_core::Limits;
use foliolight_core::dataset::Table;
use foliolight_core::document::{Document, Format, from_text};
use foliolight_core::fpath::Path as FPath;
use foliolight_core::parsers::node::Flow;
use foliolight_core::parsers::root_scan::Budget;
use foliolight_core::parsers::yaml;
use foliolight_core::view::{self, Draft, Facts, Outcome, View};
use foliolight_core::yaml_write::to_yaml_with;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Draft a view, and check what must be true of every draft.
fn draft(document: &Document) -> (Draft, View) {
    let draft = view::infer(document, "local/sample", "Sample").unwrap();
    let written = to_yaml_with(&draft.view, &draft.notes);
    let read = yaml::parse(written.as_bytes(), &Limits::default()).unwrap();
    assert_eq!(read.to_json(), draft.view, "{written}");
    let (view, report) = view::parse(&draft.view);
    assert_eq!(report, view::Report::default(), "{written}");
    let view = view.unwrap();

    let fits = view.fits(document).unwrap();
    assert_eq!(fits.outcome, Outcome::Fits, "{fits:?}\n{written}");
    assert!(fits.missing.is_empty(), "{fits:?}");

    let root = document.root_fields(&Budget::default()).unwrap();
    let declared = document.declared_schema(&root).unwrap();
    let facts = Facts {
        document,
        file_name: "sample",
        document_type: None,
        oscal: None,
        root: &root,
        declared: declared.as_deref(),
        structures: &[],
    };
    assert!(view.matches.fits(&facts).unwrap(), "{written}");
    (draft, view)
}

fn from(text: &str, format: Format) -> (Draft, View, Document) {
    let document = from_text(text, format, &Limits::default()).unwrap();
    let (draft, view) = draft(&document);
    (draft, view, document)
}

fn names(list: &Value, name: &str) -> Vec<String> {
    let items = list.as_array().unwrap().iter();
    items
        .map(|i| i[name].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn table(view: &View, document: &Document, dataset: &str) -> Table {
    let definition = &view.dataset(dataset).unwrap().definition;
    let rows = Table::build(document, definition, 0, &mut |_| Flow::Continue);
    rows.unwrap().unwrap()
}

const SCAN: &str = r#"{
  "title": "Weekly scan",
  "scanner": {"name": "Example", "version": "2.1", "home": "https://scanner.example/"},
  "tags": ["weekly", "full"],
  "findings": [
    {"note": "x", "id": "F-1", "severity": "high", "open": true, "score": 7.5, "found": "2026-01-02",
     "host": {"name": "web-1", "id": "h1"}, "ports": [80, 443], "events": [{"at": "2026-01-02"}]},
    {"id": "F-2", "severity": "low", "open": false, "score": 2, "found": "2026-02-02",
     "host": {"name": "web-2", "id": "h1"}, "ports": [22], "events": []},
    {"id": "F-3", "severity": "high", "open": true, "score": 7, "found": "2026-02-03",
     "host": {"name": "web-3", "id": "h2"}, "ports": [], "events": []},
    {"id": "F-4", "severity": "low", "open": true, "score": 1, "found": "2026-02-04",
     "host": {"name": "web-4", "id": "h2"}, "ports": [22], "events": []}
  ]
}"#;

#[test]
fn a_json_file_with_one_list() {
    let (draft, view, document) = from(SCAN, Format::Json);
    let made = &draft.view;
    assert!(!draft.partial);
    assert_eq!(made["display"]["title"], "/title");
    let labels = names(&made["sections"], "label");
    assert_eq!(labels, ["About this file", "Scanner", "Findings"]);
    let scanner = &made["sections"][1]["fields"];
    assert_eq!(scanner[2]["format"], "url");
    assert_eq!(made["sections"][0]["fields"][1]["format"], "list");

    let findings = &made["datasets"][0];
    assert_eq!(findings["source"], "/findings/*");
    assert_eq!(findings["key"], "id");
    let fields = &findings["fields"];
    assert_eq!(fields["severity"].get("type"), None);
    assert_eq!(fields["open"]["type"], "boolean");
    assert_eq!(fields["score"]["type"], "number");
    assert_eq!(fields["found"]["type"], "date");
    assert_eq!(fields["ports"]["type"], "distinct");
    assert_eq!(fields["events"]["type"], "count");
    let columns = names(&made["sections"][2]["columns"], "field");
    assert_eq!(columns.len(), 8);
    assert_eq!(columns[..3], ["id", "severity", "open"]);
    // Only one record in four has a note, so it is in the details.
    assert!(!columns.contains(&"note".to_owned()));
    assert!(names(&made["sections"][2]["detail"]["fields"], "path").contains(&"note".to_owned()));
    let filters = names(&made["sections"][2]["filters"], "field");
    assert_eq!(filters, ["severity", "open", "id-2"]);
    let rules = &made["match"]["all"];
    assert_eq!(names(rules, "rootKey"), ["scanner", "tags", "findings"]);
    assert_eq!(
        made["fit"]["required"],
        json!([{"path": "/findings", "kind": "array"}])
    );

    let rows = table(&view, &document, "findings");
    assert_eq!(rows.len(), 4);
    assert_eq!(rows.cell(0, "ports").unwrap().text(), "80, 443");
    assert_eq!(rows.cell(0, "events").unwrap().text(), "1");
}

#[test]
fn a_list_at_the_top_and_names_that_need_quotes() {
    let text = "- {asset name: a, \"x/y\": 1}\n- {asset name: b, \"x/y\": 2}\n";
    let (draft, view, document) = from(text, Format::Yaml);
    assert_eq!(draft.view["datasets"][0]["source"], "/*");
    let rows = table(&view, &document, "items");
    assert_eq!(rows.cell(1, "asset-name").unwrap().text(), "b");
    assert_eq!(rows.cell(1, "x-y").unwrap().text(), "2");
}

#[test]
fn an_xml_file_with_repeated_elements() {
    let text = r#"<report xmlns="urn:example" version="3">
      <summary>All <b>good</b></summary>
      <hosts><host id="a"><name>web</name><port>80</port><port>443</port></host>
      <host id="b"><name>db</name><port>5432</port></host></hosts></report>"#;
    let (draft, view, document) = from(text, Format::Xml);
    let about = names(&draft.view["sections"][0]["fields"], "path");
    assert_eq!(about, ["@version", "summary"]);
    let hosts = &draft.view["datasets"][0];
    assert_eq!(hosts["source"], "/report/hosts/host");
    assert_eq!(hosts["key"], "id");
    let rows = table(&view, &document, "host");
    assert_eq!(rows.cell(0, "id").unwrap().text(), "a");
    assert_eq!(rows.cell(0, "port").unwrap().text(), "80, 443");
}

#[test]
fn a_csv_file_and_its_dates() {
    let text = "Plugin ID,Found,Seen,Fixed,Code\n1,10/31/2026,01/02/2026,Yes,007\n\
                2,01/02/2026,03/04/2026,No,010\n";
    let (draft, view, document) = from(text, Format::Csv);
    let fields = &draft.view["datasets"][0]["fields"];
    assert_eq!(fields["found"]["formats"], json!(["MM/DD/YYYY"]));
    // Nothing says whether 01/02 is January or February.
    assert_eq!(fields["seen"].get("type"), None);
    assert_eq!(fields["fixed"]["type"], "boolean");
    assert_eq!(fields["code"].get("type"), None);
    let rows = table(&view, &document, "rows");
    assert_eq!(rows.cell(1, "fixed").unwrap().text(), "false");
    assert_eq!(rows.cell(0, "code").unwrap().text(), "007");
}

#[test]
fn files_with_little_in_them() {
    for (text, format) in [
        ("{}", Format::Json),
        ("[]", Format::Json),
        ("[1, 2]", Format::Json),
        (r#"{"a": {}, "b": [], "c": null}"#, Format::Json),
        (r#"{"a": [1, {"b": 2}], "c": [[1]]}"#, Format::Json),
        (
            r#"{"": 1, "a\"b": {"\\": 2}, "*": [{"..": 1}]}"#,
            Format::Json,
        ),
        ("<a/>", Format::Xml),
        ("<a>text</a>", Format::Xml),
        (
            "<n:a xmlns:n='urn:x'><n:b n:c='1'/><n:b/></n:a>",
            Format::Xml,
        ),
        ("a,b\n", Format::Csv),
    ] {
        let document = from_text(text, format, &Limits::default()).unwrap();
        let made = view::infer(&document, "local/sample", "Sample").unwrap();
        let (view, report) = view::parse(&made.view);
        assert_eq!(report.errors, [], "{text}: {}", made.view);
        assert!(view.is_some(), "{text}");
    }
}

fn files(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let kind = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        if path.is_dir() {
            files(&path, found);
        } else if matches!(kind, "json" | "yaml" | "yml" | "xml" | "csv") {
            found.push(path);
        }
    }
}

#[test]
fn every_made_up_file_gets_a_view_that_fits_it() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut found = Vec::new();
    files(&fixtures.join("library"), &mut found);
    files(&fixtures.join("formats"), &mut found);
    let mut drafted = 0;
    for path in &found {
        let go = &mut |_| Flow::Continue;
        // Some of the files are broken on purpose.
        let Ok(Some(document)) = Document::open(path, &Limits::default(), go) else {
            continue;
        };
        if document.build_index(go).is_err() || document.root().is_err() {
            continue;
        }
        println!("{}", path.display());
        draft(&document);
        drafted += 1;
    }
    assert!(drafted > 50, "{drafted} of {}", found.len());
}

#[test]
fn new_fields_are_added_to_a_view() {
    let old = r#"{"findings": [{"id": "1", "state": "open"}, {"id": "2", "state": "done"}]}"#;
    let new = r#"{"findings": [{"id": "1", "state": "open", "owner": {"name": "A"}, "due": "2026-01-02"},
        {"id": "2", "state": "done", "owner": {"name": "B"}, "due": "2026-01-03"}]}"#;
    let (mut draft, view, _) = from(old, Format::Json);
    let document = from_text(new, Format::Json, &Limits::default()).unwrap();
    let fits = view.fits(&document).unwrap();
    assert_eq!(fits.new, ["due", "owner"]);
    let before = draft.view.clone();
    let added = view::add_new(&document, &mut draft.view, &fits.new).unwrap();
    assert_eq!(added, 2);
    let (view, report) = view::parse(&draft.view);
    assert_eq!(report, view::Report::default());
    let view = view.unwrap();
    assert_eq!(view.fits(&document).unwrap().new, [""; 0]);
    assert_eq!(draft.view["datasets"][0]["fields"]["due"]["type"], "date");
    let rows = table(&view, &document, "findings");
    assert_eq!(rows.cell(1, "name").unwrap().text(), "B");
    let mut same = before.clone();
    assert_eq!(view::add_new(&document, &mut same, &[]).unwrap(), 0);
    assert_eq!(same, before);
}

#[test]
fn adding_twice_adds_once() {
    let old = r#"{"findings": [{"id": "1"}, {"id": "2"}]}"#;
    let new = r#"{"findings": [{"id": "1", "due": "x"}, {"id": "2", "due": "y"}]}"#;
    let (draft, ..) = from(old, Format::Json);
    let document = from_text(new, Format::Json, &Limits::default()).unwrap();
    let mut value = draft.view;
    let names = ["due".to_owned()];
    assert_eq!(view::add_new(&document, &mut value, &names).unwrap(), 1);
    let once = value.clone();
    assert_eq!(view::add_new(&document, &mut value, &names).unwrap(), 0);
    assert_eq!(value, once);
}

#[test]
fn names_with_an_at_sign_are_no_attributes_in_json() {
    let text = r#"{"items": [{"@tags": ["a", "b"], "id": 1}, {"@tags": ["c"], "id": 2}]}"#;
    let (draft, view, document) = from(text, Format::Json);
    let fields = &draft.view["datasets"][0]["fields"];
    assert_eq!(fields["tags"]["path"], r#""@tags"/*"#, "{fields:#}");
    assert_eq!(table(&view, &document, "items").len(), 2);
}

#[test]
fn marked_up_text_with_attributes_is_kept() {
    let text = r#"<report><note lang="en"><b>Read</b></note>
        <host id="a"><about lang="en"><b>Web</b></about></host>
        <host id="b"><about lang="en"><b>Mail</b></about></host></report>"#;
    let (draft, ..) = from(text, Format::Xml);
    let fields = &draft.view["sections"][0]["fields"];
    assert_eq!(names(fields, "path"), ["note", "note/@lang"]);
    let fields = draft.view["datasets"][0]["fields"].as_object().unwrap();
    let paths: Vec<&str> = fields.values().filter_map(|f| f["path"].as_str()).collect();
    assert_eq!(paths, ["@id", "about", "about/@lang"]);
}

/// The time grows with the size and not with its square.
#[test]
fn records_with_very_many_names_are_quick() {
    let many: String = (0..20_000).map(|i| format!("<f{i}>1</f{i}>")).collect();
    let text = format!("<r><h>{many}</h><h>{many}</h></r>");
    let started = std::time::Instant::now();
    let (draft, ..) = from(&text, Format::Xml);
    assert!(draft.partial);
    let took = started.elapsed();
    assert!(took.as_secs() < 5, "{took:?}");
}

/// Files that fuzzing found. Every one must still get a view that works.
#[test]
fn odd_files_get_a_view_that_can_be_read() {
    let odd = [
        ("<check month=\"2025-09\" s[atus=\"ok\"/>\n", Format::Xml),
        (
            "<a><b s[x=\"1\" y=\"2\"/><b y=\"3\"/><c s]x=\"1\">t</c></a>",
            Format::Xml,
        ),
        (
            r#"{"Open items": [{"id": "a"}], "b|c": {"d e": 1}}"#,
            Format::Json,
        ),
        (r#"{"a": "text", "a": [{"b": 1}, {"b": 2}]}"#, Format::Json),
        (
            r#"{"l": [{"g": {"b": 1}, "g": {"c": 2}}], "o": {"p": 1}, "o": {"q": {"r": 1}}}"#,
            Format::Json,
        ),
        ("ID\nA-1,more,still more\nA-2\n", Format::Csv),
        ("ID,Never used,Notes\n1,,x\n2\n", Format::Csv),
    ];
    for (text, format) in odd {
        from(text, format);
    }
    // Names too long for a path are left to the outline.
    let long = "n".repeat(1000);
    for (text, format) in [
        (format!(r#"{{"a": 1, "{long}": "x"}}"#), Format::Json),
        (
            format!(r#"{{"a": [{{"b": 1, "{long}": 2}}], "{long}": [{{"c": 1}}]}}"#),
            Format::Json,
        ),
        (
            format!("<r {long}=\"1\" a=\"2\"><{long}/><b/></r>"),
            Format::Xml,
        ),
        (format!("ID,{long}\n1,2\n"), Format::Csv),
    ] {
        let document = from_text(&text, format, &Limits::default()).unwrap();
        let made = view::infer(&document, "local/sample", "Sample").unwrap();
        let (_, report) = view::parse(&made.view);
        assert_eq!(report, view::Report::default(), "{:#}", made.view);
        // Rules to recognize a file may use such a name; what is shown may not.
        for part in ["datasets", "sections", "fit"] {
            assert!(!made.view[part].to_string().contains(&long), "{part}");
        }
    }
}

#[test]
fn a_path_through_a_plain_value_finds_nothing() {
    let limits = Limits::default();
    for (text, format) in [
        (r#"{"a": "text"}"#, Format::Json),
        ("a: text", Format::Yaml),
        ("<a>text</a>", Format::Xml),
    ] {
        let document = from_text(text, format, &limits).unwrap();
        for path in ["/a/b", "/a/b/*", "/a/b/c/d"] {
            let path = FPath::parse(path).unwrap();
            let read = document.records(&path, &mut |_| panic!("{text} has no {path:?}"));
            assert_eq!(read, Ok(true));
        }
    }
}
