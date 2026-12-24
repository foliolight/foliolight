// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Making, showing and saving views.

#![allow(clippy::unwrap_used)]

use foliolight_service::{Folders, Host, Service};
use serde_json::{Value, json};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

struct Fixed {
    library: PathBuf,
    save: Arc<Mutex<Option<PathBuf>>>,
}

impl Host for Fixed {
    fn choose_folder(&self) -> Option<PathBuf> {
        Some(self.library.clone())
    }
    fn choose_file(&self) -> Option<PathBuf> {
        None
    }
    fn choose_save(&self, _: &str, _: Option<&Path>) -> Option<PathBuf> {
        self.save.lock().unwrap().clone()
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
    session: Value,
    folder: tempfile::TempDir,
    save: Arc<Mutex<Option<PathBuf>>>,
}

const FILE: &str = "Example/Scans/scan 1.json";
const SCAN: &str = r#"{"findings": [
    {"id": "F-1", "state": "open", "due": "2026-01-02"},
    {"id": "F-2", "state": "done", "due": "2026-01-03"}]}"#;

fn start(content: &[u8]) -> App {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("library").join(FILE);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
    let save = Arc::new(Mutex::new(None));
    let host = Fixed {
        library: folder.path().join("library"),
        save: Arc::clone(&save),
    };
    let folders = Folders {
        data: Some(folder.path().join("data")),
        ..Folders::default()
    };
    let service = Service::new(Arc::new(host), folders);
    let library = service.call("chooseLibrary", json!({})).unwrap()["library"].clone();
    let args = json!({"library": library, "path": FILE});
    let session = service.call("open", args).unwrap()["session"].clone();
    App {
        service,
        session,
        folder,
        save,
    }
}

impl App {
    fn try_ask(&self, command: &str, mut args: Value) -> Result<Value, String> {
        args["session"] = self.session.clone();
        for _ in 0..100 {
            match self.service.call(command, args.clone()) {
                Ok(answer) if answer["waiting"] == true => {}
                Ok(answer) => return Ok(answer),
                Err(failure) => return Err(failure.code),
            }
        }
        panic!("{command} never finished");
    }

    fn ask(&self, command: &str, args: Value) -> Value {
        self.try_ask(command, args).unwrap()
    }

    fn show(&self, draft: &Value) -> Value {
        self.ask(
            "draftShow",
            json!({"view": draft["view"], "base": draft["base"]}),
        )
    }

    fn views(&self) -> PathBuf {
        self.folder.path().join("data/views")
    }
}

#[test]
fn a_draft_is_shown_changed_and_saved() {
    let app = start(SCAN.as_bytes());
    let mut draft = app.ask("draft", json!({}));
    assert_eq!(draft["view"]["metadata"]["id"], "local/scan-1");
    let shown = app.show(&draft);
    let id = shown["id"].as_str().unwrap().to_owned();
    assert_eq!(shown["errors"], json!([]));
    let layout = app.ask("view", json!({"view": id}));
    assert_eq!(layout["fit"]["outcome"], "fits");
    let rows = json!({"view": id, "dataset": "findings", "fields": ["state"], "count": 10});
    let rows = app.ask("rows", rows);
    assert_eq!(rows["rows"][1]["cells"], json!(["done"]));
    let table = layout["layout"]["pages"][0]["sections"][0]["id"].clone();
    let record = app.ask("record", json!({"view": id, "section": table, "row": 0}));
    assert_eq!(record["title"], "F-1");
    // A draft is not an installed view.
    assert_eq!(
        app.try_ask("bindView", json!({"view": id})),
        Err("no-view".into())
    );
    assert_eq!(app.ask("views", json!({}))["matching"], json!([]));

    // With a mistake the last draft stays on screen.
    draft["view"]["sections"][0]["columns"][0]["field"] = json!("nothing");
    let wrong = app.show(&draft);
    assert_eq!(wrong["id"], Value::Null);
    assert_eq!(wrong["errors"][0]["at"], "/sections/0/columns/0/field");
    assert!(app.ask("view", json!({"view": id})).is_object());
    let save = json!({"view": draft["view"]});
    assert_eq!(app.try_ask("draftSave", save), Err("view-mistakes".into()));
    assert!(!app.views().exists());

    draft["view"]["sections"][0]["columns"][0]["field"] = json!("id");
    // `con` is a device on Windows, never a file.
    let mut device = draft["view"].clone();
    device["metadata"]["id"] = json!("con/x");
    let save = json!({"view": device});
    assert_eq!(app.try_ask("draftSave", save), Err("view-id".into()));
    let saved = app.ask("draftSave", json!({"view": draft["view"]}));
    assert_eq!(saved["id"], "local/scan-1");
    let views = app.ask("views", json!({}));
    assert_eq!(views["matching"], json!(["local/scan-1"]));
    // The same id only on purpose, and not the id of a view from a pack.
    let save = json!({"view": draft["view"]});
    assert_eq!(app.try_ask("draftSave", save), Err("view-exists".into()));
    app.ask("draftSave", json!({"view": draft["view"], "replace": true}));
    assert_eq!(std::fs::read_dir(app.views()).unwrap().count(), 1);
    draft["view"]["metadata"]["id"] = json!("foliolight/incident-report");
    let save = json!({"view": draft["view"], "replace": true});
    assert_eq!(app.try_ask("draftSave", save), Err("view-exists".into()));
    // The next draft gets another id.
    let next = app.ask("draft", json!({}));
    assert_eq!(next["view"]["metadata"]["id"], "local/scan-1-2");

    // Removing it also forgets the folders that used it.
    app.ask("bindView", json!({"view": "local/scan-1"}));
    assert_eq!(app.ask("ownViews", json!({}))[0]["problem"], Value::Null);
    app.ask("removeView", json!({"view": "local/scan-1"}));
    assert_eq!(app.ask("ownViews", json!({})), json!([]));
    assert_eq!(app.ask("views", json!({}))["bound"], Value::Null);
    let other = json!({"view": "../config.yaml"});
    assert_eq!(app.try_ask("removeView", other), Err("no-view".into()));
}

fn format(name: &str) -> Value {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/formats");
    let bytes = std::fs::read(root.join(name).join("valid.json")).unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[test]
fn a_changed_copy_builds_on_the_original() {
    let mut report = format("vulnerability-detail-report");
    let list = report["vulnerabilities"].as_array_mut();
    for item in list.unwrap() {
        item["assignedTeam"] = json!("Blue");
    }
    let app = start(report.to_string().as_bytes());
    let from = "foliolight/vulnerability-detail-report";
    let plain = app.ask("draft", json!({"from": from}));
    assert_eq!((&plain["base"], &plain["added"]), (&json!(from), &json!(0)));
    let mut draft = app.ask("draft", json!({"from": from, "add": true}));
    assert_eq!(draft["added"], 1, "{:#}", draft["view"]["fit"]);
    let shown = app.show(&draft);
    assert_eq!(shown["extends"], true);
    let text = shown["text"].as_str().unwrap();
    assert!(
        text.contains("extends: \"foliolight/vulnerability-detail-report@^"),
        "{text}"
    );
    assert!(text.contains("assignedTeam"));
    let layout = app.ask("view", json!({"view": shown["id"]}));
    assert_eq!(layout["fit"]["new"], json!([]));

    let saved = app.ask("draftSave", json!({"view": draft["view"], "base": from}));
    let id = saved["id"].as_str().unwrap();
    let views = app.ask("views", json!({}));
    assert_eq!(views["matching"], json!([id, from]));
    // Changing it again keeps it a changed copy.
    draft = app.ask("draft", json!({"from": id}));
    assert_eq!(
        (&draft["own"], &draft["base"]),
        (&json!(true), &json!(from))
    );
    draft["view"]["metadata"]["name"] = json!("Other");
    let again = json!({"view": draft["view"], "base": draft["base"], "replace": true});
    assert_eq!(app.ask("draftSave", again)["extends"], true);
    assert_eq!(app.ask("ownViews", json!({}))[0]["name"], "Other");
}

#[test]
fn a_view_is_exported_only_to_a_safe_place() {
    let app = start(SCAN.as_bytes());
    let view = app.ask("draft", json!({}))["view"].clone();
    let export = |to: Option<PathBuf>| {
        *app.save.lock().unwrap() = to;
        app.try_ask(
            "draftExport",
            json!({"view": view, "notes": {"/match": "Why."}}),
        )
    };
    let base = app.folder.path();
    assert_eq!(export(None).unwrap()["cancelled"], true);
    let inside = base.join("library/Example/x.view.yaml");
    assert_eq!(export(Some(inside)), Err("view-in-library".into()));
    export(Some(base.join("mine"))).unwrap();
    let text = std::fs::read_to_string(base.join("mine.view.yaml")).unwrap();
    assert!(text.contains("# Why.\nmatch:"), "{text}");
    // The dialog did not ask about this one.
    assert_eq!(export(Some(base.join("mine"))), Err("export-place".into()));
    export(Some(base.join("mine.view.yaml"))).unwrap();
    // An ending in capitals is an ending.
    export(Some(base.join("OTHER.YAML"))).unwrap();
    assert!(!base.join("OTHER.YAML.view.yaml").exists());
    // One letter before the colon would be a drive on Windows, and `join`
    // would then leave the folder out.
    for name in ["con.yaml", "aux", "notes:b.yaml"] {
        let bad = export(Some(base.join(name)));
        assert_eq!(bad, Err("export-place".into()), "{name}");
    }
    #[cfg(unix)]
    {
        // A link that leads nowhere would be replaced without a question.
        let link = base.join("link.view.yaml");
        std::os::unix::fs::symlink(base.join("nowhere"), &link).unwrap();
        assert_eq!(export(Some(base.join("link"))), Err("export-place".into()));
        assert!(link.is_symlink());
    }
    let wrong = json!({"view": {"kind": "ViewSchema"}});
    assert_eq!(
        app.try_ask("draftExport", wrong),
        Err("view-mistakes".into())
    );
}

#[test]
fn an_earlier_draft_still_answers_while_the_next_is_made() {
    let app = start(SCAN.as_bytes());
    let draft = app.ask("draft", json!({}));
    let ids: Vec<Value> = (0..5).map(|_| app.show(&draft)["id"].clone()).collect();
    assert!(app.ask("view", json!({"view": ids[3]})).is_object());
    assert!(app.ask("view", json!({"view": ids[4]})).is_object());
    // Only the last few are kept.
    assert!(app.try_ask("view", json!({"view": ids[0]})).is_err());
}

#[test]
fn a_view_with_mistakes_is_deleted_by_its_file() {
    let app = start(SCAN.as_bytes());
    std::fs::create_dir_all(app.views()).unwrap();
    for name in ["one.view.yaml", "two.view.yaml"] {
        std::fs::write(app.views().join(name), "kind: ViewSchema\n").unwrap();
    }
    let own = app.ask("ownViews", json!({}));
    assert!(own[1]["problem"].is_string(), "{own:#}");
    assert_eq!(
        app.try_ask("removeView", json!({"view": ""})),
        Err("no-view".into())
    );
    app.ask("removeView", json!({"view": "two.view.yaml"}));
    assert!(app.views().join("one.view.yaml").exists());
    assert!(!app.views().join("two.view.yaml").exists());
}

#[test]
fn fields_to_choose_from() {
    let app = start(SCAN.as_bytes());
    let found = app.ask("draftFields", json!({"source": "/findings/*"}));
    assert_eq!(found.as_array().unwrap().len(), 3);
    assert_eq!(
        found[2]["field"],
        json!({"path": "due", "label": "Due", "type": "date"})
    );
    assert_eq!(found[2]["records"], 2);
    let bad = json!({"source": "/a//b"});
    assert_eq!(app.try_ask("draftFields", bad), Err("bad-request".into()));
}
