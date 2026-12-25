// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! One file next to another, the way the window asks for it.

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
    _folder: tempfile::TempDir,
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
        _folder: folder,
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

fn fixture(path: &str) -> Vec<u8> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    std::fs::read(root.join(path)).unwrap()
}

const VIEW: &str = "foliolight/vulnerability-detail-report";
const LIST: &str = "vulnerabilities";

#[test]
fn records_that_changed_came_and_went_are_told_apart() {
    let before = fixture("formats/vulnerability-detail-report/valid.json");
    let mut value: Value = serde_json::from_slice(&before).unwrap();
    let list = value[LIST].as_array_mut().unwrap();
    let all = list.len();
    // Not in a column of the table, so only a full comparison finds it.
    list[3]["supplementaryRiskInformation"] = json!("A new sentence.");
    let gone = list.remove(5)["providerTrackingId"].clone();
    let mut fresh = list[0].clone();
    fresh["providerTrackingId"] = json!("NEW-1");
    list.insert(0, fresh);
    list.swap(10, 11);
    let changed = list[4]["providerTrackingId"].clone();
    value["reportPeriod"]["to"] = json!("2030-01-01T00:00:00Z");
    let after = serde_json::to_vec(&value).unwrap();
    let app = start(&[("Example/R/a.json", &before), ("Example/R/b.json", &after)]);
    let (this, other) = (app.open("Example/R/b.json"), app.open("Example/R/a.json"));
    let ask = |more: Value| {
        let mut args = json!({"session": this, "other": other, "view": VIEW, "count": 50});
        let more = more.as_object().unwrap().clone();
        args.as_object_mut().unwrap().extend(more);
        app.ask("compare", args)
    };
    let found = ask(json!({"dataset": "records"}));
    assert_eq!(found["same"], all - 2, "{found:#}");
    assert_eq!(found["different"], 1);
    assert_eq!(found["onlyThis"], 1);
    assert_eq!(found["onlyOther"], 1);
    assert_eq!(
        (&found["repeated"], &found["unnamed"]),
        (&json!(0), &json!(0))
    );
    assert_eq!(found["fitsOther"], true);
    assert_eq!(found["total"], 3);
    let only = |outcome: &str| {
        let found = ask(json!({"dataset": "records", "outcome": outcome}));
        assert_eq!(found["total"], 1);
        found["items"][0].clone()
    };
    assert_eq!(only("only-this")["name"], "NEW-1");
    assert_eq!(only("only-other")["name"], gone);
    let pair = only("different");
    assert_eq!(pair["name"], changed);
    let detail = app.ask(
        "compareRecord",
        json!({"session": this, "other": other, "view": VIEW, "dataset": "records",
            "this": pair["this"], "otherRow": pair["other"]}),
    );
    let differences = detail["differences"].as_array().unwrap();
    assert_eq!(differences.len(), 1, "{detail:#}");
    assert_eq!(differences[0]["this"], "A new sentence.");
    assert_eq!(
        differences[0]["place"],
        json!(["Supplementary risk information"])
    );
    assert_eq!(detail["address"], format!("/{LIST}/4"));
    let found = ask(json!({"dataset": "records", "search": "new-"}));
    assert_eq!(found["total"], 1);

    let rest = ask(json!({}));
    let rest = rest["differences"].as_array().unwrap();
    assert_eq!(rest.len(), 1, "{rest:?}");
    assert_eq!(rest[0]["place"], json!(["Report period", "To"]));

    // Without a view the whole file is compared at once.
    let args = json!({"session": this, "other": other});
    let whole = app.ask("compare", args);
    assert!(whole["differences"].as_array().unwrap().len() > 3);
}

#[test]
fn two_versions_of_a_plan_add_up() {
    let folder = "library/Aster Example Cloud/SSP";
    let [old, new] = ["07", "10"].map(|m| fixture(&format!("{folder}/ssp-2026-{m}.json")));
    let app = start(&[("Example/SSP/07.json", &old), ("Example/SSP/10.json", &new)]);
    let (this, other) = (
        app.open("Example/SSP/10.json"),
        app.open("Example/SSP/07.json"),
    );
    let view = "builtin:oscal/ssp";
    let about = app.ask("view", json!({"session": this, "view": view}));
    let mut differs = 0;
    for dataset in about["datasets"].as_array().unwrap() {
        let id = &dataset["id"];
        let count = |session: &Value| {
            let args = json!({"session": session, "view": view, "dataset": id});
            app.ask("rows", args)["all"].as_u64().unwrap()
        };
        for without in [false, true] {
            let args = json!({"session": this, "other": other, "view": view, "dataset": id,
                "withoutUuids": without, "count": 500});
            let found = app.ask("compare", args);
            let number = |name: &str| found[name].as_u64().unwrap();
            let both = number("same") + number("different");
            assert_eq!(both + number("onlyThis"), count(&this), "{id}");
            assert_eq!(both + number("onlyOther"), count(&other), "{id}");
            differs += number("total");
            for pair in found["items"].as_array().unwrap().iter().take(20) {
                let args = json!({"session": this, "other": other, "view": view, "dataset": id,
                    "withoutUuids": without, "this": pair["this"], "otherRow": pair["other"]});
                let detail = app.ask("compareRecord", args);
                assert_ne!(detail["differences"], json!([]), "{id} {pair}");
            }
        }
    }
    assert!(differs > 0);
}

#[test]
fn a_file_without_the_rows_is_compared_as_empty() {
    let workbook = fixture("formats/workbook/plan.xlsx");
    let app = start(&[
        ("Example/A/a.csv", b"ID,Name\n1,x\n2,y\n"),
        ("Example/A/empty.csv", b"ID,Title\n"),
        ("Example/A/plan.xlsx", &workbook),
        ("Example/A/a.json", b"{\"a\": 1}"),
    ]);
    let open = |name: &str| app.open(&format!("Example/A/{name}"));
    let (this, other) = (open("a.csv"), open("empty.csv"));
    let args = json!({"session": this, "other": other, "view": "plain:csv",
        "dataset": "rows", "count": 10});
    let found = app.ask("compare", args);
    assert_eq!((&found["onlyThis"], &found["same"]), (&json!(2), &json!(0)));
    let detail = app.ask(
        "compareRecord",
        json!({"session": this, "other": other, "view": "plain:csv", "dataset": "rows",
            "this": 0, "otherRow": null}),
    );
    assert_eq!(detail["differences"].as_array().unwrap().len(), 2);
    // What is left over is the headings.
    let args = json!({"session": this, "other": other, "view": "plain:csv"});
    let rest = app.ask("compare", args);
    assert_eq!(
        rest["differences"][0]["place"],
        json!(["Columns", "Item 2"])
    );

    let args = json!({"session": open("plan.xlsx"), "other": open("a.json")});
    let failed = app.service.call("compare", args);
    assert_eq!(failed.unwrap_err().code, "other-format");
}

#[test]
fn files_that_cannot_be_compared_say_so() {
    let app = start(&[
        ("Example/A/a.json", b"{\"a\": 1}"),
        ("Example/A/b.xml", b"<a>1</a>"),
        ("Example/A/c.yaml", b"a: 2"),
        ("Example/A/d.csv", b"ID,Name\n1,x\n2,y\n"),
        ("Example/A/e.csv", b"ID,Name\n2,z\n1,x\n"),
        ("Example/A/f.xml", b"<a b='1'>1</a>"),
    ]);
    let open = |name: &str| app.open(&format!("Example/A/{name}"));
    let of = |this: &str, other: &str| json!({"session": open(this), "other": open(other)});
    let failed = app.service.call("compare", of("a.json", "b.xml"));
    assert_eq!(failed.unwrap_err().code, "other-format");
    let found = app.ask("compare", of("a.json", "c.yaml"));
    let only = &found["differences"][0];
    assert_eq!((&only["this"], &only["other"]), (&json!("1"), &json!("2")));
    let found = app.ask("compare", of("b.xml", "f.xml"));
    assert_eq!(found["differences"][0]["place"], json!(["A", "B"]));

    let mut args = of("d.csv", "e.csv");
    args["view"] = json!("plain:csv");
    args["dataset"] = json!("rows");
    args["count"] = json!(10);
    let found = app.ask("compare", args);
    assert_eq!(
        (&found["same"], &found["different"]),
        (&json!(1), &json!(1))
    );
    assert_eq!(found["items"][0]["name"], "2");
}
