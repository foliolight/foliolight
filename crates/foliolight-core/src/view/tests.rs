// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::dataset::{FieldType, Table};
use crate::document::from_text;
use crate::oscal::identify;
use crate::parsers::node::Flow;
use crate::parsers::root_scan::Budget;
use crate::parsers::yaml;
use crate::{Limits, dates::parse_iso};
use serde_json::{Value, json};

const REPORT: &str = r#"
apiVersion: foliolight/view-schema/v1
kind: ViewSchema
metadata: { id: example/report, name: Report, version: 1.2.0 }
match:
  formats: [json]
  all: [ { rootKey: findings } ]
display:
  title: /title
  summary: [ { path: /period, label: Period } ]
datasets:
  - id: found
    source: /findings/*
    key: id
    fields:
      state: { path: state, label: State }
      due: { path: dueDate, type: date }
      open: { path: open, type: boolean }
    derived:
      late:
        rules:
          - when: { all: [ { field: due, before: today }, { field: open, equals: true } ] }
            value: Late
        otherwise: On time
pages:
  - id: overview
    label: Overview
    sections:
      - id: board
        layout: dashboard
        dataset: found
        widgets:
          - { type: tile, label: All, measure: count }
          - { type: bar, label: By state, groupBy: state, order: [open] }
          - { type: matrix, label: Both, rows: state, columns: late }
          - { type: timeline, label: Due, dateField: due }
  - id: all
    sections:
      - id: rows
        layout: table
        dataset: found
        filter: { field: open, equals: true }
        columns:
          - { field: state }
          - { path: ownerName }
        defaultSort: { column: Owner name, direction: desc }
        groupBy: { path: id, format: control-family, label: Family }
        detail: { fields: [ { path: notes, format: markdown } ] }
"#;

fn value(text: &str) -> Value {
    let tree = yaml::parse(text.as_bytes(), &Limits::default()).unwrap();
    tree.to_json()
}

fn good(value: &Value) -> View {
    let (view, report) = parse(value);
    assert_eq!(report, Report::default());
    view.unwrap()
}

fn errors(change: impl FnOnce(&mut Value)) -> Vec<String> {
    let mut value = value(REPORT);
    change(&mut value);
    let (view, report) = parse(&value);
    assert!(view.is_none());
    let line = |m: &crate::condition::Mistake| format!("{}: {}", m.at, m.message);
    report.errors.iter().map(line).collect()
}

#[test]
fn a_whole_view() {
    let view = good(&value(REPORT));
    assert_eq!(view.pages[1].label, "All");
    let found = view.dataset("found").unwrap();
    assert_eq!(found.label("due"), "Due");
    let Body::Table(table) = &view.sections()[1].body else {
        panic!("not a table");
    };
    assert_eq!(table.columns[0].label, "State");
    assert_eq!(table.columns[1].label, "Owner name");
    let owner = table.columns[1].field.clone();
    assert_eq!(table.sort, Some((owner, true)));
    let family = table.group_by.as_ref().unwrap();
    assert_eq!(found.label(family), "Family");
    // Needed fields are worked out from what the view uses.
    assert_eq!(view.fit.required[0].path.as_str(), "/findings");
    assert_eq!(view.fit.required[0].list, Some(true));
    let expected: Vec<_> = view.fit.expected.iter().map(|n| n.path.as_str()).collect();
    assert!(expected.contains(&"/findings/*/dueDate"), "{expected:?}");

    let text = r#"{"findings": [
        {"id": "AC-2.1", "state": "open", "open": true, "dueDate": "2026-01-01"},
        {"id": "AU-1", "state": "done", "open": false}]}"#;
    let document = from_text(text, Format::Json, &Limits::default()).unwrap();
    let today = parse_iso("2026-06-01").unwrap();
    let rows = Table::build(&document, &found.definition, today, &mut |_| Flow::Continue);
    let rows = rows.unwrap().unwrap();
    assert_eq!(rows.cell(0, family).unwrap().text(), "AC");
    assert_eq!(rows.cell(0, "late").unwrap().text(), "Late");
    assert_eq!(rows.cell(1, "late").unwrap().text(), "On time");
}

#[test]
fn the_window_gets_layout_and_no_rules() {
    let shown = serde_json::to_value(good(&value(REPORT))).unwrap();
    let board = &shown["pages"][0]["sections"][0];
    assert_eq!(board["layout"], "dashboard");
    assert_eq!(board["widgets"][0]["type"], "tile");
    let rows = &shown["pages"][1]["sections"][0];
    assert_eq!(rows["layout"], "table");
    assert_eq!(rows["filter"], json!({"field": "open", "equals": "true"}));
    assert_eq!(shown.get("matches"), None);
}

#[test]
fn every_mistake_is_reported_with_its_place() {
    let found = errors(|v| {
        v["metadata"]["id"] = json!("No Slash");
        v["datasets"][0]["fields"]["due"]["type"] = json!("moment");
        v["pages"][0]["sections"][0]["widgets"][1]["groupBy"] = json!("nothing");
        v["pages"][1]["sections"][0]["columns"][1]["path"] = json!("a//b");
    });
    let places: Vec<_> = found
        .iter()
        .map(|e| e.split(": ").next().unwrap())
        .collect();
    for wanted in [
        "/metadata/id",
        "/datasets/0/fields/due/type",
        "/pages/0/sections/0/widgets/1/groupBy",
        "/pages/1/sections/0/columns/1/path",
    ] {
        assert!(places.contains(&wanted), "{wanted} in {found:?}");
    }
}

#[test]
fn names_must_exist_and_be_used_once() {
    let twice = errors(|v| v["pages"][1]["sections"][0]["id"] = json!("board"));
    assert_eq!(
        twice,
        ["/pages/1/sections/0/id: Another section already has this id."]
    );
    let lost = errors(|v| v["pages"][1]["sections"][0]["dataset"] = json!("other"));
    assert_eq!(lost.len(), 1);
    let filter = errors(|v| v["pages"][1]["sections"][0]["filter"]["field"] = json!("x"));
    assert_eq!(
        filter,
        ["/pages/1/sections/0/filter: There is no field called \"x\"."]
    );
    // A chart over time needs a field that holds dates.
    let time = errors(|v| {
        v["pages"][0]["sections"][0]["widgets"][3]["dateField"] = json!("state");
    });
    assert_eq!(time.len(), 1, "{time:?}");
}

#[test]
fn unknown_names_are_a_warning() {
    let mut value = value(REPORT);
    value["pages"][0]["shiny"] = json!(1);
    value["x-tool"] = json!("mine");
    let (view, report) = parse(&value);
    assert!(view.is_some());
    assert_eq!(report.warnings.len(), 1);
    assert_eq!(report.warnings[0].at, "/pages/0/shiny");
}

#[test]
fn one_view_builds_on_another() {
    let base = value(REPORT);
    let over = value(
        r#"
apiVersion: foliolight/view-schema/v1
kind: ViewSchema
metadata: { id: example/report-csv, version: 1.0.0 }
extends: example/report@^1
match: { formats: [csv], all: [ { csvHeaders: { includes: [ID, Status] } } ] }
datasets:
  - id: found
    source: /rows/*
    key: { column: ID }
    fields:
      state: { column: Status }
      due: { column: Due, type: date, formats: [MM/DD/YYYY] }
      open: { column: Open, type: boolean, "true": [Y], "false": [N] }
    derived:
      late: { rules: [], otherwise: Not worked out }
sections:
  - { id: board, remove: true }
  - { id: extra, layout: list, source: /rows, before: rows }
"#,
    );
    let from = base_of(&over).unwrap().unwrap();
    assert_eq!(from.id, "example/report");
    assert!(from.version.matches(&"1.2.0".parse().unwrap()));
    assert!(!from.version.matches(&"2.0.0".parse().unwrap()));
    let view = good(&extend(&base, &over).unwrap());
    let ids: Vec<_> = view.sections().iter().map(|s| s.id.clone()).collect();
    assert_eq!(ids, ["extra", "rows"]);
    assert_eq!(view.id, "example/report-csv");
    // The base's own paths do not count against a file in another format.
    assert_eq!(view.fit.required[0].path.as_str(), "/rows");

    let text = "ID,Status,Due,Open\nAC-2,open,01/02/2026,Y\n";
    let document = from_text(text, Format::Csv, &Limits::default()).unwrap();
    let definition = &view.dataset("found").unwrap().definition;
    let rows = Table::build(&document, definition, 0, &mut |_| Flow::Continue);
    let rows = rows.unwrap().unwrap();
    assert_eq!(rows.cell(0, "open").unwrap().text(), "true");
    assert!(definition.fields.iter().any(|f| f.kind == FieldType::Date));

    // No chains, and a missing base is an error rather than an empty view.
    assert!(extend(&over, &over).is_err());
    assert!(parse(&over).0.is_none());
    let mut lost = over.clone();
    lost["sections"][0] = json!({"id": "nowhere", "remove": true});
    assert_eq!(extend(&base, &lost).unwrap_err().at, "/sections/0");
}

#[test]
fn links_to_other_files() {
    let mut view = value(REPORT);
    view["sections"] = json!([{
        "id": "one", "layout": "cards", "source": "/rows/*",
        "fields": [{"path": "control"}, {"path": "note"}],
    }]);
    view.as_object_mut().unwrap().remove("pages");
    view["links"] = json!({"remoteUrls": "copy-only", "crossDocument": [
        {"id": "a", "field": "control", "target": {"documentType": "SSP", "idKind": "oscal-control-id"}},
        {"id": "b", "field": "nowhere", "target": {"documentType": "SSP", "idKind": "oscal-uuid"}},
    ]});
    let (made, report) = parse(&view);
    assert_eq!(report.errors, []);
    let warned: Vec<_> = report.warnings.iter().map(|w| w.at.as_str()).collect();
    assert_eq!(warned, ["/links/crossDocument/1/field"]);
    let shown = json!(made.unwrap().pages[0].sections[0]);
    assert_eq!(shown["fields"][0]["link"]["label"], "Open in SSP");
    assert_eq!(shown["fields"][0]["link"]["idKind"], "oscal-control-id");
    assert!(shown["fields"][1].get("link").is_none());

    // A table that names no details shows its columns there.
    let mut table = value(REPORT);
    let column = table["pages"][0]["sections"].as_array().unwrap().len();
    table["pages"][0]["sections"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id": "bare", "label": "Bare", "layout": "table", "source": "/more/*",
            "columns": [{"path": "control"}, {"path": "note"}],
        }));
    table["links"] = json!({"crossDocument": [
        {"id": "a", "field": "control", "target": {"documentType": "SSP", "idKind": "oscal-control-id"}},
    ]});
    let (made, report) = parse(&table);
    assert_eq!((report.errors, report.warnings), (vec![], vec![]));
    let shown = json!(made.unwrap().pages[0].sections[column]);
    assert_eq!(shown["columns"][0]["link"]["documentType"], "SSP");
    assert!(shown["columns"][1].get("link").is_none());
    let link = table["links"]["crossDocument"][0].clone();
    table["links"]["crossDocument"]
        .as_array_mut()
        .unwrap()
        .push(link);
    let twice = parse(&table).1.errors;
    assert_eq!(twice[0].at, "/links/crossDocument/1/id");

    view["links"]["crossDocument"][0]["target"]["version"] = json!("newest");
    view["links"]["crossDocument"][1] = json!({"id": "b", "field": "note"});
    let at: Vec<_> = parse(&view).1.errors.into_iter().map(|e| e.at).collect();
    assert_eq!(
        at,
        [
            "/links/crossDocument/0/target/version",
            "/links/crossDocument/1/target"
        ]
    );
}

fn fits(rules: Value, text: &str, format: Format) -> bool {
    let mut view = value(REPORT);
    view["match"] = rules;
    let view = good(&view);
    let document = from_text(text, format, &Limits::default()).unwrap();
    let root = document.root_fields(&Budget::default()).unwrap();
    let declared = document.declared_schema(&root).unwrap();
    let oscal = identify(&document).unwrap();
    let facts = Facts {
        document: &document,
        file_name: "Plan-2026.JSON",
        document_type: Some("SSP"),
        oscal: oscal.as_ref(),
        root: &root,
        declared: declared.as_deref(),
        structures: &["thing".to_owned()],
    };
    view.matches.fits(&facts).unwrap()
}

#[test]
fn match_rules() {
    let json = r#"{"$schema": "https://example.org/thing-2.json", "a": [{"b": "x"}, {"b": 7}]}"#;
    let one = |rule: Value| fits(json!({ "all": [rule] }), json, Format::Json);
    for (rule, wanted) in [
        (json!({"structure": "thing"}), true),
        (json!({"structure": "other"}), false),
        (json!({"rootKey": "a"}), true),
        (json!({"rootKey": "b"}), false),
        (
            json!({"jsonSchemaId": "https://example.org/thing-*.json"}),
            true,
        ),
        (
            json!({"jsonSchemaId": "https://example.org/other-*"}),
            false,
        ),
        (json!({"exists": "/a/*/b"}), true),
        (json!({"exists": "/a/*/c"}), false),
        (json!({"equals": {"path": "/a/*/b", "value": 7}}), true),
        (json!({"equals": {"path": "/a/*/b", "value": "y"}}), false),
        (json!({"fileGlob": ["plan-*.json"]}), true),
        (json!({"documentTypes": ["ssp"]}), true),
        (json!({"rootElement": "a"}), false),
        (json!({"csvHeaders": {"includes": ["a"]}}), false),
    ] {
        assert_eq!(one(rule.clone()), wanted, "{rule}");
    }
    let both = json!({"formats": ["yaml"], "any": [{"rootKey": "a"}]});
    assert!(!fits(both, json, Format::Json));
    // Without rules a view is never offered by itself.
    assert!(!fits(json!({}), json, Format::Json));

    let plan = r#"{"catalog": {"metadata": {"oscal-version": "1.1.2"}}}"#;
    let oscal = |versions: &str| {
        let rule = json!({"oscal": {"model": "catalog", "versions": versions}});
        fits(json!({ "all": [rule] }), plan, Format::Json)
    };
    assert!(oscal(">=1.1.0, <2.0.0"));
    assert!(!oscal("<1.1.0"));

    let xml = "<report xmlns='urn:x'><a/></report>";
    let element = |namespace: &str| {
        let rule = json!({"rootElement": {"name": "report", "namespace": namespace}});
        fits(json!({ "all": [rule] }), xml, Format::Xml)
    };
    assert!(element("urn:x"));
    assert!(!element("urn:y"));
    let csv = |rule: Value| {
        let rules = json!({ "all": [{ "csvHeaders": rule }] });
        fits(rules, "ID,State\n1,x\n", Format::Csv)
    };
    assert!(csv(json!({"includes": ["id"]})));
    assert!(!csv(json!({"equals": ["id"]})));
    assert!(csv(json!({"equals": ["State", "ID"]})));
}

#[test]
fn names_become_words() {
    for (name, words) in [
        ("implementation-status", "Implementation status"),
        ("isInternetReachable", "Is internet reachable"),
        (
            "certificationPackageOverviewUri",
            "Certification package overview uri",
        ),
        ("vendorURL", "Vendor URL"),
        ("CVEId", "CVE id"),
        ("@uuid", "Uuid"),
        ("", ""),
    ] {
        assert_eq!(humanize(name), words);
    }
}

#[test]
fn an_author_is_told_where_each_problem_is() {
    let text = "apiVersion: foliolight/view-schema/v1\n\
        metadata: { id: a/b, version: 1.0.0 }\n\
        colour: red\n\
        sections:\n\
        \x20 - id: main\n\
        \x20   layout: fields\n\
        \x20   source: /a\n\
        \x20   fields:\n\
        \x20     - { path: \"b[\", format: textual }\n";
    let found = super::check("v.view.yaml", text.as_bytes(), &[]);
    let places: Vec<_> = found
        .errors
        .iter()
        .map(|p| (p.line, p.at.as_str()))
        .collect();
    assert!(
        places.contains(&(9, "/sections/0/fields/0/path")),
        "{found:#?}"
    );
    assert!(
        places.contains(&(9, "/sections/0/fields/0/format")),
        "{found:#?}"
    );
    assert!(found.errors.iter().all(|p| p.column > 1), "{found:#?}");
    assert_eq!(found.warnings.len(), 1);
    assert_eq!((found.warnings[0].line, found.warnings[0].column), (3, 9));

    let broken = super::check("v.view.yaml", b"a: [1,\n", &[]);
    assert_eq!(broken.errors.len(), 1, "{broken:#?}");
    assert!(broken.errors[0].line > 0);

    let alone = "apiVersion: foliolight/view-schema/v1\nextends: a/missing@^1\n";
    let found = super::check("v.view.yaml", alone.as_bytes(), &[]);
    assert_eq!(found.errors[0].at, "/extends");
    assert_eq!(found.errors[0].line, 2);
}

#[test]
fn a_dashboard_without_a_table_is_given_one() {
    let view = serde_json::json!({
        "apiVersion": "foliolight/view-schema/v1",
        "kind": "ViewSchema",
        "metadata": { "id": "user/no-table", "name": "No table", "version": "1.0.0" },
        "match": { "formats": ["json"], "all": [{ "rootKey": "items" }] },
        "datasets": [{
            "id": "items",
            "label": "Items",
            "source": "/items/*",
            "fields": { "seen": { "path": "seen", "label": "Seen", "type": "date" } }
        }],
        "pages": [{ "id": "one", "sections": [{
            "id": "counts",
            "layout": "dashboard",
            "dataset": "items",
            "widgets": [{ "type": "tile", "label": "Items" }]
        }]}]
    });
    let (view, report) = super::parse(&view);
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    let sections = &view.unwrap().pages[0].sections;
    assert_eq!(sections.len(), 2);
    assert_eq!(sections[1].dataset.as_deref(), Some("items"));
    let super::Body::Table(table) = &sections[1].body else {
        panic!("not a table");
    };
    assert_eq!(table.columns.len(), 1);
    assert_eq!(table.columns[0].label, "Seen");
    assert_eq!(table.columns[0].shape.format, super::Formatter::DateTime);
}
