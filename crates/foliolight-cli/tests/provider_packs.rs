// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! The template for provider packs, and the packs offered in
//! `packs/providers`, checked the way the guide says.

#![allow(clippy::unwrap_used)]

use foliolight_core::Limits;
use foliolight_core::document::Document;
use foliolight_core::pack::{Files, Installed, Shelf, Trust, read, read_value};
use foliolight_core::pack_folder::gather;
use foliolight_core::parsers::node::Flow;
use foliolight_core::view::{Outcome, View};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

const LICENSES: [&str; 6] = [
    "Apache-2.0",
    "MIT",
    "CC0-1.0",
    "CC-BY-4.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
];

fn run(settings: &Path, args: &[&str]) -> (bool, Value) {
    let done = Command::new(env!("CARGO_BIN_EXE_foliolight-cli"))
        .arg("--config")
        .arg(settings)
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    let out = serde_json::from_slice(&done.stdout).unwrap_or(Value::Null);
    (done.status.success(), out)
}

fn yaml(path: &Path) -> Value {
    read_value("file.yaml", &std::fs::read(path).unwrap()).unwrap()
}

fn files(folder: &Path) -> Vec<PathBuf> {
    let list = std::fs::read_dir(folder).into_iter().flatten();
    let mut found: Vec<_> = list
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            !p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'))
        })
        .collect();
    found.sort();
    found
}

/// What is wrong with a pack and its samples, in a folder laid out as
/// `packs/providers` says. `id` is the name its folders give it.
fn problems(folder: &Path, id: Option<&str>) -> Vec<String> {
    let mut found = Vec::new();
    let pack = folder.join("pack");
    let pack_text = pack.to_str().unwrap();
    let settings = tempfile::tempdir().unwrap();
    let (ok, checked) = run(settings.path(), &["pack", "validate", pack_text]);
    if !ok {
        return vec![format!("the pack does not validate: {}", checked["errors"])];
    }
    if id.is_some_and(|id| checked["data"]["id"] != id) {
        found.push("its id is not the name of its folders".to_owned());
    }
    let manifest = yaml(&pack.join("pack.yaml"));
    let license = manifest["metadata"]["license"].as_str().unwrap_or_default();
    if !LICENSES.contains(&license) {
        found.push(format!("the license {license} is not on the list"));
    }
    let install = ["pack", "install", pack_text, "--allow-unsigned"];
    let (ok, installed) = run(settings.path(), &install);
    if !ok {
        found.push(format!("it cannot be installed: {}", installed["errors"]));
        return found;
    }
    let samples = files(&folder.join("samples"));
    if samples.is_empty() {
        found.push("there are no samples".to_owned());
    }
    for sample in &samples {
        let shown = sample.to_str().unwrap();
        let (ok, seen) = run(settings.path(), &["detect", "--fit", shown]);
        if !ok {
            found.push(format!("{shown} cannot be read: {}", seen["errors"]));
        }
    }
    for installed in views(&pack) {
        found.extend(untried(settings.path(), &installed.view, &samples));
    }
    found
}

fn views(pack: &Path) -> Vec<Installed> {
    let files = gather(pack).unwrap();
    let files: Files<'_> = files.iter().map(|(n, b)| (n.clone(), &b[..])).collect();
    Shelf::new(&[read(&files, Trust::Unsigned).unwrap()], &[]).views
}

/// What of a view no sample shows to work. `detect --fit` alone is not enough:
/// a view can fit a file and show none of its records.
fn untried(settings: &Path, view: &View, samples: &[PathBuf]) -> Vec<String> {
    let id = view.id.as_str();
    let go = &mut |_| Flow::Continue;
    let fitting: Vec<&PathBuf> = samples
        .iter()
        .filter(|sample| {
            let (_, seen) = run(settings, &["detect", sample.to_str().unwrap()]);
            let mut listed = seen["data"]["views"].as_array().into_iter().flatten();
            let Ok(Some(document)) = Document::open(sample, &Limits::default(), go) else {
                return false;
            };
            listed.any(|v| v["id"] == id)
                && document.build_index(go).is_ok()
                && view
                    .fits(&document)
                    .is_ok_and(|f| f.outcome != Outcome::DoesNotFit)
        })
        .collect();
    if fitting.is_empty() {
        return vec![format!("{id} fits no sample")];
    }
    let mut found = Vec::new();
    for dataset in &view.datasets {
        let has_rows = fitting.iter().any(|sample| {
            let out = settings.join("rows.csv");
            let args = [
                "export",
                sample.to_str().unwrap(),
                "--view",
                id,
                "--dataset",
                &dataset.id,
                "--format",
                "csv",
                "--out",
                out.to_str().unwrap(),
                "--force",
            ];
            let (ok, done) = run(settings, &args);
            ok && done["data"]["rows"].as_u64().is_some_and(|n| n > 0)
        });
        if !has_rows {
            found.push(format!("{id}: no sample has rows for {}", dataset.id));
        }
    }
    found
}

fn packs() -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs");
    path.canonicalize().unwrap()
}

#[test]
fn the_template_is_ready_to_copy() {
    let template = packs().join("template");
    assert_eq!(
        problems(&template, Some("example-provider/scan-views")),
        [""; 0]
    );
    // As committed, so that validating a copy of it works at once.
    let pack = template.join("pack");
    let settings = tempfile::tempdir().unwrap();
    let (_, hashed) = run(settings.path(), &["pack", "hash", pack.to_str().unwrap()]);
    assert_eq!(hashed["data"]["changed"], json!(false), "{hashed}");
}

#[test]
fn every_offered_pack_follows_the_format() {
    for publisher in files(&packs().join("providers")) {
        if !publisher.is_dir() {
            continue;
        }
        for folder in files(&publisher) {
            let name = |p: &Path| p.file_name().unwrap().to_string_lossy().into_owned();
            let id = format!("{}/{}", name(&publisher), name(&folder));
            assert_eq!(problems(&folder, Some(&id)), [""; 0], "{id}");
        }
    }
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in files(from) {
        let target = to.join(entry.file_name().unwrap());
        if entry.is_dir() {
            copy(&entry, &target);
        } else {
            std::fs::copy(&entry, target).unwrap();
        }
    }
}

#[test]
fn the_checks_find_what_they_are_for() {
    let folder = tempfile::tempdir().unwrap();
    copy(&packs().join("template"), folder.path());
    let manifest = folder.path().join("pack/pack.yaml");
    let text = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(
        &manifest,
        text.replace("license: Apache-2.0", "license: GPL-3.0"),
    )
    .unwrap();
    std::fs::remove_dir_all(folder.path().join("samples")).unwrap();
    let settings = tempfile::tempdir().unwrap();
    let pack = folder.path().join("pack");
    run(settings.path(), &["pack", "hash", pack.to_str().unwrap()]);
    let found = problems(folder.path(), Some("someone-else/scan-views"));
    assert_eq!(
        found,
        [
            "its id is not the name of its folders",
            "the license GPL-3.0 is not on the list",
            "there are no samples",
            "example-provider/scan-report fits no sample",
        ]
    );
}
