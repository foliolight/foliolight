// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Installing, listing, trusting and removing view packs.

#![allow(clippy::unwrap_used)]

use foliolight_core::config::{self, Loaded};
use foliolight_core::pack_folder::{Reason, SIGNATURE, SUMS, sha256};
use foliolight_service::{Folders, Host, Service, packs, shelf};
use minisign::{KeyAlgorithm, KeyPair};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::{fs, io};

type Choice = Arc<Mutex<Option<PathBuf>>>;

struct Fixed(Choice);

impl Host for Fixed {
    fn choose_folder(&self) -> Option<PathBuf> {
        self.0.lock().unwrap().clone()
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
    choice: Choice,
    dir: tempfile::TempDir,
}

fn put(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A pack with one view, `example-publisher/<view>`.
fn pack(folder: &Path, name: &str, version: &str, view: &str) {
    let manifest = format!(
        "apiVersion: foliolight/schema-pack/v1
kind: SchemaPack
metadata:
  id: example-publisher/{name}
  name: Example {name}
  version: {version}
  license: Apache-2.0
  publisher: {{name: Example Publisher}}
requires:
  foliolight: '>=0.1.0, <2.0.0'
  viewSchemaApi: foliolight/view-schema/v1
schemas:
  - path: schemas/a.view.yaml
"
    );
    let view = format!(
        "apiVersion: foliolight/view-schema/v1
kind: ViewSchema
metadata: {{id: example-publisher/{view}, name: Example {view}, version: 1.0.0}}
match: {{formats: [json], all: [{{rootKey: scan}}]}}
sections:
  - id: scan
    label: Scan
    source: /scan
    layout: fields
    fields: [{{path: title, label: Title}}]
"
    );
    put(&folder.join("pack.yaml"), &manifest);
    put(&folder.join("schemas/a.view.yaml"), &view);
    put(&folder.join("docs/README.md"), "# About\n");
    let names = ["docs/README.md", "pack.yaml", "schemas/a.view.yaml"];
    let line = |n: &&str| format!("{}  {n}\n", sha256(&fs::read(folder.join(n)).unwrap()));
    put(
        &folder.join(SUMS),
        &names.iter().map(line).collect::<String>(),
    );
}

/// Signed with a key made for this run and thrown away.
fn sign(folder: &Path) -> String {
    let pair = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
    let sums = fs::File::open(folder.join(SUMS)).unwrap();
    let made = minisign::sign(Some(&pair.pk), &pair.sk, sums, None, Some("test key"));
    put(&folder.join(SIGNATURE), &made.unwrap().to_string());
    pair.pk.to_base64()
}

fn start(policy: Option<&str>) -> App {
    let dir = tempfile::tempdir().unwrap();
    let choice = Choice::default();
    let mut folders = Folders {
        data: Some(dir.path().join("data")),
        ..Folders::default()
    };
    if let Some(policy) = policy {
        put(&dir.path().join("policy/foliolight-policy.yaml"), policy);
        folders.policy = vec![dir.path().join("policy")];
    }
    App {
        service: Service::new(Arc::new(Fixed(Arc::clone(&choice))), folders),
        choice,
        dir,
    }
}

impl App {
    fn ask(&self, command: &str, args: Value) -> Result<Value, String> {
        self.service.call(command, args).map_err(|f| f.code)
    }

    fn choose(&self, folder: &Path) {
        *self.choice.lock().unwrap() = Some(folder.to_owned());
    }

    fn install(&self, folder: &Path, allow: bool) -> Result<Value, String> {
        self.choose(folder);
        let shown = self.ask("packLook", json!({}))?;
        self.agree(&shown, allow)
    }

    /// Install the pack that was shown.
    fn agree(&self, shown: &Value, allow: bool) -> Result<Value, String> {
        let args = json!({"allowUnsigned": allow, "sha256sums": shown["sha256sums"]});
        self.ask("packInstall", args)
    }

    fn listed(&self) -> Vec<String> {
        let answer = self.ask("packs", json!({})).unwrap();
        let each = answer["packs"].as_array().unwrap().iter();
        each.map(|p| {
            let state = if p["active"] == true {
                "used"
            } else {
                "not used"
            };
            format!("{} {} {state}", p["name"], p["version"]).replace('"', "")
        })
        .collect()
    }

    fn data(&self) -> PathBuf {
        self.dir.path().join("data")
    }

    fn settings(&self) -> Loaded {
        config::load(Some(&self.data()), &[self.dir.path().join("policy")])
    }

    fn has_view(&self, id: &str) -> bool {
        let shelf = shelf::build(&self.settings(), Some(&self.data()));
        shelf.get(id).is_some()
    }
}

#[test]
fn a_pack_that_nothing_vouches_for_needs_a_yes() {
    let app = start(None);
    let from = app.dir.path().join("a");
    pack(&from, "scans", "1.0.0", "scan");
    app.choose(&from);
    let shown = app.ask("packLook", json!({})).unwrap();
    assert_eq!(shown["trust"], "unsigned");
    assert_eq!(shown["reason"], "no-signature");
    assert_eq!(shown["readme"], "# About\n");
    assert_eq!(app.install(&from, false).unwrap_err(), "pack-unsigned");
    assert!(app.listed().is_empty());
    app.install(&from, true).unwrap();
    assert_eq!(app.listed(), ["Example scans 1.0.0 used"]);
    assert!(app.has_view("example-publisher/scan"));
    // Once more changes nothing.
    app.install(&from, true).unwrap();
    let which = json!({"id": "example-publisher/scans", "version": "1.0.0"});
    app.ask("packRemove", which.clone()).unwrap();
    assert!(!app.has_view("example-publisher/scan"));
    assert_eq!(app.ask("packRemove", which).unwrap_err(), "no-pack");
    assert!(from.join("pack.yaml").exists());
}

#[test]
fn a_pack_changed_after_it_was_shown_is_not_installed() {
    let app = start(None);
    let from = app.dir.path().join("a");
    pack(&from, "scans", "1.0.0", "scan");
    app.choose(&from);
    let shown = app.ask("packLook", json!({})).unwrap();
    pack(&from, "scans", "1.0.0", "other");
    assert_eq!(app.agree(&shown, true).unwrap_err(), "pack-changed");
    // And what was shown is used up.
    assert_eq!(app.agree(&shown, true).unwrap_err(), "pack-changed");
    // Looking at another pack does not turn an old yes into one for it.
    let other = app.ask("packLook", json!({})).unwrap();
    assert_eq!(app.agree(&shown, true).unwrap_err(), "pack-changed");
    app.ask("packLook", json!({})).unwrap();
    app.agree(&other, true).unwrap();
}

#[test]
fn a_signature_added_later_is_kept_with_the_installed_copy() {
    let app = start(None);
    let from = app.dir.path().join("a");
    pack(&from, "scans", "1.0.0", "scan");
    app.install(&from, true).unwrap();
    let key = sign(&from);
    let (data, set) = (app.data(), app.settings());
    packs::add_key(&key, "example-publisher", &set, Some(&data)).unwrap();
    app.install(&from, false).unwrap();
    let answer = app.ask("packs", json!({})).unwrap();
    assert_eq!(answer["packs"][0]["trust"], "signed");
    assert_eq!(answer["packs"][0]["namespace"], "example-publisher");
}

#[test]
fn an_approved_pack_ends_with_its_key_even_without_the_signature() {
    let app = start(None);
    let from = app.dir.path().join("a");
    pack(&from, "scans", "1.0.0", "scan");
    let key = sign(&from);
    let (data, set) = (app.data(), app.settings());
    let data = Some(data.as_path());
    let approved = packs::pin(&from, &set, data).unwrap();
    assert_eq!(approved.reason, Reason::Pinned);
    app.install(&from, false).unwrap();
    let id = packs::add_key(&key, "example-publisher", &set, data).unwrap();
    packs::revoke_key(&id, &set, data).unwrap();
    // Once more leaves no second entry.
    packs::revoke_key(&id, &set, data).unwrap();
    assert_eq!(packs::own_trust(data).unwrap().keys.len(), 1);
    fs::remove_file(from.join("SHA256SUMS.minisig")).unwrap();
    assert_eq!(app.install(&from, true).unwrap_err(), "pack-revoked");
    let refused = packs::pin(&from, &set, data).unwrap_err();
    assert_eq!(refused.code, "pack-revoked");
    let other = packs::add_key(&key, "another", &set, data).unwrap_err();
    assert_eq!(other.code, "key-revoked");
}

#[test]
fn no_pack_is_used_when_the_list_of_keys_cannot_be_read() {
    let app = start(None);
    let from = app.dir.path().join("a");
    pack(&from, "scans", "1.0.0", "scan");
    app.install(&from, true).unwrap();
    fs::write(app.data().join("trust.yaml"), "keys: [").unwrap();
    assert!(!app.has_view("example-publisher/scan"));
    assert_eq!(app.listed(), ["Example scans 1.0.0 not used"]);
    assert_eq!(app.install(&from, true).unwrap_err(), "trust-unreadable");
}

#[test]
fn a_key_is_trusted_only_when_the_pack_is_signed_with_it() {
    let app = start(None);
    let (a, b) = (app.dir.path().join("a"), app.dir.path().join("b"));
    pack(&a, "one", "1.0.0", "one");
    pack(&b, "two", "1.0.0", "two");
    let (key, other) = (sign(&a), sign(&b));
    let (data, set) = (app.data(), app.settings());
    let data = Some(data.as_path());
    let install = |from, key: &str| packs::install(from, &set, data, true, None, Some(key));
    assert_eq!(install(&a, &other).unwrap_err().code, "key-no-match");
    assert!(packs::own_trust(data).unwrap().keys.is_empty());
    assert!(app.listed().is_empty());
    install(&a, &key).unwrap();
    assert_eq!(packs::own_trust(data).unwrap().keys.len(), 1);
}

#[cfg(unix)]
#[test]
fn removing_a_pack_never_follows_a_link() {
    let app = start(None);
    let away = app.dir.path().join("away");
    fs::create_dir_all(away.join("1.0.0")).unwrap();
    let publisher = app.data().join("packs/example-publisher");
    fs::create_dir_all(&publisher).unwrap();
    std::os::unix::fs::symlink(&away, publisher.join("scans")).unwrap();
    let which = json!({"id": "example-publisher/scans", "version": "1.0.0"});
    assert_eq!(app.ask("packRemove", which).unwrap_err(), "no-pack");
    assert!(away.join("1.0.0").exists());
}

#[test]
fn an_installed_pack_that_was_changed_stops_being_used() {
    let app = start(None);
    let from = app.dir.path().join("a");
    pack(&from, "scans", "1.0.0", "scan");
    app.install(&from, true).unwrap();
    let place = app.data().join("packs/example-publisher/scans/1.0.0");
    let view = place.join("schemas/a.view.yaml");
    let text = fs::read_to_string(&view).unwrap();
    fs::write(&view, text.replace("Title}", "Titel}")).unwrap();
    assert!(!app.has_view("example-publisher/scan"));
    let answer = app.ask("packs", json!({})).unwrap();
    assert_eq!(answer["packs"][0]["changed"], true);
}

#[test]
fn a_trusted_signature_is_enough_until_the_key_is_withdrawn() {
    let app = start(None);
    let from = app.dir.path().join("a");
    pack(&from, "scans", "1.0.0", "scan");
    let key = sign(&from);
    let data = app.data();
    let set = app.settings();
    let add = |publisher| packs::add_key(&key, publisher, &set, Some(&data));
    // A key speaks only for its own publisher.
    add("someone-else").unwrap();
    assert_eq!(app.install(&from, false).unwrap_err(), "pack-unsigned");
    let id = add("example-publisher").unwrap();
    assert_eq!(app.install(&from, false).unwrap()["trust"], "signed");
    assert!(app.has_view("example-publisher/scan"));
    packs::revoke_key(&id, &set, Some(&data)).unwrap();
    assert!(!app.has_view("example-publisher/scan"));
    assert_eq!(app.install(&from, true).unwrap_err(), "pack-revoked");
    assert_eq!(add("example-publisher").unwrap_err().code, "key-revoked");
}

#[test]
fn the_newest_version_is_used_and_removing_it_goes_back() {
    let app = start(None);
    for version in ["1.9.0", "1.10.0"] {
        let from = app.dir.path().join(version);
        pack(&from, "scans", version, "scan");
        app.install(&from, true).unwrap();
    }
    let both = ["Example scans 1.10.0 used", "Example scans 1.9.0 not used"];
    assert_eq!(app.listed(), both);
    let which = json!({"id": "example-publisher/scans", "version": "1.10.0"});
    app.ask("packRemove", which).unwrap();
    assert_eq!(app.listed(), ["Example scans 1.9.0 used"]);
}

#[test]
fn two_packs_cannot_have_the_same_view() {
    let app = start(None);
    let (a, b) = (app.dir.path().join("a"), app.dir.path().join("b"));
    pack(&a, "one", "1.0.0", "scan");
    pack(&b, "two", "1.0.0", "scan");
    app.install(&a, true).unwrap();
    assert_eq!(app.install(&b, true).unwrap_err(), "pack-clash");
}

#[test]
fn a_shared_folder_offers_packs_but_does_not_decide() {
    let app = start(None);
    let shared = app.dir.path().join("shared");
    pack(&shared.join("plain"), "plain", "1.0.0", "plain");
    pack(&shared.join("signed"), "signed", "1.0.0", "signed");
    fs::create_dir_all(shared.join("notes")).unwrap();
    let key = sign(&shared.join("signed"));
    app.choose(&shared);
    app.ask("packFolderAdd", json!({})).unwrap();
    let data = app.data();
    let set = app.settings();
    packs::add_key(&key, "example-publisher", &set, Some(&data)).unwrap();
    let expected = ["Example plain 1.0.0 not used", "Example signed 1.0.0 used"];
    assert_eq!(app.listed(), expected);
    assert!(!app.has_view("example-publisher/plain"));
    let answer = app.ask("packs", json!({})).unwrap();
    let which = json!({"pack": {"sha256sums": answer["packs"][0]["sha256sums"]}});
    let shown = app.ask("packLook", which).unwrap();
    app.agree(&shown, true).unwrap();
    assert!(app.has_view("example-publisher/plain"));
    app.ask("packFolderRemove", json!({"path": shared}))
        .unwrap();
    assert_eq!(app.listed(), ["Example plain 1.0.0 used"]);
}

#[test]
fn policy_decides_what_may_be_trusted() {
    let app = start(Some(
        "apiVersion: foliolight/policy/v1
locked: {packs.dropFolders: []}
trust: {preseedFile: trust.yaml, allowUserKeys: false, allowUnsignedPacks: false}
",
    ));
    let from = app.dir.path().join("a");
    pack(&from, "scans", "1.0.0", "scan");
    let sums = sha256(&fs::read(from.join(SUMS)).unwrap());
    let trust = app.dir.path().join("policy/trust.yaml");
    // Named and missing: nothing is trusted, and it says so.
    assert_eq!(app.settings().problems, ["policy trust.preseedFile"]);
    assert_eq!(app.install(&from, true).unwrap_err(), "pack-policy");
    assert_eq!(
        app.ask("packFolderAdd", json!({})).unwrap_err(),
        "setting-refused"
    );
    let set = app.settings();
    let pinned = packs::pin(&from, &set, Some(&app.data()));
    assert_eq!(pinned.err().unwrap().code, "trust-policy");
    put(
        &trust,
        &format!(
            "apiVersion: foliolight/trust/v1
kind: TrustStore
pinnedPacks:
  - {{id: example-publisher/scans, version: 1.0.0, sha256sums: {sums}}}
"
        ),
    );
    let set = app.settings();
    assert!(set.problems.is_empty(), "{:?}", set.problems);
    let done = packs::install(&from, &set, Some(&app.data()), false, None, None).unwrap();
    assert_eq!(done.pack.trust, foliolight_core::pack::Trust::Pinned);
    assert!(app.has_view("example-publisher/scan"));
}
