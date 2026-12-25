// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Packs from outside: what is accepted, what is not, and who vouches for
//! them. The keys are made for each run and thrown away.

#![allow(clippy::unwrap_used)]

use foliolight_core::pack::Trust;
use foliolight_core::pack_folder::{Checked, Reason, Refusal, SIGNATURE, SUMS, check, sha256};
use foliolight_core::trust::{Key, KeyStatus, Pinned, TrustStore, key_id, read_key};
use minisign::{KeyAlgorithm, KeyPair};
use semver::Version;
use std::fs;
use std::path::Path;

const MANIFEST: &str = "apiVersion: foliolight/schema-pack/v1
kind: SchemaPack
metadata:
  id: example-publisher/scans
  name: Example scans
  version: 1.2.0
  license: Apache-2.0
  publisher:
    name: Example Publisher
requires:
  foliolight: '>=0.1.0, <2.0.0'
  viewSchemaApi: foliolight/view-schema/v1
schemas:
  - path: schemas/scan.view.yaml
";

const VIEW: &str = "apiVersion: foliolight/view-schema/v1
kind: ViewSchema
metadata:
  id: example-publisher/scan
  name: Example scan
  version: 1.0.0
match:
  formats: [json]
  all:
    - rootKey: scan
sections:
  - id: scan
    label: Scan
    source: /scan
    layout: fields
    fields:
      - path: title
        label: Title
";

fn write(folder: &Path, name: &str, text: &str) {
    let path = folder.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn list(folder: &Path, names: &[&str]) {
    let line = |n: &&str| format!("{}  {n}\n", sha256(&fs::read(folder.join(n)).unwrap()));
    let text: String = names.iter().map(line).collect();
    write(folder, SUMS, &text);
}

fn good(folder: &Path) {
    write(folder, "pack.yaml", MANIFEST);
    write(folder, "schemas/scan.view.yaml", VIEW);
    list(folder, &["pack.yaml", "schemas/scan.view.yaml"]);
}

fn keys() -> KeyPair {
    KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap()
}

fn sign(folder: &Path, pair: &KeyPair) {
    let sums = fs::File::open(folder.join(SUMS)).unwrap();
    let made = minisign::sign(
        Some(&pair.pk),
        &pair.sk,
        sums,
        None,
        Some("throwaway test key"),
    );
    write(folder, SIGNATURE, &made.unwrap().to_string());
}

fn trusting(pair: &KeyPair, publisher: &str, status: KeyStatus) -> TrustStore {
    let public_key = pair.pk.to_base64();
    let key = Key {
        publisher: publisher.into(),
        key_id: key_id(&public_key).unwrap(),
        public_key,
        added_at: String::new(),
        status,
    };
    TrustStore {
        keys: vec![key],
        pinned_packs: Vec::new(),
    }
}

fn look(folder: &Path, store: &TrustStore) -> Result<Checked, Refusal> {
    check(folder, store, &Version::new(0, 1, 0), &[])
}

fn refused(folder: &Path) -> String {
    let refusal = look(folder, &TrustStore::default()).unwrap_err();
    let kind = match &refusal {
        Refusal::Changed(_) => "changed",
        Refusal::Invalid(_) => "invalid",
        Refusal::Cloud(_) => "cloud",
    };
    let first = &refusal.mistakes()[0];
    format!("{kind} {}: {}", first.at, first.message)
}

#[test]
fn a_sound_pack_is_read_and_not_trusted_by_itself() {
    let dir = tempfile::tempdir().unwrap();
    good(dir.path());
    let found = look(dir.path(), &TrustStore::default()).unwrap();
    assert_eq!(found.pack.id, "example-publisher/scans");
    assert_eq!(found.pack.trust, Trust::Unsigned);
    assert_eq!(found.reason, Reason::NoSignature);
    assert_eq!(found.files.len(), 3);
}

#[test]
fn a_changed_added_or_missing_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    good(dir.path());
    write(
        dir.path(),
        "schemas/scan.view.yaml",
        &VIEW.replace("Title", "Titel"),
    );
    assert!(refused(dir.path()).starts_with("changed schemas/scan.view.yaml"));
    good(dir.path());
    write(dir.path(), "docs/README.md", "# New");
    assert!(refused(dir.path()).starts_with("changed docs/README.md"));
    fs::remove_file(dir.path().join("docs/README.md")).unwrap();
    assert!(look(dir.path(), &TrustStore::default()).is_ok());
    fs::remove_file(dir.path().join("schemas/scan.view.yaml")).unwrap();
    assert!(refused(dir.path()).starts_with("changed schemas/scan.view.yaml"));
    fs::remove_file(dir.path().join(SUMS)).unwrap();
    assert!(refused(dir.path()).starts_with("invalid SHA256SUMS"));
}

#[test]
fn only_data_files_with_plain_names_are_allowed() {
    for name in [
        "run.ps1",
        "view.js",
        "tool.exe",
        "page.html",
        "picture.svg",
        ".hidden.yaml",
        "noextension",
        "a/b/c/d/deep.txt",
        "con.txt",
        "docs/SHA256SUMS",
    ] {
        let dir = tempfile::tempdir().unwrap();
        good(dir.path());
        // Windows does not let a test make a file with a device name.
        if cfg!(windows) && name == "con.txt" {
            continue;
        }
        write(dir.path(), name, "x");
        list(dir.path(), &["pack.yaml", "schemas/scan.view.yaml", name]);
        assert!(refused(dir.path()).starts_with("invalid "), "{name}");
    }
}

#[cfg(unix)]
#[test]
fn a_link_is_refused_even_when_its_target_is_fine() {
    let dir = tempfile::tempdir().unwrap();
    let pack = dir.path().join("pack");
    good(&pack);
    write(dir.path(), "outside.txt", "secret");
    std::os::unix::fs::symlink(dir.path().join("outside.txt"), pack.join("in.txt")).unwrap();
    assert!(refused(&pack).contains("Links are not allowed"));
    std::os::unix::fs::symlink(&pack, dir.path().join("linked")).unwrap();
    assert!(refused(&dir.path().join("linked")).contains("A pack is a folder"));
}

#[test]
fn sizes_and_counts_are_limited() {
    let dir = tempfile::tempdir().unwrap();
    good(dir.path());
    write(dir.path(), "big.txt", &"x".repeat(5 * 1024 * 1024));
    assert!(refused(dir.path()).contains("5 MB"));
    fs::remove_file(dir.path().join("big.txt")).unwrap();
    for n in 0..200 {
        write(dir.path(), &format!("docs/{n}.txt"), "x");
    }
    assert!(refused(dir.path()).contains("200 files"));
}

#[test]
fn a_pack_keeps_to_its_own_name_and_version() {
    let change = |from: &str, to: &str| {
        let dir = tempfile::tempdir().unwrap();
        good(dir.path());
        write(dir.path(), "pack.yaml", &MANIFEST.replace(from, to));
        list(dir.path(), &["pack.yaml", "schemas/scan.view.yaml"]);
        refused(dir.path())
    };
    let publisher = "id: example-publisher/scans";
    assert!(change(publisher, "id: another/scans").contains("another publisher"));
    assert!(change(publisher, "id: foliolight/scans").contains("another publisher"));
    assert!(change(publisher, "id: example-publisher/con").contains("small letters"));
    assert!(change("0.1.0, <2.0.0", "2.0.0").contains("another version"));
    assert!(change("license: Apache-2.0", "description: x").contains("missing"));
    let dir = tempfile::tempdir().unwrap();
    good(dir.path());
    write(
        dir.path(),
        "schemas/scan.view.yaml",
        &VIEW.replace("layout: fields", "layout: magic"),
    );
    list(dir.path(), &["pack.yaml", "schemas/scan.view.yaml"]);
    assert!(refused(dir.path()).starts_with("invalid schemas/scan.view.yaml/sections/0"));
}

#[test]
fn reserved_names_are_refused() {
    for name in ["foliolight", "builtin", "local"] {
        let dir = tempfile::tempdir().unwrap();
        good(dir.path());
        write(
            dir.path(),
            "pack.yaml",
            &MANIFEST.replace("example-publisher/", &format!("{name}/")),
        );
        write(
            dir.path(),
            "schemas/scan.view.yaml",
            &VIEW.replace("example-publisher/", &format!("{name}/")),
        );
        list(dir.path(), &["pack.yaml", "schemas/scan.view.yaml"]);
        assert!(refused(dir.path()).contains("reserved"), "{name}");
    }
}

#[test]
fn a_signature_counts_only_with_a_trusted_key_of_that_publisher() {
    let dir = tempfile::tempdir().unwrap();
    good(dir.path());
    let pair = keys();
    sign(dir.path(), &pair);
    let with = |store: &TrustStore| {
        let found = look(dir.path(), store).unwrap();
        (found.pack.trust, found.reason)
    };
    let own = trusting(&pair, "example-publisher", KeyStatus::Active);
    assert_eq!(with(&own), (Trust::Signed, Reason::Signed));
    let nobody = TrustStore::default();
    assert_eq!(with(&nobody), (Trust::Unsigned, Reason::UnknownKey));
    let other = trusting(&pair, "another-publisher", KeyStatus::Active);
    assert_eq!(with(&other), (Trust::Unsigned, Reason::UnknownKey));
    let mut withdrawn = trusting(&pair, "example-publisher", KeyStatus::Revoked);
    assert_eq!(with(&withdrawn), (Trust::Unsigned, Reason::RevokedKey));
    // Nor does damage to the signature turn it into one that is only unknown.
    let at = dir.path().join("SHA256SUMS.minisig");
    let text = fs::read_to_string(&at).unwrap();
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    // Past the ID of the key, in the signature itself.
    let new = if &lines[1][40..41] == "A" { "B" } else { "A" };
    lines[1].replace_range(40..41, new);
    fs::write(&at, lines.join("\n")).unwrap();
    assert_eq!(with(&withdrawn), (Trust::Unsigned, Reason::RevokedKey));
    fs::write(&at, text).unwrap();
    // An approval by hash does not bring a withdrawn key back.
    withdrawn.pinned_packs = own_pin(dir.path());
    assert_eq!(with(&withdrawn), (Trust::Unsigned, Reason::RevokedKey));
}

fn own_pin(folder: &Path) -> Vec<Pinned> {
    vec![Pinned {
        id: "example-publisher/scans".into(),
        version: "1.2.0".into(),
        sha256sums: sha256(&fs::read(folder.join(SUMS)).unwrap()),
        key_id: None,
    }]
}

#[test]
fn a_pack_listed_again_after_signing_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    good(dir.path());
    let pair = keys();
    sign(dir.path(), &pair);
    write(
        dir.path(),
        "schemas/scan.view.yaml",
        &VIEW.replace("Title", "Titel"),
    );
    list(dir.path(), &["pack.yaml", "schemas/scan.view.yaml"]);
    let store = trusting(&pair, "example-publisher", KeyStatus::Active);
    let refusal = look(dir.path(), &store).unwrap_err();
    assert!(matches!(refusal, Refusal::Changed(_)));
}

#[test]
fn an_approval_by_hash_covers_one_exact_pack() {
    let dir = tempfile::tempdir().unwrap();
    good(dir.path());
    let store = TrustStore {
        pinned_packs: own_pin(dir.path()),
        ..TrustStore::default()
    };
    assert_eq!(look(dir.path(), &store).unwrap().pack.trust, Trust::Pinned);
    write(
        dir.path(),
        "schemas/scan.view.yaml",
        &VIEW.replace("Title", "Titel"),
    );
    list(dir.path(), &["pack.yaml", "schemas/scan.view.yaml"]);
    assert_eq!(
        look(dir.path(), &store).unwrap().pack.trust,
        Trust::Unsigned
    );
}

#[test]
fn a_trust_store_comes_back_as_saved_and_mistakes_add_no_trust() {
    let pair = keys();
    let store = trusting(&pair, "example-publisher", KeyStatus::Active);
    let read = |text: &str| {
        let value = foliolight_core::pack::read_value("trust.yaml", text.as_bytes()).unwrap();
        TrustStore::read(&value)
    };
    assert_eq!(read(&store.to_yaml()), Some(store.clone()));
    let id = &store.keys[0].key_id;
    assert_eq!(
        read(&store.to_yaml().replace(id.as_str(), "0123456789ABCDEF")),
        None
    );
    let file = pair.pk.to_box().unwrap().to_string();
    assert!(file.contains(id.as_str()), "the same ID as minisign shows");
    assert_eq!(read_key(&file), Some(store.keys[0].public_key.clone()));
    assert_eq!(read_key("not a key"), None);
    // A key withdrawn by the administrator stays withdrawn.
    let withdrawn = trusting(&pair, "example-publisher", KeyStatus::Revoked);
    let both = withdrawn.clone().and(store.clone());
    assert_eq!(both, withdrawn);
    assert_eq!(store.and(withdrawn.clone()), withdrawn);
}

#[test]
fn a_view_is_limited_whatever_its_name_and_a_format_has_to_work() {
    let dir = tempfile::tempdir().unwrap();
    good(dir.path());
    let manifest = MANIFEST.replace("schemas/scan.view.yaml", "schemas/scan.yaml");
    write(dir.path(), "pack.yaml", &manifest);
    fs::remove_file(dir.path().join("schemas/scan.view.yaml")).unwrap();
    let large = format!("{VIEW}\n# {}\n", "x".repeat(1024 * 1024));
    write(dir.path(), "schemas/scan.yaml", &large);
    list(dir.path(), &["pack.yaml", "schemas/scan.yaml"]);
    assert!(refused(dir.path()).contains("1 MB"));

    let dir = tempfile::tempdir().unwrap();
    good(dir.path());
    let format = "formats:\n  - {id: scans, name: Scans, file: scans.yaml}\n";
    write(dir.path(), "pack.yaml", &format!("{MANIFEST}{format}"));
    write(dir.path(), "scans.yaml", "$id: https://example.com/scans\n");
    list(
        dir.path(),
        &["pack.yaml", "schemas/scan.view.yaml", "scans.yaml"],
    );
    assert!(refused(dir.path()).contains("formats/0/file"));
}
