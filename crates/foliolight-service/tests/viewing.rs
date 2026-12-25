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

/// The same with a view of the person's own.
fn start_with(file: &str, content: &[u8], view: &str) -> App {
    let app = start(&[(file, content)]);
    let own = app.folder.path().join("data/views");
    std::fs::create_dir_all(&own).unwrap();
    std::fs::write(own.join("a.view.yaml"), view).unwrap();
    App {
        service: again(&app.folder),
        ..app
    }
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

/// Where a view shows the only match for a text.
fn shown_at(app: &App, session: &Value, view: &str, text: &str) -> Vec<Value> {
    let found = app.ask("search", json!({"session": session, "query": text}));
    let hits = found["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 1, "{text}: {found}");
    let answer = app.ask(
        "shownAt",
        json!({
            "session": session,
            "view": view,
            "offset": hits[0]["offset"],
            "line": hits[0]["line"],
            "text": text,
        }),
    );
    answer["places"].as_array().unwrap().clone()
}

#[test]
fn a_place_in_the_file_is_found_in_the_view_in_every_format() {
    let view = "\
apiVersion: foliolight/view-schema/v1
kind: ViewSchema
metadata: { id: mine/places, name: Places, version: 1.0.0 }
datasets:
  - id: things
    source: SOURCE
    key: name
    fields:
      name: { path: name }
pages:
  - id: first
    label: First
    sections:
      - id: about
        label: About
        layout: fields
        source: ABOUT
        fields: [ { path: owner }, { path: phone } ]
  - id: second
    label: Second
    sections:
      - id: table
        layout: table
        dataset: things
        columns: [ { field: name } ]
        detail: { fields: [ { path: name }, { path: note } ] }
";
    let row = |row: u32, column: bool, field: Value, shown: bool| {
        json!({"kind": "row", "page": "second", "section": "table",
               "row": row, "column": column, "field": field, "shown": shown})
    };
    for (file, content, source, about) in [
        (
            "a.json",
            r#"{"about": {"owner": "Ada", "phone": "555-0100", "fax": "555-0199"}, "things": [
              {"name": "alpha", "note": "plain", "extra": "unseen"},
              {"name": "beta", "note": "striped", "extra": "secret"}]}"#,
            "/things/*",
            "/about",
        ),
        (
            "a.yaml",
            "about:\n  owner: Ada\n  phone: 555-0100\n  fax: 555-0199\nthings:\n- name: alpha\n  note: plain\n  extra: unseen\n- name: beta\n  note: striped\n  extra: secret\n",
            "/things/*",
            "/about",
        ),
        (
            "a.xml",
            "<r><about><owner>Ada</owner><phone>555-0100</phone><fax>555-0199</fax></about>\
             <thing><name>alpha</name><note>plain</note><extra>unseen</extra></thing>\
             <thing><name>beta</name><note>striped</note><extra>secret</extra></thing></r>",
            "/r/thing",
            "/r/about",
        ),
        (
            "a.csv",
            "name,note,extra\nalpha,plain,unseen\nbeta,striped,secret\n",
            "/rows/*",
            "/nothing",
        ),
    ] {
        let mine = view.replace("SOURCE", source).replace("ABOUT", about);
        let app = start_with(file, content.as_bytes(), &mine);
        let session = app.open(file);
        app.ask("views", json!({"session": session}));
        let places = |text: &str| shown_at(&app, &session, "mine/places", text);
        assert_eq!(places("beta"), [row(1, true, json!(0), true)], "{file}");
        assert_eq!(places("striped"), [row(1, false, json!(1), true)], "{file}");
        assert_eq!(
            places("secret"),
            [row(1, false, Value::Null, false)],
            "{file}"
        );
        if file == "a.csv" {
            continue;
        }
        let item = |field: Value, shown: bool| {
            json!({"kind": "item", "page": "first", "section": "about",
                   "item": 0, "field": field, "shown": shown})
        };
        assert_eq!(places("555-0100"), [item(json!(1), true)], "{file}");
        assert_eq!(places("555-0199"), [item(Value::Null, false)], "{file}");
    }
}

/// What a view says about each match for a text, in order of the file.
fn places_of(file: &str, content: &str, body: &str, text: &str) -> Vec<Vec<Value>> {
    let view = format!(
        "apiVersion: foliolight/view-schema/v1\nkind: ViewSchema\n\
         metadata: {{ id: mine/v, name: V, version: 1.0.0 }}\n{body}"
    );
    let app = start_with(file, content.as_bytes(), &view);
    let session = app.open(file);
    app.ask("views", json!({"session": session}));
    let found = app.ask("search", json!({"session": session, "query": text}));
    let hits = found["hits"].as_array().unwrap();
    assert!(!hits.is_empty(), "{file} {text}: nothing found");
    hits.iter()
        .map(|hit| {
            let args = json!({"session": session, "view": "mine/v", "text": text,
                              "offset": hit["offset"], "line": hit["line"]});
            app.ask("shownAt", args)["places"]
                .as_array()
                .unwrap()
                .clone()
        })
        .collect()
}

/// Whether each match is drawn, by the first part of the view that holds it.
fn drawn(file: &str, content: &str, body: &str, text: &str) -> Vec<bool> {
    let each = places_of(file, content, body, text).into_iter();
    each.map(|places| places.first().is_some_and(|p| p["shown"] == true))
        .collect()
}

/// A table of the records at `source`, with these columns, and `detail`.
fn table_of(source: &str, columns: &[&str], detail: &str) -> String {
    let fields: String = columns
        .iter()
        .enumerate()
        .map(|(i, path)| format!("      f{i}: {{ path: '{path}' }}\n"))
        .collect();
    let shown: Vec<_> = (0..columns.len())
        .map(|i| format!("{{ field: f{i} }}"))
        .collect();
    format!(
        "datasets:\n  - id: d\n    source: '{source}'\n    key: f0\n    fields:\n{fields}\
         sections:\n  - id: t\n    layout: table\n    dataset: d\n    columns: [ {} ]\n{detail}",
        shown.join(", ")
    )
}

#[test]
fn only_what_a_cell_draws_counts_as_shown() {
    let xml = |inner: &str| format!("<r><thing>{inner}</thing></r>");
    let cell = |content: &str, path: &str, text: &str| {
        drawn("a.xml", content, &table_of("/r/thing", &[path], ""), text)
    };
    // An element with no text is an empty cell, whatever its tag says.
    assert_eq!(
        cell(&xml("<badge code=\"gold\"/>"), "badge", "gold"),
        [false]
    );
    let property = xml("<property name=\"pname\">pval</property>");
    assert_eq!(cell(&property, "property", "pname"), [false]);
    assert_eq!(cell(&property, "property", "pval"), [true]);
    // Attributes and notes are not the text.
    let phone = xml("<phone tag=\"zed\">zed-0100</phone>");
    assert_eq!(cell(&phone, "phone", "zed"), [false, true]);
    let nested = xml("<item><child hidden=\"bar\">hello</child></item>");
    assert_eq!(cell(&nested, "item", "bar"), [false]);
    assert_eq!(cell(&nested, "item", "hello"), [true]);
    let note = xml("<note><!-- aside -->hello &amp; world</note>");
    assert_eq!(cell(&note, "note", "aside"), [false]);
    assert_eq!(cell(&note, "note", "world"), [true]);
    // A value that happens to be the name of a shown attribute.
    let named = "<r><thing id=\"alpha\" secret=\"id\"/></r>";
    assert_eq!(cell(named, "@id", "alpha"), [true]);
    assert_eq!(cell(named, "@id", "id"), [false, false]);
    // A cell lists the simple values of an object, and not those deeper down.
    let deep = r#"[{"meta": {"own": "near", "deep": {"secret": "far"}}}]"#;
    let meta = table_of("/*", &["meta"], "");
    assert_eq!(drawn("a.json", deep, &meta, "near"), [true]);
    assert_eq!(drawn("a.json", deep, &meta, "own"), [true]);
    assert_eq!(drawn("a.json", deep, &meta, "far"), [false]);
    // Every item of a list is in its cell.
    let tags: Vec<_> = (0..250).map(|i| format!("\"tag-{i:03}\"")).collect();
    let tags = format!("[{{\"tags\": [{}]}}]", tags.join(","));
    let column = table_of("/*", &["tags"], "");
    assert_eq!(drawn("a.json", &tags, &column, "tag-220"), [true]);
    // The column of the very name, not one that differs in case.
    let cased = table_of("/rows/*", &["name"], "");
    let csv = "Name,name\nalpha,beta\n";
    assert_eq!(drawn("a.csv", csv, &cased, "alpha"), [false]);
    assert_eq!(drawn("a.csv", csv, &cased, "beta"), [true]);
}

#[test]
fn names_and_notes_are_not_values() {
    let detail = "    detail: { fields: [ { path: name }, { path: note, label: Remarks } ] }\n";
    let view = table_of("/things/*", &["name"], detail);
    let json = r#"{"things": [{"name": "alpha", "note": "plain"}]}"#;
    assert_eq!(drawn("a.json", json, &view, "note"), [false]);
    assert_eq!(drawn("a.json", json, &view, "plain"), [true]);
    let yaml = "things:\n  - name: alpha\n    # aside\n    note: plain # later\n";
    assert_eq!(drawn("a.yaml", yaml, &view, "aside"), [false]);
    assert_eq!(drawn("a.yaml", yaml, &view, "later"), [false]);
    assert_eq!(drawn("a.yaml", yaml, &view, "plain"), [true]);
}

#[test]
fn a_table_file_has_headings_and_rows() {
    let view = table_of("/rows/*", &["name"], "");
    let csv = "Report\n\nname,note,extra\nalpha,plain,x\n";
    assert!(places_of("a.csv", csv, &view, "Report")[0].is_empty());
    assert_eq!(
        places_of("a.csv", csv, &view, "name")[0][0]["kind"],
        "heading"
    );
    assert_eq!(places_of("a.csv", csv, &view, "alpha")[0][0]["kind"], "row");
    // A list of every cell finds the one that has the text.
    let list = "sections:\n  - { id: l, layout: list, source: '/rows/*/*' }\n";
    let places = places_of("a.csv", "a,b\nfirst,second\n", list, "second");
    assert_eq!(
        (&places[0][0]["item"], &places[0][0]["shown"]),
        (&json!(1), &json!(true))
    );
}

#[test]
fn a_match_is_found_as_the_window_counts_things() {
    // The inner of two records inside one another.
    let cards = "sections:\n  - { id: c, layout: cards, source: '/all/**/sub/*', \
                 fields: [ { path: id }, { path: title } ] }\n";
    let nested = r#"{"all": {"sub": [{"id": "1", "title": "Outer",
        "sub": [{"id": "2", "title": "Inner"}]}]}}"#;
    let places = places_of("a.json", nested, cards, "Inner");
    assert_eq!(
        (&places[0][0]["item"], &places[0][0]["shown"]),
        (&json!(1), &json!(true))
    );
    // Empty values are not drawn, so they are neither counted nor marked.
    let list = "sections:\n  - { id: l, layout: list, source: '/items/*' }\n";
    let items = r#"{"items": [null, "null and void"]}"#;
    let places = places_of("a.json", items, list, "null");
    assert!(places[0].is_empty(), "{places:?}");
    assert_eq!(places[1][0]["item"], 0);
    // Only the first title is drawn.
    let titled = "display: { title: '/titles/*' }\nsections:\n  \
                  - { id: l, layout: list, source: '/items/*' }\n";
    let two = r#"{"titles": ["First", "Second"], "items": ["x"]}"#;
    assert_eq!(drawn("a.json", two, titled, "First"), [true]);
    assert_eq!(drawn("a.json", two, titled, "Second"), [false]);
    // A section made from the whole file says nothing about other parts.
    let whole = "sections:\n  - { id: top, layout: fields, source: '/', \
                 fields: [ { path: owner } ] }\n  - { id: l, layout: list, source: '/items/*' }\n";
    let places = places_of("a.json", r#"{"owner": "Ada", "items": ["x"]}"#, whole, "x");
    assert_eq!(places[0].len(), 1, "{places:?}");
    assert_eq!(places[0][0]["section"], "l");
    // Text is matched as the search matches it.
    let cased = table_of("/*", &["shown"], "");
    assert_eq!(
        drawn("a.json", r#"[{"shown": "ſum"}]"#, &cased, "sum"),
        [true]
    );
}

#[test]
fn a_row_says_where_it_is_among_those_asked_for() {
    let view = "\
apiVersion: foliolight/view-schema/v1
kind: ViewSchema
metadata: { id: mine/n, name: N, version: 1.0.0 }
datasets:
  - { id: d, source: '/*', key: n, fields: { n: { path: n } } }
sections:
  - { id: t, layout: table, dataset: d, columns: [ { field: n } ] }
";
    let app = start_with("a.json", br#"[{"n": "c"}, {"n": "a"}, {"n": "b"}]"#, view);
    let session = app.open("a.json");
    app.ask("views", json!({"session": session}));
    let at = |row: u32, more: Value| {
        let mut args = json!({"session": session, "view": "mine/n", "dataset": "d",
                              "fields": ["n"], "row": row, "count": 1});
        args.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        app.ask("rows", args)["at"].clone()
    };
    assert_eq!(at(0, json!({})), 0);
    assert_eq!(at(0, json!({"sort": ["n", false]})), 2);
    let only = json!([{"field": "n", "equals": "a"}]);
    assert_eq!(at(0, json!({"filters": only})), Value::Null);
    assert_eq!(at(1, json!({"filters": only})), 0);
}
