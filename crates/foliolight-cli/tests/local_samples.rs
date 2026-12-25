// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

//! Checks real packages that cannot be shared. `FOLIOLIGHT_LOCAL_SAMPLES`
//! names a JSON file that lists them and what is expected. Without it there is
//! nothing to check. Failures name an entry by its number, never by its file.
//!
//! ```json
//! [{
//!   "file": "path, from the folder of this list",
//!   "format": "vulnerability-detail-report",
//!   "rows": [{"dataset": "active", "filter": "status=", "count": 3}],
//!   "sameAs": "path of a file with the same content"
//! }]
//! ```
//!
//! `format` is `null` for a file that must not be recognized.

#![allow(clippy::unwrap_used)]

use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(settings: &Path, args: &[&str]) -> Value {
    let done = Command::new(env!("CARGO_BIN_EXE_foliolight-cli"))
        .args(args)
        .arg("--json")
        .arg("--config")
        .arg(settings)
        .output()
        .unwrap();
    serde_json::from_slice(&done.stdout).unwrap()
}

/// The content of a file, unpacked if it is compressed.
fn content(path: &Path) -> Vec<u8> {
    let bytes = std::fs::read(path).unwrap();
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return bytes;
    }
    let mut out = Vec::new();
    let mut unpack = flate2::read::MultiGzDecoder::new(&bytes[..]);
    unpack.read_to_end(&mut out).unwrap();
    out
}

#[test]
fn local_samples_are_read_as_expected() {
    let Some(list) = std::env::var_os("FOLIOLIGHT_LOCAL_SAMPLES").map(PathBuf::from) else {
        eprintln!("skipped: FOLIOLIGHT_LOCAL_SAMPLES is not set");
        return;
    };
    let entries: Vec<Value> = serde_json::from_slice(&std::fs::read(&list).unwrap()).unwrap();
    assert!(!entries.is_empty());
    let place = |name: &Value| list.parent().unwrap().join(name.as_str().unwrap());
    let set = tempfile::tempdir().unwrap();
    std::fs::write(set.path().join("config.yaml"), "libraries: []\n").unwrap();
    let mut wrong = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        let path = place(&entry["file"]);
        let file = path.to_str().unwrap();
        let found = &run(set.path(), &["detect", "--fit", file])["data"];
        let formats = &found["recognition"]["formats"];
        if entry["format"].is_null() {
            if found["recognition"]["result"] != "not-recognized" {
                wrong.push(format!("{i}: recognized, and should not be"));
            }
        } else {
            let exact = found["recognition"]["result"] == "matches"
                && formats[0]["id"] == entry["format"]
                && formats[0]["differences"] == json!([]);
            if !exact {
                wrong.push(format!("{i}: not recognized without differences"));
            }
            let check = &found["check"];
            let clean = check["issues"] == json!([])
                && ["more", "sampled", "partial"]
                    .iter()
                    .all(|k| check[k] == false);
            if !clean {
                wrong.push(format!("{i}: the structure check is not clean"));
            }
        }
        for asked in entry["rows"].as_array().into_iter().flatten() {
            let out = set.path().join("out.csv");
            let dataset = asked["dataset"].as_str().unwrap();
            let mut args = vec!["export", file, "--dataset", dataset, "--format", "csv"];
            args.extend(["--force", "--out", out.to_str().unwrap()]);
            if let Some(filter) = asked["filter"].as_str() {
                args.extend(["--filter", filter]);
            }
            let rows = &run(set.path(), &args)["data"]["rows"];
            if rows != &asked["count"] {
                wrong.push(format!("{i}: {dataset} has {rows} records"));
            }
        }
        if entry["sameAs"].is_string() && content(&path) != content(&place(&entry["sameAs"])) {
            wrong.push(format!("{i}: the content is not the same"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
