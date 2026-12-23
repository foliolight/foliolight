// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Links to an item in another file of the same system.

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
        Some(self.0.join("One/POAM/poam-2026-08.json"))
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
    library: Value,
    _folder: tempfile::TempDir,
}

fn start(files: &[(&str, &str)]) -> App {
    let folder = tempfile::tempdir().unwrap();
    for (name, content) in files {
        let path = folder.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    let host = Arc::new(Fixed(folder.path().to_path_buf()));
    let service = Service::new(host, Folders::default());
    let library = service.call("chooseLibrary", json!({})).unwrap()["library"].clone();
    App {
        service,
        library,
        _folder: folder,
    }
}

impl App {
    fn open(&self, path: &str) -> Value {
        let args = json!({"library": self.library, "path": path});
        self.service.call("open", args).unwrap()["session"].clone()
    }

    fn ask(&self, session: &Value, command: &str, mut args: Value) -> Result<Value, String> {
        args["session"] = session.clone();
        for _ in 0..200 {
            match self.service.call(command, args.clone()) {
                Err(failure) if failure.code == "still-opening" => {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Ok(answer) => return Ok(answer),
                Err(failure) => return Err(failure.code),
            }
        }
        panic!("{command} never finished");
    }

    fn file(&self, from: &str, same_period: bool) -> Result<String, String> {
        let args = json!({"documentType": "ssp", "samePeriod": same_period});
        let found = self.ask(&self.open(from), "otherFile", args)?;
        Ok(found["path"].as_str().unwrap().to_owned())
    }

    fn item(&self, path: &str, kind: &str, id: &str) -> Value {
        let args = json!({"idKind": kind, "id": id});
        self.ask(&self.open(path), "otherItem", args).unwrap()["address"].clone()
    }
}

const SSP: &str = r#"{"system-security-plan": {"control-implementation": {"implemented-requirements": [
    {"uuid": "11111111-1111-4111-8111-111111111111", "control-id": "ac-20"},
    {"uuid": "22222222-2222-4222-8222-222222222222", "control-id": "ac-2"},
    {"uuid": "33333333-3333-4333-8333-333333333333", "control-id": "ac-2.4", "by": "ac-9"}]}}}"#;
const LIST: &str = "/system-security-plan/control-implementation/implemented-requirements";

fn library() -> App {
    start(&[
        ("One/POAM/poam-2026-08.json", "{}"),
        ("One/POAM/poam-2020-01.json", "{}"),
        ("One/SSP/ssp-2026-07.json", SSP),
        ("One/SSP/old/ssp-2026-01.json", SSP),
        ("One/SSP/ssp-2026-10.json", SSP),
        ("Two/SSP/ssp-2027-01.json", SSP),
        ("Three/POAM/poam.json", "{}"),
        ("loose.json", "{}"),
    ])
}

#[test]
fn the_other_file_is_of_the_same_system() {
    let app = library();
    let poam = "One/POAM/poam-2026-08.json";
    assert_eq!(app.file(poam, false).unwrap(), "One/SSP/ssp-2026-10.json");
    // Closest in time, and not newer.
    assert_eq!(app.file(poam, true).unwrap(), "One/SSP/ssp-2026-07.json");
    let old = app.file("One/POAM/poam-2020-01.json", true);
    assert_eq!(old, Err("other-none-then".into()));
    assert_eq!(
        app.file("Three/POAM/poam.json", false),
        Err("other-none".into())
    );

    // The version someone chose as current counts.
    let pin = json!({"library": app.library, "path": "One/SSP/ssp-2026-07.json", "pinned": true});
    app.service.call("pin", pin).unwrap();
    assert_eq!(app.file(poam, false).unwrap(), "One/SSP/ssp-2026-07.json");

    // A type is only compared, never used as a path.
    for odd in ["../Two/SSP", "\\\\server\\share", "/etc"] {
        let args = json!({"documentType": odd});
        let found = app.ask(&app.open(poam), "otherFile", args);
        assert_eq!(found, Err("other-none".into()), "{odd}");
    }
}

#[test]
fn a_file_opened_by_itself_has_no_others() {
    let app = library();
    let place = app.service.call("chooseFile", json!({})).unwrap();
    let session = app.service.call("open", place).unwrap()["session"].clone();
    let found = app.ask(&session, "otherFile", json!({"documentType": "SSP"}));
    assert_eq!(found, Err("other-loose".into()));
}

#[test]
fn items_are_found_by_their_identifier() {
    let app = library();
    let ssp = "One/SSP/ssp-2026-10.json";
    let control = |id: &str| app.item(ssp, "oscal-control-id", id);
    for id in ["ac-2", "AC-2", "AC-02"] {
        assert_eq!(control(id), format!("{LIST}/1"), "{id}");
    }
    assert_eq!(control("AC-2(4)"), format!("{LIST}/2"));
    assert_eq!(control("ac-20"), format!("{LIST}/0"));
    // Mentioned under another name, or not at all.
    for id in ["ac-9", "ac-3", "", "..\\..\\x", "\\\\server\\share"] {
        assert_eq!(control(id), Value::Null, "{id}");
    }
    let uuid = "22222222-2222-4222-8222-222222222222";
    assert_eq!(app.item(ssp, "oscal-uuid", uuid), format!("{LIST}/1"));
    let place = format!("#{LIST}/2");
    assert_eq!(app.item(ssp, "json-pointer", &place), format!("{LIST}/2"));
    assert_eq!(app.item(ssp, "json-pointer", "/no/such"), Value::Null);
}

#[test]
fn a_record_is_found_by_the_key_of_a_view() {
    let report = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/formats/vulnerability-detail-report/valid.json"),
    )
    .unwrap();
    let app = start(&[("One/SSP/report.json", &report)]);
    let value: Value = serde_json::from_str(&report).unwrap();
    let list = value["vulnerabilities"].as_array().unwrap();
    let last = list.len() - 1;
    let id = list[last].as_object().unwrap().values().next().unwrap();
    let found = app.item("One/SSP/report.json", "record-key", id.as_str().unwrap());
    assert_eq!(found, format!("/vulnerabilities/{last}"));
}
