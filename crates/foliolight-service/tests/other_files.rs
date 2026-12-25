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
    folder: tempfile::TempDir,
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
        folder,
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

#[test]
fn systems_two_folders_deep_stay_apart() {
    let rules = "apiVersion: foliolight/library/v1\ncspFolders: {depth: 2}\n";
    let app = start(&[
        ("foliolight-library.yaml", rules),
        ("Agency/A/POAM/poam-2026-10.json", "{}"),
        ("Agency/A/SSP/ssp-2026-07.json", SSP),
        ("Agency/B/SSP/ssp-2027-01.json", SSP),
        ("Agency/notes.json", "{}"),
    ]);
    let found = app.file("Agency/A/POAM/poam-2026-10.json", false);
    assert_eq!(found.unwrap(), "Agency/A/SSP/ssp-2026-07.json");
    assert_eq!(
        app.file("Agency/notes.json", false),
        Err("other-loose".into())
    );
}

#[test]
#[cfg(unix)]
fn a_link_into_another_system_is_not_followed() {
    let mut app = start(&[
        ("One/POAM/poam-2026-10.json", "{}"),
        ("One/SSP/kept/ssp-2026-07.json", SSP),
        ("Two/SSP/ssp-2027-01.json", SSP),
        ("Two/more/ssp-2027-02.json", SSP),
    ]);
    let root = app.folder.path().to_path_buf();
    // Only the settings can turn this on.
    let set = tempfile::tempdir().unwrap();
    let config = json!({"libraries": [
        {"id": "sample", "name": "Sample", "path": root, "followLinks": "within-root"}]});
    std::fs::write(set.path().join("config.yaml"), config.to_string()).unwrap();
    let folders = Folders {
        data: Some(set.path().to_path_buf()),
        ..Folders::default()
    };
    app.service = Service::new(Arc::new(Fixed(root.clone())), folders);
    app.library = json!("sample");
    let link = |to: &str, from: &str| std::os::unix::fs::symlink(root.join(to), root.join(from));
    link("Two/SSP/ssp-2027-01.json", "One/SSP/ssp-2027-01.json").unwrap();
    link("Two/more", "One/SSP/more").unwrap();
    let found = app.file("One/POAM/poam-2026-10.json", false);
    assert_eq!(found.unwrap(), "One/SSP/kept/ssp-2026-07.json");
    // One that stays in the system is followed.
    link("One/SSP/kept/ssp-2026-07.json", "One/SSP/ssp-2026-09.json").unwrap();
    let found = app.file("One/POAM/poam-2026-10.json", false);
    assert_eq!(found.unwrap(), "One/SSP/ssp-2026-09.json");
}

#[test]
fn each_folder_has_its_own_current_file() {
    let app = library();
    let pin =
        json!({"library": app.library, "path": "One/SSP/old/ssp-2026-01.json", "pinned": true});
    app.service.call("pin", pin).unwrap();
    let poam = "One/POAM/poam-2026-08.json";
    assert_eq!(app.file(poam, false).unwrap(), "One/SSP/ssp-2026-10.json");
}

#[test]
fn versions_of_the_same_day_are_in_order() {
    let app = start(&[
        ("One/POAM/poam-2026-08.json", "{}"),
        ("One/SSP/ssp-v2.json", DATED),
        ("One/SSP/ssp-v10.json", DATED),
    ]);
    let found = app.file("One/POAM/poam-2026-08.json", true);
    assert_eq!(found.unwrap(), "One/SSP/ssp-v10.json");
}

const DATED: &str =
    r#"{"system-security-plan": {"metadata": {"last-modified": "2026-07-01T00:00:00Z"}}}"#;

#[test]
fn controls_are_found_however_they_are_written() {
    let plan = |id: &str| {
        // Another item with this `id` comes first and is not a control.
        format!(
            r#"{{"system-security-plan": {{"metadata": {{"roles": [{{"id": "{id}"}}, {{"id": "ac-2.4"}}]}},
            "control-implementation": {{"implemented-requirements": [
              {{"control-id": "AC-2(1)"}}, {{"control-id":
                "{id}"}}]}}}}}}"#
        )
    };
    for written in [
        "AC-2(4)",
        "AC-02(04)",
        "AC-2 (4)",
        "ac-2.4",
        "ac-2.04",
        "Ac-02 ( 4 )",
    ] {
        let app = start(&[("One/SSP/a.json", &plan(written))]);
        for asked in ["ac-2.4", "AC-2(4)", "AC-02 (04)"] {
            let found = app.item("One/SSP/a.json", "oscal-control-id", asked);
            assert_eq!(found, format!("{LIST}/1"), "{asked} in {written}");
        }
        let found = app.item("One/SSP/a.json", "oscal-control-id", "ac-2");
        assert_eq!(found, Value::Null, "{written}");
    }

    let catalog = r#"{"catalog": {"params": [{"id": "ac-2"}], "groups": [{"id": "ac", "controls": [
        {"id": "ac-2", "title": "Accounts"}]}]}}"#;
    let xml = r#"<system-security-plan xmlns="http://csrc.nist.gov/ns/oscal/1.0">
        <metadata><role id="ac-2"/></metadata><control-implementation>
        <implemented-requirement uuid="22222222-2222-4222-8222-222222222222" control-id="ac-02"/>
        </control-implementation></system-security-plan>"#;
    let yaml = "system-security-plan:\n  control-implementation:\n    implemented-requirements:\n      - control-id: ac-1\n      - control-id: AC-02\n";
    let app = start(&[
        ("One/SSP/a.json", catalog),
        ("One/SSP/a.xml", xml),
        ("One/SSP/a.yaml", yaml),
    ]);
    let control = |path: &str| app.item(path, "oscal-control-id", "AC-2");
    assert_eq!(control("One/SSP/a.json"), "/catalog/groups/0/controls/0");
    assert_eq!(control("One/SSP/a.yaml"), format!("{LIST}/1"));
    let found = control("One/SSP/a.xml");
    let found = found.as_str().unwrap();
    assert!(found.contains("implemented-requirement"), "{found}");
    let uuid = "22222222-2222-4222-8222-222222222222";
    assert_eq!(app.item("One/SSP/a.xml", "oscal-uuid", uuid), found);
}

#[test]
fn a_place_without_a_step_is_not_an_item() {
    let app = library();
    for id in ["#", "##", "system-security-plan"] {
        let found = app.item("One/SSP/ssp-2026-10.json", "json-pointer", id);
        assert_eq!(found, Value::Null, "{id}");
    }
}

#[test]
fn a_view_that_is_missing_or_names_no_records_is_said_so() {
    let app = start(&[("One/SSP/a.json", r#"{"list": [{"name": "x"}]}"#)]);
    let session = app.open("One/SSP/a.json");
    let mut args = json!({"idKind": "record-key", "id": "x"});
    let found = app.ask(&session, "otherItem", args.clone());
    assert_eq!(found, Err("other-no-view".into()));
    args["view"] = json!("nobody/nothing");
    let found = app.ask(&session, "otherItem", args);
    assert_eq!(found, Err("other-view-missing".into()));
}

#[test]
fn the_types_of_the_library_are_offered() {
    let app = library();
    let types = app
        .ask(
            &app.open("One/POAM/poam-2026-08.json"),
            "otherTypes",
            json!({}),
        )
        .unwrap();
    let types = types.as_array().unwrap();
    assert!(
        types
            .iter()
            .any(|t| t["id"] == "SSP" && t["label"].is_string())
    );
}
