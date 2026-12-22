// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! The service against the synthetic library, the way the window uses it.

#![allow(clippy::unwrap_used)]

use foliolight_core::config::{POLICY_FILE, Theme};
use foliolight_service::{Folders, Host, Service};
use serde_json::{Value, json};
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, UNIX_EPOCH};

#[derive(Default)]
struct Fake {
    folder: Mutex<Option<PathBuf>>,
    file: Mutex<Option<PathBuf>>,
    opened: Mutex<Vec<PathBuf>>,
}

impl Host for Fake {
    fn choose_folder(&self) -> Option<PathBuf> {
        self.folder.lock().unwrap().clone()
    }
    fn choose_file(&self) -> Option<PathBuf> {
        self.file.lock().unwrap().clone()
    }
    fn choose_save(&self, _: &str, _: Option<&Path>) -> Option<PathBuf> {
        None
    }
    fn open(&self, path: &Path) -> io::Result<()> {
        self.opened.lock().unwrap().push(path.to_owned());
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
    host: Arc<Fake>,
    service: Service,
    library: String,
    data: tempfile::TempDir,
}

/// The synthetic library, with the file dates its manifest gives. Git does not
/// keep file dates, and some version ordering depends on them.
fn fixtures() -> PathBuf {
    static DATES: Once = Once::new();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    DATES.call_once(|| {
        let text = std::fs::read(root.join("library-mtimes.json")).unwrap();
        let manifest: Value = serde_json::from_slice(&text).unwrap();
        for (path, file) in manifest["files"].as_object().unwrap() {
            let date = UNIX_EPOCH + Duration::from_secs(file["unix"].as_u64().unwrap());
            let file = File::options()
                .write(true)
                .open(root.join("library").join(path));
            file.unwrap().set_modified(date).unwrap();
        }
    });
    root.join("library")
}

fn service(host: &Arc<Fake>, data: &Path) -> Service {
    let folders = Folders {
        data: Some(data.to_owned()),
        ..Folders::default()
    };
    Service::new(host.clone(), folders)
}

fn start(root: PathBuf) -> App {
    let host = Arc::new(Fake::default());
    *host.folder.lock().unwrap() = Some(root);
    let data = tempfile::tempdir().unwrap();
    let service = service(&host, data.path());
    let added = service.call("chooseLibrary", json!({})).unwrap();
    assert_eq!(added["added"], true);
    App {
        library: added["library"].as_str().unwrap().to_owned(),
        host,
        service,
        data,
    }
}

impl App {
    fn call(&self, command: &str, mut args: Value) -> Result<Value, String> {
        if args.get("session").is_none() {
            args["library"] = json!(self.library);
        }
        self.service.call(command, args).map_err(|e| e.code)
    }
    fn ask(&self, command: &str, args: Value) -> Value {
        self.call(command, args).unwrap()
    }
    fn refused(&self, command: &str, args: Value) -> String {
        self.call(command, args).unwrap_err()
    }
    fn open(&self, path: &str) -> (u64, Value) {
        let mut status = self.ask("open", json!({"path": path}));
        let id = status["session"].as_u64().unwrap();
        while status["finished"] != true {
            std::thread::sleep(std::time::Duration::from_millis(1));
            status = self.ask("status", json!({"session": id}));
        }
        (id, status)
    }
    fn entries(&self, path: &str) -> Vec<Value> {
        let listing = self.ask("list", json!({"path": path}));
        listing["entries"].as_array().unwrap().clone()
    }
}

#[test]
fn browse_and_read() {
    let app = start(fixtures());
    let top = app.ask("list", json!({}));
    assert_eq!(top["entries"].as_array().unwrap().len(), 3);
    assert_eq!(top["problems"], json!([]));
    let ssp = app.entries("Aster Example Cloud/SSP");
    let current: Vec<&Value> = ssp
        .iter()
        .filter(|e| e["version"]["current"] == true)
        .map(|e| &e["name"])
        .collect();
    assert_eq!(current, ["ssp-2026-10.json"]);

    let (session, status) = app.open("Aster Example Cloud/SSP/ssp-2026-10.json");
    assert_eq!(status["phase"], "ready");
    assert_eq!(status["changedOnDisk"], false);
    let root = app.ask("root", json!({"session": session}));
    let page = app.ask(
        "children",
        json!({"session": session, "id": root["id"], "line": root["line"], "count": 50}),
    );
    assert_eq!(page["items"][0]["name"], "system-security-plan");
    let address = "/system-security-plan/metadata/title";
    let way = app.ask("find", json!({"session": session, "address": address}));
    // The document itself, then one node for each part of the address.
    assert_eq!(way.as_array().unwrap().len(), 4);
    assert_eq!(way[3]["address"], address);
    let title = &way[3]["node"];
    let hits = app.ask(
        "search",
        json!({"session": session, "query": title["preview"]}),
    );
    let hit = &hits["hits"][0];
    assert_eq!(hit["line"], title["line"]);
    let located = app.ask(
        "locate",
        json!({"session": session, "offset": hit["offset"], "line": hit["line"]}),
    );
    assert_eq!(located, way);
    let lines = app.ask("lines", json!({"session": session, "first": 1, "count": 3}));
    assert_eq!(lines["lines"][0]["text"], "{");

    // The folder has a hash list that names this file.
    let listed = app.ask("folderHashes", json!({"session": session}));
    assert_eq!(listed, json!({"list": "SHA256SUMS", "result": "match"}));
    let same = app.ask(
        "compareHash",
        json!({"session": session, "text": status["sha256"]}),
    );
    assert_eq!(same["result"], "match");
    app.ask("close", json!({"session": session}));
    assert_eq!(app.refused("status", json!({"session": session})), "closed");
}

fn open_all(app: &App, path: &str, seen: &mut usize) {
    for entry in app.entries(path) {
        let path = entry["path"].as_str().unwrap();
        match entry["kind"].as_str().unwrap() {
            "system" | "folder" => open_all(app, path, seen),
            "document" => {
                let (session, status) = app.open(path);
                // One fixture is cut off on purpose.
                let cut_off = path.ends_with("-truncated.json");
                let phase = if cut_off { "damaged" } else { "ready" };
                assert_eq!(status["phase"], phase, "{path}: {status}");
                app.ask("root", json!({"session": session}));
                app.ask("close", json!({"session": session}));
                *seen += 1;
            }
            _ => {}
        }
    }
}

#[test]
fn every_document_in_the_library_opens() {
    let app = start(fixtures());
    let mut seen = 0;
    open_all(&app, "", &mut seen);
    assert!(seen > 20, "{seen}");
}

#[test]
fn settings_survive_a_restart() {
    let mut app = start(fixtures());
    app.service
        .call("changeSettings", json!({"ui.textScale": 130}))
        .unwrap();
    app.ask(
        "pin",
        json!({"path": "Aster Example Cloud/SSP/ssp-2026-07.json", "pinned": true}),
    );
    let folder = "Brightwater Example Hosting/Misc 2";
    app.ask("mapFolder", json!({"path": folder, "type": "Inventory"}));
    app.service = service(&app.host, app.data.path());
    let state = app.ask("state", json!({}));
    assert_eq!(state["settings"]["ui"]["textScale"], 130);
    assert_eq!(state["problems"], json!([]));
    let mut ssp = app.entries("Aster Example Cloud/SSP");
    ssp.retain(|e| e["version"]["pinned"] == true);
    assert_eq!(ssp.len(), 1);
    assert_eq!(ssp[0]["name"], "ssp-2026-07.json");
    assert_eq!(ssp[0]["version"]["current"], true);
    let mut mapped = app.entries("Brightwater Example Hosting");
    mapped.retain(|e| e["path"] == folder);
    assert_eq!(mapped[0]["type"], "Inventory");
}

#[test]
fn the_window_cannot_reach_outside_a_library() {
    let app = start(fixtures());
    for path in ["../malicious", "/etc/hosts", "C:/x", "a\\b", "NUL"] {
        for command in ["open", "list", "image", "reveal", "openOutside"] {
            let code = app.refused(command, json!({"path": path}));
            assert_eq!(code, "path-not-allowed", "{command} {path}");
        }
    }
    let library = json!({"libraries": [{"id": "x", "name": "x", "path": "/"}]});
    let refused = app.service.call("changeSettings", library).unwrap_err();
    assert_eq!(refused.code, "setting-refused");
}

#[test]
fn opening_in_another_program() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Aster/SSP");
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["a.pdf", "b.pdf", "c.exe", "d.odd", "e.json"] {
        std::fs::write(folder.join(name), "{}").unwrap();
    }
    let app = start(dir.path().to_owned());
    let open = |name: &str, confirmed: bool| {
        let path = format!("Aster/SSP/{name}");
        app.call("openOutside", json!({"path": path, "confirmed": confirmed}))
    };
    assert_eq!(open("a.pdf", false).unwrap()["ask"], "first-time");
    assert!(app.host.opened.lock().unwrap().is_empty());
    assert_eq!(open("a.pdf", true).unwrap()["opened"], true);
    assert_eq!(open("b.pdf", false).unwrap()["opened"], true);
    assert_eq!(open("c.exe", true).unwrap_err(), "launch-blocked");
    for _ in 0..2 {
        assert_eq!(open("d.odd", false).unwrap()["ask"], "unknown-type");
        assert_eq!(open("d.odd", true).unwrap()["opened"], true);
    }
    assert_eq!(app.host.opened.lock().unwrap().len(), 4);

    let (session, _) = app.open("Aster/SSP/e.json");
    let link = |href: &str| app.ask("link", json!({"session": session, "href": href}));
    assert_eq!(link("./a.pdf")["path"], "Aster/SSP/a.pdf");
    assert_eq!(link("./a.pdf")["problem"], Value::Null);
    assert_eq!(link("./none.pdf")["problem"], "path-missing");
    assert_eq!(link("//server.example.com/x")["kind"], "text");
    assert_eq!(link("https://example.org")["kind"], "web");
}

/// A link's own name says nothing about what it would open.
#[cfg(unix)]
#[test]
fn a_link_cannot_disguise_a_program() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("library");
    let folder = root.join("Aster/SSP");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("real.pdf"), "").unwrap();
    std::fs::write(folder.join("tool.exe"), "").unwrap();
    std::os::unix::fs::symlink(folder.join("real.pdf"), folder.join("alias.exe")).unwrap();
    std::os::unix::fs::symlink(folder.join("tool.exe"), folder.join("report.pdf")).unwrap();
    std::os::unix::fs::symlink(folder.join("real.pdf"), folder.join("other.pdf")).unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let text = format!(
        "libraries:\n  - id: sample\n    name: Sample\n    path: {}\n    followLinks: within-root\n",
        json!(root)
    );
    std::fs::write(data.join("config.yaml"), text).unwrap();
    let host = Arc::new(Fake::default());
    let service = service(&host, &data);
    let open = |name: &str| {
        let path = format!("Aster/SSP/{name}");
        let args = json!({"library": "sample", "path": path, "confirmed": true});
        service.call("openOutside", args).map_err(|e| e.code)
    };
    assert_eq!(open("alias.exe").unwrap_err(), "launch-blocked");
    assert_eq!(open("report.pdf").unwrap_err(), "launch-blocked");
    assert!(open("other.pdf").is_ok());
    let real = folder.join("real.pdf").canonicalize().unwrap();
    assert_eq!(*host.opened.lock().unwrap(), [real]);
}

/// Policy and saved settings count even where nothing can be written.
#[test]
fn policy_applies_without_a_place_to_save() {
    let dir = tempfile::tempdir().unwrap();
    let policy = "apiVersion: foliolight/policy/v1\nlocked:\n  ui.theme: dark\n";
    std::fs::write(dir.path().join(POLICY_FILE), policy).unwrap();
    let fixed = dir.path().join("data");
    std::fs::create_dir_all(&fixed).unwrap();
    std::fs::write(
        fixed.join("config.yaml"),
        "ui:\n  theme: light\n  textScale: 160\n",
    )
    .unwrap();
    let folders = Folders {
        fixed: Some(fixed),
        policy: vec![dir.path().to_path_buf()],
        read_only: true,
        portable: true,
        ..Folders::default()
    };
    let loaded = folders.load();
    assert_eq!(loaded.locked, ["ui.theme"]);
    assert_eq!(loaded.config.ui.theme, Theme::Dark);
    assert_eq!(loaded.config.ui.text_scale, 160);
}

#[test]
fn damaged_and_changed_files() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Aster/SSP");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("cut.json"), "{\"a\": [1, 2, 3").unwrap();
    std::fs::write(folder.join("dtd.xml"), "<!DOCTYPE a><a/>").unwrap();
    std::fs::write(folder.join("words.json"), "just words").unwrap();
    std::fs::write(folder.join("good.json"), "{}").unwrap();
    let app = start(dir.path().to_owned());
    let (session, status) = app.open("Aster/SSP/cut.json");
    assert_eq!(status["phase"], "damaged");
    assert_eq!(status["failure"]["code"], "unexpected-end");
    let lines = app.ask("lines", json!({"session": session, "first": 1, "count": 9}));
    assert_eq!(lines["total"], 1);
    let (_, status) = app.open("Aster/SSP/dtd.xml");
    assert_eq!(status["failure"]["code"], "dtd");
    let (_, status) = app.open("Aster/SSP/words.json");
    assert_eq!(status["phase"], "failed");
    assert_eq!(status["failure"]["code"], "unknown-format");
    let (session, _) = app.open("Aster/SSP/good.json");
    std::fs::write(folder.join("good.json"), "{\"new\": 1}").unwrap();
    let status = app.ask("status", json!({"session": session}));
    assert_eq!(status["changedOnDisk"], true);
}

#[test]
fn one_file_on_its_own() {
    let app = start(fixtures());
    let path = fixtures().join("Aster Example Cloud/SSP/ssp-2026-07.json");
    *app.host.file.lock().unwrap() = Some(path);
    let chosen = app.ask("chooseFile", json!({}));
    assert_eq!(chosen["path"], "ssp-2026-07.json");
    let opened = app.service.call("open", chosen.clone()).unwrap();
    assert_eq!(opened["name"], "ssp-2026-07.json");
    // Choosing from the same folder again does not add another place.
    assert_eq!(app.ask("chooseFile", json!({})), chosen);
    let state = app.ask("state", json!({}));
    let libraries = state["settings"]["libraries"].as_array().unwrap();
    assert_eq!(libraries.len(), 1);
}
