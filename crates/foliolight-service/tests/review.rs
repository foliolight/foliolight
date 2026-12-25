// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Review files through the service, the way the window uses it.

#![allow(clippy::unwrap_used)]

use foliolight_service::{Folders, Host, Service};
use serde_json::{Value, json};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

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

fn format(name: &str, file: &str) -> Vec<u8> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/formats");
    std::fs::read(root.join(name).join(file)).unwrap()
}

fn report(file: &str) -> Vec<u8> {
    format("vulnerability-detail-report", file)
}

impl App {
    fn start(files: &[(&str, &[u8])]) -> Self {
        Self::with_settings(files, None)
    }

    /// Start with a settings file someone wrote by hand.
    fn with_settings(files: &[(&str, &[u8])], settings: Option<&str>) -> Self {
        let folder = tempfile::tempdir().unwrap();
        if let Some(settings) = settings {
            let data = folder.path().join("data");
            std::fs::create_dir_all(&data).unwrap();
            std::fs::write(data.join(foliolight_core::config::FILE), settings).unwrap();
        }
        let library = folder.path().join("library");
        std::fs::create_dir_all(&library).unwrap();
        let folders = Folders {
            data: Some(folder.path().join("data")),
            ..Folders::default()
        };
        let service = Service::new(Arc::new(Fixed(library)), folders);
        let added = service.call("chooseLibrary", json!({})).unwrap();
        let library = added["library"].as_str().unwrap().to_owned();
        let app = Self {
            service,
            library,
            folder,
        };
        for (path, content) in files {
            app.put(path, content);
        }
        app
    }

    fn put(&self, path: &str, content: &[u8]) {
        let path = self.folder.path().join("library").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    fn call(&self, command: &str, args: Value) -> Value {
        self.service.call(command, args).unwrap()
    }

    fn pending(&self) -> Value {
        self.call("reviewPending", json!({"library": self.library}))["systems"].take()
    }

    /// Start a review and wait for it to finish.
    fn review(&self) -> Value {
        let job = self.call("reviewStart", json!({"library": self.library}))["job"].clone();
        self.status(&job)
    }

    fn status(&self, job: &Value) -> Value {
        // Only to catch a review that hangs. A debug build on a slow machine
        // needs well over ten seconds for two thousand reports.
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(120) {
            let found = self.call("reviewStatus", json!({"job": job}));
            if found["running"] == false {
                return found;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the review never finished");
    }

    /// The view bound to the folder of a file, with the pattern used.
    fn bound(&self, path: &str) -> (Value, Value) {
        let args = json!({"library": self.library, "path": path});
        let session = self.call("open", args)["session"].clone();
        for _ in 0..100 {
            let found = self.call("views", json!({"session": session}));
            if found["waiting"] != true {
                let bound = &found["bound"];
                return (bound["view"].clone(), bound["pattern"].clone());
            }
        }
        panic!("views never finished");
    }

    fn snapshot(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let mut found = Vec::new();
        let mut waiting = vec![self.folder.path().join("library")];
        while let Some(folder) = waiting.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    waiting.push(path);
                } else {
                    let bytes = std::fs::read(&path).unwrap();
                    found.push((path, bytes));
                }
            }
        }
        found.sort();
        found
    }
}

/// The row for a folder with a status.
fn row<'r>(review: &'r Value, folder: &str, status: &str) -> &'r Value {
    let rows = review["rows"].as_array().unwrap();
    let found = rows
        .iter()
        .find(|r| r["folder"] == folder && r["status"] == status);
    found.unwrap_or_else(|| panic!("no {status} row for {folder} in {review:#}"))
}

#[test]
fn a_new_system_is_checked_and_confirmed_once() {
    let app = App::start(&[
        ("Aster/VDR/vdr-2026-09.json", &report("valid.json")),
        ("Aster/VDR/vdr-2026-10.json", &report("valid.json")),
        ("Aster/VDR/draft.json", &report("missing-field.json")),
        ("Aster/VDR/notes.json", br#"{"note": "nothing known"}"#),
        ("Aster/Broken/broken.json", br#"{"a": "#),
    ]);
    assert_eq!(app.pending()[0]["name"], "Aster");
    assert_eq!(app.pending()[0]["newSystem"], true);
    let before = app.snapshot();

    let review = app.review();
    assert_eq!(review["total"], 5);
    assert_eq!(review["checked"], 5);
    let green = row(&review, "VDR", "matches");
    assert_eq!(green["count"], 2);
    let view = green["views"][0]["id"].clone();
    let amber = row(&review, "VDR", "looks-like");
    assert_eq!(
        amber["recognition"]["formats"][0]["differences"][0]["kind"],
        "missing"
    );
    row(&review, "VDR", "not-recognized");
    assert_eq!(
        row(&review, "Broken", "not-recognized")["reason"],
        "unreadable"
    );

    // Only the green rows are accepted, and only for their files.
    app.call("reviewConfirm", json!({"job": review["job"]}));
    let (chosen, pattern) = app.bound("Aster/VDR/vdr-2026-10.json");
    assert_eq!(chosen, view);
    assert_eq!(pattern, "vdr-*-*.json");
    assert_eq!(app.bound("Aster/VDR/notes.json").0, Value::Null);
    assert_eq!(app.bound("Aster/VDR/draft.json").0, Value::Null);
    // The amber and grey rows still wait, so the system is still new.
    assert!(!app.pending().as_array().unwrap().is_empty());

    let after = app.call("reviewStatus", json!({"job": review["job"]}));
    for r in after["rows"].as_array().unwrap() {
        if r["status"] != "matches" {
            let args = json!({"job": review["job"], "row": r["id"], "view": null});
            app.call("reviewDecide", args);
        }
    }
    assert_eq!(app.pending(), json!([]));
    assert_eq!(app.snapshot(), before, "nothing is written in the library");
}

#[test]
fn a_folder_of_one_format_is_bound_as_a_whole() {
    let app = App::start(&[("Aster/VDR/vdr-2026-10.json", &report("valid.json"))]);
    let review = app.review();
    app.call("reviewConfirm", json!({"job": review["job"]}));
    let (view, pattern) = app.bound("Aster/VDR/vdr-2026-10.json");
    assert_ne!(view, Value::Null);
    assert_eq!(pattern, Value::Null);
    assert_eq!(app.pending(), json!([]));

    // A new folder in a known system is new. A new file in a known folder is not.
    app.put("Aster/VDR/vdr-2026-11.json", &report("valid.json"));
    assert_eq!(app.pending(), json!([]));
    app.put(
        "Aster/Decisions/d.json",
        &format("security-decision-record", "valid.json"),
    );
    let pending = app.pending();
    assert_eq!(pending[0]["folders"], json!(["Decisions"]));
    assert_eq!(pending[0]["newSystem"], false);
    assert_eq!(app.review()["total"], 1);
}

#[test]
fn files_beside_folders_never_get_a_rule_for_the_whole_system() {
    let app = App::start(&[
        ("Aster/overview.json", &report("valid.json")),
        ("Aster/Other/other.json", br#"{"note": "nothing known"}"#),
    ]);
    let review = app.review();
    app.call("reviewConfirm", json!({"job": review["job"]}));
    assert_eq!(app.bound("Aster/overview.json").1, "overview.json");
    assert_eq!(app.bound("Aster/Other/other.json").0, Value::Null);
}

#[test]
fn skipping_stops_the_question_and_chooses_nothing() {
    let app = App::start(&[("Aster/VDR/vdr-2026-10.json", &report("valid.json"))]);
    let review = app.review();
    app.call("reviewSkip", json!({"job": review["job"]}));
    assert_eq!(app.pending(), json!([]));
    assert_eq!(app.bound("Aster/VDR/vdr-2026-10.json").0, Value::Null);
}

#[test]
fn a_cancelled_review_is_asked_again() {
    let app = App::start(&[("Aster/VDR/vdr-2026-10.json", &report("valid.json"))]);
    let job = app.call("reviewStart", json!({"library": app.library}))["job"].clone();
    app.call("reviewCancel", json!({"job": job}));
    let review = app.status(&job);
    assert_eq!(review["cancelled"], true);
    if review["checked"] == 0 {
        app.call("reviewSkip", json!({"job": job}));
        assert!(!app.pending().as_array().unwrap().is_empty());
    }
}

#[test]
fn a_view_that_is_not_installed_cannot_be_chosen() {
    let app = App::start(&[("Aster/VDR/vdr-2026-10.json", &report("valid.json"))]);
    let review = app.review();
    let args = json!({"job": review["job"], "row": 0, "view": "builtin:none"});
    assert_eq!(
        app.service.call("reviewDecide", args).unwrap_err().code,
        "no-view"
    );
    let old = app.service.call("reviewStatus", json!({"job": 999_999}));
    assert_eq!(old.unwrap_err().code, "no-review");
}

#[test]
fn files_beyond_the_limit_do_not_keep_a_system_waiting() {
    let app = App::start(&[]);
    for n in 0..2001 {
        app.put(&format!("Example/Logs/entry-{n:04}.json"), b"{}");
    }
    let found = app.review();
    assert_eq!(found["total"], 2000);
    assert_eq!(found["left"], 1);
    app.call("reviewSkip", json!({"job": found["job"]}));
    assert_eq!(app.pending(), json!([]));
}

#[test]
fn confirming_matches_leaves_an_undecided_near_miss_alone() {
    // Both rows suggest the same view, and their names look alike.
    let app = App::start(&[
        ("Aster/VDR/vdr-2026-09.json", &report("valid.json")),
        ("Aster/VDR/vdr-2026-10.json", &report("missing-field.json")),
    ]);
    let review = app.review();
    app.call("reviewConfirm", json!({"job": review["job"]}));
    assert_eq!(
        app.bound("Aster/VDR/vdr-2026-09.json").1,
        "vdr-2026-09.json"
    );
    assert_eq!(app.bound("Aster/VDR/vdr-2026-10.json").0, Value::Null);
    app.call("reviewSkip", json!({"job": review["job"]}));
    assert_eq!(app.bound("Aster/VDR/vdr-2026-10.json").0, Value::Null);
}

#[test]
fn a_rule_for_a_name_does_not_reach_folders_below() {
    let unknown: &[u8] = br#"{"note": "nothing known"}"#;
    let app = App::start(&[
        ("Aster/report.json", &report("valid.json")),
        ("Aster/Other/report.json", unknown),
        ("Cobalt/VDR/report.json", &report("valid.json")),
        ("Cobalt/VDR/Archive/report.json", unknown),
    ]);
    let review = app.review();
    app.call("reviewConfirm", json!({"job": review["job"]}));
    assert_ne!(app.bound("Aster/report.json").0, Value::Null);
    assert_eq!(app.bound("Aster/Other/report.json").0, Value::Null);
    assert_ne!(app.bound("Cobalt/VDR/report.json").0, Value::Null);
    assert_eq!(app.bound("Cobalt/VDR/Archive/report.json").0, Value::Null);
}

#[test]
fn files_left_unchecked_are_not_bound() {
    let app = App::start(&[]);
    let valid = report("valid.json");
    for n in 0..2000 {
        app.put(&format!("Aster/VDR/vdr-{n:04}.json"), &valid);
    }
    app.put("Aster/VDR/vdr-9999.json", br#"{"note": "nothing known"}"#);
    let review = app.review();
    assert_eq!(review["left"], 1);
    app.call("reviewConfirm", json!({"job": review["job"]}));
    assert_ne!(app.bound("Aster/VDR/vdr-0000.json").0, Value::Null);
    assert_eq!(app.bound("Aster/VDR/vdr-9999.json").0, Value::Null);
}

#[test]
fn a_view_already_chosen_is_not_replaced() {
    // The library in these tests gets the ID "library".
    let settings = "apiVersion: foliolight/config/v1
kind: Config
schemaBindings:
  - match: { library: library, csp: Aster, fileGlob: special.json }
    schema: user/mine
";
    let app = App::with_settings(
        &[
            ("Aster/VDR/special.json", &report("valid.json")),
            ("Aster/VDR/vdr-2026-10.json", &report("valid.json")),
        ],
        Some(settings),
    );
    assert_eq!(app.bound("Aster/VDR/special.json").0, "user/mine");
    let review = app.review();
    assert_eq!(review["total"], 1);
    app.call("reviewConfirm", json!({"job": review["job"]}));
    assert_ne!(app.bound("Aster/VDR/vdr-2026-10.json").0, Value::Null);
    assert_eq!(app.bound("Aster/VDR/special.json").0, "user/mine");
}

/// Windows lets anyone mark a file as offline, as a sync client does.
#[cfg(windows)]
#[test]
fn a_cloud_only_file_is_skipped_unread() {
    let app = App::start(&[("Aster/VDR/vdr-2026-10.json", &report("valid.json"))]);
    let path = app.folder.path().join("library/Aster/VDR/vdr-2026-10.json");
    let done = std::process::Command::new("attrib")
        .arg("+O")
        .arg(&path)
        .status();
    assert!(done.unwrap().success());
    let review = app.review();
    assert_eq!(row(&review, "VDR", "skipped")["reason"], "cloud-only");
    app.call("reviewConfirm", json!({"job": review["job"]}));
    assert_eq!(app.pending(), json!([]));
}
