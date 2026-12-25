// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Files inside zip archives, and workbooks, the way the window opens them.

#![allow(clippy::unwrap_used)]

use foliolight_service::{Folders, Host, Service};
use serde_json::{Value, json};
use std::io::{self, Cursor, Write};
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

fn fixture(path: &str) -> Vec<u8> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    std::fs::read(root.join(path)).unwrap()
}

fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in files {
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(*name, options).unwrap();
        zip.write_all(content).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn entries(listing: &Value) -> Vec<(&str, &str)> {
    let entries = listing["entries"].as_array().unwrap().iter();
    entries
        .map(|e| (e["name"].as_str().unwrap(), e["kind"].as_str().unwrap()))
        .collect()
}

const HASH_OF_A: &str = "015abd7f5cc57a2dd94b7590f04ad8084273905ee33ec5cebeae62276a97f862";

fn package() -> Vec<u8> {
    let picture = fixture("library/Aster Example Cloud/SSP/boundary-diagram.png");
    pack(&[
        ("package/a.json", br#"{"a":1}"#),
        ("package/b.json", br#"{"a":2,"link":"../more/note.xml"}"#),
        ("package/diagram.png", &picture),
        (
            "package/SHA256SUMS",
            format!("{HASH_OF_A}  a.json\n").as_bytes(),
        ),
        ("more/note.xml", b"<note/>"),
        ("more/inner.zip", &pack(&[("x.json", b"1")])),
        ("../../escape.json", b"1"),
    ])
}

#[test]
fn an_archive_opens_like_a_folder() {
    let zip = package();
    let app = start(&[("Example/SSP/July.ZIP", &zip)]);
    let list = |path: &str| {
        let args = json!({"library": app.library, "path": path});
        app.service.call("list", args)
    };
    let folder = list("Example/SSP").unwrap();
    assert_eq!(entries(&folder), [("July.ZIP", "archive")]);
    let top = list("Example/SSP/July.ZIP").unwrap();
    assert_eq!(entries(&top), [("more", "folder"), ("package", "folder")]);
    assert_eq!(top["unreadable"], 1);
    let inner = list("Example/SSP/July.ZIP/more").unwrap();
    // An archive in an archive is not opened.
    let expected = [("inner.zip", "attachment"), ("note.xml", "document")];
    assert_eq!(entries(&inner), expected);
    for gone in [
        "nowhere",
        "more/inner.zip",
        "more/inner.zip/x.json",
        "../SSP",
    ] {
        assert!(list(&format!("Example/SSP/July.ZIP/{gone}")).is_err());
    }

    let session = app.open("Example/SSP/July.ZIP/package/a.json");
    let of = |more: Value| {
        let mut args = json!({"session": session});
        let more = more.as_object().unwrap().clone();
        args.as_object_mut().unwrap().extend(more);
        args
    };
    let mut status = Value::Null;
    for _ in 0..200 {
        status = app.service.call("status", of(json!({}))).unwrap();
        if status["finished"] == true {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(status["phase"], "ready", "{status:#}");
    assert_eq!(
        (&status["name"], &status["size"]),
        (&json!("a.json"), &json!(7))
    );
    assert_eq!(status["changedOnDisk"], false);
    // The hash is of the file, not of the archive.
    assert_eq!(status["sha256"], HASH_OF_A);
    let found = app.service.call("folderHashes", of(json!({}))).unwrap();
    assert_eq!(found, json!({"list": "SHA256SUMS", "result": "match"}));
    let long = "0".repeat(128);
    let found = app.service.call("compareHash", of(json!({"text": long})));
    assert_eq!(found.unwrap()["result"], "different");
    let views = app.ask("views", of(json!({})));
    assert_eq!(views["canBind"], false);
    let refused = app.service.call("bindView", of(json!({"view": null})));
    assert_eq!(refused.unwrap_err().code, "setting-refused");
    for command in ["comments", "commentStart", "commentExport"] {
        let refused = app.service.call(command, of(json!({}))).unwrap_err();
        assert_eq!(refused.code, "comments-archive");
    }

    let link = |href: &str| {
        let found = app.service.call("link", of(json!({"href": href}))).unwrap();
        (found["path"].clone(), found["problem"].clone())
    };
    let note = json!("Example/SSP/July.ZIP/more/note.xml");
    assert_eq!(link("../more/note.xml"), (note, Value::Null));
    assert_eq!(link("gone.xml").1, "path-missing");
    let place = |path: &str| json!({"library": app.library, "path": format!("Example/SSP/July.ZIP/{path}")});
    let picture = app
        .service
        .call("image", place("package/diagram.png"))
        .unwrap();
    assert_eq!(picture["type"], "image/png");
    let refused = app
        .service
        .call("openOutside", place("package/diagram.png"));
    assert_eq!(refused.unwrap_err().code, "inside-archive");
    let inside = app.service.call("inArchive", place("package/diagram.png"));
    assert_eq!(inside.unwrap(), true);
    // It leads to the archive itself.
    app.service.call("reveal", place("package/a.json")).unwrap();

    // Nothing was written anywhere in the library.
    let library = app.folder.path().join("library/Example/SSP");
    let left: Vec<_> = std::fs::read_dir(library).unwrap().collect();
    assert_eq!(left.len(), 1);
}

#[test]
fn a_real_folder_can_be_named_like_an_archive() {
    let app = start(&[("Example/SSP/old.zip/a.json", b"[]")]);
    let args = json!({"library": app.library, "path": "Example/SSP/old.zip"});
    let list = app.service.call("list", args).unwrap();
    assert_eq!(entries(&list), [("a.json", "document")]);
    app.open("Example/SSP/old.zip/a.json");
}

#[test]
fn a_view_chosen_for_the_folder_is_used_in_its_archives() {
    let report = fixture("formats/vulnerability-detail-report/valid.json");
    let zip = pack(&[("reports/report.json", &report)]);
    let app = start(&[
        ("Example/Reports/a.json", &report),
        ("Example/Reports/old.zip", &zip),
    ]);
    let session = app.open("Example/Reports/a.json");
    let view = "foliolight/vulnerability-detail-report";
    let args = json!({"session": session, "view": view});
    app.service.call("bindView", args).unwrap();
    let session = app.open("Example/Reports/old.zip/reports/report.json");
    let views = app.ask("views", json!({"session": session}));
    assert_eq!(views["bound"]["view"], view);
}

#[test]
fn bad_archives_are_refused_with_a_reason() {
    let zeros = vec![0; 40 * 1024 * 1024];
    let bomb = pack(&[("zeros.json", &zeros)]);
    let app = start(&[
        ("Example/A/bomb.zip", &bomb),
        ("Example/A/text.zip", b"this is not an archive"),
        (
            "Example/A/nested.zip",
            &fixture("malicious/archive-nested.zip"),
        ),
        (
            "Example/A/up.zip",
            &fixture("malicious/archive-path-traversal.zip"),
        ),
    ]);
    let list = |name: &str| {
        let args = json!({"library": app.library, "path": format!("Example/A/{name}")});
        app.service.call("list", args)
    };
    assert_eq!(list("text.zip").unwrap_err().code, "archive-damaged");
    let nested = list("nested.zip").unwrap();
    assert!(
        entries(&nested)
            .iter()
            .all(|(_, kind)| *kind == "attachment")
    );
    assert!(list("up.zip").unwrap()["unreadable"].as_u64() > Some(0));
    assert_eq!(
        entries(&list("bomb.zip").unwrap()),
        [("zeros.json", "document")]
    );
    let args = json!({"library": app.library, "path": "Example/A/bomb.zip/zeros.json"});
    let status = app.service.call("open", args).unwrap();
    assert_eq!(status["failure"]["code"], "too-large", "{status:#}");
}

#[test]
fn a_workbook_has_a_table_for_each_sheet() {
    let plan = fixture("formats/workbook/plan.xlsx");
    let zip = pack(&[("plan.xlsx", &plan)]);
    let app = start(&[
        ("Example/POAM/plan.xlsx", &plan),
        ("Example/POAM/plan.zip", &zip),
    ]);
    for path in ["plan.xlsx", "plan.zip/plan.xlsx"] {
        let session = app.open(&format!("Example/POAM/{path}"));
        let of = json!({"session": session});
        let status = app.ask("status", of.clone());
        assert_eq!(status["format"], "XLSX");
        assert_eq!(status["size"], plan.len());
        let kinds: Vec<_> = status["notices"].as_array().unwrap().iter().collect();
        assert_eq!(kinds[0]["kind"], "lines-above");
        assert_eq!(*kinds[1], json!({"kind": "formulas", "rows": 33}));
        assert_eq!(
            *kinds[2],
            json!({"kind": "hidden-sheets", "lines": ["Lists"]})
        );
        assert_eq!(kinds.len(), 3);

        let views = app.ask("views", of);
        assert_eq!(views["recognition"]["result"], "not-recognized");
        let plain = views["plain"].as_str().unwrap();
        let args = json!({"session": session, "view": plain});
        let view = app.ask("view", args);
        let pages = view["layout"]["pages"].as_array().unwrap();
        let labels: Vec<_> = pages.iter().map(|p| &p["label"]).collect();
        assert_eq!(
            labels,
            ["Open POA&M Items", "Closed POA&M Items", "Other sheets"]
        );
        let tables: Vec<_> = pages.iter().map(|p| &p["sections"][0]).collect();
        let others = tables[2]["fields"].as_array().unwrap();
        assert_eq!(others.len(), 2);
        let columns = tables[0]["columns"].as_array().unwrap();
        let names: Vec<_> = columns
            .iter()
            .map(|c| c["label"].as_str().unwrap())
            .collect();
        assert_eq!(
            names[..4],
            [
                "POAM ID",
                "Weakness Name",
                "Asset",
                "Original Detection Date"
            ]
        );
        assert_eq!(names.len(), 9);
        for (table, rows) in tables.iter().zip([24, 9]) {
            let args = json!({"session": session, "view": plain, "section": table["id"],
                "dataset": table["dataset"], "from": 0, "count": 5});
            assert_eq!(app.ask("rows", args)["total"], rows);
        }
    }
}

#[test]
fn a_long_markdown_file_is_cut_between_characters() {
    // The cut falls inside the two bytes of the é.
    let long = format!("# Notes\n{}é and more", "x".repeat(512 * 1024 - 9));
    let app = start(&[
        ("Example/A/a.md", long.as_bytes()),
        ("Example/A/b.txt", b"text"),
    ]);
    let ask = |name: &str| {
        let args = json!({"library": app.library, "path": format!("Example/A/{name}")});
        app.service.call("markdown", args)
    };
    let found = ask("a.md").unwrap();
    assert_eq!(found["shortened"], true);
    assert!(found["text"].as_str().unwrap().ends_with('x'));
    assert_eq!(ask("b.txt").unwrap_err().code, "not-markdown");
}
