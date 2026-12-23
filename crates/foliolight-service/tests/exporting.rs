// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Exports through the service: what is written, and where it may go.

#![allow(clippy::unwrap_used)]

use foliolight_service::{Folders, Host, Service};
use serde_json::{Value, json};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const VIEW: &str = "foliolight/vulnerability-detail-report";

#[derive(Default)]
struct Saving {
    library: PathBuf,
    save: Mutex<Option<PathBuf>>,
    asked: Mutex<Vec<(String, Option<PathBuf>)>>,
}

impl Host for Saving {
    fn choose_folder(&self) -> Option<PathBuf> {
        Some(self.library.clone())
    }
    fn choose_file(&self) -> Option<PathBuf> {
        None
    }
    fn choose_save(&self, name: &str, folder: Option<&Path>) -> Option<PathBuf> {
        let asked = (name.to_owned(), folder.map(Path::to_owned));
        self.asked.lock().unwrap().push(asked);
        self.save.lock().unwrap().clone()
    }
    fn open(&self, _: &Path) -> io::Result<()> {
        Ok(())
    }
    fn reveal(&self, _: &Path) -> io::Result<()> {
        Ok(())
    }
    fn downloads(&self) -> Option<PathBuf> {
        Some(PathBuf::from("downloads"))
    }
}

struct App {
    service: Service,
    host: Arc<Saving>,
    session: Value,
    folder: tempfile::TempDir,
}

const SOURCE: &str = "Example/VDR/report-2026-10.json";

fn start(content: &[u8]) -> App {
    let folder = tempfile::tempdir().unwrap();
    let library = folder.path().join("library");
    let source = library.join(SOURCE);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, content).unwrap();
    std::fs::create_dir(folder.path().join("out")).unwrap();
    let host = Arc::new(Saving {
        library,
        ..Saving::default()
    });
    let folders = Folders {
        data: Some(folder.path().join("data")),
        ..Folders::default()
    };
    let service = Service::new(host.clone(), folders);
    let added = service.call("chooseLibrary", json!({})).unwrap();
    let args = json!({"library": added["library"], "path": SOURCE});
    let session = service.call("open", args).unwrap()["session"].clone();
    App {
        service,
        host,
        session,
        folder,
    }
}

fn report() -> Vec<u8> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/formats");
    std::fs::read(root.join("vulnerability-detail-report/valid.json")).unwrap()
}

impl App {
    fn call(&self, command: &str, args: Value) -> Result<Value, String> {
        for _ in 0..100 {
            let answer = self.service.call(command, args.clone());
            let answer = answer.map_err(|f| f.code)?;
            if answer["waiting"] != true && answer["done"] != false {
                return Ok(answer);
            }
        }
        panic!("{command} never finished");
    }

    /// Ask to export the records table to a path under the test folder.
    fn export(&self, to: &str, changes: Value) -> Result<Value, String> {
        *self.host.save.lock().unwrap() = Some(self.folder.path().join(to));
        let view = self.call("view", json!({"session": self.session, "view": VIEW}))?;
        let pages = view["layout"]["pages"].as_array().unwrap();
        let mut sections = pages
            .iter()
            .flat_map(|p| p["sections"].as_array().unwrap().iter());
        let table = sections.find(|s| s["layout"] == "table").unwrap();
        let mut args = json!({
            "session": self.session, "view": VIEW, "name": "Vulnerabilities",
            "format": "csv", "section": table["id"],
            "question": {"view": VIEW, "dataset": table["dataset"]},
        });
        let all = args.as_object_mut().unwrap();
        all.extend(changes.as_object().unwrap().clone());
        self.call("export", args)
    }

    fn finish(&self, started: &Value) -> Result<Value, String> {
        self.call("exportStatus", json!({"job": started["job"]}))
    }

    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.folder.path().join(path)).unwrap()
    }

    fn files(&self, folder: &str) -> usize {
        std::fs::read_dir(self.folder.path().join(folder))
            .unwrap()
            .count()
    }
}

#[test]
fn a_table_as_csv_with_its_source() {
    let app = start(&report());
    let started = app
        .export(
            "out/list",
            json!({"about": true, "filters": ["Overdue: Yes"], "short": "Overdue Yes"}),
        )
        .unwrap();
    let done = app.finish(&started).unwrap();
    let all = serde_json::from_slice::<Value>(&report()).unwrap();
    let all = all["vulnerabilities"].as_array().unwrap().len();
    assert_eq!(done["rows"], all);
    let text = app.read("out/list.csv");
    let mut csv = csv::Reader::from_reader(text.trim_start_matches('\u{feff}').as_bytes());
    assert!(csv.headers().unwrap().iter().any(|h| h == "Tracking ID"));
    assert_eq!(csv.records().map(Result::unwrap).count(), all);
    assert!(text.contains("Not stated"));
    let about = app.read("out/list.about.txt");
    for part in [
        "report-2026-10.json",
        "Filters: Overdue: Yes",
        "not an official record",
    ] {
        assert!(about.contains(part), "{about}");
    }
    let hash = about.lines().find(|l| l.starts_with("SHA-256")).unwrap();
    assert_eq!(hash.trim().rsplit(' ').next().unwrap().len(), 64);
    let (name, folder) = app.host.asked.lock().unwrap()[0].clone();
    assert!(name.starts_with("report-2026-10 - "), "{name}");
    assert!(
        name.ends_with(" - Vulnerabilities - Overdue Yes.csv"),
        "{name}"
    );
    assert_eq!(folder, Some(PathBuf::from("downloads")));
}

#[test]
fn raw_values_and_all_fields_as_xlsx() {
    let app = start(&report());
    let few = app.export("out/few.csv", json!({})).unwrap();
    app.finish(&few).unwrap();
    let changes = json!({"format": "xlsx", "raw": true, "allFields": true});
    let started = app.export("out/all.xlsx", changes).unwrap();
    app.finish(&started).unwrap();
    let file = std::fs::File::open(app.folder.path().join("out/all.xlsx")).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    let mut sheet = String::new();
    let mut part = zip.by_name("xl/worksheets/sheet1.xml").unwrap();
    part.read_to_string(&mut sheet).unwrap();
    assert!(!sheet.contains("Not stated") && !sheet.contains("<f"));
    let wide = sheet.split("</row>").next().unwrap().matches("<c ").count();
    let text = app.read("out/few.csv");
    assert!(wide > text.lines().next().unwrap().split(',').count());
}

#[test]
fn package_files_are_never_replaced() {
    let app = start(&report());
    let own = format!("library/{SOURCE}");
    let before = app.read(&own);
    // Its own name, with and without the ending that is added.
    let inside = app
        .export("library/Example/VDR/new.csv", json!({}))
        .unwrap();
    assert_eq!(inside["ask"], "inside-library");
    assert_eq!(app.files("library/Example/VDR"), 1);
    // Another number, or a second use, starts nothing.
    let wrong = app.call("exportAnyway", json!({"job": 0}));
    assert_eq!(wrong, Err("closed".into()));
    let inside = app
        .export("library/Example/VDR/new.csv", json!({}))
        .unwrap();
    let job = json!({"job": inside["job"]});
    let started = app.call("exportAnyway", job.clone()).unwrap();
    app.finish(&started).unwrap();
    assert_eq!(app.call("exportAnyway", job), Err("closed".into()));
    let again = app.export("library/Example/VDR/new.csv", json!({}));
    assert_eq!(again, Err("export-exists".into()));
    assert_eq!(app.read(&own), before);
}

#[test]
fn the_open_file_and_unasked_names_are_safe() {
    let csv = b"id,title\r\n1,First\r\n";
    let app = start(&report());
    let path = app.folder.path().join("library/Example/VDR/list.csv");
    std::fs::write(&path, csv).unwrap();
    let state = app.call("state", json!({})).unwrap();
    let library = &state["settings"]["libraries"][0]["id"];
    let args = json!({"library": library, "path": "Example/VDR/list.csv"});
    app.call("open", args).unwrap();
    let onto = app.export("library/Example/VDR/list.csv", json!({}));
    assert_eq!(onto, Err("export-source".into()));
    std::fs::write(app.folder.path().join("out/taken.csv"), csv).unwrap();
    // The dialog asked about "taken", not about "taken.csv".
    let unasked = app.export("out/taken", json!({}));
    assert_eq!(unasked, Err("export-exists".into()));
    let agreed = app.export("out/taken.csv", json!({})).unwrap();
    app.finish(&agreed).unwrap();
    assert!(app.read("out/taken.csv").contains("Tracking ID"));
}

#[test]
fn numbers_of_a_chart() {
    let app = start(&report());
    *app.host.save.lock().unwrap() = Some(app.folder.path().join("out/chart.csv"));
    let ask = |chart: Value| {
        let args = json!({"session": app.session, "view": VIEW, "name": "By rating",
            "format": "csv", "chart": chart});
        app.call("export", args)
    };
    let chart = json!({"headings": ["Rating", "Records"], "rows": [["=High", 3], ["Low", null]]});
    app.finish(&ask(chart).unwrap()).unwrap();
    assert_eq!(
        app.read("out/chart.csv"),
        "\u{feff}Rating,Records\r\n'=High,3\r\nLow,\r\n"
    );
    let name = app.host.asked.lock().unwrap()[0].0.clone();
    assert!(name.ends_with("By rating (chart data).csv"), "{name}");
    let uneven = json!({"headings": ["A"], "rows": [["1", "2"]]});
    assert_eq!(ask(uneven), Err("bad-request".into()));
}

#[test]
fn cancelled_or_turned_off_leaves_nothing() {
    let mut big: Value = serde_json::from_slice(&report()).unwrap();
    let one = big["vulnerabilities"][0].clone();
    big["vulnerabilities"] = json!(vec![one; 30_000]);
    let app = start(&serde_json::to_vec(&big).unwrap());
    let started = app
        .export("out/big.xlsx", json!({"format": "xlsx", "allFields": true}))
        .unwrap();
    app.call("exportCancel", json!({"job": started["job"]}))
        .unwrap();
    assert_eq!(app.finish(&started), Err("cancelled".into()));
    assert_eq!(app.files("out"), 0);
    let off = json!({"export.enabled": false});
    app.call("changeSettings", off).unwrap();
    let refused = app.export("out/big.csv", json!({}));
    assert_eq!(refused, Err("export-off".into()));
}

#[test]
fn only_its_own_description_is_replaced_with_a_file() {
    let app = start(&report());
    let out = app.folder.path().join("out");
    let first = app.export("out/list.csv", json!({"about": true})).unwrap();
    app.finish(&first).unwrap();
    // Saving over the same file again replaces both.
    let again = app.export("out/list.csv", json!({"about": true})).unwrap();
    app.finish(&again).unwrap();
    assert!(app.read("out/list.about.txt").contains("About this export"));

    std::fs::write(out.join("list.about.txt"), "notes someone wrote").unwrap();
    let refused = app.export("out/list.csv", json!({"about": true}));
    assert_eq!(refused, Err("export-exists".into()));
    assert_eq!(app.read("out/list.about.txt"), "notes someone wrote");
}
