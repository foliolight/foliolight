// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Comments through the service, the way the window uses them.

#![allow(clippy::unwrap_used)]

use foliolight_core::library::COMMENTS_FILE;
use foliolight_service::{Folders, Host, Service};
use serde_json::{Value, json};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

struct Fixed {
    root: PathBuf,
    save: Mutex<Option<PathBuf>>,
}

impl Host for Fixed {
    fn choose_folder(&self) -> Option<PathBuf> {
        Some(self.root.clone())
    }
    fn choose_file(&self) -> Option<PathBuf> {
        Some(self.root.join("Cobalt/POAM/v1.yaml"))
    }
    fn choose_save(&self, name: &str, _: Option<&Path>) -> Option<PathBuf> {
        let folder = self.save.lock().unwrap().clone();
        folder.map(|f| f.join(name))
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
    host: Arc<Fixed>,
    library: String,
    folder: tempfile::TempDir,
}

fn fixture(path: &str) -> Vec<u8> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    std::fs::read(root.join(path)).unwrap()
}

const POAM: &str = "library/Cobalt Example Systems/POAM";
const ITEMS: &str = "/plan-of-action-and-milestones/poam-items";

fn start() -> App {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("library");
    let detail = fixture("formats/vulnerability-detail-report/valid.json");
    let other = br#"{"items": [{"name": "one"}]}"#.to_vec();
    for (path, content) in [
        (
            "Cobalt/POAM/v1.yaml",
            fixture(&format!("{POAM}/poam-v1-2026-07.yaml")),
        ),
        (
            "Cobalt/POAM/2026-08/v2.yaml",
            fixture(&format!("{POAM}/poam-v2-2026-08.yaml")),
        ),
        ("Cobalt/VulnReports/report.json", detail),
        ("Cobalt/Other/a.json", other.clone()),
        ("Cobalt/Other/b.json", other),
    ] {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    let host = Arc::new(Fixed {
        root,
        save: Mutex::default(),
    });
    let folders = Folders {
        data: Some(folder.path().join("data")),
        ..Folders::default()
    };
    let service = Service::new(Arc::clone(&host) as Arc<dyn Host>, folders);
    let added = service.call("chooseLibrary", json!({})).unwrap();
    App {
        library: added["library"].as_str().unwrap().to_owned(),
        service,
        host,
        folder,
    }
}

impl App {
    fn open(&self, path: &str) -> Value {
        self.open_in(&self.library, path)
    }

    fn open_in(&self, library: &str, path: &str) -> Value {
        let args = json!({"library": library, "path": path});
        self.service.call("open", args).unwrap()["session"].clone()
    }

    fn call(&self, command: &str, session: &Value, args: Value) -> Result<Value, String> {
        let mut args = args;
        args["session"] = session.clone();
        self.service.call(command, args).map_err(|f| f.code)
    }

    fn add(&self, session: &Value, address: Option<&str>, text: &str) -> String {
        let args = json!({"address": address, "text": text, "status": "open", "tags": ["a", "a "]});
        let added = self.call("commentAdd", session, args).unwrap();
        added["id"].as_str().unwrap().to_owned()
    }

    fn list(&self, session: &Value) -> Value {
        self.call("comments", session, json!({})).unwrap()
    }

    fn file(&self, folder: &str) -> PathBuf {
        self.host.root.join(folder).join(COMMENTS_FILE)
    }

    /// Export and return the text of the file.
    fn export(&self, session: &Value, args: Value) -> (Value, String) {
        let out = self.folder.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        *self.host.save.lock().unwrap() = Some(out);
        let job = self.call("commentExport", session, args).unwrap()["job"].clone();
        loop {
            let args = json!({ "job": job });
            let status = self.service.call("exportStatus", args).unwrap();
            if status["done"] == true {
                let path = status["path"].as_str().unwrap();
                let text = std::fs::read_to_string(path).unwrap();
                std::fs::remove_file(path).unwrap();
                return (status, text);
            }
        }
    }
}

#[test]
fn versions_share_their_comments() {
    let app = start();
    let old = app.open("Cobalt/POAM/v1.yaml");
    // Opening and looking writes nothing.
    assert_eq!(app.list(&old)["comments"], json!([]));
    assert!(!app.file("Cobalt/POAM").exists());
    app.call("commentStart", &old, json!({})).unwrap();
    assert_eq!(
        std::fs::read_dir(app.host.root.join("Cobalt/POAM"))
            .unwrap()
            .count(),
        2
    );

    for i in 0..6 {
        app.add(&old, Some(&format!("{ITEMS}/{i}")), &format!("On item {i}"));
    }
    app.add(&old, None, "On everything");
    let on_old = app.list(&old);
    let states = |list: &Value| -> Vec<String> {
        let all = list["comments"].as_array().unwrap();
        all.iter()
            .map(|c| c["state"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(states(&on_old), ["attached"; 7]);
    assert_eq!(on_old["comments"][0]["tags"], json!(["a"]));
    assert_eq!(on_old["comments"][0]["seenIn"][0]["file"], "v1.yaml");
    assert_eq!(on_old["comments"][6]["wholeFile"], true);

    // The later version is in a folder below, and shares the comments.
    let new = app.open("Cobalt/POAM/2026-08/v2.yaml");
    let on_new = app.list(&new);
    let found = states(&on_new);
    assert_eq!(found.len(), 7);
    for wanted in ["attached", "changed", "orphaned"] {
        assert!(found.iter().any(|s| s == wanted), "no {wanted}: {found:?}");
    }
    assert!(!app.file("Cobalt/POAM/2026-08").exists());

    // Confirming keeps the comment for the new content.
    let all = on_new["comments"].as_array().unwrap();
    let changed = all.iter().find(|c| c["state"] == "changed").unwrap();
    assert!(changed["now"].is_string() && changed["now"] != changed["excerpt"]);
    let which = json!({"id": changed["id"], "updated": changed["updated"]});
    app.call("commentConfirm", &new, which.clone()).unwrap();
    let after = app.list(&new);
    let after = after["comments"].as_array().unwrap();
    let after = after.iter().find(|c| c["id"] == changed["id"]).unwrap();
    assert_eq!(after["state"], "attached");
    assert_eq!(after["excerpt"], changed["now"]);
    assert_eq!(after["seenIn"][1]["file"], "2026-08/v2.yaml");
    assert_eq!(after["seenIn"][1]["state"], "attached");
    // The window still had the old one.
    let again = app.call("commentDelete", &new, which);
    assert_eq!(again, Err("comment-changed".into()));

    // An orphan can go to another place or to the whole document.
    let lost = all.iter().find(|c| c["state"] == "orphaned").unwrap();
    let mut which = json!({"id": lost["id"], "updated": lost["updated"]});
    assert_eq!(
        app.call("commentConfirm", &new, which.clone()),
        Err("comment-place".into())
    );
    which["address"] = json!(format!("{ITEMS}/0"));
    app.call("commentMove", &new, which).unwrap();
    assert_eq!(
        states(&app.list(&new))
            .iter()
            .filter(|s| *s == "orphaned")
            .count(),
        found.iter().filter(|s| *s == "orphaned").count() - 1
    );
}

#[test]
fn edits_keep_what_others_wrote() {
    let app = start();
    let session = app.open("Cobalt/POAM/v1.yaml");
    let id = app.add(&session, None, "First\r\nline\u{7}");
    let shown = app.list(&session)["comments"][0].clone();
    assert_eq!(shown["text"], "First\nline");
    let path = app.file("Cobalt/POAM");
    // Someone adds a comment and a field by hand.
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("csp: Cobalt") && text.contains("documentType: POAM"),
        "{text}"
    );
    let by_hand = format!(
        "{text}  - id: ZZZ\n    anchor:\n      kind: file\n    author: B\n    created: x\n    \
         updated: x\n    status: info\n    text: By hand\n    later: kept\n"
    );
    std::fs::write(&path, by_hand).unwrap();
    let mut edit = json!({
        "id": id, "updated": shown["updated"], "text": "Second", "status": "resolved",
        "severity": "high", "tags": ["x"],
    });
    app.call("commentEdit", &session, edit.clone()).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("later: kept") && text.contains("By hand"));
    let list = app.list(&session);
    assert_eq!(list["comments"][0]["text"], "Second");
    assert_eq!(list["comments"][0]["severity"], "high");
    assert_ne!(list["comments"][0]["updated"], shown["updated"]);
    assert_eq!(
        app.call("commentEdit", &session, edit.clone()),
        Err("comment-changed".into())
    );
    edit["text"] = json!(" \n ");
    assert_eq!(
        app.call("commentEdit", &session, edit),
        Err("comment-empty".into())
    );

    let which = json!({"id": id, "updated": list["comments"][0]["updated"]});
    app.call("commentDelete", &session, which.clone()).unwrap();
    assert_eq!(
        app.call("commentDelete", &session, which),
        Err("comment-gone".into())
    );
    assert_eq!(app.list(&session)["comments"].as_array().unwrap().len(), 1);
}

#[test]
fn a_file_that_is_not_understood_is_never_replaced() {
    let app = start();
    let session = app.open("Cobalt/POAM/v1.yaml");
    let path = app.file("Cobalt/POAM");
    std::fs::write(&path, "apiVersion: foliolight/comments/v9\n").unwrap();
    assert_eq!(app.list(&session)["problem"]["code"], "comments-broken");
    let started = app.call("commentStart", &session, json!({}));
    assert_eq!(started, Err("comments-broken".into()));
    let add = json!({"address": null, "text": "x", "status": "open"});
    assert_eq!(
        app.call("commentAdd", &session, add),
        Err("comments-broken".into())
    );
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text, "apiVersion: foliolight/comments/v9\n");
}

#[cfg(unix)]
#[test]
fn read_only_folders_and_links_are_left_alone() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let app = start();
    let session = app.open("Cobalt/POAM/v1.yaml");
    app.add(&session, None, "Still shown");
    let folder = app.host.root.join("Cobalt/POAM");
    let allow = |mode| {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(&folder, mode).unwrap();
    };
    allow(0o555);
    let started = app.call("commentStart", &session, json!({}));
    let added = app.call(
        "commentAdd",
        &session,
        json!({"address": null, "text": "x", "status": "open"}),
    );
    let shown = app.list(&session);
    allow(0o755);
    assert_eq!(started, Err("comments-denied".into()));
    assert_eq!(added, Err("comments-denied".into()));
    assert_eq!(shown["comments"][0]["text"], "Still shown");

    let elsewhere = app.folder.path().join("elsewhere.yaml");
    std::fs::rename(app.file("Cobalt/POAM"), &elsewhere).unwrap();
    symlink(&elsewhere, app.file("Cobalt/POAM")).unwrap();
    assert_eq!(app.list(&session)["problem"]["code"], "comments-link");
    let started = app.call("commentStart", &session, json!({}));
    assert_eq!(started, Err("comments-link".into()));
}

#[test]
fn files_that_are_not_versions_keep_their_own() {
    let app = start();
    let a = app.open("Cobalt/Other/a.json");
    app.add(&a, None, "About a");
    app.add(&a, Some("/items/0/name"), "About a name");
    let b = app.open("Cobalt/Other/b.json");
    let on_b = app.list(&b);
    assert_eq!(on_b["mixed"], true);
    // The same content is there too, but the note on the whole of `a` is not.
    assert_eq!(on_b["others"], 1);
    assert_eq!(app.list(&a)["comments"].as_array().unwrap().len(), 2);

    // Opened on its own, a file has the comments of its folder.
    let chosen = app.service.call("chooseFile", json!({})).unwrap();
    let versions = app.open("Cobalt/POAM/v1.yaml");
    app.add(&versions, None, "On this file");
    let alone = app.open_in(chosen["library"].as_str().unwrap(), "v1.yaml");
    assert_eq!(app.list(&alone)["comments"][0]["text"], "On this file");
    assert_eq!(app.list(&alone)["notice"], "file:");
}

#[test]
fn records_of_a_report_are_known_by_their_key() {
    let app = start();
    let session = app.open("Cobalt/VulnReports/report.json");
    let hit = app.call("search", &session, json!({"query": "providerTrackingId"}));
    let line = hit.unwrap()["hits"][0].clone();
    let place = json!({"offset": line["offset"], "line": line["line"]});
    let way = app.call("locate", &session, place).unwrap();
    let way = way.as_array().unwrap();
    let address = way[way.len() - 2]["address"].as_str().unwrap();
    app.add(&session, Some(address), "On a record");
    let text = std::fs::read_to_string(app.file("Cobalt/VulnReports")).unwrap();
    assert!(text.contains("kind: schema-key"), "{text}");
}

#[test]
fn exports_say_where_each_comment_is_now() {
    let app = start();
    let session = app.open("Cobalt/POAM/v1.yaml");
    for i in 0..6 {
        app.add(
            &session,
            Some(&format!("{ITEMS}/{i}")),
            &format!("=On item {i}"),
        );
    }
    let other = app.open("Cobalt/Other/a.json");
    app.add(&other, Some("/items"), "Elsewhere");

    let (status, text) = app.export(&session, json!({"scope": "folder", "format": "json"}));
    assert_eq!((&status["rows"], &status["unread"]), (&json!(6), &json!(0)));
    let all: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(all["comments"].as_array().unwrap().len(), 6);
    assert_eq!(all["comments"][0]["excerpt"], Value::Null);

    let (_, text) = app.export(&session, json!({"scope": "library", "format": "csv"}));
    assert!(
        text.contains("'=On item 0") && text.contains("Elsewhere"),
        "{text}"
    );
    let (_, text) = app.export(
        &session,
        json!({"scope": "system", "format": "md", "excerpts": true}),
    );
    assert!(
        text.contains("## Cobalt") && text.contains("\n> "),
        "{text}"
    );
    let none = json!({"scope": "library", "format": "csv", "status": ["resolved"]});
    assert_eq!(app.export(&session, none).0["rows"], 0);

    std::fs::write(app.file("Cobalt/Other"), "broken").unwrap();
    let (status, _) = app.export(&session, json!({"scope": "library", "format": "csv"}));
    assert_eq!((&status["rows"], &status["unread"]), (&json!(6), &json!(1)));

    // Inside a library the user is asked first.
    *app.host.save.lock().unwrap() = Some(app.host.root.clone());
    let asked = json!({"scope": "folder", "format": "csv"});
    let asked = app.call("commentExport", &session, asked).unwrap();
    assert_eq!(asked["ask"], "inside-library");
}

#[test]
fn a_newer_version_in_a_folder_of_its_own_decides() {
    let app = start();
    let old = app.open("Cobalt/POAM/v1.yaml");
    let new = app.open("Cobalt/POAM/2026-08/v2.yaml");
    for i in 0..6 {
        app.add(&old, Some(&format!("{ITEMS}/{i}")), "On an item");
    }
    let states = |list: &Value| {
        let state = |c: &Value| (c["id"].to_string(), c["state"].to_string());
        let list = list.as_array().unwrap();
        list.iter()
            .map(state)
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let shown = states(&app.list(&new)["comments"]);
    let (_, text) = app.export(&old, json!({"scope": "folder", "format": "json"}));
    let all: Value = serde_json::from_str(&text).unwrap();
    let mut lost = 0;
    for comment in all["comments"].as_array().unwrap() {
        let resolved = &comment["resolved"];
        assert_eq!(resolved["file"], "2026-08/v2.yaml");
        assert_eq!(
            resolved["state"].to_string(),
            shown[&comment["id"].to_string()]
        );
        lost += usize::from(resolved["state"] == "orphaned");
    }
    assert!(lost > 0, "{text}");
}

#[test]
fn folders_that_are_not_versions_keep_their_own_state() {
    let app = start();
    for (folder, name) in [("High", "a"), ("Low", "b")] {
        let folder = app.host.root.join("Cobalt/SAR").join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        let text = format!(r#"{{"items": [{{"name": "{name}"}}]}}"#);
        std::fs::write(folder.join("report.json"), text).unwrap();
        let session = app.open(&format!(
            "Cobalt/SAR/{}/report.json",
            folder.file_name().unwrap().display()
        ));
        app.add(&session, Some("/items/0"), name);
    }
    let session = app.open("Cobalt/SAR/Low/report.json");
    let (_, text) = app.export(&session, json!({"scope": "folder", "format": "json"}));
    let all: Value = serde_json::from_str(&text).unwrap();
    for (comment, file) in all["comments"]
        .as_array()
        .unwrap()
        .iter()
        .zip(["High", "Low"])
    {
        assert_eq!(comment["resolved"]["state"], "attached", "{text}");
        assert_eq!(comment["resolved"]["file"], format!("{file}/report.json"));
    }
}

#[test]
fn trying_twice_at_once_is_no_reason_to_refuse() {
    let app = start();
    let session = app.open("Cobalt/POAM/v1.yaml");
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for _ in 0..20 {
                    app.call("commentStart", &session, json!({})).unwrap();
                }
            });
        }
    });
    let left = std::fs::read_dir(app.host.root.join("Cobalt/POAM")).unwrap();
    assert_eq!(left.count(), 2);

    // A comments file that is marked as read-only is left as it is.
    app.add(&session, None, "One");
    let file = app.file("Cobalt/POAM");
    let mut marked = file.metadata().unwrap().permissions();
    marked.set_readonly(true);
    std::fs::set_permissions(&file, marked).unwrap();
    let refused = app.call("commentStart", &session, json!({}));
    assert_eq!(refused.unwrap_err(), "comments-denied");
}
