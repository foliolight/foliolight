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
    assert_eq!(views["all"], json!([]));
}
