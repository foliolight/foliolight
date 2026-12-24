// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Views a provider ships with its package.

#![allow(clippy::unwrap_used)]

use foliolight_core::config::Loaded;
use foliolight_core::pack_folder::{SIGNATURE, SUMS, sha256};
use foliolight_service::{Folders, Host, Service, packs};
use minisign::{KeyAlgorithm, KeyPair};
use serde_json::{Value, json};
use std::io::{self, Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::{fs, path};

type Choice = Arc<Mutex<PathBuf>>;

struct Fixed(Choice);

impl Host for Fixed {
    fn choose_folder(&self) -> Option<PathBuf> {
        Some(self.0.lock().unwrap().clone())
    }
    fn choose_file(&self) -> Option<PathBuf> {
        None
    }
    fn choose_save(&self, _: &str, _: Option<&path::Path>) -> Option<PathBuf> {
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

const REPORT: &str = r#"{"scan": {"title": "Weekly scan"}}"#;

/// The files of a pack with one view, for JSON files with a `scan` field.
fn pack(name: &str) -> Vec<(String, Vec<u8>)> {
    let manifest = format!(
        "apiVersion: foliolight/schema-pack/v1
kind: SchemaPack
metadata:
  id: example-provider/{name}
  name: Example {name}
  version: 1.0.0
  license: Apache-2.0
  publisher: {{name: Example Provider}}
requires:
  foliolight: '>=0.1.0, <2.0.0'
  viewSchemaApi: foliolight/view-schema/v1
schemas:
  - path: schemas/scan.view.yaml
"
    );
    let view = "apiVersion: foliolight/view-schema/v1
kind: ViewSchema
metadata: {id: example-provider/scan, name: Provider scan, version: 1.0.0}
match: {formats: [json], all: [{rootKey: scan}]}
sections:
  - id: scan
    label: Scan
    source: /scan
    layout: fields
    fields: [{path: title, label: Title}]
";
    let mut files = vec![
        ("pack.yaml".to_owned(), manifest.into_bytes()),
        ("schemas/scan.view.yaml".to_owned(), view.into()),
    ];
    let sums: String = files
        .iter()
        .map(|(n, b)| format!("{}  {n}\n", sha256(b)))
        .collect();
    files.push((SUMS.to_owned(), sums.into_bytes()));
    files
}

fn put(path: &Path, content: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

struct App {
    service: Service,
    choice: Choice,
    dir: tempfile::TempDir,
    library: String,
}

/// A library whose system `Example` holds a report.
fn start(policy: Option<&str>) -> App {
    let dir = tempfile::tempdir().unwrap();
    put(
        &dir.path().join("library/Example/report.json"),
        REPORT.as_bytes(),
    );
    put(
        &dir.path().join("library/Example/Scans/report.json"),
        REPORT.as_bytes(),
    );
    let choice = Choice::new(Mutex::new(dir.path().join("library")));
    let mut folders = Folders {
        data: Some(dir.path().join("data")),
        ..Folders::default()
    };
    if let Some(policy) = policy {
        put(
            &dir.path().join("policy/foliolight-policy.yaml"),
            policy.as_bytes(),
        );
        folders.policy = vec![dir.path().join("policy")];
    }
    let service = Service::new(Arc::new(Fixed(Arc::clone(&choice))), folders);
    let added = service.call("chooseLibrary", json!({})).unwrap();
    App {
        library: added["library"].as_str().unwrap().to_owned(),
        service,
        choice,
        dir,
    }
}

impl App {
    /// Write a pack below the library.
    fn add(&self, folder: &str, files: &[(String, Vec<u8>)]) -> PathBuf {
        let folder = self.dir.path().join("library").join(folder);
        for (name, content) in files {
            put(&folder.join(name), content);
        }
        folder
    }

    fn open(&self, path: &str) -> Value {
        let args = json!({"library": self.library, "path": path});
        self.service.call("open", args).unwrap()["session"].clone()
    }

    fn provided(&self, path: &str) -> Value {
        let session = self.open(path);
        let views = self.service.call("views", json!({"session": session}));
        views.unwrap()["provided"].clone()
    }
}

fn refused(found: &Value) -> &str {
    found["refused"].as_str().unwrap_or_default()
}

#[test]
fn a_pack_in_the_package_offers_its_view() {
    let app = start(None);
    app.add("Example/foliolight-views", &pack("views"));
    for file in ["Example/report.json", "Example/Scans/report.json"] {
        let found = app.provided(file);
        assert_eq!(found["folder"], "Example/foliolight-views", "{found}");
        assert_eq!(found["publisher"], "Example Provider");
        assert_eq!(found["trust"], "unsigned");
        assert_eq!(found["views"][0]["name"], "Provider scan");
    }
    let session = app.open("Example/report.json");
    let views = app
        .service
        .call("views", json!({"session": session}))
        .unwrap();
    let id = views["provided"]["views"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(id.starts_with("provider:") && id.ends_with(":example-provider/scan"));
    // It is not among the installed views, and no folder can be given it.
    let all = views["all"].as_array().unwrap();
    assert!(!all.iter().any(|v| v["id"] == id.as_str()));
    let bound = app
        .service
        .call("bindView", json!({"session": session, "view": id}));
    assert_eq!(bound.unwrap_err().code, "no-view");
    let view = app
        .service
        .call("view", json!({"session": session, "view": id}))
        .unwrap();
    assert_eq!(view["about"]["name"], "Provider scan", "{view}");
    let section = app.service.call(
        "section",
        json!({"session": session, "view": id, "section": "scan", "row": 0}),
    );
    assert!(section.is_ok(), "{section:?}");
    // Its files are listed, but not as documents.
    let listing = app
        .service
        .call(
            "list",
            json!({"library": app.library, "path": "Example/foliolight-views"}),
        )
        .unwrap();
    let kinds = listing["entries"].as_array().unwrap().iter();
    assert!(
        kinds
            .filter(|e| e["name"] == "pack.yaml")
            .all(|e| e["kind"] == "attachment"),
        "{listing}"
    );
}

#[test]
fn only_the_folders_of_the_package_are_looked_in() {
    let app = start(None);
    app.add("foliolight-views", &pack("views"));
    assert_eq!(app.provided("Example/report.json"), Value::Null);
    assert_eq!(app.provided("Example/Scans/report.json"), Value::Null);
}

#[test]
fn a_changed_pack_is_not_offered_and_the_reason_is_shown() {
    let app = start(None);
    let folder = app.add("Example/foliolight-views", &pack("views"));
    let view = fs::read_to_string(folder.join("schemas/scan.view.yaml")).unwrap();
    put(
        &folder.join("schemas/scan.view.yaml"),
        view.replace("Title", "Heading").as_bytes(),
    );
    let found = app.provided("Example/report.json");
    assert!(refused(&found).contains("changed"), "{found}");
    assert!(
        found["detail"]
            .as_str()
            .unwrap()
            .starts_with("schemas/scan.view.yaml: "),
        "{found}"
    );
    assert_eq!(found["views"], Value::Null);
}

#[test]
fn a_pack_with_mistakes_or_code_is_not_offered() {
    let app = start(None);
    let folder = app.add("Example/foliolight-views", &pack("views"));
    put(&folder.join("run.sh"), b"echo no");
    let found = app.provided("Example/report.json");
    assert_eq!(refused(&found), "It has mistakes.", "{found}");
    assert!(
        found["detail"].as_str().unwrap().starts_with("run.sh"),
        "{found}"
    );
}

#[test]
fn an_organization_can_refuse_unsigned_packs() {
    let app = start(Some(
        "apiVersion: foliolight/config/v1\npacks:\n  allowUnsignedPacks: false\n",
    ));
    app.add("Example/foliolight-views", &pack("views"));
    let found = app.provided("Example/report.json");
    assert!(refused(&found).contains("organization"), "{found}");
}

#[test]
fn a_trusted_signature_counts_and_a_revoked_one_refuses() {
    let app = start(None);
    let folder = app.add("Example/foliolight-views", &pack("views"));
    let pair = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
    let sums = fs::File::open(folder.join(SUMS)).unwrap();
    let made = minisign::sign(Some(&pair.pk), &pair.sk, sums, None, Some("test key"));
    put(
        &folder.join(SIGNATURE),
        made.unwrap().to_string().as_bytes(),
    );
    assert_eq!(app.provided("Example/report.json")["trust"], "unsigned");

    // Keys are added with the command line, which uses these.
    let key = pair.pk.to_base64();
    let data = app.dir.path().join("data");
    let settings = Loaded::default();
    let id = packs::add_key(&key, "example-provider", &settings, Some(&data)).unwrap();
    assert_eq!(app.provided("Example/report.json")["trust"], "signed");

    packs::revoke_key(&id, &settings, Some(&data)).unwrap();
    let found = app.provided("Example/report.json");
    assert!(refused(&found).contains("no longer trusted"), "{found}");
}

#[test]
fn a_package_in_a_zip_offers_its_view() {
    let app = start(None);
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default;
    for (name, content) in pack("views") {
        zip.start_file(format!("foliolight-views/{name}"), options())
            .unwrap();
        zip.write_all(&content).unwrap();
    }
    zip.start_file("SAR/report.json", options()).unwrap();
    zip.write_all(REPORT.as_bytes()).unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    put(&app.dir.path().join("library/Example/package.zip"), &bytes);
    let found = app.provided("Example/package.zip/SAR/report.json");
    assert_eq!(
        found["folder"], "Example/package.zip/foliolight-views",
        "{found}"
    );
    assert_eq!(found["views"][0]["name"], "Provider scan");
}

#[test]
fn an_installed_pack_is_not_offered_again_and_a_clash_is_said() {
    let app = start(None);
    let folder = app.add("Example/foliolight-views", &pack("views"));
    *app.choice.lock().unwrap() = folder;
    let shown = app.service.call("packLook", json!({})).unwrap();
    let args = json!({"sha256sums": shown["sha256sums"], "allowUnsigned": true});
    app.service.call("packInstall", args).unwrap();
    assert_eq!(app.provided("Example/report.json"), Value::Null);

    // Another pack with the same view id.
    app.add("Example/Scans/foliolight-views", &pack("others"));
    let found = app.provided("Example/Scans/report.json");
    assert!(refused(&found).contains("already has a view"), "{found}");
}

/// A zip in the library with a report in `SAR` and these entries. A name that
/// ends in `>` is a link.
fn zipped(app: &App, entries: &[(String, Vec<u8>)]) -> Value {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default;
    for (name, content) in entries {
        if let Some(name) = name.strip_suffix('>') {
            zip.add_symlink(name, "elsewhere", options()).unwrap();
        } else {
            zip.start_file(name.as_str(), options()).unwrap();
            zip.write_all(content).unwrap();
        }
    }
    zip.start_file("SAR/report.json", options()).unwrap();
    zip.write_all(REPORT.as_bytes()).unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    put(&app.dir.path().join("library/Example/package.zip"), &bytes);
    app.provided("Example/package.zip/SAR/report.json")
}

fn under(folder: &str) -> Vec<(String, Vec<u8>)> {
    let files = pack("views").into_iter();
    files
        .map(|(name, content)| (format!("{folder}/{name}"), content))
        .collect()
}

#[test]
fn a_zip_that_hides_something_in_the_pack_is_refused() {
    for extra in ["foliolight-views/link>", "foliolight-views\\pack.yaml"] {
        let app = start(None);
        let mut entries = under("foliolight-views");
        entries.push((extra.to_owned(), b"other".to_vec()));
        let found = zipped(&app, &entries);
        assert_eq!(refused(&found), "It has mistakes.", "{extra}: {found}");
    }
    // A link in place of the folder does not let a pack further up be used.
    for near in ["SAR/foliolight-views>", "SAR/foliolight-views/pack.yaml>"] {
        let app = start(None);
        let mut entries = under("foliolight-views");
        entries.push((near.to_owned(), Vec::new()));
        let found = zipped(&app, &entries);
        assert_eq!(found["folder"], "Example/package.zip/SAR/foliolight-views");
        assert_eq!(refused(&found), "It has mistakes.", "{near}: {found}");
    }
}

#[test]
fn capitals_in_the_folder_name_do_not_matter_in_a_zip() {
    let app = start(None);
    let found = zipped(&app, &under("Foliolight-Views"));
    assert_eq!(found["views"][0]["name"], "Provider scan", "{found}");

    let app = start(None);
    let mut entries = under("Foliolight-Views");
    entries.extend(under("foliolight-views"));
    let found = zipped(&app, &entries);
    assert_eq!(refused(&found), "It has mistakes.", "{found}");
}

#[test]
fn another_pack_cannot_take_the_name_of_an_installed_one() {
    let app = start(None);
    let folder = app.add("elsewhere", &pack("views"));
    *app.choice.lock().unwrap() = folder;
    let shown = app.service.call("packLook", json!({})).unwrap();
    let args = json!({"sha256sums": shown["sha256sums"], "allowUnsigned": true});
    app.service.call("packInstall", args).unwrap();

    let mut other = pack("views");
    other.retain(|f| f.0 != SUMS);
    for (_, content) in &mut other {
        let text = String::from_utf8(content.clone()).unwrap();
        *content = text.replace("Title", "Heading").into_bytes();
    }
    let sums: String = other
        .iter()
        .map(|(n, b)| format!("{}  {n}\n", sha256(b)))
        .collect();
    other.push((SUMS.to_owned(), sums.into_bytes()));
    app.add("Example/foliolight-views", &other);
    let found = app.provided("Example/report.json");
    assert!(refused(&found).contains("same name"), "{found}");
}

#[cfg(unix)]
#[test]
fn a_linked_folder_is_refused_and_not_passed_over() {
    let app = start(None);
    app.add("Example/foliolight-views", &pack("views"));
    let elsewhere = app.add("elsewhere", &pack("others"));
    let link = app
        .dir
        .path()
        .join("library/Example/Scans/foliolight-views");
    std::os::unix::fs::symlink(elsewhere, link).unwrap();
    let found = app.provided("Example/Scans/report.json");
    assert_eq!(found["folder"], "Example/Scans/foliolight-views", "{found}");
    assert_eq!(found["detail"], "Links are not allowed in a pack.");
}
