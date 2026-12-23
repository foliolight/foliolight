// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Views through the service, the way the window uses them.

#![allow(clippy::unwrap_used)]

use foliolight_service::{Folders, Host, Service};
use serde_json::{Value, json};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Fixed(PathBuf);

impl Host for Fixed {
    fn choose_folder(&self) -> Option<PathBuf> {
        Some(self.0.clone())
    }
    fn choose_file(&self) -> Option<PathBuf> {
        None
    }
    fn choose_save(&self, _: &str, _: Option<&Path>) -> Option<PathBuf> {
        None
    }
    fn open(&self, _: &Path) -> io::Result<()> {
        Ok(())
    }
    fn reveal(&self, _: &Path) -> io::Result<()> {
        Ok(())
    }
    fn downloads(&self) -> Option<PathBuf> {
        None
    }
}

struct App {
    service: Service,
    library: String,
    folder: tempfile::TempDir,
}

/// A library with these files, given as path and content.
fn start(files: &[(&str, &[u8])]) -> App {
    let folder = tempfile::tempdir().unwrap();
    for (path, content) in files {
        let path = folder.path().join("library").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    let service = again(&folder);
    let added = service.call("chooseLibrary", json!({})).unwrap();
    App {
        library: added["library"].as_str().unwrap().to_owned(),
        service,
        folder,
    }
}

fn again(folder: &tempfile::TempDir) -> Service {
    let folders = Folders {
        data: Some(folder.path().join("data")),
        ..Folders::default()
    };
    Service::new(Arc::new(Fixed(folder.path().join("library"))), folders)
}

impl App {
    fn open(&self, path: &str) -> Value {
        let args = json!({"library": self.library, "path": path});
        self.service.call("open", args).unwrap()["session"].clone()
    }

    fn ask(&self, command: &str, args: Value) -> Value {
        for _ in 0..100 {
            let answer = self.service.call(command, args.clone()).unwrap();
            if answer["waiting"] != true {
                return answer;
            }
        }
        panic!("{command} never finished");
    }
}

fn format(name: &str, file: &str) -> Vec<u8> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/formats");
    std::fs::read(root.join(name).join(file)).unwrap()
}

/// Every number in a widget, with the filter that opens its rows.
fn numbers(groups: &Value, before: &[Value], out: &mut Vec<(u64, Vec<Value>)>) {
    for group in groups.as_array().into_iter().flatten() {
        let mut filters = before.to_vec();
        filters.push(group["filter"].clone());
        out.push((group["rows"].as_u64().unwrap(), filters.clone()));
        numbers(&group["parts"], &filters, out);
    }
}

#[test]
fn every_number_opens_its_rows() {
    let report = format("vulnerability-detail-report", "valid.json");
    let app = start(&[("Example/Reports/report.json", &report)]);
    let session = app.open("Example/Reports/report.json");
    let views = app.ask("views", json!({"session": session}));
    assert_eq!(views["recognition"]["result"], "matches", "{views:#}");
    let id = "foliolight/vulnerability-detail-report";
    assert_eq!(views["matching"], json!([id]));
    assert_eq!(views["bound"], Value::Null);

    let of = |args: Value| {
        let mut all = json!({"session": session, "view": id});
        all.as_object_mut()
            .unwrap()
            .extend(args.as_object().unwrap().clone());
        all
    };
    let view = app.ask("view", of(json!({})));
    assert!(!view["layout"]["summary"][0]["values"][0].is_null());
    assert_eq!(view["fit"]["missing"], json!([]));

    let widgets = &view["layout"]["pages"][0]["sections"][0]["widgets"];
    let board = app.ask("dashboard", of(json!({"section": "summary"})));
    let mut checked = 0;
    for (widget, found) in widgets
        .as_array()
        .unwrap()
        .iter()
        .zip(board["widgets"].as_array().unwrap())
    {
        let own: Vec<Value> = Some(widget["filter"].clone())
            .into_iter()
            .filter(|f| !f.is_null())
            .collect();
        let mut all = vec![(found["rows"].as_u64().unwrap(), own.clone())];
        numbers(&found["groups"], &own, &mut all);
        for (count, filters) in all {
            let rows = app.ask(
                "rows",
                of(json!({"dataset": "records", "filters": filters, "fields": ["tracking"], "count": 5})),
            );
            assert_eq!(rows["total"], count, "{} {filters:?}", widget["label"]);
            assert_eq!(rows["all"], board["all"]);
            checked += 1;
        }
    }
    assert!(checked > 30, "only {checked} numbers");
}

#[test]
fn a_record_opens_in_full_in_every_format() {
    let view = "\
apiVersion: foliolight/view-schema/v1
kind: ViewSchema
metadata: { id: mine/things, name: Things, version: 1.0.0 }
datasets:
  - id: things
    source: SOURCE
    key: name
    fields:
      name: { path: name }
      size: { path: size, type: number }
sections:
  - id: table
    layout: table
    dataset: things
    columns: [ { field: name }, { field: size } ]
    detail: { fields: [ { path: name }, { path: size }, { path: note } ] }
";
    for (file, content, source) in [
        (
            "a.json",
            r#"{"things": [{"name": "one", "size": 1}, {"name": "two", "size": 2, "note": "é"}]}"#,
            "/things/*",
        ),
        (
            "a.yaml",
            "things:\n  - name: one\n    size: 1\n  - name: two\n    size: 2\n    note: é\n",
            "/things/*",
        ),
        (
            "a.xml",
            "<things><t><name>one</name><size>1</size></t><t><name>two</name><size>2</size><note>é</note></t></things>",
            "/things/t",
        ),
        ("a.csv", "name,size,note\none,1,\ntwo,2,é\n", "/rows/*"),
    ] {
        let app = start(&[(&format!("Example/{file}"), content.as_bytes())]);
        let own = app.folder.path().join("data/views");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("a.view.yaml"), view.replace("SOURCE", source)).unwrap();
        let service = again(&app.folder);
        let app = App { service, ..app };
        let session = app.open(&format!("Example/{file}"));
        let args = json!({"session": session, "view": "mine/things", "dataset": "things",
            "sort": ["size", true], "fields": ["name", "size"], "count": 10});
        let rows = app.ask("rows", args);
        assert_eq!(rows["rows"][0]["cells"], json!(["two", "2"]), "{file}");
        let row = rows["rows"][0]["row"].clone();
        let args =
            json!({"session": session, "view": "mine/things", "section": "table", "row": row});
        let record = app.ask("record", args);
        assert_eq!(record["title"], "two", "{file}");
        assert_eq!(record["fields"][2]["values"], json!(["é"]), "{file}");
        let address = record["address"].clone();
        let found = app.ask("find", json!({"session": session, "address": address}));
        assert_eq!(
            found.as_array().unwrap().last().unwrap()["address"],
            address,
            "{file}"
        );
    }
}

#[test]
fn a_view_is_remembered_for_its_folder() {
    let report = format("vulnerability-detail-report", "valid.json");
    let app = start(&[
        ("Example/Reports/report.json", &report),
        ("Example/Other/report.json", &report),
    ]);
    let session = app.open("Example/Reports/report.json");
    let id = "foliolight/vulnerability-detail-report";
    let bad = json!({"session": session, "view": "no/such"});
    assert_eq!(
        app.service.call("bindView", bad).unwrap_err().code,
        "no-view"
    );
    app.ask("bindView", json!({"session": session, "view": id}));
    // The choice is kept when the app starts again, and only for that folder.
    let app = App {
        service: again(&app.folder),
        ..app
    };
    let session = app.open("Example/Reports/report.json");
    let views = app.ask("views", json!({"session": session}));
    assert_eq!(
        views["bound"],
        json!({"view": id, "pattern": null, "installed": true})
    );
    let other = app.open("Example/Other/report.json");
    assert_eq!(
        app.ask("views", json!({"session": other}))["bound"],
        Value::Null
    );
    app.ask("bindView", json!({"session": session, "view": null}));
    assert_eq!(
        app.ask("views", json!({"session": session}))["bound"],
        Value::Null
    );
}

#[test]
fn differences_are_reported() {
    let app = start(&[
        (
            "E/extra.json",
            &format("vulnerability-detail-report", "extra-field.json"),
        ),
        (
            "E/other.json",
            &format("security-decision-record", "valid.json"),
        ),
    ]);
    let id = "foliolight/vulnerability-detail-report";
    let session = app.open("E/extra.json");
    let views = app.ask("views", json!({"session": session}));
    assert_eq!(views["recognition"]["result"], "looks-like");
    assert_eq!(
        views["recognition"]["formats"][0]["differences"][0]["kind"],
        "unknown"
    );
    // The view is offered all the same, for the user to decide.
    assert_eq!(views["matching"], json!([id]));

    let session = app.open("E/other.json");
    let view = app.ask("view", json!({"session": session, "view": id}));
    assert_eq!(view["fit"]["outcome"], "does-not-fit");
    let args = json!({"session": session, "format": "security-decision-record"});
    let check = app.ask("structure", args);
    assert_eq!(check["issues"], json!([]));
    let args = json!({"session": session, "format": "vulnerability-detail-report"});
    assert_ne!(app.ask("structure", args)["issues"], json!([]));
}

#[test]
fn a_damaged_file_gives_no_numbers() {
    let mut report = format("vulnerability-detail-report", "valid.json");
    report.truncate(report.len() * 9 / 10);
    let app = start(&[("E/report.json", &report)]);
    let session = app.open("E/report.json");
    let args = json!({"session": session, "view": "foliolight/vulnerability-detail-report",
        "section": "summary"});
    let failed = app.service.call("dashboard", args).unwrap_err();
    assert_eq!(failed.code, "unexpected-end");
}

#[test]
fn a_bundled_pack_can_be_switched_off() {
    let report = format("vulnerability-detail-report", "valid.json");
    let app = start(&[("E/report.json", &report)]);
    let off = json!({"bundledPacks.foliolight/fedramp-json.enabled": false});
    app.service.call("changeSettings", off).unwrap();
    let session = app.open("E/report.json");
    let views = app.ask("views", json!({"session": session}));
    assert_eq!(views["recognition"]["result"], "not-recognized");
    let left = views["all"].as_array().unwrap();
    assert!(left.iter().all(|v| v["pack"] != "foliolight/fedramp-json"));
}

/// A file of the synthetic library, wherever it is.
fn fixture(name: &str) -> Vec<u8> {
    fn find(folder: &Path, name: &str) -> Option<PathBuf> {
        std::fs::read_dir(folder).unwrap().find_map(|entry| {
            let path = entry.unwrap().path();
            if path.is_dir() {
                find(&path, name)
            } else {
                (path.file_name()? == name).then_some(path)
            }
        })
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/library");
    std::fs::read(find(&root, name).unwrap()).unwrap()
}

const OSCAL: [(&str, &[&str]); 7] = [
    (
        "ssp",
        &["ssp-2026-10.json", "ssp-2026-10.yaml", "ssp_v4.xml"],
    ),
    (
        "poam",
        &["poam-2026-10.json", "poam-v3-2026-09.yaml", "poam_v1.xml"],
    ),
    (
        "assessment-results",
        &["sar-2026-10.json", "sar-2026-10.yaml", "sar_v1.xml"],
    ),
    (
        "assessment-plan",
        &["sap-2026-09.json", "sap-2026-09.yaml", "sap_v1.xml"],
    ),
    (
        "catalog",
        &[
            "catalog-baseline.json",
            "catalog-baseline.yaml",
            "catalog-baseline.xml",
        ],
    ),
    (
        "profile",
        &[
            "profile-moderate.json",
            "profile-moderate.yaml",
            "profile-moderate.xml",
        ],
    ),
    (
        "component-definition",
        &[
            "component-definition.json",
            "component-definition.yaml",
            "component-definition.xml",
        ],
    ),
];

/// The first section about a dataset or a list of this kind, in page order.
fn first_of<'a>(sections: &'a Value, kind: &str) -> Option<&'a Value> {
    sections.as_array()?.iter().find_map(|s| {
        if s["layout"] == kind {
            Some(s)
        } else {
            first_of(&s["sections"], kind)
        }
    })
}

#[test]
fn every_oscal_model_has_a_view_in_every_format() {
    for (model, files) in OSCAL {
        for file in files {
            let path = format!("Example/OSCAL/{file}");
            let app = start(&[(&path, &fixture(file))]);
            let session = app.open(&path);
            let xml = file.ends_with(".xml");
            let id = format!("builtin:oscal/{model}{}", if xml { "-xml" } else { "" });
            let views = app.ask("views", json!({"session": session}));
            assert_eq!(views["matching"], json!([id]), "{file}: {views:#}");
            let result = if xml { "not-recognized" } else { "matches" };
            assert_eq!(views["recognition"]["result"], result, "{file}: {views:#}");

            let view = app.ask("view", json!({"session": session, "view": id}));
            assert_eq!(view["fit"]["outcome"], "fits", "{file}: {}", view["fit"]);
            assert!(view["title"].is_string(), "{file}");
            let summary = view["layout"]["summary"].as_array().unwrap();
            assert!(!summary[0]["values"][0].is_null(), "{file}: {summary:#?}");

            let pages = &view["layout"]["pages"];
            let mut sections = Vec::new();
            for page in pages.as_array().unwrap() {
                sections.extend(page["sections"].as_array().unwrap().clone());
            }
            let sections = Value::Array(sections);
            let table = first_of(&sections, "table").unwrap();
            let rows = app.ask(
                "rows",
                json!({"session": session, "view": id, "dataset": table["dataset"],
                       "count": 5, "fields": [table["columns"][0]["field"]]}),
            );
            assert!(rows["total"].as_u64().unwrap() > 0, "{file}: {table}");
            let record = app.ask(
                "record",
                json!({"session": session, "view": id, "section": table["id"], "row": 0}),
            );
            assert!(
                record["address"].as_str().unwrap().starts_with('/'),
                "{file}"
            );
            for section in ["about", "parties", "responsible"] {
                let found = app.ask(
                    "section",
                    json!({"session": session, "view": id, "section": section}),
                );
                assert!(
                    !found["items"].as_array().unwrap().is_empty(),
                    "{file}: {section}"
                );
            }
        }
    }
}

#[test]
fn the_same_plan_reads_the_same_in_every_format() {
    let rows = |file: &str, id: &str| {
        let path = format!("Example/SSP/{file}");
        let app = start(&[(&path, &fixture(file))]);
        let session = app.open(&path);
        app.ask(
            "rows",
            json!({"session": session, "view": id, "dataset": "controls",
                   "count": 100, "fields": ["control"]}),
        )
    };
    let cells = |answer: &Value| -> Vec<Value> {
        let rows = answer["rows"].as_array().unwrap().iter();
        rows.map(|r| r["cells"].clone()).collect()
    };
    let json = rows("ssp-2026-10.json", "builtin:oscal/ssp");
    let yaml = rows("ssp-2026-10.yaml", "builtin:oscal/ssp");
    assert!(json["total"].as_u64().unwrap() > 0);
    assert_eq!(cells(&json), cells(&yaml));
}

#[test]
fn embedded_files_and_identifiers() {
    let path = "Example/SSP/ssp-2026-10.json";
    let app = start(&[(path, &fixture("ssp-2026-10.json"))]);
    let session = app.open(path);
    let view = "builtin:oscal/ssp";
    let record = app.ask(
        "record",
        json!({"session": session, "view": view, "section": "resources-table", "row": 0}),
    );
    let fields = record["fields"].as_array().unwrap();
    let picture = fields.iter().find(|f| f["format"] == "image").unwrap();
    let found = &picture["values"][0];
    assert_eq!(found["name"], "boundary-inline.png", "{record:#}");
    assert_eq!(found["picture"]["type"], "image/png");
    assert_eq!(found["picture"]["width"], 48);

    let lookup = |id: &str| app.ask("lookup", json!({"session": session, "id": id}));
    let text = String::from_utf8(fixture("ssp-2026-10.json")).unwrap();
    let file: Value = serde_json::from_str(&text).unwrap();
    let uuid = file["system-security-plan"]["back-matter"]["resources"][0]["uuid"]
        .as_str()
        .unwrap();
    let resource = lookup(uuid);
    assert_eq!(
        resource["title"],
        "Authorization Boundary Diagram (Inline PNG)"
    );
    assert_eq!(
        resource["address"],
        "/system-security-plan/back-matter/resources/0"
    );
    assert_eq!(lookup("system-owner")["title"], "System Owner");
    assert_eq!(lookup("nothing-has-this")["found"], false);
}

#[test]
fn identifiers_are_found_in_xml() {
    let path = "Example/SSP/ssp_v4.xml";
    let app = start(&[(path, &fixture("ssp_v4.xml"))]);
    let session = app.open(path);
    app.ask("views", json!({"session": session}));
    let found = app.ask("lookup", json!({"session": session, "id": "system-owner"}));
    assert_eq!(found["title"], "System Owner", "{found:#}");
}

#[test]
fn terms_keep_their_lists_and_nested_parts() {
    let plans = [
        (
            "plan.json",
            "builtin:oscal/assessment-plan",
            r#"{"assessment-plan": {"uuid": "11111111-1111-4111-8111-111111111111",
                "metadata": {"title": "Plan", "oscal-version": "1.1.2"},
                "terms-and-conditions": {"parts": [{"name": "rules", "title": "Rules",
                    "prose": "Opening words.",
                    "parts": [{"name": "item", "prose": "- Nested rule."}]}]}}}"#,
        ),
        (
            "plan.xml",
            "builtin:oscal/assessment-plan-xml",
            r#"<assessment-plan xmlns="http://csrc.nist.gov/ns/oscal/1.0"
                uuid="11111111-1111-4111-8111-111111111111">
              <metadata><title>Plan</title><oscal-version>1.1.2</oscal-version></metadata>
              <terms-and-conditions><part name="rules"><title>Rules</title>
                <p>Opening words.</p>
                <part name="item"><ul><li>Nested rule.</li></ul></part>
              </part></terms-and-conditions>
            </assessment-plan>"#,
        ),
    ];
    for (file, view, text) in plans {
        let path = format!("Example/SAP/{file}");
        let app = start(&[(&path, text.as_bytes())]);
        let session = app.open(&path);
        let found = app.ask(
            "section",
            json!({"session": session, "view": view, "section": "terms"}),
        );
        let shown = found["items"][0]["fields"].to_string();
        for words in ["Rules", "Opening words.", "Nested rule."] {
            assert!(shown.contains(words), "{file}: {shown}");
        }
    }
}

#[test]
fn elements_with_only_attributes_are_not_blank() {
    let path = "Example/SSP/ssp_v4.xml";
    let app = start(&[(path, &fixture("ssp_v4.xml"))]);
    let session = app.open(path);
    let record = app.ask(
        "record",
        json!({"session": session, "view": "builtin:oscal/ssp-xml",
               "section": "controls-table", "row": 0}),
    );
    let fields = record["fields"].as_array().unwrap();
    let properties = fields.iter().find(|f| f["label"] == "Properties").unwrap();
    let first = &properties["values"][0];
    assert!(
        first["name"].is_string() && first["value"].is_string(),
        "{record:#}"
    );
}

#[test]
fn a_column_is_counted_for_the_records_a_table_shows() {
    let row = |i: u32| {
        json!({
            "kind": format!("Kind {}", i % 30), "even": i.is_multiple_of(2),
            "day": format!("{}-{:02}-15", 2020 + i % 4, 1 + i % 12),
        })
    };
    let mut rows: Vec<Value> = (0..240).map(row).collect();
    rows.push(json!({}));
    let view = json!({
        "apiVersion": "foliolight/view-schema/v1", "kind": "ViewSchema",
        "metadata": {"id": "user/rows", "name": "Rows", "version": "1.0.0"},
        "match": {"formats": ["json"], "all": [{"rootKey": "rows"}]},
        "datasets": [{"id": "rows", "label": "Rows", "source": "/rows/*", "fields": {
            "kind": {"path": "kind"}, "even": {"path": "even", "type": "boolean"},
            "day": {"path": "day", "type": "date"},
        }}],
        "sections": [{"id": "t", "label": "Rows", "layout": "table", "dataset": "rows",
            "columns": [{"field": "kind", "label": "Kind"}]}],
    });
    let file = json!({ "rows": rows }).to_string();
    let app = start(&[("Example/Rows/rows.json", file.as_bytes())]);
    let views = app.folder.path().join("data/views");
    std::fs::create_dir_all(&views).unwrap();
    std::fs::write(views.join("rows.view.json"), view.to_string()).unwrap();
    let session = app.open("Example/Rows/rows.json");
    let count = |field: &str, filters: Value, search: &str| {
        let args = json!({
            "session": session, "view": "user/rows", "dataset": "rows", "field": field,
            "filters": filters, "search": search,
        });
        app.ask("chart", args)
    };
    let sum = |found: &Value| {
        let groups = found["groups"].as_array().unwrap().iter();
        let shown: u64 = groups.map(|g| g["rows"].as_u64().unwrap()).sum();
        shown + found["left"]["rows"].as_u64().unwrap()
    };

    // Twenty bars, and what is left is counted, never dropped.
    let kinds = count("kind", json!([]), "");
    assert_eq!(kinds["groups"].as_array().unwrap().len(), 20);
    assert_eq!((&kinds["rows"], sum(&kinds)), (&json!(241), 241));
    // The same filters and search as the table.
    let even = json!([{"field": "even", "equals": "true"}]);
    let found = count("kind", even.clone(), "kind 4");
    let args = json!({
        "session": session, "view": "user/rows", "dataset": "rows",
        "filters": even, "search": "kind 4", "count": 1,
    });
    assert_eq!(found["rows"], app.ask("rows", args)["total"]);
    assert_eq!((&found["rows"], sum(&found)), (&json!(8), 8));
    // Four years do not fit as months, so they are quarters, and none is cut.
    let days = count("day", json!([]), "");
    assert!(
        days["groups"][0]["value"].as_str().unwrap().contains('Q'),
        "{days:#}"
    );
    assert_eq!((sum(&days), &days["left"]["rows"]), (241, &json!(0)));
}

#[test]
fn a_csv_file_without_a_view_is_a_plain_table() {
    let long = "x".repeat(400);
    let csv = format!(
        "Finding ID,State,Notes, Opened on ,State\r\nA-1,Open,{long},2026-01-02,x\r\nA-2,Closed,,2026-02-03,y\r\nA-10,Open,=1+1,,z\r\n"
    );
    let app = start(&[
        ("Example/Lists/list.csv", csv.as_bytes()),
        (
            "Example/Lists/cases.csv",
            b"DUE date,open_now,n\r\n03/14/2026,No,1.50\r\n04/15/2026,Yes,2.0\r\n",
        ),
        ("Example/Lists/empty.csv", b"A,B\r\n"),
        ("Example/Lists/other.json", b"[{\"a\": 1}]"),
    ]);
    let views = |session: &Value| app.ask("views", json!({ "session": session }));
    for file in ["empty.csv", "other.json"] {
        let session = app.open(&format!("Example/Lists/{file}"));
        assert_eq!(views(&session)["plain"], Value::Null, "{file}");
    }
    let session = app.open("Example/Lists/cases.csv");
    let view = app.ask(
        "view",
        json!({"session": session, "view": views(&session)["plain"]}),
    );
    let columns = &view["layout"]["pages"][0]["sections"][0]["columns"];
    assert_eq!(columns[0]["label"], "DUE date");
    assert_eq!(columns[1]["label"], "open_now");
    let fields: Vec<_> = (0..3).map(|i| &columns[i]["field"]).collect();
    let plain = &views(&session)["plain"];
    let section = &view["layout"]["pages"][0]["sections"][0]["id"];
    let record = app.ask(
        "record",
        json!({"session": session, "view": plain, "section": section, "row": 0}),
    );
    assert_eq!(record["fields"][0]["label"], "DUE date", "{record:#}");
    assert_eq!(record["fields"][1]["label"], "open_now");
    let rows = app.ask(
        "rows",
        json!({"session": session, "view": plain, "dataset": "rows", "fields": fields, "count": 1}),
    );
    assert_eq!(
        rows["rows"][0]["cells"],
        json!(["03/14/2026", "No", "1.50"])
    );
    let session = app.open("Example/Lists/list.csv");
    let plain = &views(&session)["plain"];
    let of = |args: Value| {
        let mut all = json!({"session": session, "view": plain, "dataset": "rows"});
        let more = args.as_object().unwrap().clone();
        all.as_object_mut().unwrap().extend(more);
        all
    };
    let view = app.ask("view", of(json!({})));
    assert_eq!(view["fit"]["new"], json!([]), "{view:#}");
    let table = &view["layout"]["pages"][0]["sections"][0];
    let columns = table["columns"].as_array().unwrap();
    // Every column, in the order of the file, whatever is in it.
    let labels: Vec<_> = columns
        .iter()
        .map(|c| c["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels.len(), 5, "{labels:?}");
    assert_eq!(&labels[..3], ["Finding ID", "State", "Notes"]);
    let fields: Vec<_> = columns.iter().map(|c| &c["field"]).collect();
    let rows = app.ask("rows", of(json!({"fields": fields, "count": 10})));
    assert_eq!(rows["total"], 3);
    assert_eq!(
        rows["rows"][0]["cells"],
        json!(["A-1", "Open", long, "2026-01-02", "x"])
    );
    assert_eq!(rows["rows"][2]["cells"][2], "=1+1");
    let found = app.ask("chart", of(json!({"field": fields[1]})));
    assert_eq!(found["groups"][1]["rows"], 2, "{found:#}");
}

#[test]
fn a_chart_with_many_values_keeps_the_most_common() {
    let mut csv = String::from("Owner,N\n");
    for i in 0..30 {
        csv.push_str(&format!("team {i:02},{i}\n"));
    }
    csv.push_str("zebra,1\nzebra,2\nzebra,3\n,4\n");
    let app = start(&[("Example/Lists/list.csv", csv.as_bytes())]);
    let session = app.open("Example/Lists/list.csv");
    let plain = &app.ask("views", json!({ "session": session }))["plain"];
    let of = json!({"session": session, "view": plain});
    let view = app.ask("view", of);
    let table = &view["layout"]["pages"][0]["sections"][0];
    let found = app.ask(
        "chart",
        json!({"session": session, "view": plain, "dataset": "rows",
            "field": table["columns"][0]["field"]}),
    );
    let groups = found["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 20);
    assert_eq!(
        (&groups[0]["value"], &groups[0]["rows"]),
        (&json!("zebra"), &json!(3))
    );
    assert_eq!(
        (&groups[19]["kind"], &groups[19]["rows"]),
        (&json!("not-stated"), &json!(1))
    );
    assert_eq!(found["left"], json!({"groups": 12, "rows": 12}));
}
